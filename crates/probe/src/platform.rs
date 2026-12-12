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

use crate::{Field, Fields};

const TIMEOUT: Duration = Duration::from_secs(8);
const KEEP: Duration = Duration::from_secs(5 * 60);

static CACHE: Mutex<Option<(Instant, Fields)>> = Mutex::new(None);

/// Fields from the system's own tools; empty on Linux and when they fail.
pub fn fields() -> Fields {
    let mut cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((at, fields)) = cache.as_ref() {
        if at.elapsed() < KEEP {
            return fields.clone();
        }
    }
    let fields = query();
    *cache = Some((Instant::now(), fields.clone()));
    fields
}

#[cfg(target_os = "macos")]
fn query() -> Fields {
    let mut fields = Fields::new();
    if let Some(json) = capture("system_profiler", &["-json", "SPHardwareDataType", "SPDisplaysDataType"]) {
        fields = parse_system_profiler(&json);
    }
    if let Some(battery) = capture("pmset", &["-g", "batt"]).as_deref().and_then(parse_pmset) {
        fields.insert(Field::Battery, battery);
    }
    // Every Mac runs the same desktop and compositor.
    fields.insert(Field::De, "Aqua".to_owned());
    fields.insert(Field::Wm, "Quartz Compositor".to_owned());
    fields
}

#[cfg(windows)]
fn query() -> Fields {
    let mut fields = capture("powershell", &["-NoProfile", "-NonInteractive", "-Command", WINDOWS_QUERY])
        .map(|json| parse_windows(&json))
        .unwrap_or_default();
    fields.insert(Field::De, "Windows Explorer".to_owned());
    fields.insert(Field::Wm, "Desktop Window Manager".to_owned());
    if std::env::var_os("WT_SESSION").is_some() {
        fields.insert(Field::Terminal, "Windows Terminal".to_owned());
    }
    fields
}

