"""Lays screenshots out side by side for review:  python3 contact.py out.png cols a.png b.png …"""
import sys, cairo
out, cols, files = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
imgs = [cairo.ImageSurface.create_from_png(f) for f in files]
w, h = max(i.get_width() for i in imgs), max(i.get_height() for i in imgs)
rows = (len(imgs) + cols - 1) // cols
sheet = cairo.ImageSurface(cairo.FORMAT_RGB24, cols * w + (cols - 1) * 8, rows * h + (rows - 1) * 8)
c = cairo.Context(sheet); c.set_source_rgb(0.55, 0.53, 0.52); c.paint()
for n, img in enumerate(imgs):
    c.set_source_surface(img, (n % cols) * (w + 8), (n // cols) * (h + 8)); c.paint()
sheet.write_to_png(out)
