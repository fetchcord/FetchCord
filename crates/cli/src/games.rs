//! Is a game running? Used to step aside so the game, not FetchCord, is what
//! a Discord profile shows.
//!
//! Only games started through Steam are recognised: Steam marks them in a
//! way that can be read without guessing from window titles or process
//! names. Other launchers are not detected.

/// True while Steam has a game running.
#[cfg(target_os = "linux")]
pub fn running() -> bool {
    // Steam wraps every game in `reaper SteamLaunch AppId=N -- ...`.
    let Ok(processes) = std::fs::read_dir("/proc") else { return false };
    processes
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.bytes().all(|b| b.is_ascii_digit())))
        .filter_map(|entry| std::fs::read(entry.path().join("cmdline")).ok())
        .any(|cmdline| launched_by_steam(&cmdline))
}

/// True while Steam has a game running.
#[cfg(windows)]
pub fn running() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Steam keeps the running game's id here, and 0 when there is none.
    std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "RunningAppID"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .is_some_and(|output| running_app(&String::from_utf8_lossy(&output.stdout)))
}

/// Not detected on this system.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn running() -> bool {
    false
}

/// Whether this system can tell at all.
pub const DETECTED_HERE: bool = cfg!(any(target_os = "linux", windows));

/// Names of all processes running right now.
pub fn running_processes() -> Vec<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut system) = System::new() else { return Vec::new() };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    system
        .processes()
        .values()
        .filter_map(|process| process.name().to_str())
        .map(str::to_owned)
        .collect()
}

/// The first configured program that is running, matched by process name.
///
/// Matching ignores case and an optional `.exe` suffix on either side, so
/// `steam` and `steam.exe` match a process named either way.
pub fn matching_process<'a>(configured: &'a [String], running: &[String]) -> Option<&'a str> {
    configured.iter().find_map(|entry| {
        let wanted = entry.trim();
        if wanted.is_empty() {
            return None;
        }
        let key = without_exe(wanted);
        let found = running.iter().any(|name| {
            let name = name.trim();
            !name.is_empty() && without_exe(name).eq_ignore_ascii_case(key)
        });
        found.then_some(wanted)
    })
}

fn without_exe(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
        name.get(..name.len() - 4).unwrap_or(name)
    } else {
        name
    }
}

/// A process command line (arguments separated by NUL) of Steam's game wrapper.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn launched_by_steam(cmdline: &[u8]) -> bool {
    let mut arguments = cmdline.split(|b| *b == 0);
    arguments.any(|argument| argument == b"SteamLaunch") && cmdline.windows(6).any(|part| part == b"AppId=")
}

/// `reg query` output for RunningAppID: true when the value is not zero.
#[cfg_attr(not(windows), allow(dead_code))]
fn running_app(output: &str) -> bool {
    output
        .lines()
        .filter(|line| line.contains("RunningAppID"))
        .filter_map(|line| line.split_whitespace().last())
        .filter_map(|value| u32::from_str_radix(value.trim_start_matches("0x"), 16).ok())
        .any(|id| id != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_steams_wrapper() {
        assert!(launched_by_steam(b"/home/u/.steam/ubuntu12_32/reaper\0SteamLaunch\0AppId=570\0--\0/game\0"));
        assert!(!launched_by_steam(b"/usr/bin/steam\0-silent\0"));
        assert!(!launched_by_steam(b"grep\0SteamLaunchAppId=\0"));
    }

    #[test]
    fn reads_the_registry_value() {
        assert!(running_app("\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    RunningAppID    REG_DWORD    0x23a\r\n"));
        assert!(!running_app("\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    RunningAppID    REG_DWORD    0x0\r\n"));
        assert!(!running_app("ERROR: The system was unable to find the specified registry key or value."));
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn pause_process_names_match_case_insensitively_with_optional_exe() {
        let configured = names(&["steam", "Steam.exe", "spotify"]);
        for running in [
            names(&["steam"]),
            names(&["STEAM.EXE"]),
            names(&["steam.exe", "explorer.exe"]),
        ] {
            assert_eq!(matching_process(&configured, &running), Some("steam"));
        }
        assert_eq!(matching_process(&names(&["Steam.exe"]), &names(&["steam"])), Some("Steam.exe"));
        assert_eq!(matching_process(&names(&["steam.exe"]), &names(&["STEAM.EXE"])), Some("steam.exe"));
        assert_eq!(matching_process(&names(&["spotify"]), &names(&["steam.exe"])), None);
        assert_eq!(matching_process(&names(&[" steam "]), &names(&["steam"])), Some("steam"));
    }

    #[test]
    fn pause_process_matching_handles_empty_config_and_names() {
        assert_eq!(matching_process(&[], &names(&["steam"])), None);
        assert_eq!(matching_process(&names(&["steam"]), &[]), None);
        assert_eq!(matching_process(&names(&["", "  "]), &names(&["", "steam"])), None);
        assert_eq!(matching_process(&names(&[""]), &names(&[""])), None);
        assert_eq!(matching_process(&names(&["steam"]), &names(&[""])), None);
    }
}
