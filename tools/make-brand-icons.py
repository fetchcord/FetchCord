#!/usr/bin/env python3
"""Fetch brand logos from Simple Icons and attach them to database entries.

    python3 tools/make-brand-icons.py <cache-dir>

Simple Icons (https://simpleicons.org) publishes its SVGs under CC0. Each logo
is drawn in its brand colour on the same tile as the generic icons, written to
db/icons/<category>/<slug>.png, and the entry gets an `icon = ` line.
Needs rsvg-convert. Downloads are kept in <cache-dir> and reused.
"""
import pathlib, re, subprocess, sys, urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent / "db"
SOURCE = "https://raw.githubusercontent.com/simple-icons/simple-icons/develop/icons/{}.svg"

# Simple Icons slug, brand colour, and the entries ("category/id") that use it.
BRANDS = [
    ("archlinux", "1793D1", ["os/arch-linux"]),
    ("ubuntu", "E95420", ["os/ubuntu"]),
    ("fedora", "51A2DA", ["os/fedora"]),
    ("debian", "A81D33", ["os/debian"]),
    ("manjaro", "35BFA4", ["os/manjaro"]),
    ("linuxmint", "86BE43", ["os/linux-mint"] + ["os/lmde"]),
    ("popos", "48B9C7", ["os/pop-os"]),
    ("nixos", "5277C3", ["os/nixos"]),
    ("gentoo", "54487A", ["os/gentoo"]),
    ("voidlinux", "478061", ["os/void-linux"]),
    ("artixlinux", "10A0CC", ["os/artix-linux"]),
    ("endeavouros", "7F7FFF", ["os/endeavouros"]),
    ("opensuse", "73BA25", ["os/opensuse-leap", "os/opensuse-tumbleweed"] + ["os/opensuse"]),
    ("centos", "262577", ["os/centos"]),
    ("freebsd", "AB2B28", ["os/freebsd"]),
    ("zorin", "15A6F0", ["os/zorin-os"]),
    ("solus", "5294E2", ["os/solus"]),
    ("garudalinux", "8839EF", ["os/garuda-linux"]),
    ("elementary", "64BAFF", ["os/elementary-os"]),
    ("macos", "000000", ["os/macos"]),
    ("parrotsecurity", "15E0ED", ["os/parrot-os"]),
    ("cachyos", "00AA88", ["os/cachyos"]),
    ("intel", "0071C5", ["gpu/intel"] + [f"cpu/intel-{m}" for m in
        ("core-i3", "core-i5", "core-i7", "core-i9", "pentium", "celeron", "core-2-duo", "core-2-quad", "xeon")] + ["cpu/intel", "cpu/intel-core-ultra", "cpu/intel-atom", "host/intel"]),
    ("amd", "ED1C24", ["gpu/amd"] + [f"cpu/amd-{m}" for m in
        ("ryzen-3", "ryzen-5", "ryzen-7", "ryzen-9", "ryzen-threadripper", "a4", "a6", "a8", "a9", "a10", "a12", "fx", "athlon")] + ["cpu/amd", "cpu/amd-epyc"]),
    ("nvidia", "76B900", ["gpu/nvidia"]),
    ("apple", "000000", ["gpu/apple", "cpu/apple-silicon", "host/macbook-air", "host/macbook-pro", "host/apple"] + ["de/aqua", "wm/quartz-compositor", "terminal/apple-terminal"]),
    ("vmware", "607078", ["gpu/vmware"] + ["host/vmware"]),
    ("lenovo", "E2231A", ["host/lenovo"]),
    ("hp", "0096D6", ["host/hp"]),
    ("dell", "007DB8", ["host/dell"]),
    ("acer", "83B81A", ["host/acer"]),
    ("asus", "000000", ["host/asus"]),
    ("republicofgamers", "FF0029", []),
    ("msi", "FF0000", ["host/msi"]),
    ("kitty", "000000", ["terminal/kitty"]),
    ("alacritty", "F46D01", ["terminal/alacritty"]),
    ("gnometerminal", "241F31", ["terminal/gnome-terminal"]),
    ("fishshell", "34C534", ["shell/fish"]),
    ("zsh", "F15A24", ["shell/zsh"]),
    ("gnubash", "4EAA25", ["shell/bash"]),
    ("kdeplasma", "1D99F3", ["de/kde-plasma"]),
    ("gnome", "4A86CF", ["de/gnome"] + ["wm/mutter"]),
    ("xfce", "2284F2", ["de/xfce"] + ["wm/xfwm", "terminal/xfce-terminal"]),
    ("cinnamon", "DC682E", ["de/cinnamon"]),
    ("deepin", "007CFF", ["de/deepin"] + ["os/deepin"]),
    ("pantheon", "FFDC28", ["de/pantheon"]),
    ("unity", "FFFFFF", ["de/unity"]),
    ("i3", "52C0FF", ["wm/i3"]),
    ("sway", "68751C", ["wm/sway"]),
    ("bspwm", "2E2E2E", ["wm/bspwm"]),
    ("awesomewm", "535D6C", ["wm/awesome"]),
    ("kalilinux", "557C94", ["os/kali-linux"]),
    ("alpinelinux", "0D597F", ["os/alpine-linux"]),
    ("rockylinux", "10B981", ["os/rocky-linux"]),
    ("redhat", "EE0000", ["os/rhel"]),
    ("suse", "0C322C", ["os/suse-linux-enterprise"]),
    ("slackware", "000000", ["os/slackware"]),
    ("mxlinux", "000000", ["os/mx-linux"]),
    ("kubuntu", "0079C1", ["os/kubuntu"]),
    ("xubuntu", "0044AA", ["os/xubuntu"]),
    ("lubuntu", "0068C8", ["os/lubuntu"]),
    ("ubuntumate", "84A454", ["os/ubuntu-mate"]),
    ("tails", "56347C", ["os/tails"]),
    ("qubesos", "3874D8", ["os/qubes-os"]),
    ("raspberrypi", "A22846", ["os/raspberry-pi-os", "host/raspberry-pi"]),
    ("netbsd", "FF6600", ["os/netbsd"]),
    ("openbsd", "F2CA30", ["os/openbsd"]),
    ("android", "3DDC84", ["os/android"]),
    ("googlechrome", "4285F4", ["os/chromeos"]),
    ("nobaralinux", "000000", ["os/nobara"]),
    ("asahilinux", "A61200", ["os/asahi-linux"]),
    ("devuan", "004489", ["os/devuan"]),
    ("kdeneon", "3DC08D", ["os/kde-neon"]),
    ("steam", "000000", ["os/steamos"]),
    ("tuxedocomputers", "000000", ["os/tuxedo-os", "host/tuxedo"]),
    ("proxmox", "E57000", ["os/proxmox"]),
    ("linux", "FCC624", ["os/linux"]),
    ("snapdragon", "C33139", ["cpu/qualcomm-snapdragon"]),
    ("qualcomm", "3253DC", ["cpu/qualcomm", "gpu/qualcomm-adreno"]),
    ("arm", "0091BD", ["cpu/arm-cortex", "gpu/arm-mali"]),
    ("mediatek", "EC9430", ["cpu/mediatek"]),
    ("riscv", "283272", ["cpu/risc-v"]),
    ("samsung", "1428A0", ["cpu/samsung-exynos", "gpu/samsung-xclipse", "host/samsung"]),
    ("broadcom", "E31837", ["cpu/broadcom", "gpu/broadcom-videocore"]),
    ("virtualbox", "2F61B4", ["gpu/virtualbox", "host/virtualbox"]),
    ("qemu", "FF6600", ["gpu/qemu", "host/qemu", "gpu/virtio"]),
    ("alienware", "541BAE", ["host/alienware"]),
    ("framework", "000000", ["host/framework"]),
    ("fujitsu", "FF0000", ["host/fujitsu"]),
    ("honor", "000000", ["host/honor"]),
    ("huawei", "FF0000", ["host/huawei"]),
    ("lg", "A50034", ["host/lg"]),
    ("panasonic", "0049AB", ["host/panasonic"]),
    ("razer", "00FF00", ["host/razer"]),
    ("sony", "FFFFFF", ["host/sony"]),
    ("system76", "585048", ["host/system76", "de/cosmic"]),
    ("thinkpad", "EE2624", ["host/thinkpad"]),
    ("toshiba", "FF0000", ["host/toshiba"]),
    ("xiaomi", "FF6900", ["host/xiaomi"]),
    ("supermicro", "151F6D", ["host/supermicro"]),
    ("steamdeck", "1A9FFF", ["host/steam-deck"]),
    ("google", "4285F4", ["host/google"]),
    ("oneplus", "F5010C", ["host/oneplus"]),
    ("oppo", "2D683D", ["host/oppo"]),
    ("fairphone", "4495D1", ["host/fairphone"]),
    ("corsair", "231F20", ["host/corsair"]),
    ("nushell", "4E9A06", ["shell/nushell"]),
    ("wezterm", "4E49EE", ["terminal/wezterm"]),
    ("ghostty", "3551F3", ["terminal/ghostty"]),
    ("iterm2", "000000", ["terminal/iterm2"]),
    ("warp", "01A4FF", ["terminal/warp"]),
    ("tmux", "1BB91F", ["terminal/tmux"]),
    ("hyper", "000000", ["terminal/hyper"]),
    ("termius", "000000", ["terminal/termius"]),
    ("zedindustries", "084CCF", ["terminal/zed"]),
    ("vscodium", "2F80ED", ["terminal/vscodium"]),
    ("jetbrains", "000000", ["terminal/jetbrains"]),
    ("neovim", "57A143", ["terminal/neovim"]),
    ("gnuemacs", "7F5AB6", ["terminal/emacs"]),
    ("cursor", "000000", ["terminal/cursor"]),
    ("hyprland", "58E1FF", ["wm/hyprland"]),
    ("niri", "D55C44", ["wm/niri"]),
    ("yabai", "00364B", ["wm/yabai"]),
    ("kde", "1D99F3", ["wm/kwin", "terminal/konsole"]),
    ("xdotorg", "F28834", ["terminal/xterm"]),
]

