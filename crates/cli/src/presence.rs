//! Turning a snapshot into the activities sent to Discord.
//!
//! Everything here is pure: the run loop, `--dry-run` and the tests all go
//! through [`plan`], so a dry run shows exactly what a real run would send.

use db::{Database, Entry};
use probe::{Field, Snapshot};
use serde_json::{json, Map, Value};

use crate::config::{category_of, parse_template, Config, Cycle, Part};

/// Discord rejects text lines outside 2..=128 characters.
const MIN_LINE: usize = 2;
const MAX_LINE: usize = 128;

/// The asset every one of the original FetchCord's applications uses for its
/// large image.
const LEGACY_LARGE_IMAGE: &str = "big";

/// One cycle, ready to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    /// Which cycle of the config this is, counted from 1.
    pub number: usize,
    /// The Discord application to send it through.
    pub client_id: String,
    /// True when `client_id` is one of the original FetchCord's applications.
    pub legacy: bool,
    pub seconds: u64,
    pub activity: Value,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub cycles: Vec<Planned>,
    /// Cards that will not be shown: their number and why.
    pub skipped: Vec<(usize, String)>,
    /// Anything else that makes the result differ from what was configured.
    pub warnings: Vec<String>,
}

impl Plan {
    /// Everything worth telling the user, as lines of text.
    pub fn notes(&self) -> Vec<String> {
        self.skipped
            .iter()
            .map(|(number, reason)| format!("card {number} skipped: {reason}"))
            .chain(self.warnings.iter().cloned())
            .collect()
    }
}

/// Apply the `[fields]` overrides from the config: set a value by hand, or
/// hide a field with an empty string.
pub fn apply_overrides(config: &Config, snapshot: &mut Snapshot) {
    for (name, picked) in &config.pick {
        let Ok(field) = name.parse::<Field>() else { continue };
        let value = snapshot.choices.get(&field).and_then(|choices| probe::shown(field, choices, picked));
        if let Some(value) = value {
            snapshot.fields.insert(field, value);
        }
    }
    for (name, value) in &config.fields {
        // Names were validated when the config was parsed.
        let Ok(field) = name.parse::<Field>() else { continue };
        if value.trim().is_empty() {
            snapshot.fields.remove(&field);
        } else {
            snapshot.fields.insert(field, value.trim().to_owned());
        }
    }
}

pub fn plan(config: &Config, snapshot: &Snapshot, database: &Database) -> Plan {
    let mut plan = Plan::default();
    for (i, cycle) in config.cycles.iter().enumerate() {
        match plan_cycle(config, cycle, snapshot, database) {
            Ok((client_id, legacy, activity)) => plan.cycles.push(Planned {
                number: i + 1,
                client_id,
                legacy,
                seconds: cycle.seconds,
                activity,
            }),
            Err(reason) => plan.skipped.push((i + 1, reason)),
        }
    }
    plan
}

/// A field's value together with what the database knows about it.
struct Icon<'a> {
    value: &'a str,
    entry: Option<&'a Entry>,
    /// The fallback icon for the field itself, relative to the index.
    generic: Option<&'a str>,
}

