//! Database tool for contributors and CI.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use db::{Category, Database, Index};

const USAGE: &str = "\
dbc - FetchCord icon database tool

usage:
  dbc check                          validate the database
  dbc build [-o FILE]                validate and write the index (default dist/index.json)
  dbc match <category> <text>        show which entry a detected string resolves to
  dbc new <category> <name> [pattern...]
                                     scaffold a new entry file

options:
  --db DIR    database directory (default: db)
";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let dir = PathBuf::from(take_option(&mut args, "--db")?.unwrap_or_else(|| "db".into()));
    let output = take_option(&mut args, "-o")?;
    let mut args = args.into_iter();

    match args.next().as_deref() {
        Some("check") => {
            let index = load(&dir)?;
            println!("ok: {}", summary(&index));
            Ok(())
        }
        Some("build") => {
            let index = load(&dir)?;
            let path = PathBuf::from(output.unwrap_or_else(|| "dist/index.json".into()));
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            let json = serde_json::to_string(&index).map_err(|e| e.to_string())?;
            fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("wrote {} ({})", path.display(), summary(&index));
            Ok(())
        }
        Some("match") => {
            let category: Category = args.next().ok_or(USAGE)?.parse()?;
            let text = args.collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                return Err(USAGE.into());
            }
            let database = Database::new(load(&dir)?).map_err(|e| e.to_string())?;
            match database.lookup(category, &text) {
                Some(entry) => println!(
                    "{category}/{} ({}){}{}",
                    entry.id,
                    entry.name,
                    entry.icon.as_deref().map(|i| format!(", icon {i}")).unwrap_or_default(),
                    entry.app_id.as_deref().map(|a| format!(", legacy app {a}")).unwrap_or_default(),
                ),
                None => println!("no {category} entry matches `{text}`"),
            }
            Ok(())
        }
        Some("new") => {
            let category: Category = args.next().ok_or(USAGE)?.parse()?;
            let name = args.next().ok_or(USAGE)?;
            new_entry(&dir, category, &name, args.collect())
        }
        _ => Err(USAGE.into()),
    }
}

fn load(dir: &Path) -> Result<Index, String> {
    db::compile(dir).map_err(|problems| {
        let mut out: Vec<String> = problems.iter().map(|p| p.to_string()).collect();
        out.push(format!("{} problem(s) found", problems.len()));
        out.join("\n")
    })
}

fn summary(index: &Index) -> String {
    let total: usize = index.categories.values().map(Vec::len).sum();
    let with_icon: usize =
        index.categories.values().flatten().filter(|e| e.icon.is_some()).count();
    format!(
        "{total} entries in {} categories, {with_icon} with icons, {} generic icons",
        index.categories.len(),
        index.generic.len()
    )
}

fn new_entry(dir: &Path, category: Category, name: &str, patterns: Vec<String>) -> Result<(), String> {
    let id = db::slugify(name);
    if id.is_empty() {
        return Err(format!("cannot derive a file name from `{name}`"));
    }
    let patterns = if patterns.is_empty() {
        vec![format!(r"\b{}\b", regex_lite::escape(&name.to_lowercase()))]
    } else {
        patterns
    };
    let path = dir.join(category.as_str()).join(format!("{id}.toml"));
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }

    // Serialize through toml so names and patterns are always escaped correctly.
    let mut table = toml::Table::new();
    table.insert("name".into(), name.into());
    table.insert("match".into(), patterns.into());
    let mut text = toml::to_string(&table).map_err(|e| e.to_string())?;
    text.push_str(&format!(
        "# Add a square image at db/icons/{category}/{id}.png and uncomment:\n# icon = \"{id}.png\"\n"
    ));

    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("created {}\nnext: add the icon, then run `dbc check`", path.display());
    Ok(())
}

/// Remove `flag VALUE` from the arguments and return the value.
fn take_option(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    if at + 1 >= args.len() {
        return Err(format!("{flag} needs a value"));
    }
    args.remove(at);
    Ok(Some(args.remove(at)))
}
