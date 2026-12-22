"""Trains `model.onnx`: CED (a general sound tagger, https://huggingface.co/mispeech/ced-tiny, Apache-2.0) taught to tell our four
sounds from everything else in the first third of a second. Needs a GPU and `windows.npz` from `make_data.py`.

  python train.py tiny                    # or mini, small; writes model-<size>.onnx (8 bit) and prints how well it does
"""
import sys
import urllib.request
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from torch import nn

SR = 16000
DIM = {"tiny": (192, 3), "mini": (256, 4), "small": (384, 6)}
BEFORE = 800
WINDOWS = (5120, 7680)                      # as in dive_sounds.py: two and three steps of the model
PRE = SR // 5                               # what a window of the data has before the sound
STEPS, BATCH = 5000, 256


class Mel(nn.Module):
    """The model's own view of sound (torchaudio's MelSpectrogram and AmplitudeToDB), in operations ONNX has."""

    def __init__(self):
        super().__init__()
        n = torch.arange(512)
        k = torch.arange(257)[:, None]
        w = torch.hann_window(512)
        turn = 2 * torch.pi * k * n / 512
        self.register_buffer("wave", torch.cat([turn.cos() * w, -turn.sin() * w])[:, None].float())
        top = 2595 * np.log10(1 + 8000 / 700)
        edge = 700 * (10 ** (torch.linspace(0, float(top), 66) / 2595) - 1)
        f = torch.linspace(0, 8000, 257)[:, None] - edge[None]
        gap = edge[1:] - edge[:-1]
        self.register_buffer("bank", torch.minimum(f[:, :-2] / gap[:-1], -f[:, 2:] / gap[1:]).clamp(min=0).T[None].float())

    def forward(self, x):
        x = x / (x.abs().amax(1, keepdim=True) + 1e-6) * 0.5
        s = F.conv1d(F.pad(x[:, None], (256, 256), mode="reflect"), self.wave, stride=160)
        m = torch.matmul(self.bank, s[:, :257] ** 2 + s[:, 257:] ** 2)
        db = 10 * torch.log10(m.clamp(min=1e-10))
        return torch.maximum(db, db.amax((1, 2), keepdim=True) - 120)


