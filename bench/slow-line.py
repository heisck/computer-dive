#!/usr/bin/env python3
"""A slow line between a program and the internet, for measuring under the conditions people really have: a local HTTPS proxy that passes the encrypted bytes on at a set rate.
slow-line.py PORT UP_KBIT DOWN_KBIT DELAY_MS [STALL_EVERY_S STALL_MS]     then: HTTPS_PROXY=http://127.0.0.1:PORT command"""
import asyncio, sys, time
port, up, down, delay, every, stall = (list(map(float, sys.argv[1:])) + [0, 0])[:6]
class Way:
    """One direction, shared by all connections as on a real line."""
    def __init__(s, kbit): s.rate, s.free = kbit * 125, 0.0
    def book(s, n):
        now = time.monotonic(); s.free = max(s.free, now) + n / s.rate
        if every and s.free % every < stall / 1000: s.free += stall / 1000
        return s.free + delay / 2000
async def pump(r, w, way):
    q = asyncio.Queue(64)
    async def send():
        while (x := await q.get())[1]:
            await asyncio.sleep(max(0, x[0] - time.monotonic())); w.write(x[1]); await w.drain()
        w.close()
    t = asyncio.create_task(send())
    try:
        while b := await r.read(4096): await q.put((way.book(len(b)), b))
    finally: await q.put((0, b"")); await t
async def serve(r, w):
    head = await r.readuntil(b"\r\n\r\n"); host, p = head.split()[1].decode().rsplit(":", 1)
    if not head.startswith(b"CONNECT"): return w.close()
    R, W = await asyncio.open_connection(host, int(p)); w.write(b"HTTP/1.1 200 OK\r\n\r\n")
    await asyncio.gather(pump(r, W, U), pump(R, w, D), return_exceptions=True)
U, D = Way(up), Way(down)
async def main():
    async with await asyncio.start_server(serve, "127.0.0.1", int(port)): await asyncio.Event().wait()
asyncio.run(main())
