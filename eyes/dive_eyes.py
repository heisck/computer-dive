"""Copies live screen frames from PipeWire into shared memory for the core.
Usage: dive_eyes.py <pipewire node id> <shared file>. Prints one line (the frame number) per frame.
Layout: 8 u64 words (sequence, width, height, 0, time of slot 0..2 in µs, 0), then 3 frame slots of width*height*4 BGRx."""
import mmap, os, struct, sys, time
import gi
gi.require_version("Gst", "1.0"); gi.require_version("GstApp", "1.0")
from gi.repository import Gst, GstApp  # noqa: F401  (GstApp adds pull_sample)

node, path = sys.argv[1], sys.argv[2]
Gst.init(None)
pipe = Gst.parse_launch(f"pipewiresrc path={node} do-timestamp=true keepalive-time=1000 ! video/x-raw,format=BGRx ! appsink name=s max-buffers=1 drop=true sync=false")
sink = pipe.get_by_name("s")
pipe.set_state(Gst.State.PLAYING)
HEAD, mem, size, seq, out = 64, None, None, 0, sys.stdout
while True:
    sample = sink.try_pull_sample(Gst.SECOND)
    if sample is None:
        if sink.is_eos() or os.getppid() == 1: break
        continue
    c = sample.get_caps().get_structure(0); w, h = c.get_value("width"), c.get_value("height")
    if size is None:
        size = (w, h); fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_TRUNC, 0o600)
        os.ftruncate(fd, HEAD + 3 * w * h * 4); mem = mmap.mmap(fd, HEAD + 3 * w * h * 4)
        struct.pack_into("<QQ", mem, 8, w, h)
    if (w, h) != size: break  # the monitor changed; the core starts us again
    buf = sample.get_buffer(); ok, m = buf.map(Gst.MapFlags.READ)
    if not ok: continue
    seq += 1; slot = seq % 3; at = HEAD + slot * w * h * 4; stride = m.size // h
    if stride == w * 4: mem[at:at + w * h * 4] = m.data[:w * h * 4]
    else:
        for y in range(h): mem[at + y * w * 4:at + (y + 1) * w * 4] = m.data[y * stride:y * stride + w * 4]
    buf.unmap(m)
    struct.pack_into("<Q", mem, 32 + slot * 8, time.monotonic_ns() // 1000)
    struct.pack_into("<Q", mem, 0, seq)
    try: out.write(f"{seq}\n"); out.flush()
    except BrokenPipeError: break
pipe.set_state(Gst.State.NULL)
