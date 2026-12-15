//! Answering Discord's /specs command from this computer.
//!
//! Strictly opt-in, and nothing is stored anywhere but here. Linking gives
//! this computer a pass: the Discord account ID with the service's signature.
//! While FetchCord runs it keeps one connection to the service open, showing
//! that pass. When the account's owner types /specs, the service passes the
//! request down that connection and FetchCord posts the card to Discord
//! itself, read fresh at that moment. The service never sees the hardware.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use db::{Category, Database};
use probe::{Field, Snapshot};
use serde_json::{json, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::config::Config;
use crate::turns::Turns;

const KEEP_ALIVE: Duration = Duration::from_secs(30);
/// How often to look for something to send.
const LOOK: Duration = Duration::from_millis(500);
const RECONNECT: Duration = Duration::from_secs(20);
const DISCORD: &str = "https://discord.com/api/v10";

pub fn pass_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name("specs-pass")
}

fn pass(config_path: &Path) -> Option<String> {
    let pass = std::fs::read_to_string(pass_path(config_path)).ok()?.trim().to_owned();
    is_pass(&pass).then_some(pass)
}

/// A Discord account ID, a dot, and a 64-digit signature.
pub fn is_pass(text: &str) -> bool {
    let Some((id, signature)) = text.split_once('.') else { return false };
    (15..=22).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_digit())
        && signature.len() == 64
        && signature.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn linked(config_path: &Path) -> bool {
    pass(config_path).is_some()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).redirects(0).build()
}

/// The application the service belongs to.
fn application(base: &str) -> Result<String, String> {
    let about = agent().get(&format!("{base}v1/about")).call().map_err(|e| format!("could not reach the service: {e}"))?;
    let about: Value = serde_json::from_str(&about.into_string().unwrap_or_default()).unwrap_or_default();
    let client = about["client_id"].as_str().unwrap_or_default();
    if client.is_empty() || !client.bytes().all(|b| b.is_ascii_digit()) {
        return Err("the service gave an answer that makes no sense".to_owned());
    }
    Ok(client.to_owned())
}

/// How asking inside the Discord app went wrong.
pub enum InApp {
    /// Discord is not running, or would not show the popup: use the browser.
    Unavailable,
    /// The user said no, or the service refused: say so and stop.
    Failed(String),
}

/// Link by asking in a popup inside the Discord app, which the user is
/// already signed in to. `ready` is called once the popup is up. Returns
/// the pass.
pub fn link_in_app(base: &str, ready: impl FnOnce()) -> Result<String, InApp> {
    let client = application(base).map_err(InApp::Failed)?;
    let (mut discord, _) = rpc::Client::connect(&client).map_err(|_| InApp::Unavailable)?;
    ready();
    // The same two things the browser sign-in asks for.
    let code = match discord.authorize(&client, &["identify", "applications.commands"], Duration::from_secs(300)) {
        Ok(code) => code,
        Err(rpc::Error::Discord { message, .. }) if message.contains("access_denied") => {
            return Err(InApp::Failed("You declined the request in Discord.".to_owned()));
        }
        Err(rpc::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            return Err(InApp::Failed("The request in Discord was not answered in time.".to_owned()));
        }
        Err(_) => return Err(InApp::Unavailable),
    };
    let sent = agent()
        .post(&format!("{base}v1/link"))
        .set("Content-Type", "application/json")
        .send_string(&json!({ "code": code }).to_string());
    let answer: Value = match sent {
        Ok(response) => serde_json::from_str(&response.into_string().unwrap_or_default()).unwrap_or_default(),
        Err(ureq::Error::Status(code, _)) => return Err(InApp::Failed(format!("The service did not accept Discord's approval (status {code})."))),
        Err(_) => return Err(InApp::Failed("Could not reach the service.".to_owned())),
    };
    match answer["pass"].as_str() {
        Some(pass) if is_pass(pass) => Ok(pass.to_owned()),
        _ => Err(InApp::Failed("The service gave an answer that makes no sense.".to_owned())),
    }
}

/// How this computer's link is doing.
pub enum Check {
    NotLinked,
    Accepted,
    Refused,
    Unreachable(String),
}

