//! System information for the presence.
//!
//! fastfetch does the detection when it is installed; a native provider fills
//! whatever it left out, and stands in alone when fastfetch is missing.

pub mod fastfetch;
pub mod native;
pub mod platform;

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
    Host,
    Chassis,
    Resolution,
    Battery,
    Disk,
    CpuUsage,
    MemoryUsage,
    Swap,
    Uptime,
    /// The machine's network name, to tell several computers apart.
    Hostname,
}

impl Field {
    pub const ALL: [Field; 20] = [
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
        Field::Host,
        Field::Chassis,
        Field::Resolution,
        Field::Battery,
        Field::Disk,
        Field::CpuUsage,
        Field::MemoryUsage,
        Field::Swap,
        Field::Uptime,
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
            Field::Host => "host",
            Field::Chassis => "chassis",
            Field::Resolution => "resolution",
            Field::Battery => "battery",
            Field::Disk => "disk",
            Field::CpuUsage => "cpu-usage",
            Field::MemoryUsage => "memory-usage",
            Field::Swap => "swap",
            Field::Uptime => "uptime",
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
    /// Unix time the machine booted, for Discord's elapsed timer.
    pub boot_time: Option<u64>,
    /// Why fastfetch contributed nothing, if it did not.
    pub fastfetch_error: Option<String>,
}

impl Snapshot {
    pub fn get(&self, field: Field) -> Option<&str> {
        self.fields.get(&field).map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct Probe {
    /// fastfetch executable; `None` skips it and uses only the native provider.
    pub fastfetch: Option<String>,
    pub timeout: Duration,
}

impl Default for Probe {
    fn default() -> Self {
        Probe { fastfetch: Some("fastfetch".into()), timeout: Duration::from_secs(10) }
    }
}

impl Probe {
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot { boot_time: native::boot_time(), ..Snapshot::default() };

        if let Some(binary) = &self.fastfetch {
            match fastfetch::run(binary, self.timeout) {
                Ok(json) => match fastfetch::parse(&json) {
                    Ok(mut fields) => {
                        drop_self_as_shell(&mut fields);
                        snapshot.fields = fields;
                    }
                    Err(e) => snapshot.fastfetch_error = Some(format!("unreadable output: {e}")),
                },
                Err(e) => snapshot.fastfetch_error = Some(e.to_string()),
            }
        }

        // Earlier providers win; the native one only fills gaps.
        for (field, value) in native::fields() {
            snapshot.fields.entry(field).or_insert(value);
        }
        // Only worth asking the system's slower tools when something they
        // know is still missing, which is to say when fastfetch is absent.
        let wanted = [Field::Host, Field::Gpu, Field::Resolution, Field::De];
        if wanted.iter().any(|field| !snapshot.fields.contains_key(field)) {
            for (field, value) in platform::fields() {
                snapshot.fields.entry(field).or_insert(value);
            }
        }
        snapshot
    }
}

/// "8.9 GiB / 62.5 GiB"
pub(crate) fn format_usage(used: u64, total: u64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    format!("{:.1} GiB / {:.1} GiB", used as f64 / GIB, total as f64 / GIB)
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
    let shell = fields.get(&Field::Shell).and_then(|s| s.split_whitespace().next());
    if let (Some(own), Some(shell)) = (own, shell) {
        let shell = shell.strip_suffix(".exe").unwrap_or(shell);
        if shell.eq_ignore_ascii_case(own) {
            fields.remove(&Field::Shell);
        }
    }
}