TEMPLATE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#2b2d31"/><stop offset="1" stop-color="#17181b"/>
  </linearGradient></defs>
  <rect width="512" height="512" fill="url(#bg)"/>
  <circle cx="256" cy="256" r="196" fill="{colour}" opacity=".13"/>
  <g transform="translate(136 136) scale(10)" fill="{colour}"><path d="{path}"/></g>
</svg>
"""

def readable(hex_colour):
    """Brand colours too dark to see on the tile are drawn in off-white."""
    r, g, b = (int(hex_colour[i:i + 2], 16) / 255 for i in (0, 2, 4))
    luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b
    return "#f2f3f5" if luminance < 0.2 else f"#{hex_colour}"

def logo_path(slug, cache):
    file = cache / f"{slug}.svg"
    if not file.exists():
        with urllib.request.urlopen(SOURCE.format(slug), timeout=30) as response:
            file.write_bytes(response.read())
    paths = re.findall(r'<path d="([^"]+)"', file.read_text())
    # Take only plain path data from the download; nothing else is reused.
    if len(paths) != 1 or not re.fullmatch(r"[MmLlHhVvCcSsQqTtAaZz0-9eE .,+-]+", paths[0]):
        raise SystemExit(f"{slug}: unexpected SVG contents")
    return paths[0]

def attach(entry, icon):
    file = ROOT / f"{entry}.toml"
    text = file.read_text()
    line = f'icon = "{icon}"\n'
    if re.search(r"^icon = ", text, re.M):
        text = re.sub(r"^icon = .*\n", line, text, flags=re.M)
    else:
        text = re.sub(r"^(match = .*\n)", r"\1" + line, text, count=1, flags=re.M)
    file.write_text(text)

def main():
    cache = pathlib.Path(sys.argv[1])
    cache.mkdir(parents=True, exist_ok=True)
    made = 0
    for slug, colour, entries in BRANDS:
        if not entries:
            continue
        svg = cache / f"{slug}.tile.svg"
        svg.write_text(TEMPLATE.format(colour=readable(colour), path=logo_path(slug, cache)))
        for category in sorted({entry.split("/")[0] for entry in entries}):
            out = ROOT / "icons" / category / f"{slug}.png"
            out.parent.mkdir(parents=True, exist_ok=True)
            subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(svg), "-o", str(out)], check=True)
            made += 1
        for entry in entries:
            attach(entry, f"{slug}.png")
    print(f"{made} icon files for {sum(len(e) for _, _, e in BRANDS)} entries")

if __name__ == "__main__":
    main()
