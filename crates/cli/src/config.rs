//! The user's config file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use db::Category;
use probe::Field;
use serde::{Deserialize, Serialize};

/// Discord allows 5 presence updates per 20 seconds.
pub const MIN_SECONDS: u64 = 5;

/// The project's own Discord application, so FetchCord works with no setup.
/// An application id is a public identifier, not a secret. These hosted
/// endpoints and the app id are retained for compatibility.
pub const DEFAULT_CLIENT_ID: &str = "1581139672741191713";
/// Where the project publishes `db/icons` and `index.json`.
pub const DEFAULT_ICON_BASE_URL: &str = "https://fetchcord.org/FetchCord/";
/// The /specs service everyone shares with unless they run their own. Set to
/// "" to not offer sharing at all.
pub const DEFAULT_SPECS_URL: &str = "https://rigcord-specs.nyannoying.workers.dev/";

/// Written by `fetchcord init`. Parsing it must give `Config::default()`,
/// which a test checks, so the file never drifts from the real defaults.
pub const DEFAULT_CONFIG: &str = r#"# FetchCord configuration

# FetchCord works as it is. Set these two only to use a Discord application of
# your own (its name is the title of the activity) or icons of your own.
# client_id = "123456789012345678"
# icon_base_url = "https://example.org/fetchcord-db/"

# Fetch the newest database (index.json) from icon_base_url when FetchCord
# starts and once a day, so new entries appear without a new release.
update_database = true

# Show entries that have no icon of their own through the original
# FetchCord's Discord applications, which carry artwork for many of them.
# Such a card appears under that application's name instead.
legacy_apps = false

# Clear the presence while one of these programs is running, so your profile
# shows that program instead. Matching ignores case and an optional ".exe".
# pause_when = ["steam", "spotify"]

# fastfetch executable. Set to "" to use only the built-in detection.
fastfetch = "fastfetch"

# Override or hide a detected value. An empty string hides the field.
# The terminal is the one most worth setting by hand: it is detected from
# whatever launched FetchCord, which is wrong when it starts at login.
[fields]
# terminal = "kitty"

# Up to two links shown as buttons on your profile.
# [[button]]
# label = "My dotfiles"
# url = "https://example.org/dotfiles"

# The presence rotates through these cards. `details` and `state` are the two
# text lines; write any field in braces. A line is left out when one of its
# fields is unknown, and a card with nothing to show is skipped.
# `large` and `small` name the fields whose icons are shown.
#
# Fields: os kernel cpu gpu memory packages shell terminal de wm font host
#         chassis resolution battery disk cpu-usage memory-usage swap uptime
#         hostname gpu-usage gpu-memory gpu-temp install-age

[[cycle]]
details = "{os}"
state = "{kernel}"
large = "os"
small = "de"
seconds = 30

[[cycle]]
details = "{cpu}"
state = "{gpu}"
large = "cpu"
small = "gpu"
seconds = 30

[[cycle]]
details = "{memory} RAM"
state = "{disk} disk"
large = "memory"
small = "disk"
seconds = 30

[[cycle]]
details = "{host}"
state = "{resolution}"
large = "host"
small = "chassis"
seconds = 30

[[cycle]]
details = "{terminal}"
state = "{shell}"
large = "terminal"
small = "shell"
seconds = 30
"#;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_base_url: Option<String>,
    pub update_database: bool,
    /// The /specs service to share hardware with, once linked. Absent uses
    /// the built-in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specs_url: Option<String>,
    /// What this computer is called on its /specs card. Absent uses the
    /// kind of computer ("Desktop", "Laptop").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specs_name: Option<String>,
    /// Answer a plain /specs from this computer when several are running.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub specs_main: bool,
    /// Rows left off the /specs card, by name ("drives", "computer", ...).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub specs_hide: Vec<String>,
    /// Hand this computer's card to the service for /specs-compare, once
    /// the person asked has agreed in Discord.
    pub specs_compare: bool,
    /// What the presence does while linked computers of the same account
    /// run FetchCord too.
    #[serde(skip_serializing_if = "Several::is_default")]
    pub several_computers: Several,
    /// Look for a newer release and say so in the settings page.
    pub check_updates: bool,
    /// Let the background app install that release by itself.
    pub install_updates: bool,
    /// Clear the presence while a game started through Steam is running.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pause_for_games: bool,
    /// Clear the presence while any of these programs is running.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pause_when: Vec<String>,
    pub legacy_apps: bool,
    pub fastfetch: String,
    pub fields: BTreeMap<String, String>,
    /// For a field the machine has several of: which ones to show, by the
    /// text each is listed with. Empty or absent shows every real one.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pick: BTreeMap<String, Vec<String>>,
    #[serde(rename = "button", skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    #[serde(rename = "cycle")]
    pub cycles: Vec<Cycle>,
    /// What this version did not know in the file and left out.
    #[serde(skip)]
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Several {
    /// Each shows its cards once, then the next one does.
    #[default]
    Turns,
    /// Show this computer; the others stay quiet while it can.
    Only,
    /// Show this computer's cards whatever the others do.
    Always,
}