class Attention(nn.Module):
    def __init__(self, dim, heads):
        super().__init__()
        self.heads, self.qkv, self.proj = heads, nn.Linear(dim, dim * 3), nn.Linear(dim, dim)

    def forward(self, x):
        b, n, c = x.shape
        q, k, v = self.qkv(x).reshape(b, n, 3, self.heads, c // self.heads).permute(2, 0, 3, 1, 4).unbind(0)
        a = (q @ k.transpose(-2, -1) * (c // self.heads) ** -0.5).softmax(-1)
        return self.proj((a @ v).transpose(1, 2).reshape(b, n, c))


class Mlp(nn.Module):
    def __init__(self, dim):
        super().__init__()
        self.fc1, self.fc2 = nn.Linear(dim, dim * 4), nn.Linear(dim * 4, dim)

    def forward(self, x):
        return self.fc2(F.gelu(self.fc1(x)))


class Block(nn.Module):
    def __init__(self, dim, heads):
        super().__init__()
        self.norm1, self.attn, self.norm2, self.mlp = nn.LayerNorm(dim, 1e-6), Attention(dim, heads), nn.LayerNorm(dim, 1e-6), Mlp(dim)

    def forward(self, x):
        x = x + self.attn(self.norm1(x))
        return x + self.mlp(self.norm2(x))


class Encoder(nn.Module):
    def __init__(self, dim, heads):
        super().__init__()
        self.init_bn = nn.BatchNorm2d(64)
        self.patch_embed = nn.Module()
        self.patch_embed.proj = nn.Conv2d(1, dim, 16, 16)
        self.time_pos_embed = nn.Parameter(torch.zeros(1, dim, 1, 63))
        self.freq_pos_embed = nn.Parameter(torch.zeros(1, dim, 4, 1))
        self.blocks = nn.Sequential(*[Block(dim, heads) for _ in range(12)])
        self.norm = nn.LayerNorm(dim, 1e-6)

    def forward(self, m):
        x = self.init_bn(m[:, :, None]).permute(0, 2, 1, 3)
        x = self.patch_embed.proj(x)
        x = x + self.time_pos_embed[:, :, :, :x.shape[3]] + self.freq_pos_embed
        return self.norm(self.blocks(x.flatten(2).transpose(1, 2)))


class Ced(nn.Module):
    def __init__(self, size):
        super().__init__()
        from safetensors.torch import load_file
        dim, heads = DIM[size]
        self.mel, self.encoder = Mel(), Encoder(dim, heads)
        self.outputlayer = nn.Sequential(nn.LayerNorm(dim), nn.Linear(dim, 527))
        path = Path(f"ced-{size}.safetensors")
        if not path.exists():
            urllib.request.urlretrieve(f"https://huggingface.co/mispeech/ced-{size}/resolve/main/model.safetensors", path)
        missing = self.load_state_dict(load_file(path), strict=False)
        assert all(k.startswith("mel.") for k in missing.missing_keys) and not missing.unexpected_keys, missing
        self.old, self.outputlayer = self.outputlayer, nn.Linear(dim, 5)

    def forward(self, waveform):
        return self.outputlayer(self.encoder(self.mel(waveform)).mean(1))


def room(x, g):
    """As other rooms, microphones and moments would have it."""
    n, device = len(x), x.device
    rnd = lambda *s: torch.rand(*s, device=device, generator=g)  # noqa: E731
    gauss = lambda *s: torch.randn(*s, device=device, generator=g)  # noqa: E731
    size = x.shape[1] * 2
    X = torch.fft.rfft(x, size)
    # echo: noise that dies away in 0.1 to 0.6 s
    t = torch.arange(8000, device=device) / SR
    h = gauss(n, 8000) * torch.exp(-6.9 * t / (0.1 + 0.5 * rnd(n, 1))) * (10 ** (-1.6 + 1.1 * rnd(n, 1))) * (rnd(n, 1) < 0.5)
    h[:, 0] = 1
    X = X * torch.fft.rfft(h, size)
    # a microphone that hears some pitches better than others
    tone = F.interpolate(gauss(n, 1, 8) * 5, X.shape[1], mode="linear", align_corners=True)[:, 0]
    X = X * 10 ** (tone / 20)
    y = torch.fft.irfft(X, size)[:, :x.shape[1]]
    y = y / (y.abs().amax(1, keepdim=True) + 1e-6)
    # something else going on, and hiss
    loud = lambda lo, hi: 10 ** (-(lo + (hi - lo) * rnd(n, 1)) / 20)  # noqa: E731
    other = x[torch.randperm(n, device=device, generator=g)].roll(int(rnd(1) * x.shape[1]), 1)
    y = y + other / (other.abs().amax(1, keepdim=True) + 1e-6) * loud(12, 40) * (rnd(n, 1) < 0.5)
    return y + gauss(*y.shape) * loud(25, 70)


def scores(p, y, clip, what):
    """By clip: a clip counts as heard, or as a false alarm, if any of its sounds does."""
    top, kind = p.max(1), p.argmax(1)
    for k in range(4):
        line = []
        for at in (.5, .6, .7, .8, .9, .95):
            heard = set(clip[(kind == k) & (top >= at)])
            own, others = set(clip[y == k]), set(clip[y == 4]) | set(clip[(y < 4) & (y != k)])
            line.append(f"{at} {len(heard & own) / len(own):.0%} ({len(heard - own) / len(others - own):.1%})")
        print(f"  {what} {('snap', 'clap', 'knock', 'bell')[k]}: " + "  ".join(line), flush=True)


def main():
    size = sys.argv[1]
    d = np.load("windows.npz")
    x, y, clip = torch.tensor(d["x"]).cuda(), d["y"], d["clip"]
    held = clip % 10 == 0
    model = Ced(size).cuda()
    ema = Ced(size).cuda().requires_grad_(False)
    ema.load_state_dict(model.state_dict())
    new = list(model.outputlayer.parameters())
    opt = torch.optim.AdamW([{"params": [*model.encoder.parameters()], "lr": 1e-4}, {"params": new, "lr": 1e-3}], weight_decay=0.05)
    warm = lambda s: min(1, s / 200) * 0.5 * (1 + np.cos(np.pi * s / STEPS))  # noqa: E731
    plan = torch.optim.lr_scheduler.LambdaLR(opt, warm)
    # Half of what it sees is something else; ours share the rest, and clips count the same however much is in them.
    pick = []
    for k in range(5):
        rows = np.where((y == k) & ~held)[0]
        _, back, count = np.unique(clip[rows], return_inverse=True, return_counts=True)
        pick.append((torch.tensor(rows), torch.tensor(1 / count[back])))
    Y = torch.tensor(y).cuda()
    g = torch.Generator("cuda").manual_seed(0)
    torch.manual_seed(0)

    def judge(m, window):
        m.eval()
        with torch.no_grad(), torch.autocast("cuda"):
            rows = np.where(held)[0]
            cut = x[torch.tensor(rows).cuda(), PRE - BEFORE:PRE - BEFORE + window].float() / 32000
            return torch.cat([m(c).softmax(1) for c in cut.split(512)]).float().cpu().numpy()

    for step in range(1, STEPS + 1):
        rows = torch.cat([r[torch.multinomial(w, n, True)] for (r, w), n in zip(pick, (40, 32, 32, 24, 128))]).cuda()
        at = PRE - BEFORE + int(torch.randint(-480, 481, ()))
        window = WINDOWS[step % 2]
        a = room(x[rows].float() / 32000, g)[:, at:at + window]
        model.train()
        model.encoder.init_bn.eval()
        with torch.autocast("cuda"):
            loss = F.cross_entropy(model(a), Y[rows].long(), label_smoothing=0.05)
        opt.zero_grad()
        loss.backward()
        nn.utils.clip_grad_norm_(model.parameters(), 1)
        opt.step()
        plan.step()
        with torch.no_grad():
            for e, m in zip(ema.parameters(), model.parameters()):
                e.lerp_(m, 1 - min(0.999, step / (step + 10)))
        if step % 1000 == 0:
            print(step, round(loss.item(), 3), flush=True)
            for w in WINDOWS:
                scores(judge(ema, w), y[held], clip[held], f"{w / SR:.2f}s")
    out = nn.Sequential(ema, nn.Softmax(1)).cpu().eval()
    out[0].old = None
    torch.onnx.export(out, (torch.randn(1, WINDOWS[0]),), f"model-{size}-32.onnx", input_names=["waveform"], output_names=["kinds"],
                      dynamic_axes={"waveform": {1: "n"}}, opset_version=17, dynamo=False)
    from onnxruntime.quantization import QuantType, quantize_dynamic
    quantize_dynamic(f"model-{size}-32.onnx", f"model-{size}.onnx", weight_type=QuantType.QInt8, op_types_to_quantize=["MatMul", "Gemm"])
    import onnxruntime
    for name in (f"model-{size}-32.onnx", f"model-{size}.onnx"):
        run = onnxruntime.InferenceSession(name, providers=["CPUExecutionProvider"])
        rows = np.where(held)[0][:600]
        a = d["x"][rows, PRE - BEFORE:PRE - BEFORE + WINDOWS[0]].astype(np.float32) / 32000
        p = np.concatenate([run.run(None, {"waveform": r[None]})[0] for r in a])
        print(name, Path(name).stat().st_size, "bytes, differs by", np.abs(p - judge(ema.cuda(), WINDOWS[0])[:600]).max().round(3), flush=True)
    print("DONE")


if __name__ == "__main__":
    main()
