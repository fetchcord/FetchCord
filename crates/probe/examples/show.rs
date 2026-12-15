//! Print what the probe detects on this machine and which database entry
//! each field resolves to.
//!
//! Usage: cargo run -p probe --example show [-- --no-fastfetch]

use std::path::Path;

use db::{Category, Database};
use probe::{Field, Probe};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut probe = Probe::default();
    if std::env::args().any(|a| a == "--no-fastfetch") {
        probe.fastfetch = None;
    }

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db");
    let index = db::compile(&dir).map_err(|p| format!("db/ has {} problem(s)", p.len()))?;
    let database = Database::new(index)?;

    let snapshot = probe.snapshot();
    if let Some(error) = &snapshot.fastfetch_error {
        println!("fastfetch: {error}; native provider only");
    }
    for field in Field::ALL {
        let value = snapshot.get(field).unwrap_or("-");
        let entry = field
            .as_str()
            .parse::<Category>()
            .ok()
            .and_then(|category| snapshot.get(field).map(|v| (category, v)))
            .map(|(category, v)| match database.lookup(category, v) {
                Some(entry) => format!("-> {category}/{}", entry.id),
                None => "-> no entry".to_owned(),
            })
            .unwrap_or_default();
        println!("{:<11} {value:<45} {entry}", field.as_str());
    }
    println!("{:<11} {}", "boot_time", snapshot.boot_time.map(|t| t.to_string()).unwrap_or("-".into()));
    Ok(())
}