impl Several {
    fn is_default(&self) -> bool {
        *self == Self::Turns
    }
}

/// Every key a config file can have. A file may have been written by a newer
/// FetchCord, so other keys are skipped with a warning, not refused.
const KEYS: [&str; 19] = [
    "client_id", "icon_base_url", "update_database", "specs_url", "specs_name", "specs_main", "specs_hide", "specs_compare",
    "several_computers", "check_updates", "install_updates", "pause_for_games", "pause_when", "legacy_apps", "fastfetch", "fields", "pick", "button", "cycle",
];
const BUTTON_KEYS: [&str; 2] = ["label", "url"];
const CYCLE_KEYS: [&str; 5] = ["details", "state", "large", "small", "seconds"];

/// Take out every key this version does not know.
fn prune(table: &mut toml::Table, skipped: &mut Vec<String>) {
    let mut keep = |table: &mut toml::Table, known: &[&str], place: &str| {
        table.retain(|key, _| {
            let fine = known.contains(&key);
            if !fine {
                skipped.push(format!("{place}unknown setting `{key}`"));
            }
            fine
        });
    };
    keep(table, &KEYS, "");
    for (name, known) in [("button", &BUTTON_KEYS[..]), ("cycle", &CYCLE_KEYS[..])] {
        let items = table.get_mut(name).and_then(toml::Value::as_array_mut).into_iter().flatten();
        for (i, item) in items.enumerate() {
            if let Some(item) = item.as_table_mut() {
                keep(item, known, &format!("{name} {}: ", i + 1));
            }
        }
    }
}

/// A link shown under the presence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cycle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small: Option<String>,
    #[serde(default = "default_seconds")]
    pub seconds: u64,
}

fn default_seconds() -> u64 {
    30
}

/// Ready-made cards, offered by the settings page. The first five are the
/// default rotation.
pub const PRESETS: [(&str, &str, &str, &str, &str); 15] = [
    ("System", "{os}", "{kernel}", "os", "de"),
    ("Processor", "{cpu}", "{gpu}", "cpu", "gpu"),
    ("Memory", "{memory} RAM", "{disk} disk", "memory", "disk"),
    ("Mainboard", "{host}", "{resolution}", "host", "chassis"),
    ("Terminal", "{terminal}", "{shell}", "terminal", "shell"),
    ("Graphics", "{gpu}", "{resolution}", "gpu", "resolution"),
    ("Storage", "{disk} disk", "{swap} swap", "disk", "swap"),
    ("System usage", "CPU {cpu-usage} · RAM {memory-usage}", "up {uptime}", "cpu-usage", "memory-usage"),
    ("Desktop", "{de}", "{wm}", "de", "wm"),
    ("Packages", "{packages} packages", "{os}", "packages", "os"),
    ("Battery", "Battery {battery}", "{host}", "battery", "chassis"),
    ("Uptime", "up {uptime}", "{kernel}", "uptime", "kernel"),
    ("This machine", "{os} on {hostname}", "{host}", "os", "hostname"),
    ("Graphics usage", "GPU {gpu-usage} · {gpu-temp}", "VRAM {gpu-memory}", "gpu", "gpu-usage"),
    ("Install age", "Installed {install-age} ago", "{os}", "os", "install-age"),
];

