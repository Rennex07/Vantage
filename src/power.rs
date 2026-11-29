use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

pub fn idle_due(last: Instant, now: Instant, minutes: u64) -> bool {
    minutes != 0
        && now.saturating_duration_since(last) >= Duration::from_secs(minutes.saturating_mul(60))
}

pub fn hardware_summary() -> String {
    fn read(path: &Path, key: &str) -> Option<String> {
        let value = fs::read_to_string(path.join(key)).ok()?.trim().to_owned();
        (!value.is_empty()).then_some(value)
    }
    let mut lines = Vec::new();
    for entry in fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = entry.path();
        let kind = read(&path, "type").unwrap_or_default();
        if read(&path, "scope").as_deref() == Some("Device") {
            continue;
        }
        if kind == "Battery" {
            let capacity = read(&path, "capacity")
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|n| *n <= 100);
            let status = read(&path, "status").unwrap_or_else(|| "Unknown status".into());
            lines.push(format!(
                "Battery: {} ({status})",
                capacity.map_or_else(|| "Unknown charge".into(), |n| format!("{n}%"))
            ));
            if let Some(health) = read(&path, "health") {
                lines.push(format!("Battery health status: {health}"));
            }
        } else if let Some(online) = read(&path, "online") {
            lines.push(format!(
                "{kind} power: {}",
                if online == "1" {
                    "Connected"
                } else {
                    "Not connected"
                }
            ));
        }
    }
    if lines.is_empty() {
        lines.push("No system battery or power supply reported.".into());
    }
    let mut backlights = 0;
    for entry in fs::read_dir("/sys/class/backlight")
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = entry.path();
        let current = read(&path, "actual_brightness")
            .or_else(|| read(&path, "brightness"))
            .and_then(|s| s.parse::<u64>().ok());
        let max = read(&path, "max_brightness")
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|n| *n > 0);
        if let (Some(current), Some(max)) = (current, max) {
            backlights += 1;
            lines.push(format!(
                "Backlight {}: {:.0}%",
                entry.file_name().to_string_lossy(),
                (current.min(max) as f64 / max as f64) * 100.0
            ));
        }
    }
    if backlights == 0 {
        lines.push("No hardware backlight exposed by Linux.".into());
    }
    lines.join("\n")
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
}
