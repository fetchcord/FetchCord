//! fastfetch provider: one `fastfetch --format json` run, mapped to fields.
//!
//! The output is an array of `{"type": "Module", "result": ...}` or, when a
//! module fails, `{"type": "Module", "error": "..."}`. Parsing is tolerant
//! throughout: a module that is missing, failed or shaped unexpectedly just
//! leaves its field unset, so one odd machine never takes the presence down.

use std::fmt;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{clean_cpu, format_usage, Field, Fields};

/// Modules requested from fastfetch.
pub const MODULES: [&str; 16] = [
    "OS", "Kernel", "CPU", "GPU", "Memory", "Packages", "Shell", "Terminal", "DE", "WM", "Host",
    "Board", "Chassis", "Display", "Battery", "Disk",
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
    let mut command = Command::new(binary);
    // A copy started at sign-in on Windows has no console; without this flag
    // every fastfetch run would flash a console window on screen.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .args(["--format", "json", "--structure", &MODULES.join(":")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => RunError::NotInstalled,
            _ => RunError::Io(e),
        })?;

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
    let modules: Vec<Value> = serde_json::from_str(json)?;
    let mut fields = Fields::new();
    let mut board = None;

    for module in &modules {
        let result = &module["result"];
        let value = match module["type"].as_str().unwrap_or_default() {
            "OS" => first_str(result, &["prettyName", "name"]).map(|s| (Field::Os, s.to_owned())),
            "Kernel" => kernel(result).map(|s| (Field::Kernel, s)),
            "CPU" => text(&result["cpu"]).map(|s| (Field::Cpu, clean_cpu(s))),
            "GPU" => gpus(result).map(|s| (Field::Gpu, s)),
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
            "Host" => text(&result["name"]).map(|s| (Field::Host, s.to_owned())),
            "Board" => {
                board = join_words(&[text(&result["vendor"]), text(&result["name"])]);
                None
            }
            "Chassis" => text(&result["type"]).map(|s| (Field::Chassis, s.to_owned())),
            "Display" => displays(result).map(|s| (Field::Resolution, s)),
            "Battery" => battery(result).map(|s| (Field::Battery, s)),
            "Disk" => disk(result).map(|s| (Field::Disk, s)),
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
    Ok(fields)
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

/// GPUs joined with " / ", discrete ones first: that is the one people mean
/// when a laptop also has an integrated GPU.
fn gpus(result: &Value) -> Option<String> {
    let mut gpus: Vec<(bool, String)> = result
        .as_array()?
        .iter()
        .filter_map(|gpu| {
            let name = text(&gpu["name"])?;
            let full = match text(&gpu["vendor"]) {
                // fastfetch gives "Arc B580" + vendor "Intel", but also
                // "NVIDIA GeForce RTX 4080" + vendor "NVIDIA".
                Some(vendor) if !name.to_lowercase().starts_with(&vendor.to_lowercase()) => {
                    format!("{vendor} {name}")
                }
                _ => name.to_owned(),
            };
            Some((gpu["type"] != "Discrete", full))
        })
        .collect();
    gpus.sort_by_key(|(integrated, _)| *integrated); // stable: keeps fastfetch's order otherwise
    gpus.dedup();
    let names: Vec<String> = gpus.into_iter().map(|(_, name)| name).collect();
    (!names.is_empty()).then(|| names.join(" / "))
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

/// "KWin (Wayland)"
fn window_manager(result: &Value) -> Option<String> {
    let name = text(&result["prettyName"])?;
    Some(match text(&result["protocolName"]) {
        Some(protocol) => format!("{name} ({protocol})"),
        None => name.to_owned(),
    })
}

/// "2560x1440 @ 200 Hz", primary display first.
fn displays(result: &Value) -> Option<String> {
    let mut displays: Vec<(bool, String)> = result
        .as_array()?
        .iter()
        .filter_map(|display| {
            let output = &display["output"];
            let (width, height) = (output["width"].as_u64()?, output["height"].as_u64()?);
            let size = match output["refreshRate"].as_f64().filter(|hz| *hz >= 1.0) {
                Some(hz) => format!("{width}x{height} @ {} Hz", hz.round()),
                None => format!("{width}x{height}"),
            };
            Some((display["primary"] != true, size))
        })
        .collect();
    displays.sort_by_key(|(secondary, _)| *secondary);
    let sizes: Vec<String> = displays.into_iter().map(|(_, size)| size).collect();
    (!sizes.is_empty()).then(|| sizes.join(", "))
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
fn disk(result: &Value) -> Option<String> {
    let disks = result.as_array()?;
    let system = ["/", "C:\\"]
        .iter()
        .find_map(|mount| disks.iter().find(|d| d["mountpoint"] == *mount))
        .or_else(|| disks.first())?;
    let bytes = &system["bytes"];
    let total = bytes["total"].as_u64()?;
    let used = match bytes["used"].as_u64() {
        Some(used) => used,
        None => total.checked_sub(bytes["free"].as_u64()?)?,
    };
    usage(Some(used), Some(total))
}