impl Cycle {
    pub fn preset(index: usize) -> Cycle {
        let (_, details, state, large, small) = PRESETS[index];
        Cycle {
            details: Some(details.into()),
            state: Some(state.into()),
            large: Some(large.into()),
            small: Some(small.into()),
            seconds: default_seconds(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            client_id: None,
            icon_base_url: None,
            update_database: true,
            specs_url: None,
            specs_name: None,
            specs_main: false,
            specs_hide: Vec::new(),
            specs_compare: true,
            several_computers: Several::Turns,
            check_updates: true,
            install_updates: true,
            pause_for_games: false,
            pause_when: Vec::new(),
            legacy_apps: false,
            fastfetch: "fastfetch".into(),
            fields: BTreeMap::new(),
            pick: BTreeMap::new(),
            buttons: Vec::new(),
            cycles: (0..5).map(Cycle::preset).collect(),
            skipped: Vec::new(),
        }
    }
}

impl Config {
    /// Parse and validate. What this version does not know is left out and
    /// listed in `skipped`; every real mistake is reported in one go.
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut skipped = Vec::new();
        let mut config: Config = match toml::from_str(text) {
            Ok(config) => config,
            Err(e) => {
                // The first error says where in the file the mistake is.
                let mut table: toml::Table = text.parse().map_err(|_| e.to_string())?;
                prune(&mut table, &mut skipped);
                if skipped.is_empty() {
                    return Err(e.to_string());
                }
                table.try_into().map_err(|e: toml::de::Error| e.to_string())?
            }
        };
        config.forget_unknown(&mut skipped);
        match config.validate() {
            Ok(config) => Ok(Config { skipped, ..config }),
            Err(errors) => Err(skipped.into_iter().chain([errors]).collect::<Vec<_>>().join("\n")),
        }
    }

    /// Leave out fields and card rows this version has not heard of.
    fn forget_unknown(&mut self, skipped: &mut Vec<String>) {
        let mut known = |name: &str, place: &str| match name.parse::<Field>() {
            Ok(_) => true,
            Err(e) => {
                skipped.push(format!("{place}{e}"));
                false
            }
        };
        self.fields.retain(|name, _| known(name, "[fields]: "));
        self.pick.retain(|name, _| known(name, "[pick]: "));
        let mut emptied = Vec::new();
        for (i, cycle) in self.cycles.iter_mut().enumerate() {
            let had_text = cycle.details.is_some() || cycle.state.is_some();
            for (key, slot) in [("large", &mut cycle.large), ("small", &mut cycle.small)] {
                if slot.as_deref().is_some_and(|name| !name.trim().is_empty() && !known(name, &format!("cycle {}: `{key}`: ", i + 1))) {
                    *slot = None;
                }
            }
            for slot in [&mut cycle.details, &mut cycle.state] {
                let fine = slot.as_deref().is_none_or(|template| {
                    field_names(template).all(|name| known(name, &format!("cycle {}: in `{template}`: ", i + 1)))
                });
                if !fine {
                    *slot = None;
                }
            }
            emptied.push(had_text && cycle.details.is_none() && cycle.state.is_none());
        }
        // A card whose every line needed something unknown has nothing to say.
        let mut emptied = emptied.into_iter();
        self.cycles.retain(|_| !emptied.next().unwrap_or(false));
        self.specs_hide.retain(|row| {
            let fine = crate::share::CARD_ROWS.contains(&row.as_str());
            if !fine {
                skipped.push(format!("specs_hide: `{row}` is not a row of the card; the rows are {}", crate::share::CARD_ROWS.join(", ")));
            }
            fine
        });
    }

    /// The Discord application to show cards through.
    pub fn client_id(&self) -> &str {
        self.client_id.as_deref().unwrap_or(DEFAULT_CLIENT_ID)
    }

    /// The /specs service, if there is one to use; always ends in `/`.
    pub fn specs_base(&self) -> Option<&str> {
        self.specs_url.as_deref().or(Some(DEFAULT_SPECS_URL)).filter(|url| !url.is_empty())
    }

