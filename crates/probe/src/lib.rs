//! System information for the presence.
//!
//! fastfetch does the detection when it is installed; a native provider fills
//! whatever it left out, and stands in alone when fastfetch is missing.

pub mod fastfetch;
pub mod gpu;
pub mod install;
pub mod native;
pub mod platform;
#[cfg(windows)]
mod windows_displays;

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

/// One line of system information that can be shown in the presence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    Os,
    Kernel,
    Cpu,
    Gpu,
    Memory,
    Packages,
    Shell,
    Terminal,
    De,
    Wm,
    /// The desktop's interface font.
    Font,
    Host,
    Chassis,
    Resolution,
    Battery,
    Disk,
    CpuUsage,
    MemoryUsage,
    Swap,
    Uptime,
    /// What the main GPU reports right now; see [`gpu`].
    GpuUsage,
    GpuMemory,
    GpuTemp,
    /// How long ago the system was installed.
    InstallAge,
    /// The machine's network name, to tell several computers apart.
    Hostname,
}

impl Field {
    pub const ALL: [Field; 25] = [
        Field::Os,
        Field::Kernel,
        Field::Cpu,
        Field::Gpu,
        Field::Memory,
        Field::Packages,
        Field::Shell,
        Field::Terminal,
        Field::De,
        Field::Wm,
        Field::Font,
        Field::Host,
        Field::Chassis,
        Field::Resolution,
        Field::Battery,
        Field::Disk,
        Field::CpuUsage,
        Field::MemoryUsage,
        Field::Swap,
        Field::Uptime,
        Field::GpuUsage,
        Field::GpuMemory,
        Field::GpuTemp,
        Field::InstallAge,
        Field::Hostname,
    ];

    /// The name used in config files. Where a field has icons, this is also
    /// its database category name.
    pub fn as_str(self) -> &'static str {
        match self {
            Field::Os => "os",
            Field::Kernel => "kernel",
            Field::Cpu => "cpu",
            Field::Gpu => "gpu",
            Field::Memory => "memory",
            Field::Packages => "packages",
            Field::Shell => "shell",
            Field::Terminal => "terminal",
            Field::De => "de",
            Field::Wm => "wm",
            Field::Font => "font",
            Field::Host => "host",
            Field::Chassis => "chassis",
            Field::Resolution => "resolution",
            Field::Battery => "battery",
            Field::Disk => "disk",
            Field::CpuUsage => "cpu-usage",
            Field::MemoryUsage => "memory-usage",
            Field::Swap => "swap",
            Field::Uptime => "uptime",
            Field::GpuUsage => "gpu-usage",
            Field::GpuMemory => "gpu-memory",
            Field::GpuTemp => "gpu-temp",
            Field::InstallAge => "install-age",
            Field::Hostname => "hostname",
        }
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Field {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Field::ALL
            .into_iter()
            .find(|f| f.as_str() == s)
            .ok_or_else(|| format!("unknown field `{s}`"))
    }
}

pub type Fields = BTreeMap<Field, String>;

/// Everything known about the machine at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Display strings. A field that could not be detected is absent.
    pub fields: Fields,
    /// For fields a machine can have several of (GPUs, displays): each one
    /// on its own, so a single one can be picked.
    pub choices: Choices,
    /// Unix time the machine booted, for Discord's elapsed timer.
    pub boot_time: Option<u64>,
    /// Which GPU the live numbers belong to, when that is known.
    pub gpu_measured: Option<String>,
    /// Why fastfetch contributed nothing, if it did not.
    pub fastfetch_error: Option<String>,
}

impl Snapshot {
    pub fn get(&self, field: Field) -> Option<&str> {
        self.fields.get(&field).map(String::as_str)
    }
}

/// One of several things a field can stand for: one GPU, one display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What the field shows for it: "NVIDIA GeForce RTX 4080", "2560x1440 @ 240 Hz".
    pub text: String,
    /// What the system calls it, when that differs: the display's name.
    pub name: Option<String>,
    /// Not real hardware: a streaming, remote-desktop or VR display, a
    /// software renderer. Left out unless picked or nothing else exists.
    pub is_virtual: bool,
    /// For a drive: bytes used and bytes in total, so several can be added up.
    pub amount: Option<(u64, u64)>,
}

pub type Choices = BTreeMap<Field, Vec<Choice>>;

