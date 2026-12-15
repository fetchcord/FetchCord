#!/usr/bin/env python3
"""Draw per-version tiles for macOS and Windows.

    python3 tools/make-os-icons.py <cache-dir>

Each tile is original artwork: the Apple mark (from Simple Icons, CC0, cached
in <cache-dir> by make-brand-icons.py) and the version number over a gradient
in colours that suggest the release. A release listed in SUPPLIED keeps a
picture that was added by hand instead.

Windows gets the mark each version shipped with, drawn here as plain shapes
in that version's colour on the same dark tile as the other brand logos, and
attached to the existing windows-* entries.
Needs rsvg-convert and a bold sans-serif font.
"""
import pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent / "db"

# id, name, number shown on the tile, patterns, gradient (top-left to bottom-right)
RELEASES = [
    ("macos-golden-gate", "macOS Golden Gate", "27", [r"\bgolden gate\b", r"\bmacos 27\b"], ("#f26b3a", "#c0362c", "#8fb8d8")),
    ("macos-tahoe", "macOS Tahoe", "26", [r"\btahoe\b", r"\bmacos 26\b"], ("#3aa0ff", "#0b3d91", "#7fe3ff")),
    ("macos-sequoia", "macOS Sequoia", "15", [r"\bsequoia\b", r"\bmacos 15\b"], ("#ff9f43", "#c2185b", "#2a6f97")),
    ("macos-sonoma", "macOS Sonoma", "14", [r"\bsonoma\b", r"\bmacos 14\b"], ("#9bd66b", "#2e7d32", "#f6c453")),
    ("macos-ventura", "macOS Ventura", "13", [r"\bventura\b", r"\bmacos 13\b"], ("#ff8a3d", "#f2542d", "#1e3a8a")),
    ("macos-monterey", "macOS Monterey", "12", [r"\bmonterey\b", r"\bmacos 12\b"], ("#b06ab3", "#4568dc", "#ff6fb5")),
    ("macos-big-sur", "macOS Big Sur", "11", [r"\bbig sur\b", r"\bmacos 11\b"], ("#2f80ed", "#b23ac7", "#ff7a59")),
    ("macos-catalina", "macOS Catalina", "10.15", [r"\bcatalina\b", r"\b10\.15\b"], ("#1b2a6b", "#5b3a8e", "#f08a5d")),
    ("macos-mojave", "macOS Mojave", "10.14", [r"\bmojave\b", r"\b10\.14\b"], ("#f4a261", "#c8553d", "#3d2c5a")),
    ("macos-high-sierra", "macOS High Sierra", "10.13", [r"\bhigh sierra\b", r"\b10\.13\b"], ("#f2a65a", "#d1495b", "#3a5a8c")),
    ("macos-sierra", "macOS Sierra", "10.12", [r"\bsierra\b", r"\b10\.12\b"], ("#e8894a", "#a8324a", "#2d3e6e")),
]

# Releases whose picture was supplied by hand; the script writes the entry
# but leaves the image in db/icons/os/ alone.
SUPPLIED = {"macos-golden-gate", "macos-tahoe", "macos-sequoia", "macos-sonoma", "macos-ventura", "macos-monterey",
            "macos-big-sur", "macos-catalina", "macos-mojave", "macos-high-sierra", "macos-sierra"}

TEMPLATE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="{a}"/><stop offset=".55" stop-color="{b}"/><stop offset="1" stop-color="{c}"/>
    </linearGradient>
    <linearGradient id="shade" x1="0" y1="0" x2="0" y2="1">
      <stop offset=".45" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".38"/>
    </linearGradient>
  </defs>
  <rect width="512" height="512" fill="url(#bg)"/>
  <rect width="512" height="512" fill="url(#shade)"/>
  <g transform="translate(160 76) scale(8)" fill="#fff"><path d="{path}"/></g>
  <text x="256" y="424" text-anchor="middle" font-family="Noto Sans, DejaVu Sans, Helvetica, Arial, sans-serif"
        font-weight="700" font-size="{size}" fill="#fff">{number}</text>
