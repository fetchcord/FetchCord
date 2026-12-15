//! fastfetch provider: one `fastfetch --format json` run, mapped to fields.
//!
//! The output is an array of `{"type": "Module", "result": ...}` or, when a
//! module fails, `{"type": "Module", "error": "..."}`. Parsing is tolerant
//! throughout: a module that is missing, failed or shaped unexpectedly just
//! leaves its field unset, so one odd machine never takes the presence down.

use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::gpu::Sensors;
use crate::{clean_cpu, drives, format_usage, is_mac_system_drive, is_virtual, shown, Choice, Choices, Field, Fields};

/// Modules requested from fastfetch.
pub const MODULES: [&str; 17] = [
    "OS", "Kernel", "CPU", "GPU", "Memory", "Packages", "Shell", "Terminal", "DE", "WM", "Font",
    "Host", "Board", "Chassis", "Display", "Battery", "Disk",
];

#[derive(Debug)]
pub enum RunError {
    NotInstalled,
    TimedOut,
    Io(std::io::Error),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::NotInstalled => write!(f, "fastfetch is not installed"),
            RunError::TimedOut => write!(f, "fastfetch did not finish in time"),
            RunError::Io(e) => write!(f, "could not run fastfetch: {e}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Run fastfetch and return its raw JSON output.
pub fn run(binary: &str, timeout: Duration) -> Result<String, RunError> {
    execute(binary, &["--format", "json", "--structure", &MODULES.join(":")], None, timeout)
}

/// The same for the GPU's sensors. They are off by default in fastfetch, and
/// the switch only exists in its config format, which it reads from stdin.
/// This is a run of its own so that a fastfetch too old for it costs nothing
/// but these numbers.
pub fn run_gpu_sensors(binary: &str, timeout: Duration) -> Result<String, RunError> {
    const CONFIG: &str = r#"{"modules":[{"type":"gpu","temp":true,"driverSpecific":true}]}"#;
    execute(binary, &["--config", "-", "--format", "json"], Some(CONFIG), timeout)
}

/// Programs opened from Finder or at login on a Mac get a short search path
/// without the package managers' folders, so look there too.
fn locate(binary: &str, on_mac: bool, exists: impl Fn(&Path) -> bool) -> PathBuf {
    const FOLDERS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
    if on_mac && !binary.contains('/') {
        if let Some(found) = FOLDERS.iter().map(|folder| Path::new(folder).join(binary)).find(|path| exists(path)) {
            return found;
        }
    }
    PathBuf::from(binary)
}

fn execute(binary: &str, args: &[&str], input: Option<&str>, timeout: Duration) -> Result<String, RunError> {
    let mut command = Command::new(locate(binary, cfg!(target_os = "macos"), |path| path.is_file()));
    // A copy started at sign-in on Windows has no console; without this flag
    // every fastfetch run would flash a console window on screen.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => RunError::NotInstalled,
            _ => RunError::Io(e),
        })?;

    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // A few dozen bytes, which fit in the pipe. Dropping it ends the input.
        let _ = stdin.write_all(input.as_bytes());
    }

    // Drain stdout on another thread so a full pipe cannot stall the child
    // while we poll it against the deadline.
    let mut stdout = child.stdout.take().expect("stdout was piped");
    let reader = thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).map(|_| out)
    });

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait().map_err(RunError::Io)? {
            Some(_) => break,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::TimedOut);
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    }
    reader.join().expect("reader thread panicked").map_err(RunError::Io)
}

/// Map fastfetch's JSON output to display strings.
pub fn parse(json: &str) -> Result<Fields, serde_json::Error> {
    parse_all(json).map(|(fields, _)| fields)
}

/// The same, with each GPU and display listed on its own as well.
pub fn parse_all(json: &str) -> Result<(Fields, Choices), serde_json::Error> {
    let modules: Vec<Value> = serde_json::from_str(json)?;
    let mut fields = Fields::new();
    let mut choices = Choices::new();
    let mut board = None;

    for module in &modules {
        let result = &module["result"];
        let value = match module["type"].as_str().unwrap_or_default() {
            "OS" => first_str(result, &["prettyName", "name"]).map(|s| (Field::Os, s.to_owned())),
            "Kernel" => kernel(result).map(|s| (Field::Kernel, s)),
            "CPU" => text(&result["cpu"]).map(|s| (Field::Cpu, clean_cpu(s))),
            "GPU" => several(Field::Gpu, gpus(result), &mut choices),
            "Memory" => usage(result["used"].as_u64(), result["total"].as_u64())
                .map(|s| (Field::Memory, s)),
            "Packages" => result["all"]
                .as_u64()
                .filter(|&n| n > 0)
                .map(|n| (Field::Packages, n.to_string())),
            "Shell" => with_version(result).map(|s| (Field::Shell, s)),
            "Terminal" => text(&result["prettyName"]).map(|s| (Field::Terminal, s.to_owned())),
            "DE" => with_version(result).map(|s| (Field::De, s)),
            "WM" => window_manager(result).map(|s| (Field::Wm, s)),
            "Font" => font(result).map(|s| (Field::Font, s)),
            "Host" => text(&result["name"]).map(|s| (Field::Host, s.to_owned())),
            "Board" => {
                board = join_words(&[text(&result["vendor"]), text(&result["name"])]);
                None
            }
            "Chassis" => text(&result["type"]).map(|s| (Field::Chassis, s.to_owned())),
            "Display" => several(Field::Resolution, displays(result), &mut choices),
            "Battery" => battery(result).map(|s| (Field::Battery, s)),
            "Disk" => several(Field::Disk, disks(result), &mut choices),
            _ => None,
        };
        if let Some((field, value)) = value {
            fields.insert(field, value);
        }
    }

    // Self-built desktops usually have no product name, only a motherboard.
    if let Some(board) = board {
        fields.entry(Field::Host).or_insert(board);
    }
    Ok((fields, choices))
}

