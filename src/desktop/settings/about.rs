use std::{fs, path::Path, process::Command};

use vte4::gtk::{self, gio, glib, prelude::*};

use super::widgets;

#[derive(Default)]
struct SystemInfo {
    package: Option<String>,
    system: Option<String>,
    kernel: Option<String>,
    processor: Option<String>,
    memory: Option<String>,
    graphics: Vec<String>,
}

fn os_name(os_release: &str) -> Option<String> {
    let field = |key: &str| {
        os_release.lines().find_map(|line| {
            let value = line.strip_prefix(key)?.strip_prefix('=')?;
            let value = value.trim().trim_matches('"').trim_matches('\'');
            (!value.is_empty()).then(|| value.to_owned())
        })
    };
    field("PRETTY_NAME").or_else(|| field("NAME"))
}

fn processor(cpuinfo: &str) -> Option<String> {
    let model = cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        matches!(key.trim(), "model name" | "Model" | "Hardware")
            .then(|| value.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|value| !value.is_empty())
    })?;
    let threads = cpuinfo
        .lines()
        .filter(|line| {
            line.split(':')
                .next()
                .is_some_and(|key| key.trim() == "processor")
        })
        .count();
    Some(if threads > 1 {
        format!("{model} × {threads}")
    } else {
        model
    })
}

fn memory(meminfo: &str) -> Option<String> {
    let kib: u64 = meminfo.lines().find_map(|line| {
        line.strip_prefix("MemTotal:")?
            .trim()
            .strip_suffix("kB")?
            .trim()
            .parse()
            .ok()
    })?;
    Some(format!("{:.1} GB", kib as f64 / (1024.0 * 1024.0)))
}

fn gpu_vendor(id: &str) -> Option<&'static str> {
    Some(match id.trim().to_ascii_lowercase().as_str() {
        "0x8086" => "Intel",
        "0x1002" => "AMD",
        "0x10de" => "NVIDIA",
        "0x15ad" => "VMware virtual graphics",
        "0x80ee" => "VirtualBox virtual graphics",
        "0x1af4" => "Virtio virtual graphics",
        "0x1234" => "QEMU virtual graphics",
        _ => return None,
    })
}

fn graphics(root: &Path) -> Vec<String> {
    let mut cards: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("card"))
                .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    cards.sort();
    cards
        .into_iter()
        .filter_map(|card| {
            let device = card.join("device");
            let driver = fs::read_link(device.join("driver")).ok().and_then(|link| {
                link.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            });
            let vendor = fs::read_to_string(device.join("vendor"))
                .ok()
                .and_then(|id| gpu_vendor(&id));
            match (vendor, driver) {
                (Some(vendor), Some(driver)) => Some(format!("{vendor} ({driver} driver)")),
                (Some(vendor), None) => Some(vendor.to_owned()),
                (None, Some(driver)) => Some(format!("{driver} driver")),
                (None, None) => None,
            }
        })
        .collect()
}

fn read_info() -> SystemInfo {
    let read = |path: &str| fs::read_to_string(path).ok();
    let package = Command::new("dpkg-query")
        .args(["-W", "-f=${Version}", "vantage"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|version| !version.is_empty());
    SystemInfo {
        package,
        system: read("/etc/os-release").and_then(|text| os_name(&text)),
        kernel: read("/proc/sys/kernel/osrelease").map(|text| text.trim().to_owned()),
        processor: read("/proc/cpuinfo").and_then(|text| processor(&text)),
        memory: read("/proc/meminfo").and_then(|text| memory(&text)),
        graphics: graphics(Path::new("/sys/class/drm")),
    }
}

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("About");
    let software = widgets::group(&content, Some("Software"));
    let version = widgets::row(&software, "Vantage", Some(env!("CARGO_PKG_VERSION")));
    let system = widgets::row(&software, "Operating system", Some("…"));
    let kernel = widgets::row(&software, "Linux kernel", Some("…"));
    let hardware = widgets::group(&content, Some("Hardware"));
    widgets::row(&hardware, "Device name", Some(glib::host_name().as_str()));
    let processor_row = widgets::row(&hardware, "Processor", Some("…"));
    let memory_row = widgets::row(&hardware, "Memory", Some("…"));
    let graphics_row = widgets::row(&hardware, "Graphics", Some("…"));
    for row in [
        &version,
        &system,
        &kernel,
        &processor_row,
        &memory_row,
        &graphics_row,
    ] {
        row.subtitle.set_selectable(true);
        row.subtitle.set_focusable(false);
    }
    glib::spawn_future_local(async move {
        let info = gio::spawn_blocking(read_info).await.unwrap_or_default();
        let unknown = || "Unknown".to_owned();
        if let Some(package) = info.package
            && package != env!("CARGO_PKG_VERSION")
        {
            version.set_subtitle(&format!(
                "{} (package {package})",
                env!("CARGO_PKG_VERSION")
            ));
        }
        system.set_subtitle(&info.system.unwrap_or_else(unknown));
        kernel.set_subtitle(&info.kernel.unwrap_or_else(unknown));
        processor_row.set_subtitle(&info.processor.unwrap_or_else(unknown));
        memory_row.set_subtitle(&info.memory.unwrap_or_else(unknown));
        graphics_row.set_subtitle(&if info.graphics.is_empty() {
            unknown()
        } else {
            info.graphics.join("\n")
        });
    });
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_details_are_summarized() {
        assert_eq!(
            os_name("NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\n")
                .as_deref(),
            Some("Debian GNU/Linux 13 (trixie)")
        );
        assert_eq!(os_name("NAME=Debian\n").as_deref(), Some("Debian"));
        let cpuinfo = "processor\t: 0\nmodel name\t: Intel(R) Core(TM)   i5-8250U\n\nprocessor\t: 1\nmodel name\t: Intel(R) Core(TM)   i5-8250U\n";
        assert_eq!(
            processor(cpuinfo).as_deref(),
            Some("Intel(R) Core(TM) i5-8250U × 2")
        );
        assert_eq!(
            memory("MemTotal:        8040212 kB\nMemFree: 1 kB\n").as_deref(),
            Some("7.7 GB")
        );
        assert_eq!(gpu_vendor("0x8086\n"), Some("Intel"));
        assert_eq!(gpu_vendor("0xffff"), None);
    }
}
