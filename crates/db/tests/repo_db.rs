//! Checks against the real database in `db/`: it must compile, and strings
//! as real machines report them must resolve to the right entries.

use std::path::Path;

use db::{Category, Database};

fn database() -> Database {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db");
    let index = db::compile(&dir).unwrap_or_else(|problems| {
        panic!("db/ has problems:\n{}", problems.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("\n"))
    });
    // Round-trip through JSON, the way a client receives it.
    Database::from_json(&serde_json::to_string(&index).unwrap()).unwrap()
}

#[test]
fn real_strings_resolve() {
    use Category::*;
    let db = database();
    let cases: &[(Category, &str, Option<&str>)] = &[
        (Os, "Arch Linux", Some("arch-linux")),
        (Os, "ArcoLinux", Some("arcolinux")),
        (Os, "Artix Linux", Some("artix-linux")),
        (Os, "Ubuntu 24.04.1 LTS", Some("ubuntu")),
        (Os, "openSUSE Tumbleweed", Some("opensuse-tumbleweed")),
        (Os, "opensuse-leap", Some("opensuse-leap")),
        (Os, "Linux Mint 22", Some("linux-mint")),
        (Os, "Pop!_OS 24.04 LTS", Some("pop-os")),
        (Os, "Windows 8.1 Pro", Some("windows-8-1")),
        (Os, "Windows 8 Pro", Some("windows-8")),
        (Os, "Windows 11 Home", Some("windows-11")),
        (Os, "macOS Sequoia 15.2", Some("macos-sequoia")),
        (Os, "macOS 26.7.3 Tahoe", Some("macos-tahoe")),
        (Os, "macOS 14.6.1", Some("macos-sonoma")),
        (Os, "Mac OS X 10.15.7", Some("macos-catalina")),
        (Os, "macOS High Sierra 10.13.6", Some("macos-high-sierra")),
        (Os, "macOS Sierra 10.12.6", Some("macos-sierra")),
        (Os, "macOS 27.0", Some("macos-golden-gate")),
        (Os, "macOS Golden Gate 27.1", Some("macos-golden-gate")),
        // A release with no tile of its own falls back to the plain logo.
        (Os, "macOS 28.0", Some("macos")),
        (Os, "Windows Server 2025 Datacenter", Some("windows")),
        (Os, "Windows 10 Pro", Some("windows-10")),
        (Os, "CachyOS", Some("cachyos")),
        // No entry yet: must not fall into a lookalike.
        (Os, "Plan 9", None),
        (Cpu, "13th Gen Intel(R) Core(TM) i5-13600K", Some("intel-core-i5")),
        (Cpu, "Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz", Some("intel-core-i7")),
        (Cpu, "Intel(R) Core(TM)2 Duo CPU E8400", Some("intel-core-2-duo")),
        (Cpu, "AMD Ryzen 7 5800X3D 8-Core Processor", Some("amd-ryzen-7")),
        (Cpu, "AMD Ryzen Threadripper 3970X", Some("amd-ryzen-threadripper")),
        (Cpu, "AMD A10-7850K Radeon R7", Some("amd-a10")),
        (Cpu, "Apple M3 Pro", Some("apple-silicon")),
        (Gpu, "NVIDIA GeForce RTX 4070", Some("nvidia")),
        (Gpu, "AMD Radeon RX 7800 XT", Some("amd")),
        (Gpu, "Intel Arc B580", Some("intel")),
        (Terminal, "kitty", Some("kitty")),
        (Terminal, "gnome-terminal-server", Some("gnome-terminal")),
        (Terminal, "st", Some("st")),
        (Terminal, "Terminal.app", Some("apple-terminal")),
        (Shell, "zsh", Some("zsh")),
        (De, "KDE Plasma", Some("kde-plasma")),
        (De, "Xfce4", Some("xfce")),
        (Wm, "i3", Some("i3")),
        (Wm, "Some Unknown Compositor", None),
        (Host, "ASUSTeK COMPUTER INC. PRIME B760-PLUS D4", Some("asus")),
        (Host, "ASUS TUF GAMING B550-PLUS", Some("asus-tuf")),
        (Host, "Gigabyte B650 AORUS ELITE", Some("aorus")),
        (Host, "ThinkPad X1 Carbon Gen 11", Some("thinkpad")),
        (Host, "Micro-Star International MS-7C02", Some("msi")),
        (Chassis, "Desktop", Some("desktop")),

        // Added with the wider database: flavours beat their parent, and the
        // generic fallbacks (linux, amd, intel, apple) lose to anything specific.
        (Os, "Kubuntu 24.04", Some("kubuntu")),
        (Os, "Ubuntu MATE 24.04", Some("ubuntu-mate")),
        (Os, "Ubuntu 24.04.1 LTS", Some("ubuntu")),
        (Os, "openSUSE Tumbleweed", Some("opensuse-tumbleweed")),
        (Os, "openSUSE MicroOS", Some("opensuse")),
        (Os, "Kali GNU/Linux Rolling", Some("kali-linux")),
        (Os, "Debian GNU/Linux 12 (bookworm)", Some("debian")),
        (Os, "Fedora Linux 41 (Workstation Edition)", Some("fedora")),
        (Os, "Arch Linux", Some("arch-linux")),
        (Os, "Alpine Linux v3.20", Some("alpine-linux")),
        (Os, "Red Hat Enterprise Linux 9.4", Some("rhel")),
        (Os, "Rocky Linux 9.4 (Blue Onyx)", Some("rocky-linux")),
        (Os, "Raspbian GNU/Linux 12 (bookworm)", Some("raspberry-pi-os")),
        (Os, "SteamOS Holo", Some("steamos")),
        (Os, "KDE neon 6.0", Some("kde-neon")),
        (Os, "Android 14", Some("android")),
        (Os, "ArchLabs Linux", Some("archlabs")),
        (Os, "Ultramarine Linux 39", Some("ultramarine")),
        (Os, "GalliumOS 3.1", Some("galliumos")),
        (Terminal, "footclient", Some("foot")),
        (Terminal, "com.raggesilver.BlackBox", Some("black-box")),
        (Terminal, "tilix", Some("tilix")),
        (Os, "Linux Lite 7.0", Some("linux")),
        (Os, "Linux Mint 22", Some("linux-mint")),
        (Cpu, "AMD EPYC 7763 64-Core Processor", Some("amd-epyc")),
        (Cpu, "AMD Opteron(tm) Processor 6276", Some("amd")),
        (Cpu, "Intel(R) Core(TM) Ultra 7 155H", Some("intel-core-ultra")),
        (Cpu, "Intel(R) N100", Some("intel")),
        (Cpu, "Intel(R) Atom(TM) x5-Z8350 CPU @ 1.44GHz", Some("intel-atom")),
        (Cpu, "Snapdragon(R) X Elite - X1E80100 - Qualcomm(R) Oryon(TM) CPU", Some("qualcomm-snapdragon")),
        (Cpu, "Cortex-A76", Some("arm-cortex")),
        (Cpu, "BCM2712", Some("broadcom")),
        (Gpu, "Qualcomm Adreno 750", Some("qualcomm-adreno")),
        (Gpu, "Mali-G78 MP14", Some("arm-mali")),
        (Gpu, "VirtualBox Graphics Adapter", Some("virtualbox")),
        (Gpu, "Red Hat, Inc. QXL paravirtual graphic card", Some("qemu")),
        (Gpu, "Intel Arc B580", Some("intel")),
        (Host, "Apple Mac mini (M2, 2023)", Some("apple")),
        (Host, "MacBook Pro (16-inch, 2023)", Some("macbook-pro")),
        (Host, "Dell Inc. Alienware Aurora R15", Some("alienware")),
        (Host, "Dell Inc. XPS 13 9340", Some("dell")),
        (Host, "LENOVO 21HM ThinkPad X1 Carbon Gen 11", Some("thinkpad")),
        (Host, "LENOVO 82WK Legion Pro 5", Some("lenovo")),
        (Host, "Framework Laptop 13 (AMD Ryzen 7040Series)", Some("framework")),
        (Host, "Valve Jupiter", Some("steam-deck")),
        (Host, "Raspberry Pi 5 Model B Rev 1.0", Some("raspberry-pi")),
        (Host, "innotek GmbH VirtualBox", Some("virtualbox")),
        (Host, "QEMU Standard PC (Q35 + ICH9, 2009)", Some("qemu")),
        (Host, "VMware, Inc. VMware Virtual Platform", Some("vmware")),
        (Host, "Intel(R) Client Systems NUC12WSHi7", Some("intel")),
        (Host, "SAMSUNG ELECTRONICS CO., LTD. Galaxy Book3 Pro", Some("samsung")),
        (Host, "HUAWEI MateBook D 14", Some("huawei")),
        (Host, "Razer Blade 15 Advanced", Some("razer")),
        (Shell, "nu 0.99.1", Some("nushell")),
        (Shell, "fish 4.9.3", Some("fish")),
        (Terminal, "WezTerm", Some("wezterm")),
        (Terminal, "ghostty", Some("ghostty")),
        (Terminal, "iTerm.app", Some("iterm2")),
        (Terminal, "Apple_Terminal", Some("apple-terminal")),
        (Terminal, "WarpTerminal", Some("warp")),
        (Terminal, "tmux", Some("tmux")),
        (Terminal, "JetBrains-JediTerm", Some("jetbrains")),
        (Terminal, "konsole", Some("konsole")),
        (De, "COSMIC 1.0", Some("cosmic")),
        (De, "Aqua", Some("aqua")),
        (Wm, "Hyprland 0.45.2 (Wayland)", Some("hyprland")),
        (Wm, "KWin (Wayland)", Some("kwin")),
        (Wm, "Mutter (Wayland)", Some("mutter")),
        (Wm, "Xfwm4 (X11)", Some("xfwm")),
        (Wm, "Quartz Compositor", Some("quartz-compositor")),
    ];
    let mut wrong = Vec::new();
    for &(category, text, expected) in cases {
        let got = db.lookup(category, text).map(|e| e.id.as_str());
        if got != expected {
            wrong.push(format!("{category} `{text}`: expected {expected:?}, got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
