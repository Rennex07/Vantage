//! Native Settings UI backed by NetworkManager and BlueZ command-line clients.
use super::{error_label, label, set_error};
use std::{
    cell::Cell,
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use vte4::gtk::{self, glib, prelude::*};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Operation {
    program: &'static str,
    args: Vec<String>,
}
impl Operation {
    fn new(program: &'static str, args: &[&str]) -> Self {
        Self {
            program,
            args: args.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
    fn run(&self) -> Result<String, String> {
        let output = Command::new(self.program)
            .args(&self.args)
            .env("LC_ALL", "C")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", self.program))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            let message = if error.trim().is_empty() {
                String::from_utf8_lossy(&output.stdout).into_owned()
            } else {
                error.into_owned()
            };
            Err(command_failure(
                self.program,
                output.status.code(),
                &message,
            ))
        }
    }
}
fn command_failure(program: &str, code: Option<i32>, message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        let status = code.map_or_else(|| "terminated".to_owned(), |n| format!("exit status {n}"));
        format!(
            "{program} returned no diagnostic ({status}). Check service and adapter availability."
        )
    } else {
        format!("{program}: {message}")
    }
}

fn device_detail(state: &str, profile: &str) -> String {
    match state {
        "unmanaged" => {
            "Unmanaged by NetworkManager; may be configured by another network service.".into()
        }
        "unavailable" => "Unavailable; check adapter, cable or radio state.".into(),
        "disconnected" => "Disconnected".into(),
        _ if profile.is_empty() || profile == "--" => state.to_owned(),
        _ => format!("{state} · {profile}"),
    }
}

