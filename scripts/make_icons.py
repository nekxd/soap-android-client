#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Рисует PNG-иконки Holo-интерфейса без внешних ассетов (только Pillow)."""
import math
import os
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "android", "res", "drawable-xhdpi")
os.makedirs(OUT, exist_ok=True)

SS = 8  # суперсэмплинг
SIZE = 24  # dp


def new_icon():
    return Image.new("RGBA", (SIZE * SS, SIZE * SS), (0, 0, 0, 0))


def save(img, name, out_size=48):
    img = img.resize((out_size, out_size), Image.LANCZOS)
    img.save(os.path.join(OUT, name))
    print("icon", name, out_size)


def S(v):
    return int(round(v * SS))


def line(d, pts, width=2.0, fill=(255, 255, 255, 255)):
    d.line([(S(x), S(y)) for x, y in pts], fill=fill, width=S(width), joint="curve")


def circle(d, cx, cy, r, fill=None, outline=None, width=2.0):
    box = [S(cx - r), S(cy - r), S(cx + r), S(cy + r)]
    d.ellipse(box, fill=fill, outline=outline, width=S(width))


def polygon(d, pts, fill):
    d.polygon([(S(x), S(y)) for x, y in pts], fill=fill)


WHITE = (255, 255, 255, 255)

# --- overflow (три точки) ---
img = new_icon(); d = ImageDraw.Draw(img)
for y in (6, 12, 18):
    circle(d, 12, y, 1.9, fill=WHITE)
save(img, "ic_menu_overflow.png")

# --- refresh (круговая стрелка) ---
img = new_icon(); d = ImageDraw.Draw(img)
cx, cy, r = 12, 12, 7.2
box = [S(cx - r), S(cy - r), S(cx + r), S(cy + r)]
d.arc(box, start=40, end=330, fill=WHITE, width=S(2.3))
ang = math.radians(35)
tip = (cx + r * math.cos(ang), cy - r * math.sin(ang))
# наконечник стрелки на конце дуги
tx, ty = tip
polygon(d, [(tx + 2.6, ty - 0.6), (tx - 2.4, ty - 2.6), (tx - 0.8, ty + 2.8)], WHITE)
save(img, "ic_refresh.png")

# --- star ---
img = new_icon(); d = ImageDraw.Draw(img)
pts = []
for i in range(10):
    rr = 8.6 if i % 2 == 0 else 3.9
    a = -math.pi / 2 + i * math.pi / 5
    pts.append((12 + rr * math.cos(a), 12.6 + rr * math.sin(a)))
polygon(d, pts, WHITE)
save(img, "ic_star.png")

# --- bookmark ---
img = new_icon(); d = ImageDraw.Draw(img)
polygon(d, [(6.5, 4), (17.5, 4), (17.5, 20.5), (12, 16.4), (6.5, 20.5)], WHITE)
save(img, "ic_bookmarks.png")

# --- theme (контраст) ---
img = new_icon(); d = ImageDraw.Draw(img)
circle(d, 12, 12, 8.2, outline=WHITE, width=2.0)
d.pieslice([S(3.8), S(3.8), S(20.2), S(20.2)], start=90, end=270, fill=WHITE)
save(img, "ic_theme.png")

# --- share ---
img = new_icon(); d = ImageDraw.Draw(img)
line(d, [(6, 12), (17, 6)], 1.8)
line(d, [(6, 12), (17, 18)], 1.8)
for (x, y) in ((6, 12), (17, 6), (17, 18)):
    circle(d, x, y, 2.4, fill=WHITE)
save(img, "ic_share.png")

# --- external ---
img = new_icon(); d = ImageDraw.Draw(img)
line(d, [(14, 5), (5.5, 5.5), (5.5, 19), (19, 19), (19, 11)], 2.0)
line(d, [(10.5, 13.5), (19.5, 4.5)], 2.2)
line(d, [(13.5, 4.5), (19.5, 4.5), (19.5, 10.5)], 2.2)
save(img, "ic_external.png")

# --- about (i) ---
img = new_icon(); d = ImageDraw.Draw(img)
circle(d, 12, 12, 8.6, outline=WHITE, width=2.0)
circle(d, 12, 7.9, 1.25, fill=WHITE)
line(d, [(12, 11), (12, 17)], 2.3)
save(img, "ic_about.png")

# --- clear (корзина) ---
img = new_icon(); d = ImageDraw.Draw(img)
line(d, [(4.5, 7), (19.5, 7)], 2.0)
line(d, [(9.5, 7), (9.5, 4.5), (14.5, 4.5), (14.5, 7)], 2.0)
line(d, [(6.5, 7), (7.5, 20), (16.5, 20), (17.5, 7)], 2.0)
line(d, [(10, 10.5), (10.5, 17)], 1.6)
line(d, [(14, 10.5), (13.5, 17)], 1.6)
save(img, "ic_clear.png")

# --- exit ---
img = new_icon(); d = ImageDraw.Draw(img)
line(d, [(12, 4.5), (5, 4.5), (5, 19.5), (12, 19.5)], 2.0)
line(d, [(10, 12), (20, 12)], 2.2)
line(d, [(16, 8), (20, 12), (16, 16)], 2.2)
save(img, "ic_exit.png")

# --- zapret (щит с молнией) ---
img = new_icon(); d = ImageDraw.Draw(img)
polygon(d, [(12, 2.6), (19.2, 5.6), (19.2, 11.8), (12, 21.2), (4.8, 11.8), (4.8, 5.6)], WHITE)
polygon(d, [(13.2, 5.8), (8.6, 12.6), (11.7, 12.6), (10.6, 18.2), (15.4, 11.0), (12.3, 11.0)], (17, 25, 32, 255))
save(img, "ic_zapret.png")

# --- иконка приложения ---
L = 384
img = Image.new("RGBA", (L, L), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
# фон: скруглённый квадрат с градиентом
grad = Image.new("RGBA", (L, L))
gd = ImageDraw.Draw(grad)
for y in range(L):
    t = y / (L - 1)
    r = int(0x22 + (0x0a - 0x22) * t)
    g = int(0x30 + (0x0e - 0x30) * t)
    b = int(0x3d + (0x13 - 0x3d) * t)
    gd.line([(0, y), (L, y)], fill=(r, g, b, 255))
mask = Image.new("L", (L, L), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, L - 1, L - 1], radius=76, fill=255)
img.paste(grad, (0, 0), mask)
d = ImageDraw.Draw(img)
# синий круг
d.ellipse([L // 2 - 132, L // 2 - 132, L // 2 + 132, L // 2 + 132], fill=(51, 181, 229, 255))
# дуга-блик
d.ellipse([L // 2 - 132, L // 2 - 132, L // 2 + 132, L // 2 + 132], outline=(102, 211, 240, 120), width=10)
font = None
for fp in (r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arial.ttf"):
    if os.path.exists(fp):
        font = ImageFont.truetype(fp, 190)
        break
if font:
    txt = "@"
    bb = d.textbbox((0, 0), txt, font=font)
    w, h = bb[2] - bb[0], bb[3] - bb[1]
    d.text(((L - w) // 2 - bb[0], (L - h) // 2 - bb[1] - 6), txt, font=font, fill=(7, 20, 28, 255))
img = img.resize((96, 96), Image.LANCZOS)
img.save(os.path.join(OUT, "ic_launcher.png"))
print("icon ic_launcher.png 96")
