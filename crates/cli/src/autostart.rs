//! `fetchcord autostart`: start FetchCord when the user logs in.
//!
//! Each system has its own mechanism, and all of them are per-user, so
//! nothing here needs administrator rights:
//!
//! - Linux: a systemd user service, or an XDG autostart entry where there is
//!   no systemd user session.
//! - macOS: a launch agent in `~/Library/LaunchAgents`.
//! - Windows: a value under the current user's `Run` registry key.
//!
//! The text of each file is built by a plain function so it can be tested on
//! any system; only `enable`, `disable` and `status` touch the machine.

// Only one system's half of this file is used in any one build.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

const UNIT: &str = "fetchcord.service";
const AGENT: &str = "fetchcord.autostart";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// What to start at login: the program and the arguments after it.
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Launch {
    /// This very binary, with `--config` carried over when one was given.
    /// With `app`, the background app (presence plus settings page) is what
    /// starts at login, without opening the page.
    pub fn current(config: Option<&Path>, app: bool) -> Result<Launch, String> {
        // Inside an AppImage our own path is a mount that is gone after we
        // exit; the AppImage file itself is what must be started.
        let program = match std::env::var_os("APPIMAGE") {
            Some(image) => PathBuf::from(image),
            None => std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?,
        };
        let mut args = Vec::new();
        if app {
            args.push("app".to_owned());
        }
        if app || cfg!(windows) {
            args.push("--background".to_owned());
        }
        if app && cfg!(unix) {
            args.push("--foreground".to_owned());
        }
        if let Some(config) = config {
            let full = std::fs::canonicalize(config).map_err(|e| format!("{}: {e}", config.display()))?;
            args.push("--config".to_owned());
            args.push(text(&full)?.to_owned());
        }
        Ok(Launch { program, args })
    }

    /// A build directory is a poor thing to start at login: the next
    /// `cargo clean` removes it.
    pub fn warning(&self) -> Option<String> {
        let inside_build = self.program.components().any(|c| c.as_os_str() == "target");
        inside_build.then(|| {
            format!(
                "note: {} is inside a build directory; install FetchCord somewhere permanent \
                 (for example `cargo install --path crates/cli`) and run `fetchcord autostart enable` again from there",
                self.program.display()
            )
        })
    }

    fn words(&self) -> Result<Vec<&str>, String> {
        let mut words = vec![text(&self.program)?];
        words.extend(self.args.iter().map(String::as_str));
        Ok(words)
    }
}

fn text(path: &Path) -> Result<&str, String> {
    let text = path.to_str().ok_or_else(|| format!("{}: this path is not valid text", path.display()))?;
    if text.contains(['\n', '\r']) {
        return Err(format!("{}: a path with a line break cannot be started at login", path.display()));
    }
    Ok(text)
}

/* ---------- the files ---------- */

/// A systemd user unit. systemd expands `%` and `$` in `ExecStart`, and
/// reads backslash escapes inside double quotes.
pub fn systemd_unit(launch: &Launch) -> Result<String, String> {
    let quote = |word: &str| {
        let escaped = word.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
        format!("\"{escaped}\"")
    };
    let command = launch.words()?.into_iter().map(quote).collect::<Vec<_>>().join(" ");
    Ok(format!(
        "[Unit]\n\
         Description=FetchCord: system information as Discord Rich Presence\n\
         \n\
         [Service]\n\
         ExecStart={command}\n\
         Restart=on-failure\n\
         RestartSec=15\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    ))
}

/// An XDG autostart entry, for desktops without a systemd user session.
/// The `Exec` key has its own quoting rules, on top of the string escapes
/// every value in a desktop file goes through.
pub fn desktop_entry(launch: &Launch) -> Result<String, String> {
    let quote = |word: &str| {
        let mut out = String::from("\"");
        for c in word.chars() {
            match c {
                '"' | '`' | '$' => out.extend(['\\', '\\', c]),
                '\\' => out.push_str("\\\\\\\\"),
                '%' => out.push_str("%%"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    };
    let command = launch.words()?.into_iter().map(quote).collect::<Vec<_>>().join(" ");
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=FetchCord\n\
         Comment=System information as Discord Rich Presence\n\
         Exec={command}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    ))
}

/// A launchd agent. Arguments are separate strings, so only XML needs escaping.
pub fn launchd_plist(launch: &Launch) -> Result<String, String> {
    let escape = |word: &str| word.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let arguments: String =
        launch.words()?.into_iter().map(|w| format!("        <string>{}</string>\n", escape(w))).collect();
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \x20   <key>Label</key>\n\
         \x20   <string>{AGENT}</string>\n\
         \x20   <key>ProgramArguments</key>\n\
         \x20   <array>\n\
         {arguments}\
         \x20   </array>\n\
         \x20   <key>RunAtLoad</key>\n\
         \x20   <true/>\n\
         \x20   <key>ProcessType</key>\n\
         \x20   <string>Background</string>\n\
         </dict>\n\
         </plist>\n"
    ))
}

/// The command line stored in the Windows `Run` key. Windows paths cannot
/// contain a double quote, so quoting each word is enough.
pub fn run_key_command(launch: &Launch) -> Result<String, String> {
    let words = launch.words()?;
    if let Some(bad) = words.iter().find(|w| w.contains('"')) {
        return Err(format!("`{bad}` contains a double quote, which Windows cannot start at login"));
    }
    Ok(words.into_iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" "))
}

