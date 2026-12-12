//! What macOS and Windows can tell us through their own tools, for machines
//! without fastfetch: the model, GPU, displays, battery and desktop.
//!
//! macOS is asked through `system_profiler` and `pmset`, Windows through one
//! PowerShell query. Both are slow (around a second), and almost everything
//! they report never changes, so the answer is kept for a few minutes.
//!
//! The parsers are plain functions over the tools' output, so they are
//! tested on every system even though each tool exists on only one.

// Only one system's half of this file is used in any one build.
#![allow(dead_code)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{is_virtual, shown, Choice, Choices, Field, Fields};

const TIMEOUT: Duration = Duration::from_secs(8);
const KEEP: Duration = Duration::from_secs(5 * 60);

type Found = (Fields, Choices);

static CACHE: Mutex<Option<(Instant, Found)>> = Mutex::new(None);

/// Fields from the system's own tools; empty on Linux and when they fail.
pub fn found() -> Found {
    let mut cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((at, found)) = cache.as_ref() {
        if at.elapsed() < KEEP {
            return found.clone();
        }
    }
    let found = query();
    *cache = Some((Instant::now(), found.clone()));
    found
}

/// Record a field's separate items and what it shows by default.
fn several(field: Field, list: Vec<Choice>, found: &mut Found) {
    if let Some(value) = shown(field, &list, &[]) {
        found.0.insert(field, value);
        found.1.insert(field, list);
    }
}

#[cfg(target_os = "macos")]
fn query() -> Found {
    let (mut fields, choices) = capture("system_profiler", &["-json", "SPHardwareDataType", "SPDisplaysDataType"])
        .map(|json| parse_system_profiler(&json))
        .unwrap_or_default();
    if let Some(battery) = capture("pmset", &["-g", "batt"]).as_deref().and_then(parse_pmset) {
        fields.insert(Field::Battery, battery);
    }
    // Every Mac runs the same desktop and compositor.
    fields.insert(Field::De, "Aqua".to_owned());
    fields.insert(Field::Wm, "Quartz Compositor".to_owned());
    (fields, choices)
}