/// Record a field's separate items and return what it shows by default.
fn several(field: Field, list: Vec<Choice>, choices: &mut Choices) -> Option<(Field, String)> {
    let value = shown(field, &list, &[])?;
    choices.insert(field, list);
    Some((field, value))
}

/// A non-empty string, trimmed.
fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn first_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| text(&value[*key]))
}

fn join_words(parts: &[Option<&str>]) -> Option<String> {
    let words: Vec<&str> = parts.iter().flatten().copied().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn kernel(result: &Value) -> Option<String> {
    let release = text(&result["release"])?;
    join_words(&[text(&result["name"]), Some(release)])
}

fn gpu_name(gpu: &Value) -> Option<String> {
    let name = text(&gpu["name"])?;
    Some(match text(&gpu["vendor"]) {
        // fastfetch gives "Arc B580" + vendor "Intel", but also
        // "NVIDIA GeForce RTX 4080" + vendor "NVIDIA".
        Some(vendor) if !name.to_lowercase().starts_with(&vendor.to_lowercase()) => format!("{vendor} {name}"),
        _ => name.to_owned(),
    })
}

/// What the main GPU (the discrete one, if there is one) reports about
/// itself. Which numbers are there depends on the maker, driver and system.
pub fn parse_gpu_sensors(json: &str) -> Option<Sensors> {
    let modules: Vec<Value> = serde_json::from_str(json).ok()?;
    let gpus = modules.iter().find(|module| module["type"] == "GPU")?["result"].as_array()?;
    let real = || gpus.iter().filter(|gpu| gpu_name(gpu).is_some_and(|name| !is_virtual(&name)));
    let gpu = real().find(|gpu| gpu["type"] == "Discrete").or_else(|| real().next())?;
    let dedicated = &gpu["memory"]["dedicated"];
    Some(Sensors {
        name: gpu_name(gpu),
        // "DRM (card0)": which of the kernel's devices it is.
        card: text(&gpu["platformApi"])
            .and_then(|api| api.strip_prefix("DRM (")?.strip_suffix(')'))
            .filter(|card| card.strip_prefix("card").is_some_and(|n| n.parse::<u32>().is_ok()))
            .map(str::to_owned),
        usage: gpu["coreUsage"].as_f64(),
        memory: dedicated["used"].as_u64().zip(dedicated["total"].as_u64()),
        temperature: gpu["temperature"].as_f64(),
    })
}

/// GPUs joined with " / ", discrete ones first: that is the one people mean
/// when a laptop also has an integrated GPU.
fn gpus(result: &Value) -> Vec<Choice> {
    let mut gpus: Vec<(bool, String)> = result
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|gpu| {
            Some((gpu["type"] != "Discrete", gpu_name(gpu)?))
        })
        .collect();
    gpus.sort_by_key(|(integrated, _)| *integrated); // stable: keeps fastfetch's order otherwise
    gpus.dedup();
    gpus.into_iter().map(|(_, name)| Choice { is_virtual: is_virtual(&name), text: name, name: None, amount: None }).collect()
}

fn usage(used: Option<u64>, total: Option<u64>) -> Option<String> {
    let total = total.filter(|&t| t > 0)?;
    Some(format_usage(used?, total))
}

/// "zsh 5.9.2", "KDE Plasma 6.8.4"
fn with_version(result: &Value) -> Option<String> {
    let name = text(&result["prettyName"])?;
    join_words(&[Some(name), text(&result["version"])])
}