fn plan_cycle(
    config: &Config,
    cycle: &Cycle,
    snapshot: &Snapshot,
    database: &Database,
) -> Result<(String, bool, Value), String> {
    let details = cycle.details.as_deref().and_then(|t| render(t, snapshot));
    let state = cycle.state.as_deref().and_then(|t| render(t, snapshot));
    if details.is_none() && state.is_none() {
        return Err("none of its fields were detected".into());
    }

    let icon = |name: &Option<String>| -> Option<Icon> {
        let field: Field = name.as_deref()?.parse().ok()?;
        let value = snapshot.get(field)?;
        Some(Icon {
            value,
            entry: category_of(field).and_then(|category| database.lookup(category, value)),
            generic: database.generic_icon(field.as_str()),
        })
    };
    let large = icon(&cycle.large);
    let small = icon(&cycle.small);

    let base = config.icon_base();
    let serve = |path: Option<&str>| -> Option<String> { Some(format!("{base}{}", path?)) };
    let own_icon = |icon: &Option<Icon>| icon.as_ref()?.entry?.icon.clone();
    let generic_icon = |icon: &Option<Icon>| icon.as_ref()?.generic.map(str::to_owned);
    let value = |icon: &Option<Icon>| icon.as_ref().map(|i| i.value.to_owned());

    // An entry that ships no icon can still show the original project's art,
    // which lives in a Discord application of its own. That beats a generic
    // icon, but not an icon of the entry's own.
    let large_own = serve(own_icon(&large).as_deref());
    let legacy_app = large
        .as_ref()
        .and_then(|icon| icon.entry?.app_id.as_deref())
        .filter(|_| config.legacy_apps && large_own.is_none());
    let small_url = serve(own_icon(&small).or_else(|| generic_icon(&small)).as_deref());

    let mut assets = Map::new();
    let mut set = |key: &str, value: Option<String>| {
        if let Some(value) = value {
            assets.insert(key.to_owned(), Value::String(truncate(&value)));
        }
    };

    let client_id = if let Some(app_id) = legacy_app {
        set("large_image", Some(LEGACY_LARGE_IMAGE.to_owned()));
        set("large_text", value(&large));
        // Those applications name their small images after what our ids are
        // called too ("nvidia", "fish", "laptop"). A missing one shows nothing.
        let small_key = small.as_ref().and_then(|i| i.entry).map(|e| e.id.clone());
        if let Some(image) = small_url.or(small_key) {
            set("small_image", Some(image));
            set("small_text", value(&small));
        }
        app_id.to_owned()
    } else {
        let large_url = large_own.or_else(|| serve(generic_icon(&large).as_deref()));
        match (large_url, small_url) {
            (Some(large_url), small_url) => {
                set("large_image", Some(large_url));
                set("large_text", value(&large));
                if small_url.is_some() {
                    set("small_image", small_url);
                    set("small_text", value(&small));
                }
            }
            // Discord shows no small image without a large one, so promote it.
            (None, Some(small_url)) => {
                set("large_image", Some(small_url));
                set("large_text", value(&small));
            }
            (None, None) => {}
        }
        config.client_id().to_owned()
    };
    let legacy = legacy_app.is_some();

    let mut activity = Map::new();
    activity.insert("type".into(), json!(0));
    // A legacy application is already named after the thing ("Arch Linux").
    // Our own has one name for everything, so let a text line stand in.
    let display = match (legacy, details.is_some()) {
        (true, _) => 0,
        (false, true) => 2,
        (false, false) => 1,
    };
    activity.insert("status_display_type".into(), json!(display));
    if let Some(details) = details {
        activity.insert("details".into(), Value::String(details));
    }
    if let Some(state) = state {
        activity.insert("state".into(), Value::String(state));
    }
    if let Some(boot_time) = snapshot.boot_time {
        activity.insert("timestamps".into(), json!({ "start": boot_time }));
    }
    if !assets.is_empty() {
        activity.insert("assets".into(), Value::Object(assets));
    }
    if !config.buttons.is_empty() {
        let buttons: Vec<Value> = config
            .buttons
            .iter()
            .map(|b| json!({ "label": b.label.trim(), "url": b.url }))
            .collect();
        activity.insert("buttons".into(), Value::Array(buttons));
    }
    Ok((client_id, legacy, Value::Object(activity)))
}