#[cfg(windows)]
fn query() -> Found {
    let (mut fields, choices) = capture("powershell", &["-NoProfile", "-NonInteractive", "-Command", WINDOWS_QUERY])
        .map(|json| parse_windows(&json))
        .unwrap_or_default();
    fields.insert(Field::De, "Windows Explorer".to_owned());
    fields.insert(Field::Wm, "Desktop Window Manager".to_owned());
    if std::env::var_os("WT_SESSION").is_some() {
        fields.insert(Field::Terminal, "Windows Terminal".to_owned());
    }
    (fields, choices)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn query() -> Found {
    Found::default()
}

/// Run a system tool and return what it printed, or nothing if it is
/// missing, fails or takes too long.
fn capture(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child =
        command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).map(|_| out)
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait().ok()? {
            Some(status) if status.success() => break,
            Some(_) => return None,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    }
    reader.join().ok()?.ok()
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/* ---------- macOS ---------- */

/// `system_profiler -json SPHardwareDataType SPDisplaysDataType`
pub fn parse_system_profiler(json: &str) -> Found {
    let mut found = Found::default();
    let Ok(root) = serde_json::from_str::<Value>(json) else { return found };
    let fields = &mut found.0;

    if let Some(name) = text(&root["SPHardwareDataType"][0]["machine_name"]) {
        let laptop = name.to_lowercase().contains("book");
        fields.insert(Field::Chassis, if laptop { "Laptop" } else { "Desktop" }.to_owned());
        // "MacBook Pro (Mac14,7)": the name people know, then the exact model.
        let host = match text(&root["SPHardwareDataType"][0]["machine_model"]) {
            Some(model) => format!("{name} ({model})"),
            None => name.to_owned(),
        };
        fields.insert(Field::Host, host);
    }

    let cards = root["SPDisplaysDataType"].as_array().map(Vec::as_slice).unwrap_or_default();
    let gpus = cards
        .iter()
        .filter_map(|card| text(&card["sppci_model"]).or_else(|| text(&card["_name"])))
        .map(|name| Choice { text: name.to_owned(), name: None, is_virtual: is_virtual(name), amount: None })
        .collect();
    let displays = cards
        .iter()
        .flat_map(|card| card["spdisplays_ndrvs"].as_array().map(Vec::as_slice).unwrap_or_default())
        .filter_map(|display| {
            let size = text(&display["_spdisplays_resolution"]).or_else(|| text(&display["_spdisplays_pixels"]))?;
            let name = text(&display["_name"]).map(str::to_owned);
            // AirPlay and Sidecar targets are someone else's screen.
            let is_virtual = name.as_deref().is_some_and(is_virtual)
                || display["spdisplays_virtualdevice"] == "spdisplays_yes"
                || text(&display["spdisplays_connection_type"]).is_some_and(|c| c.contains("airplay"));
            Some(Choice { text: tidy_resolution(size), name, is_virtual, amount: None })
        })
        .collect();
    several(Field::Gpu, gpus, &mut found);
    several(Field::Resolution, displays, &mut found);
    found
}

/// "1512 x 982 @ 120.00Hz" -> "1512x982 @ 120 Hz"
fn tidy_resolution(raw: &str) -> String {
    let (size, rate) = match raw.split_once('@') {
        Some((size, rate)) => (size, Some(rate)),
        None => (raw, None),
    };
    let size: String = size.split_whitespace().collect();
    let rate = rate
        .and_then(|r| r.trim().trim_end_matches(|c: char| c.is_ascii_alphabetic()).trim().parse::<f64>().ok());
    match rate {
        Some(rate) => format!("{size} @ {} Hz", rate.round()),
        None => size,
    }
}

/// `pmset -g batt`: "... -InternalBattery-0 (id=123) 87%; discharging; 4:12 remaining ..."
pub fn parse_pmset(output: &str) -> Option<String> {
    let line = output.lines().find(|line| line.contains("InternalBattery"))?;
    let percent_at = line.find('%')?;
    let digits_from = line[..percent_at].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    let percent = &line[digits_from..percent_at];
    if percent.is_empty() {
        return None;
    }
    let status = line[percent_at + 1..].split(';').nth(1).map(str::trim).unwrap_or_default();
    Some(match status {
        "charging" | "finishing charge" => format!("{percent}% (charging)"),
        "discharging" => format!("{percent}%"),
        "charged" => format!("{percent}% (full)"),
        _ => format!("{percent}%"),
    })
}

/* ---------- Windows ---------- */

/// One query for everything, printed as a single JSON object.
const WINDOWS_QUERY: &str = "$ErrorActionPreference='SilentlyContinue';\
$cs=Get-CimInstance Win32_ComputerSystem;$bb=Get-CimInstance Win32_BaseBoard;\
$gpu=@(Get-CimInstance Win32_VideoController);$bat=@(Get-CimInstance Win32_Battery);\
[pscustomobject]@{manufacturer=$cs.Manufacturer;model=$cs.Model;type=[int]$cs.PCSystemType;\
board_maker=$bb.Manufacturer;board=$bb.Product;\
gpus=@($gpu|ForEach-Object{$_.Name});\
displays=@($gpu|Where-Object{$_.CurrentHorizontalResolution}|ForEach-Object{\
[pscustomobject]@{name=$_.Name;w=[int]$_.CurrentHorizontalResolution;h=[int]$_.CurrentVerticalResolution;\
hz=[int]$_.CurrentRefreshRate}});\
battery=@($bat|ForEach-Object{$_.EstimatedChargeRemaining})}|ConvertTo-Json -Compress";

/// Placeholder text board makers leave in the firmware of self-built PCs.
const UNSET: [&str; 6] =
    ["system product name", "system manufacturer", "to be filled by o.e.m.", "default string", "not applicable", "o.e.m."];

fn real(value: &Value) -> Option<&str> {
    text(value).filter(|s| !UNSET.contains(&s.to_lowercase().as_str()))
}

/// The JSON printed by [`WINDOWS_QUERY`].
pub fn parse_windows(json: &str) -> Found {
    let mut found = Found::default();
    let Ok(root) = serde_json::from_str::<Value>(json) else { return found };
    let fields = &mut found.0;

    // A branded PC names itself; a self-built one only has a mainboard.
    let host = match (real(&root["manufacturer"]), real(&root["model"])) {
        (Some(maker), Some(model)) => Some(format!("{maker} {model}")),
        _ => match (real(&root["board_maker"]), real(&root["board"])) {
            (Some(maker), Some(board)) => Some(format!("{maker} {board}")),
            (maker, board) => maker.or(board).map(str::to_owned),
        },
    };
    if let Some(host) = host {
        fields.insert(Field::Host, host);
    }
    // Win32_ComputerSystem.PCSystemType: 1 desktop, 2 mobile, 3 workstation.
    match root["type"].as_i64() {
        Some(2) => fields.insert(Field::Chassis, "Laptop".to_owned()),
        Some(1 | 3) => fields.insert(Field::Chassis, "Desktop".to_owned()),
        _ => None,
    };

    // PowerShell prints a one-element array as a bare value.
    let list = |value: &Value| -> Vec<Value> {
        match value {
            Value::Array(items) => items.clone(),
            Value::Null => Vec::new(),
            single => vec![single.clone()],
        }
    };
    if let Some(percent) = list(&root["battery"]).first().and_then(Value::as_f64) {
        fields.insert(Field::Battery, format!("{}%", percent.round()));
    }
    let gpus = list(&root["gpus"])
        .iter()
        .filter_map(|g| text(g))
        .map(|name| Choice { text: name.to_owned(), name: None, is_virtual: is_virtual(name), amount: None })
        .collect();
    // Windows reports the mode per adapter, so a display is named after the
    // adapter driving it; that is also what gives a virtual one away.
    let displays = list(&root["displays"])
        .iter()
        .filter_map(|d| {
            let (width, height) = (d["w"].as_u64()?, d["h"].as_u64()?);
            let size = match d["hz"].as_u64().filter(|hz| *hz > 1) {
                Some(hz) => format!("{width}x{height} @ {hz} Hz"),
                None => format!("{width}x{height}"),
            };
            let name = text(&d["name"]).map(str::to_owned);
            Some(Choice { is_virtual: name.as_deref().is_some_and(is_virtual), text: size, name, amount: None })
        })
        .collect();
    several(Field::Gpu, gpus, &mut found);
    several(Field::Resolution, displays, &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macbook() {
        let (fields, choices) = parse_system_profiler(
            r#"{"SPDisplaysDataType":[{"_name":"Apple M2 Pro","sppci_model":"Apple M2 Pro","spdisplays_ndrvs":[
                {"_name":"Color LCD","_spdisplays_pixels":"3024 x 1964","_spdisplays_resolution":"1512 x 982 @ 120.00Hz"},
                {"_name":"DELL U2723QE","_spdisplays_resolution":"3840 x 2160 @ 60.00Hz"}]}],
              "SPHardwareDataType":[{"chip_type":"Apple M2 Pro","machine_model":"Mac14,9","machine_name":"MacBook Pro"}]}"#,
        );
        assert_eq!(fields[&Field::Host], "MacBook Pro (Mac14,9)");
        assert_eq!(fields[&Field::Chassis], "Laptop");
        assert_eq!(fields[&Field::Gpu], "Apple M2 Pro");
        assert_eq!(fields[&Field::Resolution], "1512x982 @ 120 Hz, 3840x2160 @ 60 Hz");
        assert_eq!(choices[&Field::Resolution][1].name.as_deref(), Some("DELL U2723QE"));
    }

    #[test]
    fn mac_leaves_out_a_virtual_display() {
        let (fields, choices) = parse_system_profiler(
            r#"{"SPDisplaysDataType":[{"sppci_model":"Apple M3","spdisplays_ndrvs":[
                {"_name":"Color LCD","_spdisplays_resolution":"1470 x 956 @ 60.00Hz"},
                {"_name":"Virtual Desktop","_spdisplays_resolution":"3664 x 1920 @ 90.00Hz"},
                {"_name":"LG TV","_spdisplays_resolution":"1920 x 1080 @ 60.00Hz","spdisplays_virtualdevice":"spdisplays_yes"}]}]}"#,
        );
        assert_eq!(fields[&Field::Resolution], "1470x956 @ 60 Hz");
        assert_eq!(choices[&Field::Resolution].len(), 3);
        let picked = ["3664x1920 @ 90 Hz".to_owned()];
        assert_eq!(shown(Field::Resolution, &choices[&Field::Resolution], &picked).as_deref(), Some("3664x1920 @ 90 Hz"));
    }

    #[test]
    fn headless_mac_and_garbage() {
        let (fields, _) = parse_system_profiler(
            r#"{"SPDisplaysDataType":[{"_name":"Apple M1 (Virtual)"}],"SPHardwareDataType":[{"machine_name":"Mac mini"}]}"#,
        );
        assert_eq!(fields[&Field::Host], "Mac mini");
        assert_eq!(fields[&Field::Chassis], "Desktop");
        assert_eq!(fields[&Field::Gpu], "Apple M1 (Virtual)");
        assert!(!fields.contains_key(&Field::Resolution));
        assert!(parse_system_profiler("not json").0.is_empty());
        assert!(parse_system_profiler("{}").0.is_empty());
    }

    #[test]
    fn mac_battery() {
        let on_battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t87%; discharging; 4:12 remaining present: true\n";
        assert_eq!(parse_pmset(on_battery).as_deref(), Some("87%"));
        let charging = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        assert_eq!(parse_pmset(charging).as_deref(), Some("100% (full)"));
        let plugged = " -InternalBattery-0 (id=1)\t42%; charging; 1:05 remaining present: true\n";
        assert_eq!(parse_pmset(plugged).as_deref(), Some("42% (charging)"));
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n"), None);
    }

    #[test]
    fn windows_laptop() {
        let (fields, _) = parse_windows(
            r#"{"manufacturer":"LENOVO","model":"21HMCTO1WW","type":2,"board_maker":"LENOVO","board":"21HMCTO1WW",
                "gpus":["Intel(R) Iris(R) Xe Graphics","NVIDIA GeForce RTX 4050 Laptop GPU"],
                "displays":{"name":"Intel(R) Iris(R) Xe Graphics","w":1920,"h":1200,"hz":60},"battery":76}"#,
        );
        assert_eq!(fields[&Field::Host], "LENOVO 21HMCTO1WW");
        assert_eq!(fields[&Field::Chassis], "Laptop");
        assert_eq!(fields[&Field::Gpu], "Intel(R) Iris(R) Xe Graphics / NVIDIA GeForce RTX 4050 Laptop GPU");
        assert_eq!(fields[&Field::Resolution], "1920x1200 @ 60 Hz");
        assert_eq!(fields[&Field::Battery], "76%");
    }

    #[test]
    fn windows_self_built_desktop_and_server() {
        let (fields, choices) = parse_windows(
            r#"{"manufacturer":"System manufacturer","model":"System Product Name","type":1,
                "board_maker":"ASUSTeK COMPUTER INC.","board":"PRIME B760-PLUS D4",
                "gpus":["Intel(R) Arc(TM) B580 Graphics","Parsec Virtual Display Adapter","Meta Virtual Monitor"],
                "displays":[{"name":"Intel(R) Arc(TM) B580 Graphics","w":2560,"h":1440,"hz":240},
                    {"name":"Parsec Virtual Display Adapter","w":1920,"h":1080,"hz":60}],"battery":[]}"#,
        );
        assert_eq!(fields[&Field::Host], "ASUSTeK COMPUTER INC. PRIME B760-PLUS D4");
        assert_eq!(fields[&Field::Chassis], "Desktop");
        assert_eq!(fields[&Field::Gpu], "Intel(R) Arc(TM) B580 Graphics");
        assert_eq!(fields[&Field::Resolution], "2560x1440 @ 240 Hz");
        assert_eq!(choices[&Field::Gpu].iter().filter(|c| c.is_virtual).count(), 2);
        assert!(!fields.contains_key(&Field::Battery));

        // With nothing real to show, a virtual machine still shows what it has.
        let (vm, _) = parse_windows(r#"{"manufacturer":"Microsoft Corporation","model":"Virtual Machine","type":0,"gpus":"Microsoft Hyper-V Video","displays":{"name":"Microsoft Hyper-V Video","w":1024,"h":768,"hz":1},"battery":null}"#);
        assert_eq!(vm[&Field::Host], "Microsoft Corporation Virtual Machine");
        assert_eq!(vm[&Field::Gpu], "Microsoft Hyper-V Video");
        assert_eq!(vm[&Field::Resolution], "1024x768");
        assert!(parse_windows("").0.is_empty());
    }
}