#[cfg(not(any(target_os = "macos", windows)))]
fn query() -> Fields {
    Fields::new()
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
pub fn parse_system_profiler(json: &str) -> Fields {
    let mut fields = Fields::new();
    let Ok(root) = serde_json::from_str::<Value>(json) else { return fields };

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
    let names: Vec<&str> =
        cards.iter().filter_map(|card| text(&card["sppci_model"]).or_else(|| text(&card["_name"]))).collect();
    if !names.is_empty() {
        fields.insert(Field::Gpu, names.join(", "));
    }
    let displays: Vec<String> = cards
        .iter()
        .flat_map(|card| card["spdisplays_ndrvs"].as_array().map(Vec::as_slice).unwrap_or_default())
        .filter_map(|display| {
            text(&display["_spdisplays_resolution"]).or_else(|| text(&display["_spdisplays_pixels"]))
        })
        .map(tidy_resolution)
        .collect();
    if !displays.is_empty() {
        fields.insert(Field::Resolution, displays.join(", "));
    }
    fields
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
\"$($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution) @ $($_.CurrentRefreshRate) Hz\"});\
battery=@($bat|ForEach-Object{$_.EstimatedChargeRemaining})}|ConvertTo-Json -Compress";

/// Placeholder text board makers leave in the firmware of self-built PCs.
const UNSET: [&str; 6] =
    ["system product name", "system manufacturer", "to be filled by o.e.m.", "default string", "not applicable", "o.e.m."];

fn real(value: &Value) -> Option<&str> {
    text(value).filter(|s| !UNSET.contains(&s.to_lowercase().as_str()))
}

/// The JSON printed by [`WINDOWS_QUERY`].
pub fn parse_windows(json: &str) -> Fields {
    let mut fields = Fields::new();
    let Ok(root) = serde_json::from_str::<Value>(json) else { return fields };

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
    let gpus: Vec<String> = list(&root["gpus"])
        .iter()
        .filter_map(|g| text(g).map(str::to_owned))
        // The fallback driver is not a GPU anyone means.
        .filter(|name| !name.starts_with("Microsoft Basic") && !name.starts_with("Microsoft Remote"))
        .collect();
    if !gpus.is_empty() {
        fields.insert(Field::Gpu, gpus.join(", "));
    }
    let displays: Vec<String> = list(&root["displays"]).iter().filter_map(|d| text(d).map(str::to_owned)).collect();
    if !displays.is_empty() {
        fields.insert(Field::Resolution, displays.join(", "));
    }
    if let Some(percent) = list(&root["battery"]).first().and_then(Value::as_f64) {
        fields.insert(Field::Battery, format!("{}%", percent.round()));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macbook() {
        let fields = parse_system_profiler(
            r#"{"SPDisplaysDataType":[{"_name":"Apple M2 Pro","sppci_model":"Apple M2 Pro","spdisplays_ndrvs":[
                {"_name":"Color LCD","_spdisplays_pixels":"3024 x 1964","_spdisplays_resolution":"1512 x 982 @ 120.00Hz"},
                {"_name":"DELL U2723QE","_spdisplays_resolution":"3840 x 2160 @ 60.00Hz"}]}],
              "SPHardwareDataType":[{"chip_type":"Apple M2 Pro","machine_model":"Mac14,9","machine_name":"MacBook Pro"}]}"#,
        );
        assert_eq!(fields[&Field::Host], "MacBook Pro (Mac14,9)");
        assert_eq!(fields[&Field::Chassis], "Laptop");
        assert_eq!(fields[&Field::Gpu], "Apple M2 Pro");
        assert_eq!(fields[&Field::Resolution], "1512x982 @ 120 Hz, 3840x2160 @ 60 Hz");
    }

    #[test]
    fn headless_mac_and_garbage() {
        let fields = parse_system_profiler(
            r#"{"SPDisplaysDataType":[{"_name":"Apple M1 (Virtual)"}],"SPHardwareDataType":[{"machine_name":"Mac mini"}]}"#,
        );
        assert_eq!(fields[&Field::Host], "Mac mini");
        assert_eq!(fields[&Field::Chassis], "Desktop");
        assert_eq!(fields[&Field::Gpu], "Apple M1 (Virtual)");
        assert!(!fields.contains_key(&Field::Resolution));
        assert!(parse_system_profiler("not json").is_empty());
        assert!(parse_system_profiler("{}").is_empty());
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
        let fields = parse_windows(
            r#"{"manufacturer":"LENOVO","model":"21HMCTO1WW","type":2,"board_maker":"LENOVO","board":"21HMCTO1WW",
                "gpus":["Intel(R) Iris(R) Xe Graphics","NVIDIA GeForce RTX 4050 Laptop GPU"],
                "displays":"1920x1200 @ 60 Hz","battery":76}"#,
        );
        assert_eq!(fields[&Field::Host], "LENOVO 21HMCTO1WW");
        assert_eq!(fields[&Field::Chassis], "Laptop");
        assert_eq!(fields[&Field::Gpu], "Intel(R) Iris(R) Xe Graphics, NVIDIA GeForce RTX 4050 Laptop GPU");
        assert_eq!(fields[&Field::Resolution], "1920x1200 @ 60 Hz");
        assert_eq!(fields[&Field::Battery], "76%");
    }

    #[test]
    fn windows_self_built_desktop_and_server() {
        let fields = parse_windows(
            r#"{"manufacturer":"System manufacturer","model":"System Product Name","type":1,
                "board_maker":"ASUSTeK COMPUTER INC.","board":"PRIME B760-PLUS D4",
                "gpus":"Intel(R) Arc(TM) B580 Graphics","displays":["2560x1440 @ 240 Hz","2560x1440 @ 200 Hz"],"battery":[]}"#,
        );
        assert_eq!(fields[&Field::Host], "ASUSTeK COMPUTER INC. PRIME B760-PLUS D4");
        assert_eq!(fields[&Field::Chassis], "Desktop");
        assert_eq!(fields[&Field::Resolution], "2560x1440 @ 240 Hz, 2560x1440 @ 200 Hz");
        assert!(!fields.contains_key(&Field::Battery));

        let vm = parse_windows(r#"{"manufacturer":"Microsoft Corporation","model":"Virtual Machine","type":0,"gpus":"Microsoft Basic Display Adapter","displays":null,"battery":null}"#);
        assert_eq!(vm[&Field::Host], "Microsoft Corporation Virtual Machine");
        assert!(!vm.contains_key(&Field::Gpu));
        assert!(parse_windows("").is_empty());
    }
}
