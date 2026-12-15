//! `fetchcord ui`: a settings page served on localhost.
//!
//! The page edits the same config file the presence reads. The server only
//! listens on 127.0.0.1, and because any website can make a browser send
//! requests to localhost, the API additionally requires a per-run token that
//! only the page itself is given, and refuses requests addressed to any other
//! host name.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use db::Database;
use probe::{Field, Probe, Snapshot};
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::autostart;
use crate::share;
use crate::config::{Config, PRESETS};
use crate::presence;
use crate::upgrade;

/// The generic icons, built into the binary so the preview always has them
/// (see build.rs).
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}

const PAGE: &str = include_str!("ui.html");
const TOKEN_HEADER: &str = "X-Fetchcord-Token";
const MAX_BODY: u64 = 1 << 20;

struct Ui<'a> {
    config_path: PathBuf,
    database: &'a Database,
    /// A `--db` directory, so contributors can preview icons they are adding.
    db_dir: Option<&'a Path>,
    token: String,
    hosts: [String; 2],
    /// What was last detected, before the config's overrides.
    detected: RefCell<Snapshot>,
    /// Set when this server belongs to the background app, not `fetchcord ui`.
    app: Option<App>,
    /// Set by the page's Quit button; the serve loop stops after replying.
    quit: Cell<bool>,
    /// The port this page is served on, for Discord's sign-in to come back to.
    port: u16,
    /// A /specs link that is under way, shared with the thread doing it.
    link: Arc<Mutex<Link>>,
    /// What is known about a newer release.
    newer: Arc<Mutex<Newer>>,
    /// When the page last asked for anything: while someone is using it, an
    /// update does not restart the app under them.
    used: Arc<Mutex<Option<Instant>>>,
}

#[derive(Default)]
struct Newer {
    version: Option<String>,
    /// It is in place and starts once the page is no longer in use.
    installed: bool,
    /// Why it was not installed.
    problem: Option<String>,
}

/// How long the page has to be left alone before an update restarts the app.
const LEFT_ALONE: Duration = Duration::from_secs(30 * 60);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Look for a newer release now and once a day, unless switched off. The
/// background app also installs it and starts over as the new version.
fn watch_releases(config_path: PathBuf, app: bool, used: Arc<Mutex<Option<Instant>>>) -> Arc<Mutex<Newer>> {
    let newer: Arc<Mutex<Newer>> = Arc::default();
    let found = newer.clone();
    std::thread::spawn(move || loop {
        // Settings that cannot be read may well say not to look.
        let config = Config::load_or_new(&config_path).unwrap_or(Config { check_updates: false, ..Config::default() });
        let looked = if config.check_updates { crate::update::newer_release() } else { Ok(None) };
        if let Err(why) = &looked {
            eprintln!("could not look for a newer version: {why}");
        }
        if let Ok(Some(release)) = looked {
            let version = release.version.clone();
            lock(&found).version = Some(version.clone());
            if app && config.install_updates {
                let installed = upgrade::installed();
                match installed.and_then(|installed| upgrade::install(&installed, &release).map(|()| installed)) {
                    Ok(installed) => {
                        println!("FetchCord {version} is installed and starts once the settings page is not in use");
                        *lock(&found) = Newer { version: Some(version), installed: true, problem: None };
                        while lock(&used).is_some_and(|last| last.elapsed() < LEFT_ALONE) {
                            std::thread::sleep(Duration::from_secs(20));
                        }
                        forget_instance(&config_path);
                        match upgrade::restart(&installed) {
                            Ok(()) => crate::quit_app(0),
                            Err(why) => lock(&found).problem = Some(why),
                        }
                        // Still here: the new version waits for the next start.
                        return;
                    }
                    Err(why) => {
                        eprintln!("FetchCord {version} is out but was not installed: {why}");
                        lock(&found).problem = Some(why);
                    }
                }
            }
        }
        std::thread::sleep(crate::update::EVERY);
    });
    newer
}