impl Choice {
    /// Older Windows configs picked displays by mode alone. A mode can
    /// match more than one monitor, just as it did before labels were added.
    pub fn legacy_mode(&self, field: Field) -> Option<&str> {
        if field != Field::Resolution {
            return None;
        }
        self.text.rsplit_once(": ").map(|(_, mode)| mode)
    }
}

/// Names that virtual display drivers and adapters give themselves.
const VIRTUAL: &[&str] = &[
    "virtual", "parsec", "oculus", "steamvr", "iddcx", "indirect display", "vdd", "sudovda", "sudomaker",
    "spacedesk", "dummy", "headless", "remote display", "microsoft basic", "hyper-v", "llvmpipe", "mtt1337",
    "meta quest", "sunshine", "moonlight", "citrix", "rdp",
    // Virtual display drivers and remote-desktop tools.
    "amyuni", "usbmmidd", "splashtop", "teamviewer", "anydesk", "rustdesk", "luna display", "duet display",
    "vnc", "vmware", "virtualbox", "qxl", "virtio", "parallels",
    // VR headsets, which systems list as displays.
    "valve index", "htc vive", "pimax", "varjo", "bigscreen beyond", "psvr",
];

pub fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL.iter().any(|word| name.contains(word))
}

/// The choices that count: the picked ones that are present, else every
/// real one, else (a virtual machine) all of them.
pub fn selected<'a>(field: Field, choices: &'a [Choice], picked: &[String]) -> Vec<&'a Choice> {
    let chosen: Vec<&Choice> = choices.iter().filter(|c| {
        picked.contains(&c.text) || c.legacy_mode(field).is_some_and(|mode| picked.iter().any(|p| p == mode))
    }).collect();
    let real: Vec<&Choice> = choices.iter().filter(|c| !c.is_virtual).collect();
    match (chosen.is_empty(), real.is_empty()) {
        (false, _) => chosen,
        (true, false) => real,
        (true, true) => choices.iter().collect(),
    }
}

/// The value a field shows for its choices. `picked` are the texts the user
/// chose; when none of them is present any more (or none was chosen), every
/// real one is shown, and the virtual ones only if there is nothing else.
pub fn shown(field: Field, choices: &[Choice], picked: &[String]) -> Option<String> {
    let list = selected(field, choices, picked);
    if field == Field::Disk {
        // Drives are added up, not listed: six drives do not fit on a card.
        let (used, total) = list.iter().filter_map(|c| c.amount).fold((0, 0), |(u, t), (used, total)| (u + used, t + total));
        return (total > 0).then(|| format_usage(used, total));
    }
    let mut texts: Vec<&str> = Vec::new();
    for choice in list {
        if !texts.contains(&choice.text.as_str()) {
            texts.push(&choice.text);
        }
    }
    let separator = if field == Field::Gpu { " / " } else { ", " };
    (!texts.is_empty()).then(|| texts.join(separator))
}

#[derive(Debug, Clone)]
pub struct Probe {
    /// fastfetch executable; `None` skips it and uses only the native provider.
    pub fastfetch: Option<String>,
    pub timeout: Duration,
    /// Whether to read the GPU's load, memory and temperature. Asking can
    /// wake a laptop's sleeping GPU, so it is only done when they are shown.
    pub gpu_sensors: bool,
}

impl Default for Probe {
    fn default() -> Self {
        Probe { fastfetch: Some("fastfetch".into()), timeout: Duration::from_secs(10), gpu_sensors: false }
    }
}

impl Probe {
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot { boot_time: native::boot_time(), ..Snapshot::default() };

        if let Some(binary) = &self.fastfetch {
            match fastfetch::run(binary, self.timeout) {
                Ok(json) => match fastfetch::parse_all(&json) {
                    Ok((mut fields, choices)) => {
                        drop_self_as_shell(&mut fields);
                        snapshot.fields = fields;
                        snapshot.choices = choices;
                    }
                    Err(e) => snapshot.fastfetch_error = Some(format!("unreadable output: {e}")),
                },
                Err(e) => snapshot.fastfetch_error = Some(e.to_string()),
            }
        }

        // Earlier providers win; the native one only fills gaps.
        let (fields, choices) = native::found();
        for (field, value) in fields {
            if !snapshot.fields.contains_key(&field) {
                if let Some(list) = choices.get(&field) {
                    snapshot.choices.insert(field, list.clone());
                }
                snapshot.fields.insert(field, value);
            }
        }
        // Windows reports each active target, even when several share a GPU
        // or a cloned desktop. Read it on each refresh, outside the WMI cache.
        #[cfg(windows)]
        windows_displays::update(&mut snapshot);

