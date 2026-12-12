//! The fastfetch parser against saved output from each OS.
//!
//! `linux.json` is a real recording (fastfetch 2.72, identifying values
//! scrubbed). `windows.json` and `macos.json` start from the original
//! FetchCord's fixtures and were extended by hand for the newer modules, so
//! they check the mapping, not what those platforms really emit.

use probe::{fastfetch, Field};

fn parse(name: &str) -> Vec<(Field, String)> {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(path).unwrap();
    fastfetch::parse(&json).unwrap().into_iter().collect()
}

fn expect(name: &str, expected: &[(Field, &str)]) {
    let got = parse(name);
    let got: Vec<(Field, &str)> = got.iter().map(|(f, v)| (*f, v.as_str())).collect();
    assert_eq!(got, expected, "{name}");
}

#[test]
fn linux() {
    expect(
        "linux",
        &[
            (Field::Os, "CachyOS"),
            (Field::Kernel, "Linux 7.3.8-1-cachyos"),
            (Field::Cpu, "13th Gen Intel Core i5-13600K"),
            (Field::Gpu, "Intel Arc B580"),
            (Field::Memory, "8.9 GiB / 62.5 GiB"),
            (Field::Packages, "1574"),
            (Field::Shell, "zsh 5.9.2"),
            (Field::Terminal, "claude"),
            (Field::De, "KDE Plasma 6.8.4"),
            (Field::Wm, "KWin (Wayland)"),
            // Host errored on this self-built desktop; the board stands in.
            (Field::Host, "ASUSTeK COMPUTER INC. PRIME B760-PLUS D4"),
            (Field::Chassis, "Desktop"),
            (Field::Resolution, "2560x1440 @ 240 Hz, 2560x1440 @ 200 Hz"),
            // Battery is an empty list here, so the field is absent.
            (Field::Disk, "833.3 GiB / 931.0 GiB"),
        ],
    );
}

#[test]
fn windows() {
    expect(
        "windows",
        &[
            (Field::Os, "Windows 11 Pro"),
            (Field::Kernel, "Windows 10.0.22631"),
            (Field::Cpu, "AMD Ryzen 7 7800X3D"),
            (Field::Gpu, "NVIDIA GeForce RTX 4080"),
            (Field::Memory, "15.0 GiB / 32.0 GiB"),
            (Field::Packages, "120"),
            (Field::Shell, "PowerShell"),
            (Field::Terminal, "Windows Terminal"),
            (Field::De, "Fluent"),
            (Field::Wm, "Desktop Window Manager"),
            (Field::Host, "MS-7E12"),
            (Field::Chassis, "Desktop"),
            (Field::Resolution, "2560x1440 @ 165 Hz, 1920x1080 @ 60 Hz"),
            (Field::Disk, "697.6 GiB / 930.4 GiB"),
        ],
    );
}

#[test]
fn macos() {
    expect(
        "macos",
        &[
            (Field::Os, "macOS 15.1"),
            (Field::Kernel, "Darwin 24.3.0"),
            (Field::Cpu, "Apple M4 Pro"),
            (Field::Gpu, "Apple M4 Pro"),
            (Field::Memory, "11.0 GiB / 32.0 GiB"),
            // Zero packages is reported as absent rather than shown as "0".
            (Field::Shell, "zsh"),
            (Field::Terminal, "Apple_Terminal"),
            (Field::De, "Aqua"),
            (Field::Wm, "Quartz Compositor"),
            (Field::Host, "MacBook Pro (16-inch, 2024)"),
            (Field::Resolution, "3456x2234 @ 120 Hz"),
            (Field::Battery, "87% (Discharging)"),
            (Field::Disk, "542.6 GiB / 926.4 GiB"),
        ],
    );
}

#[test]
fn tolerates_garbage() {
    assert!(fastfetch::parse("not json").is_err());
    assert!(fastfetch::parse("[]").unwrap().is_empty());
    // Wrong shapes everywhere: nothing panics, nothing is set.
    let odd = r#"[
        {"type": "OS", "result": "string"},
        {"type": "GPU", "result": {"name": "not a list"}},
        {"type": "Memory", "result": {"total": 0, "used": 0}},
        {"type": "Display", "result": [{"output": {}}]},
        {"type": "Disk", "result": [{"mountpoint": "/", "bytes": {"total": 1, "free": 2}}]},
        {"type": "Battery", "result": []},
        {"type": 5},
        "nonsense"
    ]"#;
    assert!(fastfetch::parse(odd).unwrap().is_empty());
}

#[test]
fn orders_and_dedupes_gpus() {
    let json = r#"[{"type": "GPU", "result": [
        {"name": "UHD Graphics 770", "vendor": "Intel", "type": "Integrated"},
        {"name": "GeForce RTX 4070", "vendor": "NVIDIA", "type": "Discrete"},
        {"name": "GeForce RTX 4070", "vendor": "NVIDIA", "type": "Discrete"}
    ]}]"#;
    let fields = fastfetch::parse(json).unwrap();
    assert_eq!(fields[&Field::Gpu], "NVIDIA GeForce RTX 4070 / Intel UHD Graphics 770");
}
