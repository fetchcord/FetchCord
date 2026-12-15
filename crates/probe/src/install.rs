//! When this system was installed.
//!
//! No system keeps a plain "installed on" date that survives everything, so
//! this reads the closest thing each has: on Linux when the root filesystem
//! was made, on macOS when the first-run setup finished, on Windows the
//! oldest install date in the registry (a feature update writes a new one
//! and files the previous one away).

// Only one system's half of this file is used in any one build.
#![allow(dead_code)]

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;
/// 2000-01-01. Anything before is a clock that was not set yet.
const EARLIEST: u64 = 946_684_800;

/// "412 days", "1 day", "less than a day"
pub fn age() -> Option<String> {
    static INSTALLED: OnceLock<Option<u64>> = OnceLock::new();
    let installed = (*INSTALLED.get_or_init(|| installed().filter(|&at| at >= EARLIEST)))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(days((now.checked_sub(installed)?) / DAY))
}

fn days(days: u64) -> String {
    match days {
        0 => "less than a day".to_owned(),
        1 => "1 day".to_owned(),
        n => format!("{n} days"),
    }
}

#[cfg(unix)]
fn created(path: &str) -> Option<u64> {
    let at = std::fs::metadata(path).ok()?.created().ok()?;
    Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

#[cfg(target_os = "linux")]
fn installed() -> Option<u64> {
    let made = created("/")?;
    // A live system, or one that rebuilds its root in memory on every start:
    // that says when it booted, not when it was installed.
    let at_boot = crate::native::boot_time().is_some_and(|boot| made.abs_diff(boot) < 300);
    (!at_boot).then_some(made)
}

#[cfg(target_os = "macos")]
fn installed() -> Option<u64> {
    created("/var/db/.AppleSetupDone")
}

#[cfg(windows)]
fn installed() -> Option<u64> {
    let ask = |args: &[&str]| crate::platform::capture("reg", args).as_deref().and_then(oldest_install_date);
    let current = ask(&["query", r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "/v", "InstallDate"]);
    let earlier = ask(&["query", r"HKLM\SYSTEM\Setup", "/s", "/v", "InstallDate"]);
    [current, earlier].into_iter().flatten().min()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn installed() -> Option<u64> {
    None
}

/// From `reg query`: lines like `InstallDate    REG_DWORD    0x6593f2a1`.
fn oldest_install_date(output: &str) -> Option<u64> {
    output
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (name, kind, value) = (words.next()?, words.next()?, words.next()?);
            (name == "InstallDate" && kind == "REG_DWORD").then_some(())?;
            u64::from_str_radix(value.strip_prefix("0x")?, 16).ok()
        })
        .filter(|&at| at >= EARLIEST)
        .min()
}

#[cfg(test)]
mod tests {
    use super::{days, oldest_install_date};

    #[test]
    fn ages() {
        assert_eq!([0, 1, 412].map(days), ["less than a day", "1 day", "412 days"]);
    }

    #[test]
    fn the_install_before_the_last_feature_update_counts() {
        let output = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\Setup\\Source OS (Updated on 3/1/2024 10:00:00)\r\n    \
                      InstallDate    REG_DWORD    0x6377a1c0\r\n\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\Setup\\Other\r\n    \
                      InstallDate    REG_DWORD    0x65e1b2c3\r\n    InstallDate    REG_DWORD    0x0\r\n\r\n\
                      End of search: 3 match(es) found.\r\n";
        assert_eq!(oldest_install_date(output), Some(0x6377a1c0));
        assert_eq!(oldest_install_date("ERROR: nothing found"), None);
    }
}