/// Fill a template. `None` when a field in it is unknown, or the result is
/// too short for Discord to accept.
fn render(template: &str, snapshot: &Snapshot) -> Option<String> {
    let mut line = String::new();
    // Templates were validated when the config was parsed.
    for part in parse_template(template).ok()? {
        match part {
            Part::Text(text) => line.push_str(&text),
            Part::Field(field) => line.push_str(snapshot.get(field)?),
        }
    }
    let line = truncate(line.trim());
    (line.chars().count() >= MIN_LINE).then_some(line)
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_LINE {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(MAX_LINE - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use db::{Category, Index, INDEX_VERSION};
    use std::collections::BTreeMap;

    fn entry(id: &str, icon: bool, app_id: Option<&str>) -> Entry {
        Entry {
            id: id.into(),
            name: id.into(),
            patterns: vec![id.into()],
            icon: icon.then(|| format!("icons/x/{id}.png")),
            app_id: app_id.map(str::to_owned),
            priority: 0,
        }
    }

    fn database() -> Database {
        let categories = BTreeMap::from([
            (Category::Os, vec![entry("arch", false, Some("111111111111111111")), entry("cachyos", true, None)]),
            (Category::De, vec![entry("kde", false, None), entry("gnome", true, None)]),
            (Category::Cpu, vec![entry("ryzen", true, Some("222222222222222222"))]),
        ]);
        let generic = BTreeMap::from([
            ("memory".to_owned(), "icons/generic/memory.png".to_owned()),
            ("cpu".to_owned(), "icons/generic/cpu.png".to_owned()),
        ]);
        Database::new(Index { version: INDEX_VERSION, categories, generic }).unwrap()
    }

    fn snapshot(fields: &[(Field, &str)]) -> Snapshot {
        Snapshot {
            fields: fields.iter().map(|(f, v)| (*f, v.to_string())).collect(),
            boot_time: Some(1000),
            fastfetch_error: None,
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_picked_display_replaces_the_default() {
        let choice = |text: &str, is_virtual| probe::Choice { text: text.to_owned(), name: None, is_virtual, amount: None };
        let mut snapshot = snapshot(&[(Field::Resolution, "2560x1440 @ 240 Hz")]);
        snapshot.choices.insert(
            Field::Resolution,
            vec![choice("2560x1440 @ 240 Hz", false), choice("1920x1080 @ 60 Hz", false), choice("3664x1920 @ 90 Hz", true)],
        );
        let mut picked = snapshot.clone();
        apply_overrides(&config("[pick]\nresolution = [\"3664x1920 @ 90 Hz\", \"1920x1080 @ 60 Hz\"]"), &mut picked);
        assert_eq!(picked.get(Field::Resolution), Some("1920x1080 @ 60 Hz, 3664x1920 @ 90 Hz"));

        // A pick that is not plugged in right now falls back to the real ones.
        let mut gone = snapshot.clone();
        apply_overrides(&config("[pick]\nresolution = [\"800x600\"]"), &mut gone);
        assert_eq!(gone.get(Field::Resolution), Some("2560x1440 @ 240 Hz, 1920x1080 @ 60 Hz"));

        assert!(Config::parse("[pick]\nos = [\"x\"]\n[[cycle]]\ndetails = \"a\"").is_err());
    }

    fn config(extra: &str) -> Config {
        Config::parse(&format!(
            "{extra}\n[[cycle]]\ndetails = \"{{os}}\"\nstate = \"{{kernel}}\"\nlarge = \"os\"\nsmall = \"de\"\n"
        ))
        .unwrap()
    }

    fn only(plan: Plan) -> Planned {
        assert_eq!(plan.cycles.len(), 1, "notes: {:?}", plan.notes());
        plan.cycles.into_iter().next().unwrap()
    }

    #[test]
    fn legacy_entry_uses_the_original_app() {
        let snapshot = snapshot(&[(Field::Os, "Arch Linux"), (Field::Kernel, "Linux 6"), (Field::De, "KDE Plasma")]);
        let planned = only(plan(&config("legacy_apps = true"), &snapshot, &database()));
        assert_eq!(planned.client_id, "111111111111111111");
        assert!(planned.legacy);
        assert_eq!(
            planned.activity,
            json!({
                "type": 0,
                "status_display_type": 0,
                "details": "Arch Linux",
                "state": "Linux 6",
                "timestamps": { "start": 1000 },
                "assets": {
                    "large_image": "big",
                    "large_text": "Arch Linux",
                    "small_image": "kde",
                    "small_text": "KDE Plasma",
                },
            })
        );
    }

    #[test]
    fn entry_with_icon_uses_own_app_and_urls() {
        let snapshot = snapshot(&[(Field::Os, "CachyOS"), (Field::Kernel, "Linux 6"), (Field::De, "GNOME 47")]);
        let config = config("client_id = \"999\"\nicon_base_url = \"https://example.org/db\"");
        let planned = only(plan(&config, &snapshot, &database()));
        assert_eq!(planned.client_id, "999");
        assert!(!planned.legacy);
        assert_eq!(planned.activity["status_display_type"], 2);
        assert_eq!(
            planned.activity["assets"],
            json!({
                "large_image": "https://example.org/db/icons/x/cachyos.png",
                "large_text": "CachyOS",
                "small_image": "https://example.org/db/icons/x/gnome.png",
                "small_text": "GNOME 47",
            })
        );
    }

    #[test]
    fn own_icon_beats_the_legacy_app() {
        let snapshot = snapshot(&[(Field::Cpu, "Ryzen 7")]);
        let config = Config::parse(
            "client_id = \"999\"\nlegacy_apps = true\n[[cycle]]\ndetails = \"{cpu}\"\nlarge = \"cpu\"\n",
        )
        .unwrap();
        let planned = only(plan(&config, &snapshot, &database()));
        assert_eq!(planned.client_id, "999");
        assert!(!planned.legacy);
    }

    #[test]
    fn works_with_no_setup() {
        use crate::config::{DEFAULT_CLIENT_ID, DEFAULT_ICON_BASE_URL};
        // Nothing configured: the project's application and icon address.
        let snapshot_ = snapshot(&[(Field::Os, "CachyOS"), (Field::Kernel, "Linux 6")]);
        let planned = only(plan(&config(""), &snapshot_, &database()));
        assert_eq!(planned.client_id, DEFAULT_CLIENT_ID);
        assert_eq!(planned.activity["assets"]["large_image"], format!("{DEFAULT_ICON_BASE_URL}icons/x/cachyos.png"));

        // The legacy applications are opt-in: Arch has one, but is shown
        // through ours, with no picture in this small test database.
        let arch = snapshot(&[(Field::Os, "Arch Linux"), (Field::Kernel, "Linux 6")]);
        let planned = only(plan(&config(""), &arch, &database()));
        assert_eq!(planned.client_id, DEFAULT_CLIENT_ID);
        assert!(!planned.legacy);
        assert_eq!(planned.activity.get("assets"), None);
    }

    #[test]
    fn small_icon_is_promoted_when_there_is_no_large_one() {
        let snapshot = snapshot(&[(Field::Os, "Mystery OS"), (Field::De, "GNOME")]);
        let config = config("client_id = \"999\"\nicon_base_url = \"https://example.org/\"");
        let planned = only(plan(&config, &snapshot, &database()));
        assert_eq!(
            planned.activity["assets"],
            json!({ "large_image": "https://example.org/icons/x/gnome.png", "large_text": "GNOME" })
        );
    }

    #[test]
    fn missing_fields_drop_lines_then_the_cycle() {
        let config = config("client_id = \"999\"");
        let planned = only(plan(&config, &snapshot(&[(Field::Kernel, "Linux 6")]), &database()));
        assert_eq!(planned.activity.get("details"), None);
        assert_eq!(planned.activity["state"], "Linux 6");
        assert_eq!(planned.activity["status_display_type"], 1);

        let nothing = plan(&config, &snapshot(&[]), &database());
        assert!(nothing.cycles.is_empty());
        assert_eq!(nothing.notes(), ["card 1 skipped: none of its fields were detected"]);
    }

    #[test]
    fn generic_icons_fill_in_and_buttons_are_sent() {
        let config = Config::parse(
            "client_id = \"999\"\nicon_base_url = \"https://example.org/\"\n\
             [[button]]\nlabel = \"Dotfiles\"\nurl = \"https://example.org/d\"\n\
             [[cycle]]\ndetails = \"{memory} RAM\"\nlarge = \"memory\"\nsmall = \"cpu\"\n",
        )
        .unwrap();
        // "Mystery CPU" has no entry, so its generic icon is used.
        let snapshot = snapshot(&[(Field::Memory, "8 GiB / 16 GiB"), (Field::Cpu, "Mystery CPU")]);
        let planned = only(plan(&config, &snapshot, &database()));
        assert_eq!(
            planned.activity["assets"],
            json!({
                "large_image": "https://example.org/icons/generic/memory.png",
                "large_text": "8 GiB / 16 GiB",
                "small_image": "https://example.org/icons/generic/cpu.png",
                "small_text": "Mystery CPU",
            })
        );
        assert_eq!(planned.activity["buttons"], json!([{ "label": "Dotfiles", "url": "https://example.org/d" }]));
    }

    #[test]
    fn overrides_set_and_hide_fields() {
        let config = Config::parse("[fields]\nterminal = \"kitty\"\nshell = \"\"").unwrap();
        let mut snapshot = snapshot(&[(Field::Terminal, "claude"), (Field::Shell, "zsh")]);
        apply_overrides(&config, &mut snapshot);
        assert_eq!(snapshot.get(Field::Terminal), Some("kitty"));
        assert_eq!(snapshot.get(Field::Shell), None);
    }

    #[test]
    fn lines_respect_discord_limits() {
        let long = "x".repeat(300);
        let config = config("client_id = \"999\"");
        let planned = only(plan(&config, &snapshot(&[(Field::Os, &long), (Field::Kernel, "6")]), &database()));
        assert_eq!(planned.activity["details"].as_str().unwrap().chars().count(), 128);
        assert_eq!(planned.activity.get("state"), None, "one character is too short for Discord");
    }
}
