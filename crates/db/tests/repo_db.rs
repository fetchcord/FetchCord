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
        (Os, "macOS Sequoia 15.2", Some("macos")),
        (Os, "CachyOS", Some("cachyos")),
        // No entry yet: must not fall into a lookalike.
        (Os, "ArchLabs Linux", None),
        (Os, "Kubuntu 24.04", None),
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
        (Terminal, "ghostty", None),
        (Terminal, "Terminal.app", Some("apple-terminal")),
        (Shell, "zsh", Some("zsh")),
        (De, "KDE Plasma", Some("kde-plasma")),
        (De, "Xfce4", Some("xfce")),
        (Wm, "i3", Some("i3")),
        (Wm, "KWin", None),
        (Host, "ASUSTeK COMPUTER INC. PRIME B760-PLUS D4", Some("asus")),
        (Host, "ASUS TUF GAMING B550-PLUS", Some("asus-tuf")),
        (Host, "Gigabyte B650 AORUS ELITE", Some("aorus")),
        (Host, "ThinkPad X1 Carbon Gen 11", Some("lenovo")),
        (Host, "Micro-Star International MS-7C02", Some("msi")),
        (Chassis, "Desktop", Some("desktop")),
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
