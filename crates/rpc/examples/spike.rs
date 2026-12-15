//! Step-1 spike: does one Discord app + URL icons + `status_display_type`
//! give us what the original needed one Discord app per distro for?
//!
//! Usage: cargo run -p rpc --example spike -- <client_id> [seconds] [large_url] [small_url]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

const DEFAULT_LARGE: &str = "https://avatars.githubusercontent.com/u/9919?s=256";
const DEFAULT_SMALL: &str = "https://avatars.githubusercontent.com/u/5430905?s=128";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let client_id = args.next().ok_or("usage: spike <client_id> [seconds] [large_url] [small_url]")?;
    let seconds: u64 = args.next().map(|s| s.parse()).transpose()?.unwrap_or(30);
    let large = args.next().unwrap_or_else(|| DEFAULT_LARGE.to_owned());
    let small = args.next().unwrap_or_else(|| DEFAULT_SMALL.to_owned());

    let (mut client, ready) = rpc::Client::connect(&client_id)?;
    println!("connected as {}", ready["data"]["user"]["username"]);

    let start = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let activity = json!({
        "type": 0,
        "status_display_type": 2, // member list shows `details` instead of the app name
        "details": "CachyOS",
        "state": "Linux 7.3.8-1-cachyos",
        "timestamps": { "start": start },
        "assets": {
            "large_image": large,
            "large_text": "CachyOS",
            "small_image": small,
            "small_text": "small icon by URL",
        },
    });

    let resolved = client.set_activity(Some(&activity))?;
    println!("Discord resolved the activity as:\n{}", serde_json::to_string_pretty(&resolved)?);

    println!("holding for {seconds}s, check your profile...");
    std::thread::sleep(Duration::from_secs(seconds));

    client.set_activity(None)?;
    println!("cleared");
    Ok(())
}