    /// Whether any card uses what the GPU's sensors report.
    pub fn shows_gpu_sensors(&self) -> bool {
        let sensor = |field: Field| matches!(field, Field::GpuUsage | Field::GpuMemory | Field::GpuTemp);
        self.cycles.iter().any(|cycle| {
            let in_text = [&cycle.details, &cycle.state].into_iter().flatten().any(|template| {
                parse_template(template).is_ok_and(|parts| parts.iter().any(|part| matches!(part, Part::Field(f) if sensor(*f))))
            });
            in_text || [&cycle.large, &cycle.small].into_iter().flatten().any(|name| name.parse().is_ok_and(sensor))
        })
    }

    /// Where icons are loaded from; always ends in `/`.
    pub fn icon_base(&self) -> &str {
        self.icon_base_url.as_deref().unwrap_or(DEFAULT_ICON_BASE_URL)
    }

    /// The config as a file. Comments are not kept.
    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("a config is always representable as TOML")
    }

    pub fn validate(self) -> Result<Config, String> {
        let mut config = self;
        let mut errors = Vec::new();
        // The settings page sends empty strings for fields left blank.
        config.client_id = config.client_id.filter(|v| !v.trim().is_empty());
        config.icon_base_url = config.icon_base_url.filter(|v| !v.trim().is_empty());
        for cycle in &mut config.cycles {
            for slot in [&mut cycle.details, &mut cycle.state, &mut cycle.large, &mut cycle.small] {
                if slot.as_deref().is_some_and(|v| v.trim().is_empty()) {
                    *slot = None;
                }
            }
        }

        if let Some(id) = &config.client_id {
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                errors.push(format!("client_id must be a numeric Discord application id, got `{id}`"));
            }
        }
        if let Some(url) = &mut config.icon_base_url {
            if !url.starts_with("https://") {
                errors.push("icon_base_url must start with https:// (Discord only loads https images)".into());
            }
            if !url.ends_with('/') {
                url.push('/');
            }
        }
        config.specs_url = config.specs_url.filter(|v| !v.trim().is_empty());
        config.specs_name = config.specs_name.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        config.pause_when = config.pause_when.into_iter().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).collect();
        if config.specs_name.as_ref().is_some_and(|name| name.chars().count() > 32) {
            errors.push("specs_name must be at most 32 characters".into());
        }
        for row in &config.specs_hide {
            if !crate::share::CARD_ROWS.contains(&row.as_str()) {
                errors.push(format!("specs_hide: `{row}` is not a row of the card; the rows are {}", crate::share::CARD_ROWS.join(", ")));
            }
        }
        if let Some(url) = &mut config.specs_url {
            // Plain http only for a service being developed on this machine.
            if !["https://", "http://127.0.0.1:", "http://localhost:"].iter().any(|start| url.starts_with(start)) {
                errors.push("specs_url must start with https://".into());
            }
            if !url.ends_with('/') {
                url.push('/');
            }
        }
        for name in config.fields.keys() {
            if let Err(e) = name.parse::<Field>() {
                errors.push(format!("[fields]: {e}"));
            }
        }
        config.pick.retain(|_, picked| !picked.is_empty());
        for (name, picked) in &config.pick {
            if !matches!(name.parse::<Field>(), Ok(Field::Gpu | Field::Resolution | Field::Disk)) {
                errors.push(format!("[pick]: only `gpu`, `resolution` and `disk` can be picked, got `{name}`"));
            }
            if picked.len() > 16 || picked.iter().any(|text| text.len() > 200) {
                errors.push(format!("[pick]: too much listed for `{name}`"));
            }
        }
        if config.buttons.len() > 2 {
            errors.push("Discord shows at most 2 buttons".into());
        }
        for (i, button) in config.buttons.iter().enumerate() {
            let n = i + 1;
            if !(1..=32).contains(&button.label.trim().chars().count()) {
                errors.push(format!("button {n}: label must be 1 to 32 characters"));
            }
            if !button.url.starts_with("https://") || button.url.len() > 512 {
                errors.push(format!("button {n}: url must start with https:// and be at most 512 characters"));
            }
        }
        if config.cycles.is_empty() {
            errors.push("at least one [[cycle]] is needed".into());
        }
        for (i, cycle) in config.cycles.iter().enumerate() {
            let n = i + 1;
            if cycle.seconds < MIN_SECONDS {
                errors.push(format!("cycle {n}: seconds must be at least {MIN_SECONDS}"));
            }
            if cycle.details.is_none() && cycle.state.is_none() {
                errors.push(format!("cycle {n}: needs `details` or `state`"));
            }
            for line in [&cycle.details, &cycle.state].into_iter().flatten() {
                if let Err(e) = parse_template(line) {
                    errors.push(format!("cycle {n}: {e}"));
                }
            }
            for (key, value) in [("large", &cycle.large), ("small", &cycle.small)] {
                if let Some(name) = value {
                    if let Err(e) = name.parse::<Field>() {
                        errors.push(format!("cycle {n}: `{key}`: {e}"));
                    }
                }
            }
        }

        if errors.is_empty() {
            Ok(config)
        } else {
            Err(errors.join("\n"))
        }
    }

    /// Load the config file, or the defaults when there is none.
    pub fn load(path: Option<PathBuf>) -> Result<Config, String> {
        let explicit = path.is_some();
        let Some(path) = path.or_else(default_path) else {
            return Ok(Config::default());
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text).map_err(|e| format!("{}:\n{e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Like `load`, but no file yet is the normal first run: the defaults.
    /// A file that cannot be read is still an error, so that nobody's
    /// choices are silently replaced by the defaults.
    pub fn load_or_new(path: &std::path::Path) -> Result<Config, String> {
        if path.exists() { Config::load(Some(path.to_owned())) } else { Ok(Config::default()) }
    }
}

/// The database category a field's entries live in, if it has one. Fields
/// without one (memory, disk, ...) only ever show a generic icon.
pub fn category_of(field: Field) -> Option<Category> {
    field.as_str().parse().ok()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Field(Field),
}

/// What stands between braces in a template.
fn field_names(template: &str) -> impl Iterator<Item = &str> {
    template.split('{').skip(1).filter_map(|rest| Some(rest.split_once('}')?.0))
}

/// Split "{memory} RAM" into its field and text parts.
pub fn parse_template(template: &str) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            parts.push(Part::Text(rest[..open].to_owned()));
        }
        let close = rest[open..]
            .find('}')
            .ok_or_else(|| format!("`{template}` has a `{{` without a closing `}}`"))?;
        let name = &rest[open + 1..open + close];
        parts.push(Part::Field(name.parse().map_err(|e| format!("in `{template}`: {e}"))?));
        rest = &rest[open + close + 1..];
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest.to_owned()));
    }
    Ok(parts)
}

