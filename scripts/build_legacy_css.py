#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Собирает assets/holo/holo.css (совместимый со старым WebKit Android 2.3)
из scripts/holo-modern.css и scripts/holo-legacy-fixes.css.

Что делает:
  • подставляет значения CSS-переменных (var(--x)) литералами;
  • заменяет flex/grid-раскладку на block + ручные правила из legacy-fixes;
  • добавляет -webkit-префиксы (border-radius, box-shadow, transform, ...);
  • переводит linear-gradient() в старый синтаксис -webkit-gradient();
  • дублирует @keyframes как @-webkit-keyframes;
  • убирает свойства, которых нет в WebKit 533 (Android 2.3).
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "scripts", "holo-modern.css")
FIXES = os.path.join(ROOT, "scripts", "holo-legacy-fixes.css")
OUT = os.path.join(ROOT, "assets", "holo", "holo.css")

DROP_PROPS = {
    "color-scheme", "flex", "flex-direction", "flex-wrap", "flex-flow",
    "flex-grow", "flex-shrink", "flex-basis", "align-items", "align-content",
    "align-self", "justify-content", "gap", "row-gap", "column-gap", "order",
    "grid-template-columns", "grid-template-rows", "grid-auto-flow",
    "font-variant-numeric", "object-fit", "scrollbar-width", "filter",
    "-webkit-line-clamp", "-webkit-box-orient", "text-size-adjust",
}

PREFIX = {
    "border-radius": ["-webkit-border-radius"],
    "border-top-left-radius": ["-webkit-border-top-left-radius"],
    "border-top-right-radius": ["-webkit-border-top-right-radius"],
    "border-bottom-left-radius": ["-webkit-border-bottom-left-radius"],
    "border-bottom-right-radius": ["-webkit-border-bottom-right-radius"],
    "box-shadow": ["-webkit-box-shadow"],
    "transform": ["-webkit-transform"],
    "transform-origin": ["-webkit-transform-origin"],
    "box-sizing": ["-webkit-box-sizing"],
    "background-size": ["-webkit-background-size"],
    "transition": ["-webkit-transition"],
    "transition-property": ["-webkit-transition-property"],
    "transition-duration": ["-webkit-transition-duration"],
    "animation": ["-webkit-animation"],
    "animation-delay": ["-webkit-animation-delay"],
    "animation-duration": ["-webkit-animation-duration"],
    "animation-name": ["-webkit-animation-name"],
    "animation-fill-mode": ["-webkit-animation-fill-mode"],
    "animation-timing-function": ["-webkit-animation-timing-function"],
    "animation-iteration-count": ["-webkit-animation-iteration-count"],
    "user-select": ["-webkit-user-select"],
}

DIRECTIONS = {
    "180deg": "left top, left bottom", "to bottom": "left top, left bottom",
    "0deg": "left bottom, left top", "to top": "left bottom, left top",
    "90deg": "left top, right top", "to right": "left top, right top",
    "270deg": "right top, left top", "to left": "right top, left top",
    "155deg": "left top, right bottom", "135deg": "left top, right bottom",
    "45deg": "left bottom, right top", "315deg": "right top, left bottom",
    "-45deg": "right top, left bottom",
}

DECL_RE = re.compile(r"^(\s*)([a-zA-Z-]+)\s*:\s*(.*?)(\s*!important)?;\s*$")


def split_top(text, sep=","):
    parts, depth, cur = [], 0, []
    for ch in text:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == sep and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    parts.append("".join(cur))
    return parts


def convert_linear(value):
    """linear-gradient(...) -> старый -webkit-gradient(...) или None."""
    m = re.search(r"linear-gradient\((.*)\)", value)
    if not m:
        return None
    parts = [p.strip() for p in split_top(m.group(1))]
    if len(parts) < 3:
        return None
    direction = parts[0].lower()
    if direction not in DIRECTIONS:
        return None
    raw_stops = parts[1:]
    stops = []
    for s in raw_stops:
        mm = re.match(r"^(.*?)\s+(-?\d+(?:\.\d+)?)%$", s)
        if mm:
            stops.append((mm.group(1).strip(), float(mm.group(2))))
        else:
            stops.append((s, None))
    # неявные позиции
    n = len(stops)
    if stops[0][1] is None:
        stops[0] = (stops[0][0], 0.0)
    if stops[-1][1] is None:
        stops[-1] = (stops[-1][0], 100.0)
    if n >= 3:
        for i in range(1, n - 1):
            if stops[i][1] is None:
                prev_pos = stops[i - 1][1]
                stops[i] = (stops[i][0], round(prev_pos + (100.0 - prev_pos) / (n - i), 1))
    out = []
    for i, (color, pos) in enumerate(stops):
        color = re.sub(r"\s+", " ", color)
        if i == 0 and pos <= 0:
            out.append("from(%s)" % color)
        elif i == n - 1 and pos >= 100:
            out.append("to(%s)" % color)
        else:
            out.append("color-stop(%s%%, %s)" % (("%g" % pos), color))
    return "-webkit-gradient(linear, %s, %s)" % (DIRECTIONS[direction], ", ".join(out))


