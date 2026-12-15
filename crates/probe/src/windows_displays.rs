//! One active Windows display path per monitor, including cloned outputs.

use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};

use crate::{is_virtual, shown, Choice, Field, Snapshot};

pub(super) fn update(snapshot: &mut Snapshot) {
    apply(snapshot, active_displays());
}

fn apply(snapshot: &mut Snapshot, displays: Vec<Choice>) {
    let field = Field::Resolution;
    // Remote sessions can deny access to the console's display config.
    // In that case keep any displays fastfetch found.
    if !displays.is_empty() {
        snapshot.choices.insert(field, displays);
    }
    let Some(displays) = snapshot.choices.get_mut(&field) else { return };
    label(displays);
    if let Some(value) = shown(field, displays, &[]) {
        snapshot.fields.insert(field, value);
    }
}

// The text is both the card value and the picker's key. Give even identical
// monitors distinct labels without exposing serial numbers or device paths.
fn label(displays: &mut [Choice]) {
    let mut seen = Vec::new();
    for display in displays {
        let name = display.name.take().unwrap_or_else(|| "Display".into());
        let n = seen.iter().filter(|s| **s == name).count() + 1;
        let suffix = if n > 1 { format!(" #{n}") } else { String::new() };
        display.text = format!("{name}{suffix}: {}", display.text);
        seen.push(name);
    }
}

fn active_displays() -> Vec<Choice> {
    const FLAGS: u32 = QDC_ONLY_ACTIVE_PATHS;
    // Hotplug between the size and data calls can invalidate both sizes.
    for _ in 0..3 {
        let (mut npaths, mut nmodes) = (0, 0);
        // SAFETY: both counts are writable and the vectors below have exactly
        // the capacities passed to QueryDisplayConfig. No topology is requested.
        if unsafe { GetDisplayConfigBufferSizes(FLAGS, &mut npaths, &mut nmodes) } != ERROR_SUCCESS {
            break;
        }
        if npaths == 0 || nmodes == 0 {
            break;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); npaths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nmodes as usize];
        match unsafe {
            QueryDisplayConfig(FLAGS, &mut npaths, paths.as_mut_ptr(), &mut nmodes, modes.as_mut_ptr(), null_mut())
        } {
            ERROR_INSUFFICIENT_BUFFER => continue,
            ERROR_SUCCESS => (),
            _ => break,
        }
        modes.truncate(nmodes as usize);
        paths.truncate(npaths as usize);
        return from_paths(&paths, &modes, monitor_name);
    }
    Vec::new()
}

fn from_paths(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    name_for: impl Fn(&DISPLAYCONFIG_PATH_TARGET_INFO) -> Option<String>,
) -> Vec<Choice> {
    let mut displays: Vec<_> = paths
        .iter()
        .filter_map(|path| {
            // SAFETY: without QDC_VIRTUAL_MODE_AWARE the whole index is used.
            let index = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
            let mode = modes.get(index as usize)?;
            if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                return None;
            }
            // SAFETY: infoType above selects the sourceMode union member.
            let source = unsafe { mode.Anonymous.sourceMode };
            let secondary = source.position.x != 0 || source.position.y != 0;
            let target = &path.targetInfo;
            let name = name_for(target);
            let is_virtual = target.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL
                || name.as_deref().is_some_and(is_virtual);
            let mut text = format!("{}x{}", source.width, source.height);
            let rate = target.refreshRate;
            if rate.Denominator != 0 && rate.Numerator > rate.Denominator {
                let hz = f64::from(rate.Numerator) / f64::from(rate.Denominator);
                text.push_str(&format!(" @ {} Hz", hz.round()));
            }
            Some((secondary, Choice { text, name, is_virtual, amount: None }))
        })
        .collect();
    displays.sort_by_key(|(secondary, _)| *secondary);
    displays.into_iter().map(|(_, choice)| choice).collect()
}

fn monitor_name(target: &DISPLAYCONFIG_PATH_TARGET_INFO) -> Option<String> {
    let mut info = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    // SAFETY: the header is the first field of the requested repr(C) packet.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut info).cast()) } != 0 {
        return None;
    }
    let buf = &info.monitorFriendlyDeviceName;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let model = String::from_utf16_lossy(&buf[..len]);
    // SAFETY: value reads the raw flags word. Bit 2 marks valid EDID IDs.
    let valid = unsafe { info.flags.Anonymous.value } & 4 != 0;
    let vendor = if valid { u16::from_be(info.edidManufactureId) } else { 0 };
    brand_model(vendor, model.trim())
}

