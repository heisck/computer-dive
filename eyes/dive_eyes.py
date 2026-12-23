"""Copies live screen frames from PipeWire into shared memory for the core.
Usage: dive_eyes.py <pipewire node id> <shared file>. Prints one line (the frame number) per frame.
Layout: 8 u64 words (sequence, width, height, 0, time of slot 0..2 in µs, 0), then 3 frame slots of width*height*4 BGRx."""
import ctypes, mmap, os, struct, sys, time
import gi
gi.require_version("Gst", "1.0"); gi.require_version("GstApp", "1.0")
from gi.repository import Gst, GstApp  # noqa: F401  (GstApp adds pull_sample)

# Python's buf.map hands out a copy of the whole frame, so each one was copied twice and its memory asked for anew. Mapping
# it ourselves leaves the one copy into shared memory.
class Map(ctypes.Structure):
    _fields_ = [("memory", ctypes.c_void_p), ("flags", ctypes.c_int), ("data", ctypes.c_void_p), ("size", ctypes.c_size_t),
                ("maxsize", ctypes.c_size_t), ("user", ctypes.c_void_p * 4), ("reserved", ctypes.c_void_p * 4)]


gst = ctypes.CDLL("libgstreamer-1.0.so.0")
gst.gst_buffer_map.argtypes = [ctypes.c_void_p, ctypes.POINTER(Map), ctypes.c_int]
gst.gst_buffer_unmap.argtypes = [ctypes.c_void_p, ctypes.POINTER(Map)]


def frame(buf, put):
    """Has `put` take what is in the buffer, by its address and size."""
    # The address is what hash() gives, but nothing promises that; where the buffer doesn't tell the same itself, it is the slow way.
    at, m = hash(buf), Map()
    if f"at 0x{at:x})" not in repr(buf):
        ok, m = buf.map(Gst.MapFlags.READ)
        if ok: data = m.data; put(ctypes.cast(data, ctypes.c_void_p).value, m.size); buf.unmap(m)
    elif gst.gst_buffer_map(at, m, 1):  # 1: for reading
        put(m.data, m.size); gst.gst_buffer_unmap(at, m)


node, path = sys.argv[1], sys.argv[2]
Gst.init(None)
pipe = Gst.parse_launch(f"pipewiresrc path={node} do-timestamp=true keepalive-time=1000 ! video/x-raw,format=BGRx ! appsink name=s max-buffers=1 drop=true sync=false")
sink = pipe.get_by_name("s")
bus, parent = pipe.get_bus(), os.getppid()
pipe.set_state(Gst.State.PLAYING)
HEAD, mem, size, seq, out = 64, None, None, 0, sys.stdout
while True:
    sample = sink.try_pull_sample(Gst.SECOND)
    if sample is None:
        # A stream that broke says so here only, never with an end of stream; the core starts us again.
        if broke := bus.pop_filtered(Gst.MessageType.ERROR):
            print(f"dive-eyes: screen stream broke: {broke.parse_error()[0].message}", file=sys.stderr, flush=True); break
        # Orphans go to whoever collects them, which in a user session is not process 1.
        if sink.is_eos() or os.getppid() != parent: break
        continue
    c = sample.get_caps().get_structure(0); w, h = c.get_value("width"), c.get_value("height")
    if size is None:
        size = (w, h); fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_TRUNC, 0o600)
        os.ftruncate(fd, HEAD + 3 * w * h * 4); mem = mmap.mmap(fd, HEAD + 3 * w * h * 4)
        base = ctypes.addressof(ctypes.c_char.from_buffer(mem))
        struct.pack_into("<QQ", mem, 8, w, h)
    if (w, h) != size: break  # the monitor changed; the core starts us again
    slot, whole = (seq + 1) % 3, False
    def put(data, size):
        global whole
        at = base + HEAD + slot * w * h * 4; stride = size // h; whole = stride >= w * 4
        if stride == w * 4: ctypes.memmove(at, data, w * h * 4)
        elif whole:
            for y in range(h): ctypes.memmove(at + y * w * 4, data + y * stride, w * 4)
    frame(sample.get_buffer(), put)
    if not whole: continue
    seq += 1
    struct.pack_into("<Q", mem, 32 + slot * 8, time.monotonic_ns() // 1000)
    struct.pack_into("<Q", mem, 0, seq)
    try: out.write(f"{seq}\n"); out.flush()
    except BrokenPipeError: break
os._exit(0)  # not set_state(NULL): on a broken stream it never returns, and the core waits for us to be gone
