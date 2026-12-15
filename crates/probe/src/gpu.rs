//! The main GPU's load, memory in use and temperature.
//!
//! What can be known differs by maker, driver and system, so every number is
//! optional and the ones nobody reports are simply absent. fastfetch is asked
//! first: it speaks to each maker's own library on each system. On Linux the
//! kernel fills what is left, and NVIDIA's own tool is the last resort.

use std::time::Duration;

use crate::{fastfetch, format_usage, platform, Field, Snapshot};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sensors {
    /// The GPU these belong to, named as in the list of GPUs.
    pub name: Option<String>,
    /// Linux: the kernel's name for it, such as "card0".
    pub card: Option<String>,
    /// Percent.
    pub usage: Option<f64>,
    /// Bytes of its own memory: in use, and in total.
    pub memory: Option<(u64, u64)>,
    /// Degrees Celsius.
    pub temperature: Option<f64>,
}

pub fn read(fastfetch: Option<&str>, timeout: Duration) -> Sensors {
    let mut sensors = fastfetch
        .and_then(|binary| fastfetch::run_gpu_sensors(binary, timeout).ok())
        .and_then(|json| fastfetch::parse_gpu_sensors(&json))
        .unwrap_or_default();
    #[cfg(target_os = "linux")]
    linux::fill(&mut sensors);
    let silent = sensors.usage.is_none() && sensors.memory.is_none() && sensors.temperature.is_none();
    if silent && sensors.name.as_deref().is_none_or(|name| name.starts_with("NVIDIA")) {
        let query = ["--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu", "--format=csv,noheader,nounits"];
        if let Some(found) = platform::capture("nvidia-smi", &query).as_deref().and_then(parse_nvidia_smi) {
            sensors = found;
        }
    }
    sensors
}

impl Sensors {
    pub(crate) fn add_to(self, snapshot: &mut Snapshot) {
        let mut set = |field, value: Option<String>| {
            if let Some(value) = value {
                snapshot.fields.insert(field, value);
            }
        };
        set(Field::GpuUsage, self.usage.filter(|u| (0.0..=100.0).contains(u)).map(|u| format!("{u:.0}%")));
        set(
            Field::GpuMemory,
            self.memory.filter(|&(used, total)| total > 0 && used <= total).map(|(used, total)| format_usage(used, total)),
        );
        // Some drivers answer 0 for a sensor that is asleep or missing.
        set(Field::GpuTemp, self.temperature.filter(|t| (1.0..150.0).contains(t)).map(|t| format!("{t:.0} °C")));
        snapshot.gpu_measured = self.name;
    }
}

/// "NVIDIA GeForce RTX 4080, 12, 1830, 16376, 41": the first GPU's line.
/// A number the card does not report reads "[N/A]".
fn parse_nvidia_smi(output: &str) -> Option<Sensors> {
    let parts: Vec<&str> = output.lines().next()?.split(',').map(str::trim).collect();
    let [name, usage, used, total, temperature] = parts[..] else { return None };
    let mib = |text: &str| text.parse::<u64>().ok().map(|n| n << 20);
    Some(Sensors {
        name: Some(name.to_owned()),
        card: None,
        usage: usage.parse().ok(),
        memory: mib(used).zip(mib(total)),
        temperature: temperature.parse().ok(),
    })
}