/// Where the config file lives on this platform.
pub fn default_path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    Some(dir.join("fetchcord").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_default_config() {
        assert_eq!(Config::parse(DEFAULT_CONFIG).unwrap(), Config::default());
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn survives_a_round_trip_through_toml() {
        let mut config = Config { client_id: Some("123".into()), ..Config::default() };
        config.fields.insert("terminal".into(), "kitty".into());
        config.buttons.push(Button { label: "Dotfiles".into(), url: "https://example.org".into() });
        config.pause_when.push("steam".into());
        config.cycles[0].small = None;
        assert_eq!(Config::parse(&config.to_toml()).unwrap(), config);
    }

    #[test]
    fn every_preset_is_valid() {
        let cycles = (0..PRESETS.len()).map(Cycle::preset).collect();
        Config { cycles, ..Config::default() }.validate().unwrap();
    }

    #[test]
    fn templates() {
        assert_eq!(
            parse_template("{memory} RAM").unwrap(),
            vec![Part::Field(Field::Memory), Part::Text(" RAM".into())]
        );
        assert_eq!(parse_template("plain").unwrap(), vec![Part::Text("plain".into())]);
        assert!(parse_template("{nope}").unwrap_err().contains("unknown field `nope`"));
        assert!(parse_template("{os").unwrap_err().contains("without a closing"));
    }

    #[test]
    fn reports_all_mistakes_together() {
        let error = Config::parse(
            r#"
            client_id = "abc"
            icon_base_url = "http://example.org"
            [fields]
            colour = "red"
            [[button]]
            label = ""
            url = "http://example.org"
            [[button]]
            label = "b"
            url = "https://example.org"
            [[button]]
            label = "c"
            url = "https://example.org"
            [[cycle]]
            details = "{nope}"
            state = "{os}"
            large = "nope"
            seconds = 1
            [[cycle]]
            small = "os"
            "#,
        )
        .unwrap_err();
        for expected in [
            "client_id must be a numeric",
            "icon_base_url must start with https://",
            "[fields]: unknown field `colour`",
            "cycle 1: seconds must be at least 5",
            "cycle 1: in `{nope}`: unknown field `nope`",
            "cycle 1: `large`: unknown field `nope`",
            "Discord shows at most 2 buttons",
            "button 1: label must be 1 to 32 characters",
            "button 1: url must start with https://",
            "cycle 2: needs `details` or `state`",
        ] {
            assert!(error.contains(expected), "missing `{expected}` in:\n{error}");
        }
    }

    #[test]
    fn normalizes_base_url() {
        let config = Config::parse("icon_base_url = \"https://example.org/db\"").unwrap();
        assert_eq!(config.icon_base_url.as_deref(), Some("https://example.org/db/"));
    }

    #[test]
    fn pause_when_is_trimmed_and_empties_dropped() {
        let config = Config::parse("pause_when = [\" steam \", \"\", \"  \", \"Spotify.exe\"]").unwrap();
        assert_eq!(config.pause_when, ["steam", "Spotify.exe"]);
    }

    #[test]
    fn a_file_from_a_newer_version_still_works() {
        let config = Config::parse(
            r#"
            colour = 1
            check_updates = false
            specs_hide = ["drives", "smell"]
            [fields]
            smell = "new"
            terminal = "kitty"
            [pick]
            smell = ["a"]
            [[button]]
            label = "b"
            url = "https://example.org"
            colour = "red"
            [[cycle]]
            details = "{os}"
            state = "{smell}"
            small = "smell"
            blink = true
            [[cycle]]
            details = "{smell}"
            "#,
        )
        .unwrap();
        // What is known was kept...
        assert!(!config.check_updates);
        assert_eq!(config.specs_hide, ["drives"]);
        assert_eq!(config.fields.keys().collect::<Vec<_>>(), ["terminal"]);
        assert_eq!((config.buttons.len(), config.cycles.len()), (1, 1));
        assert_eq!((config.cycles[0].details.as_deref(), &config.cycles[0].state, &config.cycles[0].small), (Some("{os}"), &None, &None));
        // ...and everything else is named.
        let said = config.skipped.join("\n");
        for expected in ["unknown setting `colour`", "button 1: unknown setting `colour`", "cycle 1: unknown setting `blink`",
            "specs_hide: `smell`", "[fields]: unknown field `smell`", "[pick]: unknown field `smell`", "cycle 1: `small`",
            "cycle 1: in `{smell}`", "cycle 2: in `{smell}`"] {
            assert!(said.contains(expected), "missing `{expected}` in:\n{said}");
        }
        assert_eq!(config.skipped.len(), 9);

        // A value of the wrong kind is a mistake, and says where it is.
        assert!(Config::parse("check_updates = \"no\"").unwrap_err().contains("line 1"));
        assert!(Config::parse("[[cycle]]\ndetails = \"{smell}\"").is_err(), "no card is left");
    }

    #[test]
    fn the_list_of_known_settings_is_complete() {
        let full = Config {
            client_id: Some("1".into()), icon_base_url: Some("a".into()), specs_url: Some("a".into()), specs_name: Some("a".into()),
            specs_main: true, specs_hide: vec!["drives".into()], several_computers: Several::Only, pause_for_games: true, pause_when: vec!["steam".into()],
            pick: [("gpu".to_owned(), vec!["a".to_owned()])].into(),
            buttons: vec![Button { label: "a".into(), url: "b".into() }],
            ..Config::default()
        };
        let table: toml::Table = full.to_toml().parse().unwrap();
        let sorted = |keys: &[&str]| keys.iter().map(|key| key.to_string()).collect::<std::collections::BTreeSet<_>>();
        let found = |value: &toml::Value| value[0].as_table().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(table.keys().cloned().collect::<std::collections::BTreeSet<_>>(), sorted(&KEYS));
        assert_eq!(found(&table["button"]), sorted(&BUTTON_KEYS));
        assert_eq!(found(&table["cycle"]), sorted(&CYCLE_KEYS));
    }
}
