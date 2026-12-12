use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

pub fn idle_due(last: Instant, now: Instant, minutes: u64) -> bool {
    minutes != 0
        && now.saturating_duration_since(last) >= Duration::from_secs(minutes.saturating_mul(60))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub capacity: Option<u8>,
    pub status: String,
    pub health: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerStatus {
    pub batteries: Vec<Battery>,
    /// Whether an AC adapter is connected, when the system reports one.
    pub plugged_in: Option<bool>,
}

pub fn power_status() -> PowerStatus {
    power_status_in(Path::new("/sys/class/power_supply"))
}

fn power_status_in(root: &Path) -> PowerStatus {
    fn read(path: &Path, key: &str) -> Option<String> {
        let value = fs::read_to_string(path.join(key)).ok()?.trim().to_owned();
        (!value.is_empty()).then_some(value)
    }
    let mut entries: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    let mut status = PowerStatus::default();
    for path in entries {
        // Peripheral batteries, such as a wireless mouse, report a device scope.
        if read(&path, "scope").as_deref() == Some("Device") {
            continue;
        }
        if read(&path, "type").as_deref() == Some("Battery") {
            status.batteries.push(Battery {
                capacity: read(&path, "capacity")
                    .and_then(|value| value.parse::<u8>().ok())
                    .filter(|value| *value <= 100),
                status: read(&path, "status").unwrap_or_default(),
                health: read(&path, "health"),
            });
        } else if let Some(online) = read(&path, "online") {
            status.plugged_in = Some(status.plugged_in.unwrap_or(false) || online == "1");
        }
    }
    status
}

/// Plain-language battery state, such as "72% · Charging".
pub fn battery_text(battery: &Battery, plugged_in: Option<bool>) -> String {
    let state = match battery.status.as_str() {
        "Charging" => "Charging",
        "Discharging" => "On battery",
        "Full" => "Fully charged",
        "Not charging" => "Plugged in, not charging",
        _ if plugged_in == Some(true) => "Plugged in",
        _ if plugged_in == Some(false) => "On battery",
        _ => "",
    };
    match (battery.capacity, state.is_empty()) {
        (Some(level), false) => format!("{level}% · {state}"),
        (Some(level), true) => format!("{level}%"),
        (None, false) => state.to_owned(),
        (None, true) => "Charge level unknown".to_owned(),
    }
}

/// A battery condition worth mentioning; healthy or unknown batteries return `None`.
pub fn battery_warning(battery: &Battery) -> Option<String> {
    let health = battery.health.as_deref()?;
    (!matches!(health, "Good" | "Unknown")).then(|| format!("Battery condition: {health}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_timeout_is_opt_in_and_counts_from_last_activity() {
        let now = Instant::now();
        assert!(!idle_due(now, now + Duration::from_secs(600), 0));
        assert!(!idle_due(now, now + Duration::from_secs(59), 1));
        assert!(idle_due(now, now + Duration::from_secs(60), 1));
        assert!(!idle_due(
            now + Duration::from_secs(58),
            now + Duration::from_secs(60),
            1
        ));
    }

    #[test]
    fn battery_text_reads_naturally() {
        let battery = |capacity, status: &str| Battery {
            capacity,
            status: status.into(),
            health: None,
        };
        assert_eq!(
            battery_text(&battery(Some(72), "Charging"), Some(true)),
            "72% · Charging"
        );
        assert_eq!(
            battery_text(&battery(Some(45), "Discharging"), None),
            "45% · On battery"
        );
        assert_eq!(
            battery_text(&battery(Some(100), "Full"), Some(true)),
            "100% · Fully charged"
        );
        assert_eq!(
            battery_text(&battery(Some(80), "Unknown"), Some(true)),
            "80% · Plugged in"
        );
        assert_eq!(
            battery_text(&battery(None, ""), None),
            "Charge level unknown"
        );
        let worn = Battery {
            health: Some("Dead".into()),
            ..battery(Some(5), "Discharging")
        };
        assert_eq!(
            battery_warning(&worn).as_deref(),
            Some("Battery condition: Dead")
        );
        assert_eq!(battery_warning(&battery(Some(5), "Full")), None);
    }

    #[test]
    fn power_status_ignores_device_batteries() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let write = |name: &str, entries: &[(&str, &str)]| -> std::io::Result<()> {
            let dir = root.path().join(name);
            fs::create_dir(&dir)?;
            for (key, value) in entries {
                fs::write(dir.join(key), format!("{value}\n"))?;
            }
            Ok(())
        };
        write("AC", &[("type", "Mains"), ("online", "1")])?;
        write(
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "64"),
                ("status", "Charging"),
            ],
        )?;
        write(
            "hidpp_battery_0",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "20")],
        )?;
        let status = power_status_in(root.path());
        assert_eq!(status.plugged_in, Some(true));
        assert_eq!(status.batteries.len(), 1);
        assert_eq!(status.batteries[0].capacity, Some(64));
        assert_eq!(
            power_status_in(&root.path().join("missing")),
            PowerStatus::default()
        );
        Ok(())
    }
}
