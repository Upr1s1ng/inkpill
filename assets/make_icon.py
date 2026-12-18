"""Renders the app icon (assets/icon.png, assets/icon.ico) (embedded into the exe by build.rs via assets/app.rc). Run: python assets/make_icon.py"""
import io, struct
from PIL import Image, ImageDraw, ImageFilter

S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
# Squircle-ish tile with an indigo -> violet diagonal gradient.
grad = Image.new("RGBA", (S, S))
px = grad.load()
for y in range(S):
    for x in range(S):
        t = (x + y) / (2 * S)
        px[x, y] = (int(34 + 70 * t), int(30 + 34 * t), int(86 + 110 * t), 255)
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((24, 24, S - 24, S - 24), radius=230, fill=255)
img.paste(grad, (0, 0), mask)
# Soft aurora glow low-left.
glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(glow).ellipse((60, 520, 700, 1100), fill=(110, 200, 255, 120))
glow = glow.filter(ImageFilter.GaussianBlur(120))
img = Image.alpha_composite(img, Image.composite(glow, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mask))
d = ImageDraw.Draw(img)
# The island: a dark pill with a lit rim, two eyes.
pill = (190, 250, S - 190, 470)
sh = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(sh).rounded_rectangle((pill[0], pill[1] + 24, pill[2], pill[3] + 24), radius=140, fill=(0, 0, 0, 150))
img = Image.alpha_composite(img, sh.filter(ImageFilter.GaussianBlur(26)))
d = ImageDraw.Draw(img)
d.rounded_rectangle(pill, radius=140, fill=(12, 13, 22, 255), outline=(255, 255, 255, 90), width=6)
for ex in (S // 2 - 120, S // 2 + 120):
    d.ellipse((ex - 38, 360 - 38, ex + 38, 360 + 38), fill=(255, 255, 255, 255))
# Ripples spreading down from the island.
for i, a in enumerate((230, 140, 70)):
    r = 190 + i * 110
    d.arc((S // 2 - r, 470 - r + 40, S // 2 + r, 470 + r + 40), 48, 132, fill=(255, 255, 255, a), width=24)
img.save("assets/icon.png")

sizes = [256, 128, 64, 48, 32, 24, 16]
pngs = []
for n in sizes:
    b = io.BytesIO()
    img.resize((n, n), Image.LANCZOS).save(b, "PNG")
    pngs.append((n, b.getvalue()))
# .ico
ico = struct.pack("<HHH", 0, 1, len(pngs))
off = 6 + 16 * len(pngs)
body = b""
for n, data in pngs:
    ico += struct.pack("<BBBBHHII", 0 if n == 256 else n, 0 if n == 256 else n, 0, 0, 1, 32, len(data), off + len(body))
    body += data
open("assets/icon.ico", "wb").write(ico + body)

print("ok")