/// Where linking stands. `attempt` goes up on every Link and Cancel, so a
/// thread whose attempt was cancelled or replaced does nothing more.
#[derive(Default)]
struct Link {
    attempt: u64,
    /// Waiting for an answer to the popup inside the Discord app.
    in_discord: bool,
    /// The one-time word of a sign-in under way in the browser.
    word: Option<String>,
    /// Why the last attempt failed, until the page has been told.
    error: Option<String>,
}

fn locked(link: &Mutex<Link>) -> MutexGuard<'_, Link> {
    link.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Link in the background: ask inside the Discord app, which the user is
/// already signed in to; where that is not possible, use the browser.
fn link_in_background(link: Arc<Mutex<Link>>, attempt: u64, base: String, config_path: PathBuf, port: u16) {
    std::thread::spawn(move || {
        let current = |link: &Link| link.attempt == attempt;
        let outcome = share::link_in_app(&base, || {});
        let mut link = locked(&link);
        if !current(&link) {
            return;
        }
        link.in_discord = false;
        match outcome {
            Ok(pass) => link.error = share::save_pass(&config_path, &pass).err(),
            Err(share::InApp::Failed(why)) => link.error = Some(why),
            Err(share::InApp::Unavailable) => {
                // A fresh word each time, so only the sign-in begun here can finish.
                let word = new_token();
                match share::sign_in_url(&base, port, &word) {
                    Ok(url) => {
                        open_browser(&url);
                        link.word = Some(word);
                    }
                    Err(why) => link.error = Some(why),
                }
            }
        }
    });
}

/// What the background app adds to the settings page: it can be quit from
/// there, and a second launch finds it through the port it wrote down.
pub struct App {
    /// The `--config` the app was started with, to carry into autostart.
    pub launch_config: Option<PathBuf>,
    /// Told the page's address once it is being served.
    pub ready: Option<std::sync::mpsc::Sender<String>>,
}

/// Remove the note a running app left, when it quits by another way than
/// its own page.
pub fn forget_instance(config_path: &Path) {
    let _ = std::fs::remove_file(port_file(config_path));
}

/// Where a running app notes its port, next to the config file.
fn port_file(config_path: &Path) -> PathBuf {
    config_path.with_file_name("running-port")
}

/// The settings address of an app that is already running for this config.
pub fn running_instance(config_path: &Path) -> Option<String> {
    let port: u16 = std::fs::read_to_string(port_file(config_path)).ok()?.trim().parse().ok()?;
    let url = format!("http://127.0.0.1:{port}/");
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(2)).build();
    let answer = agent.get(&format!("{url}api/hello")).call().ok()?.into_string().ok()?;
    (answer == HELLO).then_some(url)
}

const HELLO: &str = "fetchcord";

type Reply = Response<std::io::Cursor<Vec<u8>>>;

