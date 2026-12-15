#!/usr/bin/env python3
"""Draw the generic icon set: db/icons/generic/svg/*.svg, rendered to *.png.

One icon per field, used when nothing more specific matches. Glyphs are drawn
on a 24-unit grid and kept inside the middle of the tile, because Discord
crops the small image to a circle. Needs rsvg-convert.
"""
import pathlib, subprocess

OUT = pathlib.Path(__file__).resolve().parent.parent / "db" / "icons" / "generic"

def rect(x, y, w, h, r=1.5, fill=False):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}"{" fill=\"currentColor\"" if fill else ""}/>'
def line(*p): return f'<path d="M{p[0]} {p[1]}' + "".join(f" L{p[i]} {p[i+1]}" for i in range(2, len(p), 2)) + '"/>'
def circle(x, y, r, fill=False): return f'<circle cx="{x}" cy="{y}" r="{r}"{" fill=\"currentColor\"" if fill else ""}/>'
def path(d): return f'<path d="{d}"/>'

# name: (accent colour, glyph)
ICONS = {
 "os":        ("#5865f2", rect(3, 4, 18, 16, 2) + line(3, 9, 21, 9) + circle(6, 6.5, .6, True) + circle(8.5, 6.5, .6, True)),
 "kernel":    ("#eb459e", path("M12 2.5 L20.2 7.2 V16.8 L12 21.5 L3.8 16.8 V7.2 Z") + circle(12, 12, 3.2)),
 "cpu":       ("#ed4245", rect(6.5, 6.5, 11, 11, 2) + rect(10, 10, 4, 4, .8) +
               "".join(line(x, 3, x, 6.5) + line(x, 17.5, x, 21) + line(3, x, 6.5, x) + line(17.5, x, 21, x) for x in (9.5, 14.5))),
 "gpu":       ("#57f287", rect(4, 7, 17, 10, 1.5) + line(2, 5, 4, 5, 4, 19) + circle(9.5, 12, 2.6) + circle(16, 12, 2.6) + line(7, 17, 7, 19.5) + line(11, 17, 11, 19.5)),
 "memory":    ("#fee75c", rect(2, 7.5, 20, 8, 1) + rect(5, 10, 3, 3, .5) + rect(10.5, 10, 3, 3, .5) + rect(16, 10, 3, 3, .5) + line(6, 15.5, 6, 18) + line(10, 15.5, 10, 18) + line(14, 15.5, 14, 18) + line(18, 15.5, 18, 18)),
 "packages":  ("#f0b232", path("M12 2.8 L20.5 7.4 V16.6 L12 21.2 L3.5 16.6 V7.4 Z") + line(3.5, 7.4, 12, 12, 20.5, 7.4) + line(12, 12, 12, 21.2) + line(7.7, 5.1, 16.3, 9.7)),
 "shell":     ("#3ba55d", line(5, 7, 11, 12, 5, 17) + line(13, 17.5, 19.5, 17.5)),
 "terminal":  ("#9b59b6", rect(2.5, 4, 19, 16, 2) + line(6.5, 9.5, 9.5, 12, 6.5, 14.5) + line(11.5, 15, 16, 15)),
 "de":        ("#00a8fc", rect(2.5, 4, 19, 12.5, 1.5) + line(2.5, 13.5, 21.5, 13.5) + line(12, 16.5, 12, 20) + line(8, 20, 16, 20)),
 "wm":        ("#1abc9c", rect(3, 4, 18, 16, 2) + line(12, 4, 12, 20) + line(12, 12, 21, 12)),
 "host":      ("#2ecc71", rect(3, 3, 18, 18, 2) + rect(6.5, 6.5, 6, 6, 1) + line(16, 6, 16, 13) + line(18.3, 6, 18.3, 13) + line(6.5, 16, 14, 16) + line(6.5, 18.2, 11, 18.2) + circle(17.2, 17, 1.2)),
 "chassis":   ("#99aab5", rect(6.5, 2.5, 11, 19, 1.8) + circle(12, 7, 1.6) + line(9.5, 12, 14.5, 12) + line(9.5, 15, 14.5, 15) + line(9.5, 18, 14.5, 18)),
 "resolution":("#e67e22", rect(2.5, 4, 19, 13, 1.5) + line(8, 20.5, 16, 20.5) + line(12, 17, 12, 20.5) + line(7, 11.5, 7, 8, 10.5, 8) + line(17, 9.5, 17, 13, 13.5, 13)),
 "battery":   ("#43b581", rect(2.5, 7.5, 16.5, 9, 2) + line(21.5, 10.5, 21.5, 13.5) + rect(5, 10, 2.2, 4, .4, True) + rect(8.6, 10, 2.2, 4, .4, True) + rect(12.2, 10, 2.2, 4, .4, True)),
 "disk":      ("#7289da", rect(4.5, 2.5, 15, 19, 2) + circle(12, 9.5, 4) + circle(12, 9.5, .8, True) + line(8, 18, 12, 18) + circle(16, 18, .6, True)),
 "cpu-usage": ("#f47b67", path("M4.2 17 A9 9 0 1 1 19.8 17") + line(12, 13, 16, 8) + circle(12, 13, 1.3, True) + line(7, 20, 17, 20)),
 "memory-usage": ("#faa61a", line(3.5, 20, 20.5, 20) + rect(5, 12, 3, 8, .5, True) + rect(10.5, 7, 3, 13, .5, True) + rect(16, 4, 3, 16, .5, True)),
 "swap":      ("#a78bfa", line(4, 8.5, 19, 8.5) + line(15.5, 5, 19, 8.5, 15.5, 12) + line(20, 15.5, 5, 15.5) + line(8.5, 12, 5, 15.5, 8.5, 19)),
 "uptime":    ("#f8a532", circle(12, 12, 9) + line(12, 6.5, 12, 12, 16, 14.5)),
 "gpu-usage": ("#4fd1a5", path("M4.2 17 A9 9 0 1 1 19.8 17") + line(12, 13, 7.5, 8.5) + circle(12, 13, 1.3, True) + rect(7, 19, 10, 2.6, .8)),
 "gpu-memory": ("#8bd450", rect(5, 5, 14, 14, 2) + "".join(rect(x, y, 3, 3, .5, True) for x in (8, 13) for y in (8, 13)) +
               "".join(line(2.5, y, 5, y) + line(19, y, 21.5, y) for y in (9.5, 14.5))),
 "gpu-temp":  ("#ff7a59", path("M9.5 13.6 V5.5 A2.5 2.5 0 0 1 14.5 5.5 V13.6 A4.5 4.5 0 1 1 9.5 13.6 Z") + line(12, 9, 12, 16) + circle(12, 17.2, 1.7, True)),
 "install-age": ("#c792ea", rect(3.5, 5, 17, 15.5, 2) + line(3.5, 10, 20.5, 10) + line(8, 3, 8, 6.5) + line(16, 3, 16, 6.5) + line(8.5, 15, 11, 17.5, 15.5, 13)),
 "hostname":  ("#5dadec", path("M3 11.5 V4.5 A1.5 1.5 0 0 1 4.5 3 H11.5 L21 12.5 L12.5 21 Z") + circle(7.5, 7.5, 1.4)),
}

TEMPLATE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#2b2d31"/><stop offset="1" stop-color="#17181b"/>
  </linearGradient></defs>
  <rect width="512" height="512" fill="url(#bg)"/>
  <circle cx="256" cy="256" r="196" fill="{colour}" opacity=".13"/>
  <g transform="translate(112 112) scale(12)" fill="none" stroke="{colour}" color="{colour}"
     stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{glyph}</g>
</svg>
"""

(OUT / "svg").mkdir(parents=True, exist_ok=True)
for name, (colour, glyph) in ICONS.items():
    svg = OUT / "svg" / f"{name}.svg"
    svg.write_text(TEMPLATE.format(colour=colour, glyph=glyph))
    subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(svg), "-o", str(OUT / f"{name}.png")], check=True)
print(f"{len(ICONS)} icons in {OUT}")
