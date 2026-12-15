//! Fetch a newer database from where the icons are published.
//!
//! The site that serves the icons (`icon_base_url`) also serves the compiled
//! index as `index.json`, built from the same commit. Using that index means
//! a new distro or CPU added to the repository shows up without a new
//! release, and the entries always agree with the icons next to them.
//!
//! Nothing is kept on disk: when the fetch fails, the database built into
//! the binary is used.

use std::io::Read;
use std::time::{Duration, Instant};

use db::Database;

/// The index is about 15 KiB today; anything far beyond that is not ours.
const LIMIT: u64 = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);
/// How often a running copy looks again.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How soon to try again after a failure.
const RETRY: Duration = Duration::from_secs(30 * 60);

/// Download and check the index published under `base` (which ends in `/`).
pub fn fetch(base: &str) -> Result<Database, String> {
    let url = format!("{base}index.json");
    let agent = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        // A database is fetched from where the user pointed, and nowhere else.
        .redirects(0)
        .user_agent(concat!("rigcord/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent.get(&url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("{url} answered {code}"),
        ureq::Error::Transport(e) => format!("could not reach {url}: {e}"),
    })?;
    let mut body = String::new();
    response
        .into_reader()
        .take(LIMIT + 1)
        .read_to_string(&mut body)
        .map_err(|e| format!("{url}: {e}"))?;
    if body.len() as u64 > LIMIT {
        return Err(format!("{url} is larger than {} MiB", LIMIT / 1024 / 1024));
    }
    Database::from_json(&body).map_err(|e| format!("{url}: {e}"))
}

/// Where releases are published.
pub const RELEASES: &str = "https://github.com/nyannoying1337/rigcord/releases/latest";

/// The version of the latest release, if it is newer than this copy.
///
/// Asks the releases page where "latest" points and reads the version out
/// of that address; nothing is downloaded and nothing about this computer
/// is sent beyond rigcord's own version.
pub fn newer_release() -> Option<String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .redirects(0)
        .user_agent(concat!("rigcord/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent.get(RELEASES).call().ok()?;
    let latest = version_in(response.header("location")?)?;
    newer(&latest, env!("CARGO_PKG_VERSION")).then_some(latest)
}

/// "1.2.3" out of ".../releases/tag/v1.2.3".
fn version_in(address: &str) -> Option<String> {
    let version = address.rsplit_once("/tag/v")?.1;
    let plain = !version.is_empty() && version.len() <= 20 && version.split('.').all(|part| part.parse::<u32>().is_ok());
    plain.then(|| version.to_owned())
}

fn newer(latest: &str, current: &str) -> bool {
    let numbers = |version: &str| version.split('.').filter_map(|part| part.parse::<u32>().ok()).collect::<Vec<_>>();
    numbers(latest) > numbers(current)
}

/// Decides when a running copy fetches, and remembers what it last said so
/// the same message is not printed every rotation.
#[derive(Default)]
pub struct Updater {
    /// The address the current attempt schedule belongs to.
    base: Option<String>,
    next: Option<Instant>,
    said: String,
}

impl Updater {
    /// Returns a database to switch to, when one was just fetched.
    /// `base` is `None` when updates are off or no address is set.
    pub fn poll(&mut self, base: Option<&str>, now: Instant) -> Option<Database> {
        if self.base.as_deref() != base {
            // The address changed (or updates were switched): start over.
            self.base = base.map(str::to_owned);
            self.next = None;
        }
        let base = base?;
        if self.next.is_some_and(|at| now < at) {
            return None;
        }
        match fetch(base) {
            Ok(database) => {
                self.next = Some(now + EVERY);
                self.say(format!("database updated from {base}index.json ({} entries)", database.len()));
                Some(database)
            }
            Err(e) => {
                self.next = Some(now + RETRY);
                self.say(format!("database not updated: {e}; using the one this copy has"));
                None
            }
        }
    }

    fn say(&mut self, message: String) {
        if message != self.said {
            eprintln!("{message}");
            self.said = message;
        }
    }
}

#[cfg(test)]
mod release_tests {
    use super::{newer, version_in};

    #[test]
    fn reads_and_compares_versions() {
        assert_eq!(version_in("https://github.com/o/r/releases/tag/v0.10.2").as_deref(), Some("0.10.2"));
        assert_eq!(version_in("https://github.com/o/r/releases"), None);
        assert_eq!(version_in("https://github.com/o/r/releases/tag/v1.2.3-<script>"), None);
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("0.3.2", "0.3.1"));
        assert!(!newer("0.3.1", "0.3.1"));
        assert!(!newer("0.3.0", "0.3.1"));
        // A test build hears about the release it was a test for, not older ones.
        assert!(newer("0.5.0", "0.5.0-test"));
        assert!(!newer("0.4.1", "0.5.0-test"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serve `body` once on a local port and return the base address.
    fn serve(status: u16, body: Vec<u8>) -> String {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", server.server_addr());
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                assert_eq!(request.url(), "/index.json");
                let _ = request.respond(tiny_http::Response::from_data(body.clone()).with_status_code(status));
            }
        });
        base
    }

    #[test]
    fn fetches_a_published_index() {
        let base = serve(200, crate::EMBEDDED_INDEX.as_bytes().to_vec());
        let database = fetch(&base).unwrap();
        assert_eq!(database.len(), Database::from_json(crate::EMBEDDED_INDEX).unwrap().len());
    }

    fn error(base: String) -> String {
        fetch(&base).err().expect("the fetch should fail")
    }

    #[test]
    fn refuses_what_is_not_an_index() {
        assert!(error(serve(200, b"<html>not found</html>".to_vec())).contains("index.json"));
        assert!(error(serve(404, Vec::new())).contains("answered 404"));
        assert!(fetch(&serve(200, br#"{"version":99,"categories":{},"generic":{}}"#.to_vec())).is_err());
        assert!(error(serve(200, vec![b' '; LIMIT as usize + 10])).contains("larger than"));
    }

    #[test]
    fn updater_waits_between_attempts_and_restarts_on_a_new_address() {
        let good = serve(200, crate::EMBEDDED_INDEX.as_bytes().to_vec());
        let bad = serve(500, Vec::new());
        let start = Instant::now();
        let mut updater = Updater::default();

        assert!(updater.poll(None, start).is_none());
        assert!(updater.poll(Some(&good), start).is_some());
        assert!(updater.poll(Some(&good), start + EVERY / 2).is_none(), "too soon");
        assert!(updater.poll(Some(&good), start + EVERY).is_some());

        assert!(updater.poll(Some(&bad), start).is_none(), "a failure keeps the current database");
        assert!(updater.poll(Some(&good), start).is_some(), "a new address is tried at once");
    }
}