fn interface_addresses(output: &str) -> String {
    output
        .lines()
        .flat_map(|line| line.split_whitespace().skip(2))
        .filter_map(|field| {
            let (address, prefix) = field.split_once('/')?;
            let ip = address.parse::<std::net::IpAddr>().ok()?;
            let bits = prefix.parse::<u8>().ok()?;
            if bits > if ip.is_ipv4() { 32 } else { 128 } {
                return None;
            }
            Some(field)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn nm(args: &[&str]) -> Operation {
    let mut all = vec!["--wait", "15"];
    all.extend_from_slice(args);
    Operation::new("nmcli", &all)
}
fn bt(args: &[&str]) -> Operation {
    let mut all = vec!["--timeout", "12"];
    all.extend_from_slice(args);
    Operation::new("bluetoothctl", &all)
}
fn fields(line: &str) -> Vec<String> {
    let mut result = vec![String::new()];
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            result.last_mut().unwrap().push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            result.push(String::new());
        } else {
            result.last_mut().unwrap().push(ch);
        }
    }
    if escaped {
        result.last_mut().unwrap().push('\\');
    }
    result
}
fn address(value: &str) -> bool {
    let parts: Vec<_> = value.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && value.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    section: &'static str,
    title: String,
    detail: String,
    actions: Vec<(&'static str, Operation)>,
}
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    status: String,
    rows: Vec<Row>,
    actions: Vec<(&'static str, Operation)>,
}
fn network() -> Result<Snapshot, String> {
    let radio = nm(&["radio", "wifi"]).run()?;
    let enabled = radio.trim() == "enabled";
    let devices = nm(&[
        "-t",
        "-f",
        "DEVICE,TYPE,STATE,CONNECTION",
        "device",
        "status",
    ])
    .run()?;
    let mut rows = Vec::new();
    let mut wifi = false;
    for line in devices.lines() {
        let f = fields(line);
        if f.len() != 4 || !matches!(f[1].as_str(), "wifi" | "ethernet") {
            continue;
        }
        wifi |= f[1] == "wifi";
        let mut detail = device_detail(&f[2], &f[3]);
        if let Ok(output) = Operation::new("ip", &["-brief", "address", "show", "dev", &f[0]]).run()
        {
            let addresses = interface_addresses(&output);
            if !addresses.is_empty() {
                detail.push_str("\nAddresses: ");
                detail.push_str(&addresses);
            }
        }
        rows.push(Row {
            section: "Network interfaces",
            title: format!(
                "{} · {}",
                if f[1] == "wifi" { "Wi-Fi" } else { "Ethernet" },
                f[0]
            ),
            detail,
            actions: vec![],
        });
    }
    let mut actions = Vec::new();
    if wifi {
        actions.push((
            if enabled {
                "Turn Wi-Fi off"
            } else {
                "Turn Wi-Fi on"
            },
            nm(&["radio", "wifi", if enabled { "off" } else { "on" }]),
        ));
        if enabled {
            actions.push(("Scan for networks", nm(&["device", "wifi", "rescan"])));
            let aps = nm(&[
                "-t",
                "-f",
                "IN-USE,BSSID,SSID,SIGNAL,SECURITY",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ])
            .run()?;
            for line in aps.lines() {
                let f = fields(line);
                if f.len() != 5 || !address(&f[1]) || f[2].is_empty() {
                    continue;
                }
                let connected = f[0] == "*";
                let open = f[4].is_empty() || f[4] == "--";
                rows.push(Row {
                    section: "Available Wi-Fi networks",
                    title: f[2].clone(),
                    detail: format!(
                        "{}% signal · {}{}",
                        f[3],
                        if open { "Open" } else { &f[4] },
                        if connected { " · Connected" } else { "" }
                    ),
                    actions: if connected || !open {
                        vec![]
                    } else {
                        vec![("Connect", nm(&["device", "wifi", "connect", &f[1]]))]
                    },
                });
            }
        }
    }
    let profiles = nm(&["-t", "-f", "UUID,NAME,TYPE,DEVICE", "connection", "show"]).run()?;
    for line in profiles.lines() {
        let f = fields(line);
        if f.len() != 4
            || !uuid(&f[0])
            || !matches!(
                f[2].as_str(),
                "802-11-wireless" | "802-3-ethernet" | "wifi" | "ethernet"
            )
        {
            continue;
        }
        let active = !f[3].is_empty() && f[3] != "--";
        rows.push(Row {
            section: "Saved connections",
            title: f[1].clone(),
            detail: if active {
                format!("Active on {}", f[3])
            } else {
                "Not connected".into()
            },
            actions: vec![(
                if active { "Disconnect" } else { "Connect" },
                nm(&[
                    "connection",
                    if active { "down" } else { "up" },
                    "uuid",
                    &f[0],
                ]),
            )],
        });
    }
    Ok(Snapshot {
        status: if wifi {
            format!(
                "Wi-Fi {}. Select a saved connection or an open network. New protected networks are not supported yet.",
                if enabled { "enabled" } else { "disabled" }
            )
        } else {
            "No Wi-Fi adapter is exposed to this system. Virtual machines commonly present Ethernet instead of the host Wi-Fi radio.".into()
        },
        rows,
        actions,
    })
}
fn kernel_bluetooth_controller(path: &std::path::Path) -> std::io::Result<bool> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let name = entry?.file_name();
        if name
            .to_str()
            .and_then(|name| name.strip_prefix("hci"))
            .is_some_and(|index| {
                !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
            })
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn no_bluetooth_controller() -> Snapshot {
    Snapshot {
        status: "No Bluetooth adapter detected. Connect an adapter or pass one through to the virtual machine.".into(),
        rows: vec![],
        actions: vec![],
    }
}

fn bluetooth() -> Result<Snapshot, String> {
    // BlueZ can skip startup on a system with no controller. Avoid waiting for
    // bluetoothctl to time out, while still querying BlueZ if sysfs can't be read.
    if matches!(
        kernel_bluetooth_controller(std::path::Path::new("/sys/class/bluetooth")),
        Ok(false)
    ) {
        return Ok(no_bluetooth_controller());
    }
    let controllers = bt(&["list"]).run()?;
    if !controllers
        .lines()
        .any(|line| line.trim_start().starts_with("Controller "))
    {
        return Ok(no_bluetooth_controller());
    }
    let show = bt(&["show"]).run()?;
    if !show
        .lines()
        .any(|s| s.trim_start().starts_with("Controller "))
    {
        return Ok(no_bluetooth_controller());
    }
    let powered = show.lines().any(|s| s.trim() == "Powered: yes");
    let mut actions = vec![(
        if powered {
            "Turn Bluetooth off"
        } else {
            "Turn Bluetooth on"
        },
        bt(&["power", if powered { "off" } else { "on" }]),
    )];
    let mut rows = Vec::new();
    if powered {
        actions.push(("Discover devices", bt(&["scan", "on"])));
        let paired = bt(&["devices", "Paired"]).run()?;
        let connected = bt(&["devices", "Connected"]).run()?;
        let devices = bt(&["devices"]).run()?;
        for line in devices.lines() {
            let Some(rest) = line.strip_prefix("Device ") else {
                continue;
            };
            let Some((mac, name)) = rest.split_once(' ') else {
                continue;
            };
            if !address(mac) {
                continue;
            }
            let listed = |s: &str| {
                s.lines().any(|l| {
                    l.strip_prefix("Device ")
                        .and_then(|r| r.split_once(' '))
                        .is_some_and(|(a, _)| a == mac)
                })
            };
            let is_paired = listed(&paired);
            let is_connected = listed(&connected);
            rows.push(Row {
                section: "Bluetooth devices",
                title: name.into(),
                detail: if is_connected {
                    "Connected"
                } else if is_paired {
                    "Paired"
                } else {
                    "Not paired"
                }
                .into(),
                actions: if is_paired {
                    vec![(
                        if is_connected {
                            "Disconnect"
                        } else {
                            "Connect"
                        },
                        bt(&[
                            if is_connected {
                                "disconnect"
                            } else {
                                "connect"
                            },
                            mac,
                        ]),
                    )]
                } else {
                    vec![]
                },
            });
        }
    }
    Ok(Snapshot {
        status: if powered {
            "Bluetooth enabled. Pairing new devices is not supported yet.".into()
        } else {
            "Bluetooth disabled.".into()
        },
        rows,
        actions,
    })
}

type Reply = (Result<Snapshot, String>, Option<String>);
fn start(
    busy: &Rc<Cell<bool>>,
    tx: &mpsc::Sender<Reply>,
    bluetooth_page: bool,
    operation: Option<Operation>,
) {
    if busy.replace(true) {
        return;
    }
    let tx = tx.clone();
    thread::spawn(move || {
        let error = operation.and_then(|op| op.run().err());
        let result = if bluetooth_page {
            bluetooth()
        } else {
            network()
        };
        let _ = tx.send((result, error));
    });
}
pub(super) fn page(bluetooth_page: bool) -> gtk::Box {
    let content = super::page(if bluetooth_page {
        "Bluetooth"
    } else {
        "Network & Wi-Fi"
    });
    let devices = super::section(&content, "Devices");
    let status = label("Loading device information…");
    status.add_css_class("dim-label");
    devices.append(&status);
    let error = error_label();
    devices.append(&error);
    let refresh = gtk::Button::with_label("Refresh");
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    toolbar.append(&refresh);
    devices.append(&toolbar);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    list.add_css_class("boxed-list");
    content.append(&list);
    let (tx, rx) = mpsc::channel();
    let busy = Rc::new(Cell::new(false));
    let mut last_refresh = Instant::now();
    let mut previous_snapshot: Option<Snapshot> = None;
    refresh.connect_clicked({
        let busy = busy.clone();
        let tx = tx.clone();
        move |_| start(&busy, &tx, bluetooth_page, None)
    });
    let (weak_list, weak_bar, weak_status, weak_error, weak_refresh) = (
        list.downgrade(),
        toolbar.downgrade(),
        status.downgrade(),
        error.downgrade(),
        refresh.downgrade(),
    );
    glib::timeout_add_local(Duration::from_millis(150), move || {
        let (Some(list), Some(bar), Some(status), Some(error), Some(refresh)) = (
            weak_list.upgrade(),
            weak_bar.upgrade(),
            weak_status.upgrade(),
            weak_error.upgrade(),
            weak_refresh.upgrade(),
        ) else {
            return glib::ControlFlow::Break;
        };
        if let Ok((result, action_error)) = rx.try_recv() {
            busy.set(false);
            last_refresh = Instant::now();
            if let (Ok(snapshot), Some(previous)) = (&result, &previous_snapshot)
                && snapshot == previous
                && action_error.is_none()
            {
                status.set_label(&snapshot.status);
                set_error(&error, None);
                bar.set_sensitive(true);
                list.set_sensitive(true);
                return glib::ControlFlow::Continue;
            }
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            while let Some(child) = bar.last_child() {
                if child == refresh.clone().upcast::<gtk::Widget>() {
                    break;
                }
                bar.remove(&child);
            }
            set_error(&error, action_error.as_deref());
            match result {
                Err(reason) => {
                    previous_snapshot = None;
                    status.set_label("Unable to read device status.");
                    set_error(&error, Some(&reason));
                }
                Ok(snapshot) => {
                    status.set_label(&snapshot.status);
                    let button = |title: &str, op: Operation| {
                        let b = gtk::Button::with_label(title);
                        let busy = busy.clone();
                        let tx = tx.clone();
                        let status = status.clone();
                        b.connect_clicked(move |_| {
                            if !busy.get() {
                                status.set_label("Applying change…");
                                start(&busy, &tx, bluetooth_page, Some(op.clone()));
                            }
                        });
                        b
                    };
                    let mut section = "";
                    for (title, op) in &snapshot.actions {
                        bar.append(&button(title, op.clone()));
                    }
                    for row in &snapshot.rows {
                        if section != row.section {
                            section = row.section;
                            let heading = label(section);
                            heading.add_css_class("title-4");
                            heading.set_margin_top(10);
                            heading.set_margin_start(12);
                            list.append(&heading);
                        }
                        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                        line.add_css_class("settings-row");
                        let labels = gtk::Box::new(gtk::Orientation::Vertical, 4);
                        labels.set_hexpand(true);
                        let title = label(&row.title);
                        title.add_css_class("heading");
                        labels.append(&title);
                        let detail = label(&row.detail);
                        detail.add_css_class("dim-label");
                        labels.append(&detail);
                        line.append(&labels);
                        for (title, op) in &row.actions {
                            line.append(&button(title, op.clone()));
                        }
                        list.append(&line);
                    }
                    previous_snapshot = Some(snapshot);
                }
            }
        }
        if list.is_mapped()
            && !busy.get()
            && (status.label().as_str() == "Loading device information…"
                || last_refresh.elapsed() >= Duration::from_secs(5))
        {
            start(&busy, &tx, bluetooth_page, None);
        }
        bar.set_sensitive(!busy.get());
        list.set_sensitive(!busy.get());
        glib::ControlFlow::Continue
    });
    content
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_nmcli_escaped_fields() {
        assert_eq!(
            fields(r"*:AA\:BB\:CC\:DD\:EE\:FF:Cafe\: WiFi:80:WPA2"),
            ["*", "AA:BB:CC:DD:EE:FF", "Cafe: WiFi", "80", "WPA2"]
        );
    }
    #[test]
    fn empty_command_failures_are_explained() {
        let message = command_failure("bluetoothctl", Some(1), "");
        assert!(message.contains("exit status 1"));
        assert!(message.contains("no diagnostic"));
        assert_eq!(command_failure("nmcli", Some(2), "denied"), "nmcli: denied");
    }
    #[test]
    fn unmanaged_state_is_not_misreported_as_disconnected() {
        assert!(device_detail("unmanaged", "--").contains("NetworkManager"));
        assert_eq!(device_detail("connected", "Wired"), "connected · Wired");
        assert_eq!(device_detail("disconnected", "--"), "Disconnected");
    }
    #[test]
    fn reads_interface_addresses_without_assuming_network_manager_ownership() {
        assert_eq!(
            interface_addresses("enp0s3 UP 10.0.2.15/24 fe80::1/64\n"),
            "10.0.2.15/24, fe80::1/64"
        );
        assert_eq!(interface_addresses("eth0 DOWN\n"), "");
        assert_eq!(interface_addresses("eth0 UP malformed/24 10.0.0.1/99"), "");
    }
    #[test]
    fn detects_kernel_bluetooth_controllers() -> std::io::Result<()> {
        let sysfs = tempfile::tempdir()?;
        assert!(!kernel_bluetooth_controller(&sysfs.path().join("absent"))?);
        assert!(!kernel_bluetooth_controller(sysfs.path())?);
        std::fs::create_dir(sysfs.path().join("hci0:1"))?;
        assert!(!kernel_bluetooth_controller(sysfs.path())?);
        std::fs::create_dir(sysfs.path().join("hci12"))?;
        assert!(kernel_bluetooth_controller(sysfs.path())?);
        Ok(())
    }

    #[test]
    fn validates_identifiers() {
        assert!(address("AA:BB:CC:DD:EE:FF"));
        assert!(!address("--help"));
        assert!(uuid("12345678-1234-1234-1234-123456789abc"));
        assert!(!uuid("--help"));
    }
}
