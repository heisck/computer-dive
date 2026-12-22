"""Makes a three-minute film with a different scene every 9 seconds; one has a face with sunglasses."""
import subprocess, sys, cairo, gi
gi.require_version("Pango","1.0"); gi.require_version("PangoCairo","1.0")
from gi.repository import Pango, PangoCairo
FACES="🐘 🚲 🌋 🍉 ⛵ 🦉 🎻 🏔 🚜 🌵 🐙 🎈 🕰 😎 🚀 🐢 🍄 🎡 🦋 🏝".split(); p=None
p=subprocess.Popen(["ffmpeg","-y","-loglevel","error","-f","rawvideo","-pix_fmt","bgra","-s","640x360","-r","1","-i","-","-r","12","-pix_fmt","yuv420p","-c:v","libvpx","-b:v","400k","-g","12",sys.argv[1]],stdin=subprocess.PIPE)
for n,e in enumerate(FACES):
    s=cairo.ImageSurface(cairo.FORMAT_RGB24,640,360); c=cairo.Context(s); h=(n*0.37)%1; c.set_source_rgb(.35+.5*h,.75-.4*h,.4+.3*((n*.61)%1)); c.paint()
    l=PangoCairo.create_layout(c); l.set_font_description(Pango.FontDescription("Noto Color Emoji 110")); l.set_text(e,-1); c.move_to(220,70); PangoCairo.show_layout(c,l); s.flush()
    for _ in range(9): p.stdin.write(bytes(s.get_data()))
p.stdin.close(); p.wait()