fn brand_model(vendor: u16, model: &str) -> Option<String> {
    // EDID stores three five-bit letters, with A = 1.
    let code = [10, 5, 0].map(|shift| b'@' + ((vendor >> shift) & 31) as u8);
    let brand = match &code {
        b"ACR" => "Acer",
        b"AOC" => "AOC",
        b"APP" => "Apple",
        b"AUS" | b"ACI" => "ASUS",
        b"BNQ" => "BenQ",
        b"DEL" if model.starts_with("AW") || model.to_ascii_lowercase().starts_with("alienware") => "Alienware",
        b"DEL" => "Dell",
        b"GSM" | b"LGD" => "LG",
        b"HWP" | b"HPN" => "HP",
        b"LEN" => "Lenovo",
        b"MSI" => "MSI",
        b"PHL" => "Philips",
        b"SAM" => "Samsung",
        b"SNY" => "Sony",
        b"VSC" => "ViewSonic",
        _ => return (!model.is_empty()).then(|| model.to_owned()),
    };
    if model.is_empty() {
        Some(brand.to_owned())
    } else if model.to_ascii_lowercase().starts_with(&brand.to_ascii_lowercase()) {
        Some(model.to_owned())
    } else {
        Some(format!("{brand} {model}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edid_brand_and_model() {
        assert_eq!(brand_model(0x4c2d, "Odyssey G85SB").as_deref(), Some("Samsung Odyssey G85SB"));
        assert_eq!(brand_model(0x10ac, "AW2725Q").as_deref(), Some("Alienware AW2725Q"));
        assert_eq!(brand_model(0x10ac, "DELL P2419H").as_deref(), Some("DELL P2419H"));
        assert_eq!(brand_model(0x10ac, "").as_deref(), Some("Dell"));
        assert_eq!(brand_model(0, "Panel").as_deref(), Some("Panel"));
        assert_eq!(brand_model(0, ""), None);
    }

    #[test]
    fn cloned_targets_are_individually_selectable() {
        let mut mode = DISPLAYCONFIG_MODE_INFO { infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, ..Default::default() };
        mode.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE { width: 1920, height: 1080, ..Default::default() };
        let mut path = DISPLAYCONFIG_PATH_INFO::default();
        path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: 60000, Denominator: 1001 };
        let mut other = path;
        other.targetInfo.id = 1;
        let mut remote = path;
        remote.targetInfo.id = 2;
        remote.targetInfo.outputTechnology = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL;
        remote.targetInfo.refreshRate.Denominator = 0;
        let displays =
            from_paths(&[path, other, remote], &[mode], |target| (target.id != 2).then(|| "Dell P2419H".to_owned()));
        let mut snapshot = Snapshot::default();
        apply(&mut snapshot, displays);
        let field = Field::Resolution;
        let list = &snapshot.choices[&field];
        assert_eq!(list.len(), 3);
        assert_eq!(snapshot.get(field), Some("Dell P2419H: 1920x1080 @ 60 Hz, Dell P2419H #2: 1920x1080 @ 60 Hz"));
        assert_eq!(shown(field, list, &[list[1].text.clone()]), Some(list[1].text.clone()));
        assert_eq!(shown(field, list, &["1920x1080 @ 60 Hz".into()]).as_deref(), snapshot.get(field));
        assert_eq!(shown(field, list, &["1920x1080".into()]).as_deref(), Some("Display: 1920x1080"));
    }

    #[test]
    fn extended_desktop_uses_each_paths_source_mode_and_target_name() {
        let mut primary =
            DISPLAYCONFIG_MODE_INFO { infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, ..Default::default() };
        primary.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE { width: 3440, height: 1440, ..Default::default() };
        let mut secondary = primary;
        secondary.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE {
            width: 2160,
            height: 3840,
            position: windows_sys::Win32::Foundation::POINTL { x: -2160, y: 0 },
            ..Default::default()
        };
        let mut left = DISPLAYCONFIG_PATH_INFO::default();
        left.sourceInfo.Anonymous.modeInfoIdx = 1;
        left.targetInfo.id = 7;
        let mut invalid = left;
        invalid.sourceInfo.Anonymous.modeInfoIdx = u32::MAX;
        let displays =
            from_paths(&[left, invalid, DISPLAYCONFIG_PATH_INFO::default()], &[primary, secondary], |target| {
                (target.id == 7).then(|| "Alienware AW2725Q".to_owned())
            });
        let (fields, choices) = crate::fastfetch::parse_all(include_str!("../tests/fixtures/windows.json")).unwrap();
        let mut snapshot = Snapshot { fields, choices, ..Default::default() };
        apply(&mut snapshot, displays);
        assert_eq!(snapshot.get(Field::Resolution), Some("Display: 3440x1440, Alienware AW2725Q: 2160x3840"));
    }

    #[test]
    fn keeps_fastfetch_names_when_display_config_is_unavailable() {
        let (fields, choices) = crate::fastfetch::parse_all(include_str!("../tests/fixtures/windows.json")).unwrap();
        let mut snapshot = Snapshot { fields, choices, ..Default::default() };
        apply(&mut snapshot, Vec::new());
        assert_eq!(
            snapshot.get(Field::Resolution),
            Some("DELL S2721DGF: 2560x1440 @ 165 Hz, DELL P2419H: 1920x1080 @ 60 Hz")
        );
    }
}