/// Show the pass to the service without opening the real connection, which
/// would push out the copy of FetchCord that is using it.
pub fn check(base: &str, config_path: &Path) -> Check {
    let Some(pass) = pass(config_path) else { return Check::NotLinked };
    match agent().get(&format!("{base}v1/live")).set("Authorization", &format!("Bearer {pass}")).call() {
        Err(ureq::Error::Status(401, _)) => Check::Refused,
        // "Expected a WebSocket": the pass was checked first, and is good.
        Err(ureq::Error::Status(426, _)) => Check::Accepted,
        Err(ureq::Error::Status(code, _)) => Check::Unreachable(format!("the service answered with status {code}")),
        Err(_) => Check::Unreachable("the service could not be reached".to_owned()),
        Ok(_) => Check::Unreachable("the service gave an answer that makes no sense".to_owned()),
    }
}

/// The Discord sign-in address that ends with the service sending a pass
/// back to this computer's settings page on `port`. `word` is a one-time
/// secret the settings page checks when the pass arrives.
pub fn sign_in_url(base: &str, port: u16, word: &str) -> Result<String, String> {
    let client = application(base)?;
    let redirect = percent(&format!("{base}callback"));
    Ok(format!(
        // One approval does both jobs: it says who the user is, and it adds
        // the commands to their account. Asking for `identify` alone would
        // replace an earlier approval and take the commands away again.
        "https://discord.com/oauth2/authorize?client_id={client}&response_type=code&scope=identify%20applications.commands\
         &integration_type=1&redirect_uri={redirect}&state={port}.{word}&prompt=consent"
    ))
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Keep the pass, readable by this user only.
pub fn save_pass(config_path: &Path, pass: &str) -> Result<(), String> {
    if !is_pass(pass) {
        return Err("that is not a pass from the service".to_owned());
    }
    let path = pass_path(config_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    write_private(&path, pass).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(path);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(text.as_bytes())
}
#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text) // the user's profile folder is already private on Windows
}

/// Stop answering /specs from this computer. There is nothing to delete
/// anywhere else.
pub fn unlink(config_path: &Path) -> Result<(), String> {
    match std::fs::remove_file(pass_path(config_path)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// What this computer is called on the card and in the command's list. Not
/// the hostname, which often carries a person's name.
pub fn name(config: &Config, snapshot: &Snapshot) -> String {
    let chosen = config.specs_name.as_deref().map(str::trim).filter(|name| !name.is_empty());
    let name = chosen.or(snapshot.get(Field::Chassis)).unwrap_or("Computer");
    name.chars().filter(|c| !c.is_control()).take(32).collect()
}

/// The rows a card can have, as named in `specs_hide`.
pub const CARD_ROWS: [&str; 13] = [
    "system", "computer", "processor", "graphics", "memory", "storage", "drives", "displays", "desktop", "shell", "battery", "uptime", "installed",
];

/// The card: everything on one message, each drive and display on its own line.
pub fn card(config: &Config, snapshot: &Snapshot, database: &Database) -> Value {
    let get = |field: Field| snapshot.get(field).map(str::to_owned);
    let pair = |a: Option<String>, b: Option<String>| -> Option<String> {
        let parts: Vec<String> = [a, b].into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    };
    // Each item of a field the machine has several of; empty if it has one,
    // or if the user replaced the value with text of their own.
    let list = |field: Field| -> Vec<String> {
        if snapshot.get(field).is_none() || config.fields.contains_key(field.as_str()) {
            return Vec::new();
        }
        let picked = config.pick.get(field.as_str()).map(Vec::as_slice).unwrap_or_default();
        let items: Vec<String> = snapshot
            .choices
            .get(&field)
            .map(|choices| probe::selected(field, choices, picked))
            .unwrap_or_default()
            .into_iter()
            .map(|choice| match (&choice.name, field) {
                (Some(usage), Field::Disk) => format!("`{}`  {usage}", choice.text),
                (Some(name), _) => format!("{name}: {}", choice.text),
                (None, _) => choice.text.clone(),
            })
            .collect();
        if items.len() > 1 { items } else { Vec::new() }
    };
    let lines = |field: Field| -> Option<String> {
        let items = list(field);
        if items.is_empty() { get(field) } else { Some(items.join("\n")) }
    };
    let drives = list(Field::Disk);
    // What the main GPU is doing right now. With several GPUs, say which.
    let sensors: Vec<String> = [
        get(Field::GpuUsage).map(|usage| format!("{usage} used")),
        get(Field::GpuMemory),
        get(Field::GpuTemp),
    ]
    .into_iter()
    .flatten()
    .collect();
    let graphics = lines(Field::Gpu).map(|gpus| match (&snapshot.gpu_measured, sensors.is_empty()) {
        (_, true) => gpus,
        (Some(name), _) if gpus.contains('\n') => format!("{gpus}\n{name}: {}", sensors.join(" · ")),
        (None, _) if gpus.contains('\n') => gpus,
        _ => format!("{gpus}\n{}", sensors.join(" · ")),
    });

    let rows: [(&str, Option<String>, bool); 13] = [
        ("System", pair(get(Field::Os), get(Field::Kernel)), false),
        ("Computer", pair(get(Field::Host), get(Field::Chassis)), false),
        ("Processor", pair(get(Field::Cpu), get(Field::CpuUsage).map(|u| format!("{u} used"))), false),
        ("Graphics", graphics, false),
        ("Memory", pair(get(Field::Memory), get(Field::Swap).map(|s| format!("swap {s}"))), true),
        ("Storage", get(Field::Disk), true),
        ("Drives", (!drives.is_empty()).then(|| drives.join("\n")), false),
        ("Displays", lines(Field::Resolution), false),
        ("Desktop", pair(get(Field::De), get(Field::Wm)), true),
        ("Shell", pair(get(Field::Shell), get(Field::Terminal)), true),
        ("Battery", get(Field::Battery), true),
        ("Uptime", get(Field::Uptime), true),
        ("Installed", get(Field::InstallAge).map(|age| format!("{age} ago")), true),
    ];
    let fields: Vec<Value> = rows
        .into_iter()
        .filter(|(name, _, _)| !config.specs_hide.iter().any(|hidden| hidden.eq_ignore_ascii_case(name)))
        .filter_map(|(name, value, inline)| {
            let value: String = value?.chars().take(1024).collect();
            Some(json!({ "name": name, "value": value, "inline": inline }))
        })
        .collect();
    let icon = snapshot
        .get(Field::Os)
        .and_then(|os| database.lookup(Category::Os, os))
        .and_then(|entry| entry.icon.as_ref())
        .map(|icon| json!({ "url": format!("{}{icon}", config.icon_base()) }));
    json!({
        "title": name(config, snapshot),
        "color": 0x7b86f5,
        "fields": fields,
        "thumbnail": icon,
        "footer": { "text": "FetchCord" },
    })
}

/// Posted instead of the card when the settings cannot be read: they may
/// hide rows, so the hardware is not shown without them.
fn unreadable() -> Value {
    json!({
        "title": "Settings problem",
        "color": 0x7b86f5,
        "fields": [{ "name": "System", "value": "FetchCord cannot read its settings on this computer. `fetchcord doctor` says what is wrong." }],
        "footer": { "text": "FetchCord" },
    })
}

/// The card as Discord's newer kind of message: the computer with its logo,
/// then its hardware, then drives and displays, with dividers between them.
fn layout(card: &Value) -> Value {
    // Discord allows 4000 characters in one message.
    let mut left = 3800usize;
    let mut block = |lines: Vec<String>| -> Option<Value> {
        let mut kept: Vec<String> = Vec::new();
        for line in lines {
            let line: String = line.chars().take(200).collect();
            let length = line.chars().count() + 1;
            if length > left {
                break;
            }
            left -= length;
            kept.push(line);
        }
        (!kept.is_empty()).then(|| json!({ "type": 10, "content": kept.join("\n") }))
    };
    let row = |name: &str| -> Vec<&str> {
        let fields = card["fields"].as_array().map(Vec::as_slice).unwrap_or_default();
        let value = fields.iter().find(|field| field["name"] == name).and_then(|field| field["value"].as_str());
        // A value of the user's own must not start a heading or a quote.
        value.unwrap_or_default().lines().map(|line| line.trim_start_matches(['#', '>', '-', ' '])).filter(|line| !line.is_empty()).collect()
    };
    let first = |name: &str| row(name).first().map(|line| (*line).to_owned());
    // "A · B" as A in bold with B in small print below it.
    let split = |line: &str| -> Vec<String> {
        match line.split_once(" · ") {
            Some((main, rest)) => vec![format!("**{main}**"), format!("-# {rest}")],
            None => vec![format!("**{line}**")],
        }
    };

    let mut about = vec![format!("### {}", card["title"].as_str().unwrap_or("Computer"))];
    about.extend(first("System"));
    about.extend(first("Computer"));
    let desktop: Vec<String> = [first("Desktop"), first("Shell")].into_iter().flatten().collect();
    if !desktop.is_empty() {
        about.push(desktop.join(" · "));
    }
    let now: Vec<String> = [("Uptime", "Up"), ("Installed", "Installed"), ("Battery", "Battery")]
        .into_iter()
        .filter_map(|(name, label)| Some(format!("{label} {}", first(name)?)))
        .collect();
    if !now.is_empty() {
        about.push(format!("-# {}", now.join(" · ")));
    }

    let mut hardware: Vec<String> = row("Processor").into_iter().flat_map(split).collect();
    for line in row("Graphics") {
        // The line with the sensors belongs under the GPU, in small print.
        let sensors = line.contains("% used") || line.contains(" °C") || line.contains("iB / ");
        hardware.push(if sensors { format!("-# {line}") } else { format!("**{line}**") });
    }
    if let Some(memory) = first("Memory") {
        let (main, swap) = memory.split_once(" · ").map_or((memory.as_str(), None), |(main, swap)| (main, Some(swap)));
        hardware.push(format!("**Memory** {main}"));
        hardware.extend(swap.map(|swap| format!("-# {swap}")));
    }

    let mut rest: Vec<String> = first("Storage").map(|total| format!("**Storage** {total}")).into_iter().collect();
    rest.extend(row("Drives").into_iter().map(|drive| format!("-# {drive}")));
    let displays = row("Displays");
    if displays.len() > 1 {
        rest.push("**Displays**".to_owned());
        rest.extend(displays.into_iter().map(|display| format!("-# {display}")));
    } else {
        rest.extend(displays.into_iter().map(|display| format!("**Display** {display}")));
    }

    let top = block(about).map(|text| match card["thumbnail"]["url"].as_str() {
        Some(url) => json!({ "type": 9, "components": [text], "accessory": { "type": 11, "media": { "url": url } } }),
        None => text,
    });
    let mut parts: Vec<Value> = Vec::new();
    for part in [top, block(hardware), block(rest)].into_iter().flatten() {
        if !parts.is_empty() {
            parts.push(json!({ "type": 14, "spacing": 2 }));
        }
        parts.push(part);
    }
    json!([{ "type": 17, "accent_color": card["color"], "components": parts }])
}

/// Post the card as the answer to one /specs. `token` is the one-time reply
/// address Discord made for that command; it only ever goes to discord.com.
fn reply(application: &str, token: &str, card: &Value) -> Result<(), String> {
    let plain = |text: &str, extra: &[u8]| {
        !text.is_empty() && text.len() <= 400 && text.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
    };
    if !plain(application, b"") || !plain(token, b"._-") {
        return Err("the service sent a reply address that makes no sense".to_owned());
    }
    // The error is Discord's status code, if it answered at all. Never the
    // error's own text: it would put the reply token in the log.
    let post = |body: Value| -> Result<(), Option<u16>> {
        agent()
            .request("PATCH", &format!("{DISCORD}/webhooks/{application}/{token}/messages/@original"))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map(|_| ())
            .map_err(|e| match e {
                ureq::Error::Status(code, _) => Some(code),
                _ => None,
            })
    };
    // 1 << 15 marks a message made of components.
    let mut sent = post(json!({ "flags": 1 << 15, "components": layout(card), "allowed_mentions": { "parse": [] } }));
    if sent == Err(Some(400)) {
        // Should Discord refuse that, the plain card still answers.
        sent = post(json!({ "embeds": [card], "allowed_mentions": { "parse": [] } }));
    }
    sent.map_err(|code| match code {
        Some(code) => format!("Discord did not take the card (status {code})"),
        None => "could not reach Discord to post the card".to_owned(),
    })
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

fn connect(base: &str, pass: &str, name: &str, main: bool) -> Result<Socket, String> {
    let address = format!("{}v1/live?name={}&main={}", base.replacen("http", "ws", 1), percent(name), u8::from(main));
    let mut request = address.into_client_request().map_err(|e| e.to_string())?;
    let bearer = format!("Bearer {pass}").parse().map_err(|_| "unusable pass".to_owned())?;
    request.headers_mut().insert("Authorization", bearer);
    let (socket, _) = tungstenite::connect(request).map_err(|e| e.to_string())?;
    // Wake up regularly to send a keep-alive and to notice changed settings.
    let timeout = Some(LOOK);
    let _ = match socket.get_ref() {
        MaybeTlsStream::Plain(stream) => stream.set_read_timeout(timeout),
        MaybeTlsStream::Rustls(stream) => stream.sock.set_read_timeout(timeout),
        _ => Ok(()),
    };
    Ok(socket)
}

/// Run for as long as FetchCord does: while this computer is linked, stay
/// connected and answer each /specs. `snapshot` reads the machine afresh;
/// its second argument asks for everything, which a card needs.
pub fn listen(config_path: PathBuf, database: Database, turns: &Turns, snapshot: impl Fn(&Config, bool) -> Snapshot) {
    let mut complained = String::new();
    loop {
        // Settings that cannot be read may name another service; wait for them.
        let Ok(config) = Config::load_or_new(&config_path) else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let (Some(base), Some(pass)) = (config.specs_base(), pass(&config_path)) else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let name = name(&config, &snapshot(&config, false));
        let settings = (base.to_owned(), pass.clone(), name.clone(), config.specs_main);
        match connect(base, &pass, &name, config.specs_main) {
            Ok(mut socket) => {
                complained.clear();
                turns.connected();
                let mut checked = Instant::now();
                let mut greeted = Instant::now();
                loop {
                    if let Some(text) = turns.outgoing(Instant::now()) {
                        if socket.send(Message::text(text)).is_err() {
                            break;
                        }
                    }
                    if greeted.elapsed() >= KEEP_ALIVE {
                        greeted = Instant::now();
                        if socket.send(Message::text("ping")).is_err() {
                            break;
                        }
                    }
                    match socket.read() {
                        Ok(Message::Text(text)) => {
                            let message: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                            if turns.heard(&message) {
                                continue;
                            }
                            // A comparison: both people agreed in Discord, and the
                            // service puts the two cards into one message.
                            if let Some(id) = message["want"]["id"].as_str().filter(|id| id.len() <= 64) {
                                // Settings that cannot be read may hide rows or forbid this.
                                if let Some(config) = Config::load_or_new(&config_path).ok().filter(|config| config.specs_compare) {
                                    let card = card(&config, &snapshot(&config, true), &database);
                                    let answer = json!({ "card": { "id": id, "title": card["title"], "fields": card["fields"] } });
                                    if socket.send(Message::text(answer.to_string())).is_err() {
                                        break;
                                    }
                                }
                            }
                            let ask = &message["ask"];
                            if let (Some(application), Some(token)) = (ask["application"].as_str(), ask["token"].as_str()) {
                                let card = match Config::load_or_new(&config_path) {
                                    Ok(config) => card(&config, &snapshot(&config, true), &database),
                                    Err(e) => {
                                        eprintln!("/specs: {e}");
                                        unreadable()
                                    }
                                };
                                if let Err(e) = reply(application, token, &card) {
                                    eprintln!("/specs: {e}");
                                }
                            }
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                        Err(_) => break,
                    }
                    // Unlinked, renamed or pointed elsewhere: connect anew.
                    if checked.elapsed() >= Duration::from_secs(10) {
                        checked = Instant::now();
                        // While the settings cannot be read, stay as we are.
                        let Ok(config) = Config::load_or_new(&config_path) else { continue };
                        let now = (
                            config.specs_base().unwrap_or_default().to_owned(),
                            self::pass(&config_path).unwrap_or_default(),
                            self::name(&config, &snapshot(&config, false)),
                            config.specs_main,
                        );
                        if now != settings {
                            let _ = socket.close(None);
                            break;
                        }
                    }
                }
                turns.disconnected();
            }
            Err(e) => {
                turns.disconnected();
                if e != complained {
                    eprintln!("/specs: could not connect to the service: {e}");
                    complained = e;
                }
            }
        }
        std::thread::sleep(RECONNECT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Database {
        let Ok(database) = Database::from_json(crate::EMBEDDED_INDEX) else { panic!("built-in database") };
        database
    }

    #[test]
    fn displays_keep_their_labels_when_only_one_is_picked() {
        let mut snapshot = Snapshot::default();
        let first = "Dell U2723QE: 3840x2160 @ 60 Hz";
        let second = "LG 27GP850: 2560x1440 @ 165 Hz";
        let list = [first, second].map(|text| probe::Choice {
            text: text.to_owned(), name: None, is_virtual: false, amount: None,
        });
        snapshot.fields.insert(Field::Resolution, format!("{first}, {second}"));
        snapshot.choices.insert(Field::Resolution, list.into());
        let mut config = Config::default();
        let db = database();
        assert_eq!(card(&config, &snapshot, &db)["fields"][0]["value"], format!("{first}\n{second}"));

        config.pick.insert("resolution".into(), vec!["2560x1440 @ 165 Hz".into()]);
        crate::presence::apply_overrides(&config, &mut snapshot);
        assert_eq!(card(&config, &snapshot, &db)["fields"][0]["value"], second);
    }

    #[test]
    fn card_lists_each_drive_and_respects_hidden_values() {
        let drive = |mount: &str, used: u64, total: u64| probe::Choice {
            text: mount.to_owned(),
            name: Some(format!("{used} / {total}")),
            is_virtual: false,
            amount: Some((used, total)),
        };
        let mut snapshot = Snapshot::default();
        snapshot.fields.insert(Field::Hostname, "nicks-desktop".into());
        snapshot.fields.insert(Field::Chassis, "Desktop".into());
        snapshot.fields.insert(Field::Os, "Arch Linux".into());
        snapshot.fields.insert(Field::Disk, "3 / 6".into());
        snapshot.fields.insert(Field::Terminal, "kitty".into());
        snapshot.choices.insert(Field::Disk, vec![drive("/", 1, 2), drive("/mnt/games", 2, 4)]);

        let mut config = Config::default();
        config.fields.insert("terminal".into(), String::new());
        crate::presence::apply_overrides(&config, &mut snapshot);
        let card = card(&config, &snapshot, &database());
        let field = |name: &str| card["fields"].as_array().unwrap().iter().find(|f| f["name"] == name).map(|f| f["value"].clone());

        // The hostname is never used: the card is named after the kind of computer.
        assert_eq!(card["title"], "Desktop");
        assert!(!card.to_string().contains("nicks-desktop"));
        assert_eq!(field("Storage"), Some(json!("3 / 6")));
        assert_eq!(field("Drives"), Some(json!("`/`  1 / 2\n`/mnt/games`  2 / 4")));
        assert_eq!(field("Shell"), None);
        assert!(card["thumbnail"]["url"].as_str().unwrap().contains("icons/os/arch"));

        // Rows the user switched off stay off the card.
        config.specs_hide = vec!["drives".into(), "computer".into()];
        let card = super::card(&config, &snapshot, &database());
        let names: Vec<&str> = card["fields"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
        assert_eq!(names, ["System", "Storage"]);
        assert!(CARD_ROWS.iter().all(|row| row.chars().all(|c| c.is_ascii_lowercase())));

        config.specs_name = Some("  Battlestation  ".into());
        assert_eq!(name(&config, &snapshot), "Battlestation");
    }

    #[test]
    fn graphics_row_carries_the_sensors_and_names_the_gpu_when_there_are_two() {
        let mut snapshot = Snapshot::default();
        snapshot.fields.insert(Field::Gpu, "Intel Arc B580".into());
        snapshot.fields.insert(Field::GpuMemory, "1.3 GiB / 11.9 GiB".into());
        snapshot.fields.insert(Field::GpuTemp, "51 °C".into());
        snapshot.fields.insert(Field::InstallAge, "412 days".into());
        snapshot.gpu_measured = Some("Intel Arc B580".into());
        let (config, db) = (Config::default(), database());
        let row = |snapshot: &Snapshot, n: usize| card(&config, snapshot, &db)["fields"][n]["value"].clone();
        assert_eq!(row(&snapshot, 0), "Intel Arc B580\n1.3 GiB / 11.9 GiB · 51 °C");
        assert_eq!(row(&snapshot, 1), "412 days ago");

        let gpus = ["Intel Arc B580", "Intel UHD Graphics 770"];
        let list = gpus.map(|text| probe::Choice { text: text.into(), name: None, is_virtual: false, amount: None });
        snapshot.choices.insert(Field::Gpu, list.into());
        assert_eq!(
            row(&snapshot, 0),
            "Intel Arc B580\nIntel UHD Graphics 770\nIntel Arc B580: 1.3 GiB / 11.9 GiB · 51 °C"
        );
    }

    #[test]
    fn layout_keeps_every_row_and_stays_within_discords_limit() {
        let field = |name: &str, value: &str| json!({ "name": name, "value": value, "inline": false });
        let mut card = json!({ "title": "Desktop", "color": 1, "thumbnail": { "url": "https://example.com/os.png" }, "fields": [
            field("System", "CachyOS · Linux 7"), field("Processor", "i5-13600K · 1% used"),
            field("Graphics", "Intel Arc B580\n11% used · 52 °C"), field("Memory", "6.8 GiB / 62.5 GiB · swap 0.0 GiB / 1.0 GiB"),
            field("Storage", "3 / 6"), field("Drives", "`/`  1 / 2\n`/mnt`  2 / 4"), field("Displays", "# 2560x1440 @ 240 Hz"),
            field("Shell", "fish"), field("Battery", "80%"), field("Uptime", "5h"),
        ] });
        let parts = layout(&card)[0]["components"].clone();
        assert_eq!(parts[0]["accessory"]["media"]["url"], "https://example.com/os.png");
        assert_eq!(parts[0]["components"][0]["content"], "### Desktop\nCachyOS · Linux 7\nfish\n-# Up 5h · Battery 80%");
        assert_eq!(parts[2]["content"],
            "**i5-13600K**\n-# 1% used\n**Intel Arc B580**\n-# 11% used · 52 °C\n**Memory** 6.8 GiB / 62.5 GiB\n-# swap 0.0 GiB / 1.0 GiB");
        assert_eq!(parts[4]["content"], "**Storage** 3 / 6\n-# `/`  1 / 2\n-# `/mnt`  2 / 4\n**Display** 2560x1440 @ 240 Hz");

        card["fields"] = json!([field("Graphics", &"g\n".repeat(1500)), field("Drives", &"d\n".repeat(1500))]);
        card["thumbnail"] = Value::Null;
        let parts = layout(&card)[0]["components"].clone();
        let text: usize = parts.as_array().unwrap().iter().filter_map(|p| p["content"].as_str()).map(|t| t.chars().count()).sum();
        assert!(text <= 4000);
        assert_eq!(parts[0]["content"], "### Desktop");
    }

    #[test]
    fn only_a_real_pass_counts() {
        assert!(is_pass(&format!("424242424242424242.{}", "a1".repeat(32))));
        assert!(!is_pass(&format!("nick.{}", "a1".repeat(32))));
        assert!(!is_pass(&format!("424242424242424242.{}", "zz".repeat(32))));
        assert!(!is_pass("424242424242424242"));
    }

    #[test]
    fn a_reply_only_goes_to_a_plain_token() {
        assert!(reply("123", "../../users/@me", &json!({})).is_err());
        assert!(reply("12/3", "abc", &json!({})).is_err());
        assert_eq!(percent("https://a.b/c d"), "https%3A%2F%2Fa.b%2Fc%20d");
    }
}