/// ".AppleSystemUIFont [System], Helvetica [User]"
fn font(result: &Value) -> Option<String> {
    if let Some(display) = text(&result["display"]) {
        return Some(display.to_owned());
    }
    let fonts: Vec<&str> = result["fonts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(text)
        .collect();
    (!fonts.is_empty()).then(|| fonts.join(", "))
}

/// "KWin (Wayland)"
fn window_manager(result: &Value) -> Option<String> {
    let name = text(&result["prettyName"])?;
    Some(match text(&result["protocolName"]) {
        Some(protocol) => format!("{name} ({protocol})"),
        None => name.to_owned(),
    })
}

/// "2560x1440 @ 200 Hz", primary display first.
fn displays(result: &Value) -> Vec<Choice> {
    let mut displays: Vec<(bool, Choice)> = result
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|display| {
            let output = &display["output"];
            let (width, height) = (output["width"].as_u64()?, output["height"].as_u64()?);
            let size = match output["refreshRate"].as_f64().filter(|hz| *hz >= 1.0) {
                Some(hz) => format!("{width}x{height} @ {} Hz", hz.round()),
                None => format!("{width}x{height}"),
            };
            let name = text(&display["name"]).map(str::to_owned);
            let is_virtual = name.as_deref().is_some_and(is_virtual);
            Some((display["primary"] != true, Choice { text: size, name, is_virtual, amount: None }))
        })
        .collect();
    displays.sort_by_key(|(secondary, _)| *secondary);
    displays.into_iter().map(|(_, choice)| choice).collect()
}

/// "87% (Discharging)"
fn battery(result: &Value) -> Option<String> {
    let battery = result.as_array()?.first()?;
    let percent = battery["capacity"].as_f64()?.round();
    Some(match text(&battery["status"]) {
        Some(status) => format!("{percent}% ({status})"),
        None => format!("{percent}%"),
    })
}

/// Usage of the system disk: `/`, else `C:\`, else the first one listed.
fn disks(result: &Value) -> Vec<Choice> {
    let volumes = result
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|disk| {
            let bytes = &disk["bytes"];
            let total = bytes["total"].as_u64()?;
            let used = match bytes["used"].as_u64() {
                Some(used) => used,
                None => total.checked_sub(bytes["free"].as_u64()?)?,
            };
            let kinds = disk["volumeType"].as_array().map(Vec::as_slice).unwrap_or_default();
            let extra = kinds.iter().any(|k| k == "External" || k == "ReadOnly" || k == "Hidden");
            let mount = text(&disk["mountpoint"])?.to_owned();
            let system = is_mac_system_drive(&mount, text(&disk["filesystem"]).unwrap_or_default());
            Some((mount, used, total, extra && !system))
        })
        .collect();
    drives(volumes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_macs_sealed_system_drive_counts_but_a_linux_image_does_not() {
        let shown = |filesystem: &str| {
            let json = format!(
                r#"[{{"type":"Disk","result":[
                    {{"mountpoint":"/","filesystem":"{filesystem}","volumeType":["ReadOnly"],"bytes":{{"total":500000000000,"used":200000000000}}}},
                    {{"mountpoint":"/Volumes/x","filesystem":"apfs","volumeType":["Regular"],"bytes":{{"total":10000000000,"used":7500000000}}}}]}}]"#
            );
            parse(&json).unwrap().remove(&Field::Disk).unwrap()
        };
        assert_eq!(shown("apfs"), "193.2 GiB / 475.0 GiB");
        assert_eq!(shown("composefs"), "7.0 GiB / 9.3 GiB");
    }

    #[test]
    fn reads_the_font_module() {
        let json = r#"[{"type":"Font","result":{"display":" .AppleSystemUIFont [System], Helvetica [User] ","fonts":[".AppleSystemUIFont","Helvetica"]}}]"#;
        assert_eq!(parse(json).unwrap().get(&Field::Font).map(String::as_str), Some(".AppleSystemUIFont [System], Helvetica [User]"));
        let fallback = r#"[{"type":"Font","result":{"fonts":["Iosevka","JetBrains Mono",""]}}]"#;
        assert_eq!(parse(fallback).unwrap().get(&Field::Font).map(String::as_str), Some("Iosevka, JetBrains Mono"));
        let empty = r#"[{"type":"Font","result":{"display":"  ","fonts":[]}}]"#;
        assert!(!parse(empty).unwrap().contains_key(&Field::Font));
    }

    #[test]
    fn a_mac_app_finds_homebrews_fastfetch() {
        let brew = |path: &Path| path == Path::new("/opt/homebrew/bin/fastfetch");
        assert_eq!(locate("fastfetch", true, brew), Path::new("/opt/homebrew/bin/fastfetch"));
        // Not installed there, a path given by hand, or another system: as it was.
        assert_eq!(locate("fastfetch", true, |_| false), Path::new("fastfetch"));
        assert_eq!(locate("/opt/x/fastfetch", true, |_| true), Path::new("/opt/x/fastfetch"));
        assert_eq!(locate("fastfetch", false, |_| true), Path::new("fastfetch"));
    }
}