pub fn serve(
    config_path: PathBuf,
    database: &Database,
    db_dir: Option<&Path>,
    port: u16,
    open: bool,
    app: Option<App>,
) -> Result<(), String> {
    let server = Server::http(("127.0.0.1", port)).map_err(|e| format!("could not start: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("could not find the port")?;
    let url = format!("http://127.0.0.1:{port}/");
    let used = Arc::default();
    let newer = watch_releases(config_path.clone(), app.is_some(), Arc::clone(&used));

    let ui = Ui {
        config_path,
        database,
        db_dir,
        token: new_token(),
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        detected: RefCell::new(Snapshot::default()),
        app,
        quit: Cell::new(false),
        port,
        link: Arc::default(),
        newer,
        used,
    };

    let note = ui.app.is_some().then(|| port_file(&ui.config_path));
    if let Some(note) = &note {
        if let Some(parent) = note.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(note, port.to_string());
        if let Some(ready) = ui.app.as_ref().and_then(|app| app.ready.as_ref()) {
            let _ = ready.send(url.clone());
        }
    } else {
        println!("settings page: {url}\npress Ctrl+C to close it");
    }
    if open {
        open_browser(&url);
    }
    for mut request in server.incoming_requests() {
        let reply = ui.handle(&mut request);
        let _ = request.respond(reply);
        if ui.quit.get() {
            break;
        }
    }
    if let Some(note) = &note {
        let _ = std::fs::remove_file(note);
    }
    Ok(())
}

impl Ui<'_> {
    fn handle(&self, request: &mut Request) -> Reply {
        let header = |name: &'static str| {
            request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_owned())
        };
        if !header("Host").is_some_and(|host| self.hosts.contains(&host)) {
            return text(403, "wrong host");
        }
        if request.url() != "/api/hello" {
            *lock(&self.used) = Some(Instant::now());
        }
        let authorized = header(TOKEN_HEADER).as_deref() == Some(self.token.as_str());
        let method = request.method().clone();
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let (path, query) = (path.to_owned(), query.to_owned());

        match (method, path.as_str()) {
            (Method::Get, "/") => {
                data(PAGE.replace("__TOKEN__", &self.token).into_bytes(), "text/html; charset=utf-8")
            }
            (Method::Get, _) if path.starts_with("/icons/") => self.icon(&path[1..]),
            // Lets a second launch recognise a running app; tells nothing else.
            (Method::Get, "/api/hello") => text(200, HELLO),
            (Method::Get, "/api/share/done") => self.share_done(&query),
            (_, _) if path.starts_with("/api/") && !authorized => text(403, "missing token"),
            (Method::Post, "/api/quit") if self.app.is_some() => {
                self.quit.set(true);
                json_reply(json!({ "error": null }))
            }
            (Method::Post, "/api/autostart/on" | "/api/autostart/off" | "/api/autostart/move") => {
                let done = if path.ends_with("/move") {
                    autostart::take_over()
                } else if path.ends_with("/on") {
                    let config = self.app.as_ref().and_then(|app| app.launch_config.as_deref());
                    autostart::Launch::current(config, self.app.is_some()).and_then(|launch| autostart::enable(&launch))
                } else {
                    autostart::disable()
                };
                json_reply(json!({ "error": done.err(), "autostart": autostart_enabled(), "autostart_other": autostart_other() }))
            }
            (Method::Get, "/api/share") => json_reply(self.share(None)),
            (Method::Post, "/api/share/link") => json_reply(self.share(Some(true))),
            (Method::Post, "/api/share/unlink") => json_reply(self.share(Some(false))),
            (Method::Get, "/api/state") => json_reply(self.state()),
            (Method::Post, "/api/preview" | "/api/save") => {
                let mut body = String::new();
                if request.as_reader().take(MAX_BODY).read_to_string(&mut body).is_err() {
                    return text(400, "unreadable request");
                }
                self.post(&path, &body)
            }
            _ => text(404, "not found"),
        }
    }

    fn post(&self, path: &str, body: &str) -> Reply {
        let config = match serde_json::from_str::<Config>(body) {
            Ok(config) => config.validate(),
            Err(e) => Err(format!("unreadable settings: {e}")),
        };
        json_reply(match (path, config) {
            (_, Err(error)) => json!({ "error": error }),
            ("/api/save", Ok(config)) => json!({ "error": self.save(&config).err() }),
            (_, Ok(config)) => self.preview(&config),
        })
    }

    fn state(&self) -> Value {
        let (config, error) = match Config::load(Some(self.config_path.clone())) {
            Ok(config) => (config, None),
            // No file yet is the normal first run, not a problem to report.
            Err(_) if !self.config_path.exists() => (Config::default(), None),
            Err(e) => (Config::default(), Some(format!("{e}\nShowing the defaults instead."))),
        };

        let probe = Probe {
            fastfetch: Some(config.fastfetch.clone()).filter(|f| !f.is_empty()),
            gpu_sensors: true,
            ..Probe::default()
        };
        let snapshot = probe.snapshot();
        let detected: serde_json::Map<String, Value> = Field::ALL
            .iter()
            .filter_map(|f| Some((f.as_str().to_owned(), Value::from(snapshot.get(*f)?))))
            .collect();
        let choices: serde_json::Map<String, Value> = snapshot
            .choices
            .iter()
            .map(|(field, list)| {
                let list: Vec<Value> = list
                    .iter()
                    .map(|c| json!({
                        "text": c.text, "name": c.name, "virtual": c.is_virtual, "amount": c.amount,
                        "legacyMode": c.legacy_mode(*field),
                    }))
                    .collect();
                (field.as_str().to_owned(), Value::from(list))
            })
            .collect();
        let note = snapshot.fastfetch_error.clone();
        let newer = lock(&self.newer);
        *self.detected.borrow_mut() = snapshot;

        json!({
            "app": self.app.is_some(),
            "version": env!("CARGO_PKG_VERSION"),
            "newer": newer.version,
            "newer_installed": newer.installed,
            "newer_problem": newer.problem,
            "releases": crate::update::RELEASES,
            "games_detected": crate::games::DETECTED_HERE,
            "card_rows": share::CARD_ROWS,
            "autostart": autostart_enabled(),
            "autostart_other": autostart_other(),
            "path": self.config_path.display().to_string(),
            "exists": self.config_path.exists(),
            "error": error,
            "skipped": config.skipped,
            "fastfetch_note": note,
            "choices": choices,
            "config": config,
            "defaults": { "client_id": crate::config::DEFAULT_CLIENT_ID, "icon_base_url": crate::config::DEFAULT_ICON_BASE_URL },
            "fields": Field::ALL.iter().map(|f| f.as_str()).collect::<Vec<_>>(),
            "detected": detected,
            "presets": PRESETS.iter().map(|(name, details, state, large, small)| json!({
                "name": name, "details": details, "state": state, "large": large, "small": small,
            })).collect::<Vec<_>>(),
        })
    }

    fn preview(&self, config: &Config) -> Value {
        let mut snapshot = self.detected.borrow().clone();
        presence::apply_overrides(config, &mut snapshot);

        // What a real run would do decides which cards exist and what is
        // said about them.
        let real = presence::plan(config, &snapshot, self.database);

        // For the pictures, plan again with icons pointed at this server, so
        // they show even before the user has anywhere to host them.
        let mut local = config.clone();
        local.icon_base_url = Some("/".into());
        local.client_id.get_or_insert_with(|| "0".into());
        let drawn = presence::plan(&local, &snapshot, self.database);

        let cards: Vec<Value> = drawn
            .cycles
            .iter()
            .filter_map(|card| {
                // Only cards a real run would send; but drawn as they will
                // look once the icons are published, so text and pictures agree.
                real.cycles.iter().find(|c| c.number == card.number)?;
                Some(json!({
                    "number": card.number,
                    "seconds": card.seconds,
                    "legacy": card.legacy,
                    "activity": card.activity,
                }))
            })
            .collect();
        let skipped: Vec<Value> = real
            .skipped
            .iter()
            .map(|(number, reason)| json!({ "number": number, "reason": reason }))
            .collect();
        json!({ "error": null, "cards": cards, "skipped": skipped, "warnings": real.warnings })
    }

    /// Answering /specs: report where it stands, after starting
    /// (`Some(true)`) or ending (`Some(false)`) the link if asked to.
    fn share(&self, change: Option<bool>) -> Value {
        let config = Config::load(Some(self.config_path.clone())).unwrap_or_default();
        let Some(base) = config.specs_base() else {
            return json!({ "available": false });
        };
        let mut link = locked(&self.link);
        let mut error = link.error.take();
        match change {
            Some(true) => {
                link.attempt += 1;
                *link = Link { attempt: link.attempt, in_discord: true, ..Link::default() };
                link_in_background(self.link.clone(), link.attempt, base.to_owned(), self.config_path.clone(), self.port);
            }
            Some(false) => {
                link.attempt += 1;
                *link = Link { attempt: link.attempt, ..Link::default() };
                error = share::unlink(&self.config_path).err();
            }
            None => {}
        }
        let (state, place) = match (share::linked(&self.config_path), link.in_discord, link.word.is_some()) {
            (true, _, _) => ("linked", None),
            (false, true, _) => ("pending", Some("discord")),
            (false, false, true) => ("pending", Some("browser")),
            (false, false, false) => ("off", None),
        };
        drop(link);
        let mut snapshot = self.detected.borrow().clone();
        presence::apply_overrides(&config, &mut snapshot);
        json!({ "available": true, "state": state, "name": share::name(&config, &snapshot), "where": place, "error": error })
    }

    /// The browser coming back from Discord's sign-in with the pass. It
    /// carries no page token, so it must name the word this page made up.
    fn share_done(&self, query: &str) -> Reply {
        let value = |name: &str| {
            query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, v)| v.to_owned()))
        };
        let expected = locked(&self.link).word.take();
        let saved = match (expected, value("word"), value("pass")) {
            (Some(expected), Some(word), Some(pass)) if expected == word => share::save_pass(&self.config_path, &pass),
            _ => Err("This sign-in was not started from this settings page, or was already used.".to_owned()),
        };
        let (title, text) = match &saved {
            Ok(()) => ("Linked", "This computer now answers /specs for your Discord account while FetchCord runs. You can close this tab."),
            Err(e) => ("Not linked", e.as_str()),
        };
        let page = format!(
            "<!doctype html><meta charset=\"utf-8\"><title>{title}</title><body style=\"font:16px system-ui;background:#15161a;\
             color:#e6e6ea;display:grid;place-items:center;min-height:100vh;margin:0\"><main style=\"max-width:32rem;padding:2rem\">\
             <h1 style=\"font-size:1.25rem\">{title}</h1><p style=\"color:#a0a2ad\">{text}</p></main>\
             <script>history.replaceState(null, \"\", \"/linked\")</script>"
        );
        data(page.into_bytes(), "text/html; charset=utf-8").with_status_code(if saved.is_ok() { 200 } else { 400 })
    }

    fn save(&self, config: &Config) -> Result<(), String> {
        let path = &self.config_path;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        // Settings this version does not know would be lost by writing the
        // file anew, so the old one is kept beside it.
        if Config::load_or_new(path).map_or(true, |old| !old.skipped.is_empty()) {
            let _ = std::fs::copy(path, path.with_extension("toml.old"));
        }
        let text = format!("# FetchCord configuration, written by `fetchcord ui`\n\n{}", config.to_toml());
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn icon(&self, relative: &str) -> Reply {
        let content_type = match relative.rsplit('.').next() {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("gif") => "image/gif",
            _ => return text(404, "not found"),
        };
        if let Some((_, bytes)) = embedded::ICONS.iter().find(|(path, _)| *path == relative) {
            return data(bytes.to_vec(), content_type);
        }
        // Only plain path segments, so a request cannot climb out of the folder.
        let plain = relative
            .split('/')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && part != "..");
        match self.db_dir.filter(|_| plain).and_then(|dir| std::fs::read(dir.join(relative)).ok()) {
            Some(bytes) => data(bytes, content_type),
            None => text(404, "not found"),
        }
    }
}

fn autostart_enabled() -> bool {
    autostart::status().is_ok_and(|said| said.starts_with("enabled"))
}

/// The program that starts at login, when it is another copy than this one.
fn autostart_other() -> Option<String> {
    autostart::other().map(|other| other.program.display().to_string())
}

fn data(bytes: Vec<u8>, content_type: &str) -> Reply {
    Response::from_data(bytes)
        .with_header(Header::from_bytes("Content-Type", content_type).expect("static header"))
        // The page and its data must never be reused across runs or tokens.
        .with_header(Header::from_bytes("Cache-Control", "no-store").expect("static header"))
}

fn json_reply(value: Value) -> Reply {
    data(value.to_string().into_bytes(), "application/json")
}

fn text(status: u16, message: &str) -> Reply {
    data(message.as_bytes().to_vec(), "text/plain; charset=utf-8").with_status_code(status)
}

/// 128 bits from the OS, by way of the standard library's hash seeds.
fn new_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let word = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", word(), word())
}

pub fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("cmd", &["/C", "start", ""])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let _ = std::process::Command::new(program)
        .args(args)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
