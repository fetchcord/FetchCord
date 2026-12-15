//! Native provider: the basics, read directly from the OS through `sysinfo`.
//!
//! It knows far less than fastfetch (no GPU, terminal, desktop or host), but
//! it needs nothing installed, so a presence still works without fastfetch.
//! Anything the OS refuses to tell us is simply left unset.

use std::path::Path;

use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

use crate::{clean_cpu, drives, format_usage, install, is_mac_system_drive, shown, Choices, Field, Fields};

/// Unix time the machine booted.
pub fn boot_time() -> Option<u64> {
    System::boot_time().ok().filter(|&t| t > 0)
}

pub fn found() -> (Fields, Choices) {
    let mut fields = Fields::new();
    let mut choices = Choices::new();
    let mut set = |field: Field, value: Option<String>| {
        if let Some(value) = value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
            fields.insert(field, value);
        }
    };

    set(Field::Os, os_name());
    set(
        Field::Kernel,
        System::kernel_version().ok().map(|release| format!("{} {release}", kernel_name())),
    );

    let refresh = RefreshKind::nothing()
        .with_cpu(CpuRefreshKind::nothing().with_usage())
        .with_memory(MemoryRefreshKind::nothing().with_ram().with_swap());
    if let Ok(mut system) = System::new_with_specifics(refresh) {
        set(Field::Cpu, system.cpus().first().map(|cpu| clean_cpu(cpu.brand())));
        if system.total_memory() > 0 {
            set(Field::Memory, Some(format_usage(system.used_memory(), system.total_memory())));
            let percent = system.used_memory() as f64 / system.total_memory() as f64 * 100.0;
            set(Field::MemoryUsage, Some(format!("{percent:.0}%")));
        }
        if system.total_swap() > 0 {
            set(Field::Swap, Some(format_usage(system.used_swap(), system.total_swap())));
        }
        // CPU usage is a difference between two samples, so take a second one.
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        system.refresh_cpu_usage();
        set(Field::CpuUsage, Some(format!("{:.0}%", system.global_cpu_usage())));
    }
    set(Field::Uptime, System::uptime().ok().map(format_uptime));
    set(Field::InstallAge, install::age());
    set(Field::Hostname, System::host_name().ok().map(|name| short_hostname(&name).to_owned()));

    if let Ok(disks) = Disks::new_with_refreshed_list() {
        let volumes = disks
            .iter()
            .map(|d| {
                let used = d.total_space().saturating_sub(d.available_space());
                let mount = d.mount_point().to_string_lossy().into_owned();
                let system = is_mac_system_drive(&mount, &d.file_system().to_string_lossy());
                (mount, used, d.total_space(), !system && (d.is_removable() || d.is_read_only()))
            })
            .collect();
        let list = drives(volumes);
        set(Field::Disk, shown(Field::Disk, &list, &[]));
        choices.insert(Field::Disk, list);
    }

    // Weaker than fastfetch's process inspection, but right for most people:
    // the login shell, and the terminal if it announces itself.
    set(Field::Shell, env_basename("SHELL"));
    set(Field::Terminal, std::env::var("TERM_PROGRAM").ok());

    (fields, choices)
}

/// "CachyOS Linux", "Ubuntu 24.04", "Windows 11 Pro", "macOS 15.1 Sequoia"
fn os_name() -> Option<String> {
    if cfg!(target_os = "linux") {
        // `long_os_version` reads "Linux (Ubuntu 24.04)" here; build the
        // distro-first form instead, skipping non-numeric versions like "rolling".
        let name = System::name().ok()?;
        let version = System::os_version().ok().filter(|v| v.starts_with(|c: char| c.is_ascii_digit()));
        return Some(match version {
            Some(version) => format!("{name} {version}"),
            None => name,
        });
    }
    System::long_os_version().or_else(|_| System::name()).ok()
}

/// "3d 4h", "4h 12m", "12m"
/// `nicks-macbook.local` and `desktop.lan` are both just the first label.
fn short_hostname(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

fn format_uptime(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

fn env_basename(var: &str) -> Option<String> {
    let value = std::env::var_os(var)?;
    Path::new(&value).file_stem()?.to_str().map(str::to_owned)
}

fn kernel_name() -> &'static str {
    match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Darwin",
        "windows" => "Windows",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::{format_uptime, short_hostname};

    #[test]
    fn hostname_drops_the_domain() {
        assert_eq!(short_hostname("nicks-macbook.local"), "nicks-macbook");
        assert_eq!(short_hostname("desktop"), "desktop");
    }

    #[test]
    fn uptime() {
        assert_eq!(format_uptime(59), "0m");
        assert_eq!(format_uptime(12 * 60), "12m");
        assert_eq!(format_uptime(4 * 3600 + 12 * 60), "4h 12m");
        assert_eq!(format_uptime(3 * 86_400 + 4 * 3600 + 59), "3d 4h");
    }
}