/// The kernel's own numbers. amdgpu publishes everything as files. Intel's
/// drivers have no such file for the load, but count each program's GPU time,
/// so the load is added up from the programs this user may look at. The
/// desktop's compositor is often not one of them.
#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use super::Sensors;

    const SAMPLE: Duration = Duration::from_millis(500);

    pub fn fill(sensors: &mut Sensors) {
        fill_from(sensors, Path::new("/sys/class/drm"), Path::new("/proc"));
    }

    pub(super) fn fill_from(sensors: &mut Sensors, drm: &Path, proc: &Path) {
        let card = sensors.card.clone().or_else(|| main_card(drm));
        let Some(device) = card.map(|card| drm.join(card).join("device")) else { return };
        if sensors.usage.is_none() {
            sensors.usage = number(&device.join("gpu_busy_percent")).map(|n| n as f64).or_else(|| {
                let driver = fs::read_link(device.join("driver")).ok()?;
                let intel = driver.file_name().is_some_and(|name| name == "xe" || name == "i915");
                let address = fs::canonicalize(&device).ok()?.file_name()?.to_str()?.to_owned();
                if intel { load(proc, &address) } else { None }
            });
        }
        if sensors.memory.is_none() {
            sensors.memory = memory(&device);
        }
        if sensors.temperature.is_none() {
            sensors.temperature = temperature(&device.join("hwmon"));
        }
    }

    fn line(path: &Path) -> Option<String> {
        fs::read_to_string(path).ok().map(|text| text.trim().to_owned())
    }

    fn number(path: &Path) -> Option<u64> {
        line(path)?.parse().ok()
    }

    fn memory(device: &Path) -> Option<(u64, u64)> {
        number(&device.join("mem_info_vram_used")).zip(number(&device.join("mem_info_vram_total")))
    }

    /// The card with the most memory of its own, else the first.
    fn main_card(drm: &Path) -> Option<String> {
        let mut cards: Vec<String> = fs::read_dir(drm)
            .ok()?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.strip_prefix("card").is_some_and(|n| n.parse::<u32>().is_ok()))
            .collect();
        cards.sort();
        let own = |card: &String| memory(&drm.join(card).join("device")).map_or(0, |(_, total)| total);
        // `max_by_key` keeps the last of equals, so look from the back.
        cards.into_iter().rev().max_by_key(own)
    }

    /// The sensor of the chip as a whole, where it is labelled; else the first.
    fn temperature(hwmon: &Path) -> Option<f64> {
        let sensors = fs::read_dir(hwmon).ok()?.next()?.ok()?.path();
        let labelled = (1..=20)
            .find(|n| line(&sensors.join(format!("temp{n}_label"))).is_some_and(|label| label == "edge" || label == "pkg"));
        let milli = number(&sensors.join(format!("temp{}_input", labelled.unwrap_or(1))))?;
        Some(milli as f64 / 1000.0)
    }

    /// One program's use of the GPU so far, per engine: time busy, and the
    /// clock it is measured against (absent: nanoseconds of real time).
    type Engines = BTreeMap<String, (u64, Option<u64>)>;

    /// Percent, of the busiest engine over a short moment.
    fn load(proc: &Path, address: &str) -> Option<f64> {
        let before = clients(proc, address);
        if before.is_empty() {
            return None;
        }
        let started = Instant::now();
        std::thread::sleep(SAMPLE);
        let mut busy: BTreeMap<String, f64> = BTreeMap::new();
        for (path, engines) in before.values() {
            // A program that just ended, or closed this, did nothing more.
            let Some((_, now)) = fs::read_to_string(path).ok().and_then(|text| parse_client(&text, address)) else { continue };
            for (engine, share) in shares(engines, &now, started.elapsed()) {
                *busy.entry(engine).or_default() += share;
            }
        }
        Some(busy.into_values().fold(0.0, f64::max).min(1.0) * 100.0)
    }

    pub(super) fn shares(before: &Engines, now: &Engines, elapsed: Duration) -> Vec<(String, f64)> {
        now.iter()
            .filter_map(|(engine, (busy, clock))| {
                let (busy_before, clock_before) = before.get(engine)?;
                let passed = match (clock, clock_before) {
                    (Some(now), Some(before)) => now.saturating_sub(*before) as f64,
                    _ => elapsed.as_nanos() as f64,
                };
                (passed > 0.0).then(|| (engine.clone(), busy.saturating_sub(*busy_before) as f64 / passed))
            })
            .collect()
    }

    /// Every open connection to this GPU we may read, once each: programs
    /// share and duplicate them.
    fn clients(proc: &Path, address: &str) -> BTreeMap<u64, (PathBuf, Engines)> {
        let mut clients = BTreeMap::new();
        for process in fs::read_dir(proc).into_iter().flatten().flatten() {
            if !process.file_name().to_string_lossy().starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            for open in fs::read_dir(process.path().join("fd")).into_iter().flatten().flatten() {
                if !fs::read_link(open.path()).is_ok_and(|target| target.starts_with("/dev/dri")) {
                    continue;
                }
                let path = process.path().join("fdinfo").join(open.file_name());
                if let Some((id, engines)) = fs::read_to_string(&path).ok().and_then(|text| parse_client(&text, address)) {
                    clients.entry(id).or_insert((path, engines));
                }
            }
        }
        clients
    }

    /// The kernel's `drm-*` lines: xe counts cycles against a total, i915
    /// counts nanoseconds. Engines that exist several times say how often.
    pub(super) fn parse_client(text: &str, address: &str) -> Option<(u64, Engines)> {
        let values: BTreeMap<&str, &str> =
            text.lines().filter_map(|line| line.split_once(':')).map(|(key, value)| (key, value.trim())).collect();
        if values.get("drm-pdev") != Some(&address) {
            return None;
        }
        let count = |key: &str| values.get(key)?.split_whitespace().next()?.parse::<u64>().ok();
        let id = count("drm-client-id")?;
        let mut engines = Engines::new();
        for key in values.keys() {
            let (engine, clock) = if let Some(engine) = key.strip_prefix("drm-cycles-") {
                (engine, Some(count(&format!("drm-total-cycles-{engine}"))?))
            } else if let Some(engine) = key.strip_prefix("drm-engine-").filter(|e| !e.starts_with("capacity-")) {
                (engine, None)
            } else {
                continue;
            };
            let several = count(&format!("drm-engine-capacity-{engine}")).unwrap_or(1).max(1);
            engines.insert(engine.to_owned(), (count(key)? / several, clock));
        }
        Some((id, engines))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_gpu_reports_is_shown() {
        // An Arc B580 on Linux: memory and temperature, no load.
        let json = r#"[{"type":"GPU","result":[
            {"name":"UHD Graphics 770","vendor":"Intel","type":"Integrated","temperature":40.0,"memory":{"dedicated":{"total":null,"used":null}}},
            {"coreUsage":null,"memory":{"dedicated":{"total":12809404416,"used":1404153856}},"name":"Arc B580",
             "temperature":51.0,"type":"Discrete","vendor":"Intel","platformApi":"DRM (card0)"}]}]"#;
        let sensors = fastfetch::parse_gpu_sensors(json).unwrap();
        assert_eq!(sensors.card.as_deref(), Some("card0"));
        let mut snapshot = Snapshot::default();
        sensors.add_to(&mut snapshot);
        assert_eq!(snapshot.get(Field::GpuUsage), None);
        assert_eq!(snapshot.get(Field::GpuMemory), Some("1.3 GiB / 11.9 GiB"));
        assert_eq!(snapshot.get(Field::GpuTemp), Some("51 °C"));
        assert_eq!(snapshot.gpu_measured.as_deref(), Some("Intel Arc B580"));

        // A fastfetch that fails at the module, or prints something else.
        assert_eq!(fastfetch::parse_gpu_sensors(r#"[{"type":"GPU","error":"no"}]"#), None);
        assert_eq!(fastfetch::parse_gpu_sensors("{}"), None);
    }

    #[test]
    fn nvidia_smi() {
        let found = parse_nvidia_smi("NVIDIA GeForce RTX 4080, 12, 1830, 16376, 41\nNVIDIA T4, 0, 0, 1, 2\n").unwrap();
        assert_eq!((found.usage, found.temperature), (Some(12.0), Some(41.0)));
        assert_eq!(found.memory, Some((1830 << 20, 16376 << 20)));
        assert_eq!(parse_nvidia_smi("NVIDIA GeForce GT 710, [N/A], 100, 2048, 38").unwrap().usage, None);
        assert_eq!(parse_nvidia_smi("NVIDIA-SMI has failed"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn amd_numbers_come_from_the_kernel_without_fastfetch() {
        let root = std::env::temp_dir().join(format!("fetchcord-gpu-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        // An integrated GPU first, then the card people mean.
        write("drm/card0/device/mem_info_vram_total", "536870912\n");
        write("drm/card0/device/mem_info_vram_used", "1\n");
        write("drm/card1/device/mem_info_vram_total", "17163091968\n");
        write("drm/card1/device/mem_info_vram_used", "2147483648\n");
        write("drm/card1/device/gpu_busy_percent", "37\n");
        write("drm/card1/device/hwmon/hwmon3/temp1_label", "edge\n");
        write("drm/card1/device/hwmon/hwmon3/temp1_input", "48000\n");
        write("drm/card1-DP-1/status", "connected\n");
        let mut sensors = Sensors::default();
        linux::fill_from(&mut sensors, &root.join("drm"), &root.join("proc"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            (sensors.usage, sensors.memory, sensors.temperature),
            (Some(37.0), Some((2147483648, 17163091968)), Some(48.0))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn intel_load_is_added_up_from_programs() {
        let xe = |cycles: u64, total: u64| {
            let text = format!(
                "pos:\t0\ndrm-driver:\txe\ndrm-client-id:\t30\ndrm-pdev:\t0000:03:00.0\ndrm-resident-vram0:\t393676 KiB\n\
                 drm-cycles-rcs:\t{cycles}\ndrm-total-cycles-rcs:\t{total}\n"
            );
            assert_eq!(linux::parse_client(&text, "0000:00:02.0"), None);
            linux::parse_client(&text, "0000:03:00.0").unwrap()
        };
        let ((id, before), (_, now)) = (xe(1000, 10_000), xe(1250, 11_000));
        assert_eq!(id, 30);
        assert_eq!(linux::shares(&before, &now, Duration::from_secs(9)), [("rcs".to_owned(), 0.25)]);

        let i915 = |render: u64, video: u64| {
            let text = format!(
                "drm-client-id:\t7\ndrm-pdev:\t0000:00:02.0\ndrm-engine-render:\t{render} ns\n\
                 drm-engine-video:\t{video} ns\ndrm-engine-capacity-video:\t2\n"
            );
            linux::parse_client(&text, "0000:00:02.0").unwrap().1
        };
        let shares = linux::shares(&i915(0, 0), &i915(500, 1000), Duration::from_nanos(1000));
        assert_eq!(shares, [("render".to_owned(), 0.5), ("video".to_owned(), 0.5)]);
    }
}