        // Only worth asking the system's slower tools when something they
        // know is still missing, which is to say when fastfetch is absent.
        let wanted = [Field::Host, Field::Gpu, Field::Resolution, Field::De];
        if wanted.iter().any(|field| !snapshot.fields.contains_key(field)) {
            let (fields, choices) = platform::found();
            for (field, value) in fields {
                // Choices belong to the provider whose value is used.
                if !snapshot.fields.contains_key(&field) {
                    if let Some(list) = choices.get(&field) {
                        snapshot.choices.insert(field, list.clone());
                    }
                    snapshot.fields.insert(field, value);
                }
            }
        }
        if self.gpu_sensors {
            // Without a working fastfetch there is no point in running it again.
            let binary = self.fastfetch.as_deref().filter(|_| snapshot.fastfetch_error.is_none());
            gpu::read(binary, self.timeout).add_to(&mut snapshot);
        }
        snapshot
    }
}

/// "8.9 GiB / 62.5 GiB", or "3.42 TiB / 9.10 TiB" once it gets that big.
pub(crate) fn format_usage(used: u64, total: u64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    if total as f64 >= 1024.0 * GIB {
        return format!("{:.2} TiB / {:.2} TiB", used as f64 / GIB / 1024.0, total as f64 / GIB / 1024.0);
    }
    format!("{:.1} GiB / {:.1} GiB", used as f64 / GIB, total as f64 / GIB)
}

/// The drive a Mac starts from. macOS mounts it sealed and read-only and
/// keeps the user's files on a hidden volume sharing the same space, so being
/// read-only says nothing about it. (On some Linux systems `/` is a small
/// read-only image, which is why this is not simply about `/`.)
pub(crate) fn is_mac_system_drive(mount: &str, filesystem: &str) -> bool {
    mount == "/" && filesystem.eq_ignore_ascii_case("apfs")
}

/// Turn the mounted volumes into drives worth counting: `(mount point,
/// used, total, extra)`, where `extra` marks removable and read-only ones.
/// A filesystem mounted in several places (btrfs subvolumes) counts once,
/// and boot and recovery partitions are left out by default.
pub(crate) fn drives(volumes: Vec<(String, u64, u64, bool)>) -> Vec<Choice> {
    const SMALL: u64 = 4 << 30;
    let mut seen: Vec<(u64, u64)> = Vec::new();
    let mut drives = Vec::new();
    for (mount, used, total, extra) in volumes {
        if total == 0 || seen.contains(&(used, total)) {
            continue;
        }
        seen.push((used, total));
        drives.push(Choice {
            text: mount,
            name: Some(format_usage(used, total)),
            is_virtual: extra || total < SMALL,
            amount: Some((used, total)),
        });
    }
    drives
}

/// "13th Gen Intel(R) Core(TM) i5-13600K" -> "13th Gen Intel Core i5-13600K"
pub(crate) fn clean_cpu(cpu: &str) -> String {
    let cleaned = cpu.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// fastfetch finds the shell by walking up from its parent process, and its
/// parent is us. Unless a real shell sits between, it reports this program
/// as the shell; drop that so the native provider can supply `$SHELL`.
fn drop_self_as_shell(fields: &mut Fields) {
    let own = std::env::current_exe().ok();
    let own = own.as_deref().and_then(|p| p.file_stem()).and_then(|s| s.to_str());
    // Linux adds this when the program file was replaced while running,
    // as an update does.
    let own = own.map(|name| name.strip_suffix(" (deleted)").unwrap_or(name));
    let shell = fields.get(&Field::Shell).and_then(|s| s.split_whitespace().next());
    if let (Some(own), Some(shell)) = (own, shell) {
        let shell = shell.strip_suffix(".exe").unwrap_or(shell);
        if shell.eq_ignore_ascii_case(own) {
            fields.remove(&Field::Shell);
        }
    }
    // Started from a menu, the tray or at login there is no terminal, and
    // the "shell" fastfetch finds is whatever launched us (systemd, the
    // desktop's launcher). The login shell is the honest answer then.
    if !fields.contains_key(&Field::Terminal) {
        fields.remove(&Field::Shell);
    }
}