def process_decl(line, stats):
    m = DECL_RE.match(line)
    if not m:
        return [line]
    indent, prop, value, imp = m.group(1), m.group(2), m.group(3).strip(), (m.group(4) or "")
    if prop.startswith("--") or prop in DROP_PROPS:
        stats["dropped"] += 1
        return []
    if prop.startswith(("-moz-", "-ms-", "-o-")):
        stats["dropped"] += 1
        return []
    if prop == "display" and value.split()[0] in ("flex", "inline-flex", "grid", "inline-grid", "-webkit-box"):
        stats["display"] += 1
        new_val = "inline-block" if "inline" in value.split()[0] else "block"
        return ["%sdisplay: %s;\n" % (indent, new_val)]
    if "vh" in value:
        if prop == "height":
            value = "320px"
        elif prop in ("min-height", "max-height"):
            stats["dropped"] += 1
            return []
    if "calc(" in value and prop == "width":
        value = "74%"
    if "radial-gradient" in value:
        stats["radial"] += 1
    if "linear-gradient" in value:
        legacy = convert_linear(value)
        if legacy:
            stats["gradients"] += 1
            return ["%s%s: %s%s;\n" % (indent, prop, legacy, imp), "%s%s: %s%s;\n" % (indent, prop, value, imp)]
        stats["grad_fail"] += 1

    out = []
    if prop in PREFIX and not value.startswith("-webkit-"):
        for p in PREFIX[prop]:
            out.append("%s%s: %s%s;\n" % (indent, p, value, imp))
    out.append("%s%s: %s%s;\n" % (indent, prop, value, imp))
    if prop == "overflow-wrap":
        out.append("%sword-wrap: %s%s;\n" % (indent, value, imp))
    return out


def transform_lines(lines, stats, in_keyframes=False):
    out = []
    i = 0
    while i < len(lines):
        line = lines[i]
        stripped = line.strip()
        if stripped.startswith("@keyframes"):
            # Собираем блок целиком по балансу скобок.
            block = [line]
            depth = line.count("{") - line.count("}")
            i += 1
            while i < len(lines) and depth > 0:
                block.append(lines[i])
                depth += lines[i].count("{") - lines[i].count("}")
                i += 1
            body = transform_lines(block[1:-1], stats, in_keyframes=True)
            for prefix in ("@-webkit-keyframes", "@keyframes"):
                head = re.sub(r"^(\s*)@keyframes", r"\1" + prefix, block[0])
                out.extend([head] + body + [block[-1]])
            continue
        out.extend(process_decl(line, stats))
        i += 1
    return out


def main():
    src = open(SRC, encoding="utf-8").read()

    # 1. Многострочные градиенты (два места) сводим к одному linear-gradient.
    src = re.sub(
        r"background:\s*\n\s*radial-gradient\([^;]*?linear-gradient\([^;]*?!important;",
        "background: linear-gradient(180deg, #0c131a 0%, #0a0e13 42%, #080b0f 100%) !important;",
        src, count=1, flags=re.S)
    src = re.sub(
        r"background:\s*\n\s*radial-gradient\([^;]*?linear-gradient\([^;]*?!important;",
        "background: linear-gradient(180deg, #173c58 0%, #112737 46%, #101a23 100%) !important;",
        src, count=1, flags=re.S)

    # 2. Значения переменных.
    variables = dict(re.findall(r"^\s*(--[a-zA-Z0-9-]+)\s*:\s*([^;]+);", src, re.M))
    src = re.sub(r"var\((--[a-zA-Z0-9-]+)\)", lambda m: variables[m.group(1)].strip(), src)
    src = re.sub(r"^[ \t]*--[a-zA-Z0-9-]+\s*:[^;]*;\s*\n", "", src, flags=re.M)

    stats = {k: 0 for k in ("dropped", "display", "gradients", "grad_fail", "radial")}
    lines = transform_lines(src.splitlines(keepends=True), stats)

    header = ("/* Soap Holo — встроенная Holo-тема для soap.ynd.su.\n"
              "   Сгенерировано scripts/build_legacy_css.py из scripts/holo-modern.css\n"
              "   и scripts/holo-legacy-fixes.css. Совместимо с WebKit Android 2.3:\n"
              "   без CSS-переменных, flexbox и grid; с -webkit-префиксами и старым\n"
              "   синтаксисом -webkit-gradient(). Палитра и приёмы — по holo-web (MIT). */\n\n")
    fixes = open(FIXES, encoding="utf-8").read() if os.path.exists(FIXES) else ""
    result = header + "".join(lines) + "\n" + fixes
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write(result)
    print("written", OUT, len(result), "chars; stats:", stats)
    bad = []
    for i, l in enumerate(result.splitlines(), 1):
        if re.search(r"var\(--|display:\s*(inline-)?flex|display:\s*grid|\bgap:|\bcalc\(|\d+vh\b|grid-template", l):
            bad.append((i, l.strip()[:110]))
    print("leftovers:", len(bad))
    for b in bad[:25]:
        print("  ", b[0], b[1])


if __name__ == "__main__":
    main()