</svg>
"""

# The four panes of the Windows mark, in a 24x24 box.
FLAT = [(2.5, 2.5, 9, 9), (12.5, 2.5, 9, 9), (2.5, 12.5, 9, 9), (12.5, 12.5, 9, 9)]
TILTED = ["M2 5.2 L10.5 4 V11.5 H2 Z", "M11.5 3.85 L22 2.3 V11.5 H11.5 Z",
          "M2 12.5 H10.5 V20 L2 18.8 Z", "M11.5 12.5 H22 V21.7 L11.5 20.15 Z"]
FLAG = ["#f25022", "#7fba00", "#00a4ef", "#ffb900"]

def panes(style, colours):
    if style == "flat":
        return "".join(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{c}"/>' for (x, y, w, h), c in zip(FLAT, colours))
    return "".join(f'<path d="{d}" fill="{c}"/>' for d, c in zip(TILTED, colours))

# entry id, pane style, pane colours, tile tint
WINDOWS = [
    ("windows-11", "flat", ["#0078d4"] * 4, "#0078d4"),
    ("windows-10", "tilted", ["#0078d7"] * 4, "#0078d7"),
    ("windows-8-1", "tilted", ["#00adef"] * 4, "#00adef"),
    ("windows-8", "tilted", ["#00adef"] * 4, "#00adef"),
    ("windows-7", "tilted", FLAG, "#00a4ef"),
    ("windows", "flat", ["#0078d4"] * 4, "#0078d4"),
]

WINDOWS_TILE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#2b2d31"/><stop offset="1" stop-color="#17181b"/>
  </linearGradient></defs>
  <rect width="512" height="512" fill="url(#bg)"/>
  <circle cx="256" cy="256" r="196" fill="{tint}" opacity=".13"/>
  <g transform="translate(136 136) scale(10)">{panes}</g>
</svg>
"""

def windows(cache):
    fallback = ROOT / "os" / "windows.toml"
    if not fallback.exists():
        # Windows Server and anything newer than the entries below.
        fallback.write_text("name = \"Windows\"\nmatch = ['\\bwindows\\b']\npriority = -10\n")
    for ident, style, colours, tint in WINDOWS:
        svg = cache / f"{ident}.tile.svg"
        svg.write_text(WINDOWS_TILE.format(tint=tint, panes=panes(style, colours)))
        out = ROOT / "icons" / "os" / f"{ident}.png"
        subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(svg), "-o", str(out)], check=True)
        entry = ROOT / "os" / f"{ident}.toml"
        text = re.sub(r"^icon = .*\n", "", entry.read_text(), flags=re.M)
        entry.write_text(re.sub(r"^(match = .*\n)", r"\1" + f'icon = "{ident}.png"\n', text, count=1, flags=re.M))
    print(f"{len(WINDOWS)} Windows tiles")

def main():
    cache = pathlib.Path(sys.argv[1])
    paths = re.findall(r'<path d="([^"]+)"', (cache / "apple.svg").read_text())
    if len(paths) != 1 or not re.fullmatch(r"[MmLlHhVvCcSsQqTtAaZz0-9eE .,+-]+", paths[0]):
        raise SystemExit("apple.svg: unexpected SVG contents")
    for ident, name, number, patterns, (a, b, c) in RELEASES:
        if ident not in SUPPLIED:
            svg = cache / f"{ident}.tile.svg"
            size = 132 if len(number) <= 2 else 104
            svg.write_text(TEMPLATE.format(a=a, b=b, c=c, path=paths[0], number=number, size=size))
            out = ROOT / "icons" / "os" / f"{ident}.png"
            subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(svg), "-o", str(out)], check=True)
        match = ", ".join(f"'{p}'" for p in patterns)
        # Priority 1: a named release beats the plain "macOS" entry.
        (ROOT / "os" / f"{ident}.toml").write_text(
            f'name = "{name}"\nmatch = [{match}]\nicon = "{ident}.png"\npriority = 1\n')
    print(f"{len(RELEASES)} macOS tiles and entries")
    windows(cache)

if __name__ == "__main__":
    main()
