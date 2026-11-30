//! Native Settings UI backed by NetworkManager and BlueZ command-line clients.
use super::{error_label, label, set_error};
use std::{
    cell::Cell,
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    thread,
    time::Duration,
};
use vte4::gtk::{self, glib, prelude::*};

#[derive(Clone, Debug)]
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
            Err(format!("{}: {}", self.program, message.trim()))
        }
    }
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

struct Row {
    title: String,
    detail: String,
    actions: Vec<(&'static str, Operation)>,
}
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
        rows.push(Row {
            title: format!(
                "{} · {}",
                if f[1] == "wifi" { "Wi-Fi" } else { "Ethernet" },
                f[0]
            ),
            detail: format!("{} · {}", f[2], f[3]),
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
            title: format!("Saved · {}", f[1]),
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
            "No Wi-Fi adapter detected. Ethernet and saved connections are shown below.".into()
        },
        rows,
        actions,
    })
}
fn bluetooth() -> Result<Snapshot, String> {
    let controllers = bt(&["list"]).run()?;
    if !controllers
        .lines()
        .any(|line| line.trim_start().starts_with("Controller "))
    {
        return Ok(Snapshot {
            status: "No Bluetooth adapter detected.".into(),
            rows: vec![],
            actions: vec![],
        });
    }
    let show = bt(&["show"]).run()?;
    if !show
        .lines()
        .any(|s| s.trim_start().starts_with("Controller "))
    {
        return Ok(Snapshot {
            status: "No Bluetooth adapter detected.".into(),
            rows: vec![],
            actions: vec![],
        });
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
    let status = label("Loading device information…");
    status.add_css_class("dim-label");
    content.append(&status);
    let error = error_label();
    content.append(&error);
    let refresh = gtk::Button::with_label("Refresh");
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    toolbar.append(&refresh);
    content.append(&toolbar);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    list.add_css_class("boxed-list");
    content.append(&list);
    let (tx, rx) = mpsc::channel();
    let busy = Rc::new(Cell::new(false));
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
                    status.set_label("Device service unavailable.");
                    set_error(&error, Some(&reason));
                }
                Ok(snapshot) => {
                    status.set_label(&snapshot.status);
                    let button = |title: &str, op: Operation| {
                        let b = gtk::Button::with_label(title);
                        let busy = busy.clone();
                        let tx = tx.clone();
                        b.connect_clicked(move |_| {
                            start(&busy, &tx, bluetooth_page, Some(op.clone()))
                        });
                        b
                    };
                    for (title, op) in snapshot.actions {
                        bar.append(&button(title, op));
                    }
                    for row in snapshot.rows {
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
                        for (title, op) in row.actions {
                            line.append(&button(title, op));
                        }
                        list.append(&line);
                    }
                }
            }
        }
        if list.is_mapped()
            && !busy.get()
            && status.label().as_str() == "Loading device information…"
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
    fn validates_identifiers() {
        assert!(address("AA:BB:CC:DD:EE:FF"));
        assert!(!address("--help"));
        assert!(uuid("12345678-1234-1234-1234-123456789abc"));
        assert!(!uuid("--help"));
    }
}
