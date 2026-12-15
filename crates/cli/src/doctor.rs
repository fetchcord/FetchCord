//! `fetchcord doctor`: go through everything that has to work and say which
//! part does not, and what to do about it.
//!
//! The output is meant to be pasted into a bug report, so it names no
//! account, no hostname and no home folder. It only looks: nothing is
//! changed, and nothing is sent that a normal run would not send.

use std::io::ErrorKind;
use std::path::Path;

use probe::{Field, Snapshot};

use crate::config::Config;
use crate::{autostart, presence, share, ui, update};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    Fine,
    /// Not wrong, but worth knowing.
    Note,
    Problem,
}
use Verdict::{Fine, Note, Problem};

struct Report {
    home: Option<String>,
    problems: usize,
}

impl Report {
    fn say(&mut self, verdict: Verdict, what: &str, text: &str) {
        let mark = match verdict {
            Fine => "ok",
            Note => "note",
            Problem => "PROBLEM",
        };
        self.problems += usize::from(verdict == Problem);
        let text = without_home(text, self.home.as_deref());
        println!("{mark:<8} {what:<12} {}", text.trim().replace('\n', &format!("\n{:22}", "")));
    }
}

/// The home folder usually carries the user's name.
fn without_home(text: &str, home: Option<&str>) -> String {
    match home.map(|home| home.trim_end_matches(['/', '\\'])).filter(|home| home.len() > 1) {
        Some(home) => text.replace(home, "~"),
        None => text.to_owned(),
    }
}

/// `database` is the built-in one, used to say which cards would be shown.
pub fn run(
    path: Option<&Path>,
    loaded: Result<Config, String>,
    database: &db::Database,
    snapshot: impl Fn(&Config) -> Snapshot,
) -> Result<(), String> {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok();
    let mut report = Report { home, problems: 0 };

    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let version = env!("CARGO_PKG_VERSION");
    match update::newer_release() {
        Ok(Some(newer)) => report.say(Note, "version", &format!("{version} on {system}; {} is out: run `fetchcord update`, or see {}", newer.version, update::RELEASES)),
        Ok(None) => report.say(Fine, "version", &format!("{version} on {system}")),
        Err(e) => report.say(Note, "version", &format!("{version} on {system}; could not look for a newer one: {e}")),
    }

    let exists = path.is_some_and(Path::exists);
    let config = match loaded {
        Ok(config) => {
            let place = path.map(|path| path.display().to_string()).unwrap_or_default();
            report.say(Fine, "settings", &if exists { place } else { "no file yet, using the defaults".to_owned() });
            if !config.skipped.is_empty() {
                report.say(Note, "settings", &format!("left out, as this version does not know it:\n{}", config.skipped.join("\n")));
            }
            config
        }
        Err(e) => {
            report.say(Problem, "settings", &format!("{e}\nThe checks below use the defaults instead."));
            Config::default()
        }
    };

    match path.and_then(ui::running_instance) {
        Some(_) => report.say(Fine, "background", "the background app is running"),
        None => report.say(Note, "background", "the background app is not running; `fetchcord app` starts it"),
    }
    match autostart::status() {
        Ok(status) => match autostart::other() {
            Some(other) if other.gone => report.say(
                Problem,
                "login",
                &format!("start at login points to {}, which is gone\n`fetchcord autostart move` makes it start this copy", other.program.display()),
            ),
            Some(other) => report.say(Note, "login", &format!("start at login starts another copy: {}", other.program.display())),
            None => report.say(Fine, "login", &format!("start at login is {status}")),
        },
        Err(e) => report.say(Note, "login", &e),
    }

    let snapshot = snapshot(&config);
    match (&snapshot.fastfetch_error, config.fastfetch.is_empty()) {
        (_, true) => report.say(Note, "fastfetch", "turned off in the settings; using built-in detection only"),
        (Some(e), _) => report.say(Note, "fastfetch", &format!("{e}; using built-in detection only")),
        (None, _) => report.say(Fine, "fastfetch", "works"),
    }
    let missing = |fields: &[Field]| -> Vec<&'static str> {
        fields.iter().filter(|field| snapshot.get(**field).is_none()).map(|field| field.as_str()).collect()
    };
    let unknown = missing(&Field::ALL);
    let count = format!("{} of {} values", Field::ALL.len() - unknown.len(), Field::ALL.len());
    if missing(&[Field::Os, Field::Cpu, Field::Memory]).is_empty() {
        let rest = if unknown.is_empty() { String::new() } else { format!("; not found or hidden: {}", unknown.join(", ")) };
        report.say(Fine, "detection", &format!("{count}{rest}"));
    } else {
        report.say(Problem, "detection", &format!("only {count}; not found or hidden: {}", unknown.join(", ")));
    }

    let plan = presence::plan(&config, &snapshot, database);
    let notes = plan.notes();
    let shown = format!("{} of {} will be shown", plan.cycles.len(), config.cycles.len());
    match (plan.cycles.is_empty(), notes.is_empty()) {
        (true, _) => report.say(Problem, "cards", &format!("none can be shown\n{}", notes.join("\n"))),
        (false, true) => report.say(Fine, "cards", &shown),
        (false, false) => report.say(Note, "cards", &format!("{shown}\n{}", notes.join("\n"))),
    }

    match rpc::Client::connect(config.client_id()) {
        Ok(_) => report.say(Fine, "discord", "running, and it accepts FetchCord"),
        Err(rpc::Error::NotRunning) => report.say(
            Problem,
            "discord",
            "not found. The desktop app must be open; Discord in a browser or on a phone cannot show a presence.",
        ),
        Err(rpc::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            report.say(Problem, "discord", "running, but it does not answer; quit Discord completely and open it again")
        }
        Err(e) => report.say(Problem, "discord", &format!("running, but refused the connection: {e}")),
    }

    match update::fetch(config.icon_base()) {
        Ok(database) => report.say(Fine, "icons", &format!("{} answers ({} entries)", config.icon_base(), database.len())),
        Err(e) => report.say(Problem, "icons", &format!("{e}\nCards may appear without their icons.")),
    }

    match config.specs_base() {
        None => report.say(Note, "/specs", "turned off in the settings"),
        Some(base) => match path.map(|path| share::check(base, path)) {
            None | Some(share::Check::NotLinked) => {
                report.say(Note, "/specs", "not linked; press Link Discord in the settings page to use it")
            }
            Some(share::Check::Accepted) => report.say(Fine, "/specs", "linked, and the service accepts this computer"),
            Some(share::Check::Refused) => report.say(
                Problem,
                "/specs",
                "the service no longer accepts this computer's link; press Unlink and then Link Discord in the settings page",
            ),
            Some(share::Check::Unreachable(e)) => report.say(Problem, "/specs", &format!("linked, but {e}")),
        },
    }

    match report.problems {
        0 => {
            println!("\nEverything that has to work does.");
            Ok(())
        }
        1 => Err("\n1 problem found.".to_owned()),
        n => Err(format!("\n{n} problems found.")),
    }
}

#[cfg(test)]
mod tests {
    use super::without_home;

    #[test]
    fn the_home_folder_is_not_printed() {
        assert_eq!(without_home("/home/nick/.config/x", Some("/home/nick/")), "~/.config/x");
        assert_eq!(without_home(r"C:\Users\Nick\x", Some(r"C:\Users\Nick")), r"~\x");
        // Running as a service with no real home must not eat every slash.
        assert_eq!(without_home("/etc/x", Some("/")), "/etc/x");
        assert_eq!(without_home("/etc/x", None), "/etc/x");
    }
}