/* ---------- acting on the machine ---------- */

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).ok_or_else(|| "HOME is not set".to_owned())
}

fn config_home() -> Result<PathBuf, String> {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|h| !h.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(home()?.join(".config")),
    }
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("{}: {e}", path.display()))
}

fn remove(path: &Path) -> Result<bool, String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Run a helper program; `Ok(true)` when it exited successfully.
fn ran(program: &str, args: &[&str]) -> Result<bool, String> {
    let output = Command::new(program).args(args).output().map_err(|e| format!("could not run {program}: {e}"))?;
    Ok(output.status.success())
}

/// Run a helper program that must succeed.
fn must(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program).args(args).output().map_err(|e| format!("could not run {program}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(format!("`{program} {}` failed: {}", args.join(" "), said.trim()))
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::*;

    fn unit_path() -> Result<PathBuf, String> {
        Ok(config_home()?.join("systemd/user").join(UNIT))
    }
    fn entry_path() -> Result<PathBuf, String> {
        Ok(config_home()?.join("autostart/fetchcord.desktop"))
    }
    /// Is there a systemd user session to talk to?
    fn has_systemd() -> bool {
        ran("systemctl", &["--user", "show-environment"]).unwrap_or(false)
    }

    pub fn enable(launch: &Launch) -> Result<String, String> {
        if has_systemd() {
            let path = unit_path()?;
            write(&path, &systemd_unit(launch)?)?;
            must("systemctl", &["--user", "daemon-reload"])?;
            must("systemctl", &["--user", "enable", UNIT])?;
            remove(&entry_path()?)?; // never start twice
            Ok(format!(
                "FetchCord will start when you log in (systemd user service, {}).\n\
                 To start it right now:  systemctl --user start fetchcord\n\
                 To read its messages:   journalctl --user -u fetchcord",
                path.display()
            ))
        } else {
            let path = entry_path()?;
            write(&path, &desktop_entry(launch)?)?;
            Ok(format!("FetchCord will start when you log in (autostart entry, {}).", path.display()))
        }
    }

    pub fn disable() -> Result<String, String> {
        let unit = unit_path()?;
        let mut removed = false;
        if unit.exists() {
            if has_systemd() {
                // Also stops a copy that systemd started; one started by hand is left alone.
                must("systemctl", &["--user", "disable", "--now", UNIT])?;
            }
            removed |= remove(&unit)?;
            if has_systemd() {
                must("systemctl", &["--user", "daemon-reload"])?;
            }
        }
        removed |= remove(&entry_path()?)?;
        Ok(if removed { "FetchCord will no longer start when you log in." } else { "Autostart was not enabled." }.to_owned())
    }

    pub fn status() -> Result<String, String> {
        let (unit, entry) = (unit_path()?, entry_path()?);
        if unit.exists() && has_systemd() && ran("systemctl", &["--user", "is-enabled", "--quiet", UNIT])? {
            let running = ran("systemctl", &["--user", "is-active", "--quiet", UNIT])?;
            return Ok(format!(
                "enabled: systemd user service, {} ({})",
                unit.display(),
                if running { "running now" } else { "not running now" }
            ));
        }
        if entry.exists() {
            return Ok(format!("enabled: autostart entry, {}", entry.display()));
        }
        Ok("not enabled".to_owned())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    fn agent_path() -> Result<PathBuf, String> {
        Ok(home()?.join("Library/LaunchAgents").join(format!("{AGENT}.plist")))
    }

    pub fn enable(launch: &Launch) -> Result<String, String> {
        let path = agent_path()?;
        write(&path, &launchd_plist(launch)?)?;
        Ok(format!(
            "FetchCord will start when you log in (launch agent, {}).\n\
             To start it right now:  launchctl load {}",
            path.display(),
            path.display()
        ))
    }

    pub fn disable() -> Result<String, String> {
        let path = agent_path()?;
        if !path.exists() {
            return Ok("Autostart was not enabled.".to_owned());
        }
        // Stops a copy launchd started; fails harmlessly when it never loaded.
        let _ = ran("launchctl", &["unload", text(&path)?]);
        remove(&path)?;
        Ok("FetchCord will no longer start when you log in.".to_owned())
    }

    pub fn status() -> Result<String, String> {
        let path = agent_path()?;
        Ok(if path.exists() { format!("enabled: launch agent, {}", path.display()) } else { "not enabled".to_owned() })
    }
}

#[cfg(windows)]
mod system {
    use super::*;

    pub fn enable(launch: &Launch) -> Result<String, String> {
        let command = run_key_command(launch)?;
        must("reg", &["add", RUN_KEY, "/v", "fetchcord", "/t", "REG_SZ", "/d", &command, "/f"])?;
        Ok("FetchCord will start when you sign in (registry Run key for your user).".to_owned())
    }

    pub fn disable() -> Result<String, String> {
        if !ran("reg", &["query", RUN_KEY, "/v", "fetchcord"])? {
            return Ok("Autostart was not enabled.".to_owned());
        }
        must("reg", &["delete", RUN_KEY, "/v", "fetchcord", "/f"])?;
        Ok("FetchCord will no longer start when you sign in.".to_owned())
    }

    pub fn status() -> Result<String, String> {
        let enabled = ran("reg", &["query", RUN_KEY, "/v", "fetchcord"])?;
        Ok(if enabled { "enabled: registry Run key for your user" } else { "not enabled" }.to_owned())
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    use super::*;
    const NO: &str = "autostart is not supported on this system";
    pub fn enable(_: &Launch) -> Result<String, String> { Err(NO.into()) }
    pub fn disable() -> Result<String, String> { Err(NO.into()) }
    pub fn status() -> Result<String, String> { Err(NO.into()) }
}

pub use system::{disable, enable, status};

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(program: &str, args: &[&str]) -> Launch {
        Launch { program: PathBuf::from(program), args: args.iter().map(|a| a.to_string()).collect() }
    }

    #[test]
    fn systemd_unit_quotes_and_escapes() {
        let unit = systemd_unit(&launch("/opt/my apps/fetchcord", &["--config", "/home/a b/100%/$x.toml"])).unwrap();
        assert!(unit.contains("ExecStart=\"/opt/my apps/fetchcord\" \"--config\" \"/home/a b/100%%/$$x.toml\"\n"), "{unit}");
        assert!(unit.contains("WantedBy=default.target"));
        assert!(unit.contains("Restart=on-failure"));
    }

    #[test]
    fn desktop_entry_quotes_and_escapes() {
        let entry = desktop_entry(&launch("/opt/my apps/fetchcord", &["--config", "/a/$HOME 50%.toml"])).unwrap();
        assert!(entry.contains("Exec=\"/opt/my apps/fetchcord\" \"--config\" \"/a/\\\\$HOME 50%%.toml\"\n"), "{entry}");
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
    }

    #[test]
    fn launchd_plist_escapes_xml() {
        let plist = launchd_plist(&launch("/Applications/R&D/fetchcord", &["--config", "/Users/a/<x>.toml"])).unwrap();
        assert!(plist.contains("        <string>/Applications/R&amp;D/fetchcord</string>\n"), "{plist}");
        assert!(plist.contains("        <string>/Users/a/&lt;x&gt;.toml</string>\n"));
        assert!(plist.contains("    <key>RunAtLoad</key>\n    <true/>\n"), "{plist}");
        assert!(plist.contains(&format!("<string>{AGENT}</string>")));
    }

    #[test]
    fn login_keeps_the_background_app_attached() {
        let launch = Launch::current(None, true).unwrap();
        assert!(launch.args.iter().any(|arg| arg == "app"));
        assert!(launch.args.iter().any(|arg| arg == "--background"));
        #[cfg(unix)]
        assert!(launch.args.iter().any(|arg| arg == "--foreground"));
    }

    #[test]
    fn run_key_command_quotes_each_word() {
        let command =
            run_key_command(&launch(r"C:\Program Files\fetchcord\fetchcord.exe", &["--background", "--config", r"C:\Users\a b\c.toml"]))
                .unwrap();
        assert_eq!(command, r#""C:\Program Files\fetchcord\fetchcord.exe" "--background" "--config" "C:\Users\a b\c.toml""#);
        assert!(run_key_command(&launch(r#"C:\a"b.exe"#, &[])).is_err());
    }

    #[test]
    fn line_breaks_are_refused() {
        assert!(systemd_unit(&launch("/opt/fetch\ncord", &[])).is_err());
    }

    #[test]
    fn build_directory_is_flagged() {
        assert!(launch("/home/a/fetchcord/target/debug/fetchcord", &[]).warning().is_some());
        assert!(launch("/usr/bin/fetchcord", &[]).warning().is_none());
    }
}
