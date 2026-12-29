#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Готовит графику бренда Soap из исходников в assets/branding/:
  • logo_site.png  — исходный оранжевый логотип @ в стиле сайта (от пользователя);
  • logo_at.png    — логотип @ с прозрачным фоном (шапка приложения, error page);
  • larpkate.png   — иконка проекта LarpKate Mobile (48x48, для плитки на главной);
  • android/res/drawable-*/ic_launcher.png — иконка приложения из icon.png
    (зелёная «soap for Android» от пользователя).
"""
import os
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BRAND = os.path.join(ROOT, "assets", "branding")
FONTS = os.path.join(ROOT, "assets", "fonts")
RES = os.path.join(ROOT, "android", "res")


def font(size, bold=True):
    fn = "Roboto-Bold.ttf" if bold else "Roboto-Regular.ttf"
    return ImageFont.truetype(os.path.join(FONTS, fn), size)


def make_logo_at():
    """Вырезает оранжевый @ из logo_site.png и делает белый фон прозрачным."""
    src = Image.open(os.path.join(BRAND, "logo_site.png")).convert("RGBA")
    w, h = src.size
    sp = src.load()
    xs, ys = [], []
    for y in range(h):
        for x in range(w):
            r, g, b, a = sp[x, y]
            if a > 10 and not (r > 240 and g > 240 and b > 240):
                xs.append(x)
                ys.append(y)
    if not xs:
        raise SystemExit("logo_site.png: не найдены непрозрачные пиксели логотипа")
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    half = max(x1 - x0, y1 - y0) // 2 + 4
    crop = src.crop((cx - half, cy - half, cx + half, cy + half))
    out = Image.new("RGBA", crop.size, (0, 0, 0, 0))
    cp, op = crop.load(), out.load()
    for y in range(crop.size[1]):
        for x in range(crop.size[0]):
            r, g, b, a = cp[x, y]
            if a <= 10:
                continue
            m = min(r, g, b)
            na = 255 - m
            if na <= 2:
                continue
            nr = max(0, min(255, int(round((r - (255 - na)) * 255 / na))))
            ng = max(0, min(255, int(round((g - (255 - na)) * 255 / na))))
            nb = max(0, min(255, int(round((b - (255 - na)) * 255 / na))))
            op[x, y] = (nr, ng, nb, na)
    out = out.resize((96, 96), Image.LANCZOS)
    out.save(os.path.join(BRAND, "logo_at.png"))
    # копия как drawable для ImageView в шапке
    out.save(os.path.join(RES, "drawable-xhdpi", "ic_logo_at.png"))
    print("logo_at.png", out.size)


def make_larpkate():
    """Иконка LarpKate Mobile в стиле Holo: синий квадрат с буквами LK."""
    size = 192
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    grad = Image.new("RGBA", (size, size))
    gd = ImageDraw.Draw(grad)
    for y in range(size):
        t = y / (size - 1)
        gd.line([(0, y), (size, y)], fill=(int(0x4f + (0x1b - 0x4f) * t), int(0xc3 + (0x8f - 0xc3) * t), int(0xf7 + (0xbd - 0xf7) * t), 255))
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, size - 1, size - 1], radius=34, fill=255)
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    f = font(86, True)
    bb = d.textbbox((0, 0), "LK", font=f)
    tw, th = bb[2] - bb[0], bb[3] - bb[1]
    d.text(((size - tw) // 2 - bb[0], (size - th) // 2 - bb[1] - 4), "LK", font=f, fill=(255, 255, 255, 255))
    out = img.resize((48, 48), Image.LANCZOS)
    out.save(os.path.join(BRAND, "larpkate.png"))
    print("larpkate.png", out.size)


def make_launcher_icons():
    """Иконка приложения из icon.png (зелёная «soap for Android»)."""
    src = Image.open(os.path.join(BRAND, "icon.png")).convert("RGBA")
    dens = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    for name, px in dens.items():
        d = os.path.join(RES, "drawable-" + name)
        os.makedirs(d, exist_ok=True)
        src.resize((px, px), Image.LANCZOS).save(os.path.join(d, "ic_launcher.png"))
    print("launcher icons written")


if __name__ == "__main__":
    make_logo_at()
    make_larpkate()
    make_launcher_icons()
