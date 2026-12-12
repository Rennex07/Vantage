//! Native Settings UI backed by NetworkManager and BlueZ.
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::Read,
    process::{Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

use vte4::gtk::{self, gio, glib, prelude::*};

use super::widgets::{self, Row};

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
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    format!("{} is not installed.", package(self.program))
                } else {
                    format!("Could not start {}.", self.program)
                }
            })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        // bluetoothctl reports some failures on stdout with a zero exit status.
        let failed_quietly = self.program == "bluetoothctl"
            && stdout
                .lines()
                .any(|line| line.trim_start().starts_with("Failed to"));
        if output.status.success() && !failed_quietly {
            Ok(stdout)
        } else {
            let error = String::from_utf8_lossy(&output.stderr);
            let message = if error.trim().is_empty() {
                stdout
            } else {
                error.into_owned()
            };
            Err(friendly_error(self.program, &message))
        }
    }
}

fn package(program: &str) -> &'static str {
    match program {
        "nmcli" => "NetworkManager",
        "bluetoothctl" => "BlueZ",
        "blueman-manager" => "Bluetooth Manager (blueman)",
        _ => "A required tool",
    }
}

fn friendly_error(program: &str, message: &str) -> String {
    const RULES: [(&[&str], &str); 16] = [
        (
            &[
                "Secrets were required",
                "secrets were required",
                "802-1x supplicant",
                "(7)",
            ],
            "The password was not accepted. Check it and try again.",
        ),
        (
            &["psk: property is invalid", "psk: invalid"],
            "Wi-Fi passwords have 8 to 63 characters.",
        ),
        (
            &["No network with SSID", "No network with BSSID"],
            "The network is out of range.",
        ),
        (
            &[
                "Insufficient privileges",
                "not authorized",
                "PermissionDenied",
                "Not authorized",
            ],
            "You don't have permission to change this setting.",
        ),
        (
            &["NetworkManager is not running", "Could not create NMClient"],
            "The network service isn't running.",
        ),
        (&["No Wi-Fi device found"], "No Wi-Fi adapter is available."),
        (
            &["IP configuration could not be reserved"],
            "Joined the network, but it didn't provide an address.",
        ),
        (
            &["Unknown connection", "unknown connection"],
            "That saved network no longer exists.",
        ),
        (
            &["Timeout", "timed out", "timeout expired"],
            "The connection didn't finish in time. Try again closer to the router or device.",
        ),
        (
            &[
                "AuthenticationFailed",
                "AuthenticationRejected",
                "AuthenticationCanceled",
            ],
            "Pairing failed. Put the device in pairing mode and try again.",
        ),
        (
            &["No default controller"],
            "No Bluetooth adapter is available.",
        ),
        (
            &["InProgress"],
            "Another Bluetooth action is still running. Try again shortly.",
        ),
        (&["NotReady"], "Bluetooth is turned off."),
        (&["not available"], "The device is no longer nearby."),
        (&["AlreadyExists"], "The device is already paired."),
        (
            &[
                "org.bluez.Error.Failed",
                "Failed to connect",
                "page-timeout",
                "ConnectionAttemptFailed",
            ],
            "Could not reach the device. Make sure it's turned on and nearby.",
        ),
    ];
    let message = message.trim();
    if let Some((_, text)) = RULES
        .iter()
        .find(|(needles, _)| needles.iter().any(|needle| message.contains(needle)))
    {
        return (*text).to_owned();
    }
    let source = if program == "bluetoothctl" {
        "Bluetooth"
    } else {
        "The network service"
    };
    let detail = message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_start_matches("Error: "))
        .unwrap_or_default();
    if detail.is_empty() {
        format!("{source} didn't complete the change.")
    } else {
        format!("{source} didn't complete the change: {detail}")
    }
}

fn nm_wait(seconds: &str, args: &[&str]) -> Operation {
    let mut all = vec!["--wait", seconds];
    all.extend_from_slice(args);
    Operation::new("nmcli", &all)
}

fn nm(args: &[&str]) -> Operation {
    nm_wait("15", args)
}

fn bt_wait(seconds: &str, args: &[&str]) -> Operation {
    let mut all = vec!["--timeout", seconds];
    all.extend_from_slice(args);
    Operation::new("bluetoothctl", &all)
}

fn bt(args: &[&str]) -> Operation {
    bt_wait("12", args)
}

fn fields(line: &str) -> Vec<String> {
    let mut result = vec![String::new()];
    let mut escaped = false;
    for ch in line.chars() {
        let last = result.last_mut().expect("fields always has one entry");
        if escaped {
            last.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            result.push(String::new());
        } else {
            last.push(ch);
        }
    }
    if escaped && let Some(last) = result.last_mut() {
        last.push('\\');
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

fn device_detail(state: &str, profile: &str) -> String {
    let state = match state {
        "unmanaged" => return "Managed by another network service.".into(),
        "unavailable" => return "Unavailable. Check the adapter, cable or radio switch.".into(),
        "disconnected" => return "Disconnected".into(),
        "connected" => "Connected",
        state if state.starts_with("connecting") => "Connecting…",
        state => state,
    };
    if profile.is_empty() || profile == "--" {
        state.to_owned()
    } else {
        format!("{state} · {profile}")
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Security {
    Open,
    Personal { sae: bool },
    Unsupported,
}

fn security_kind(security: &str) -> Security {
    let security = security.trim();
    if security.is_empty() || security == "--" || security == "OWE" {
        Security::Open
    } else if security.contains("802.1X") || security.contains("WEP") {
        Security::Unsupported
    } else {
        let sae =
            security.contains("WPA3") && !security.contains("WPA2") && !security.contains("WPA1");
        Security::Personal { sae }
    }
}

fn signal_label(signal: u8) -> &'static str {
    match signal {
        75.. => "Excellent signal",
        50..=74 => "Good signal",
        25..=49 => "Fair signal",
        _ => "Weak signal",
    }
}

fn signal_level(signal: u8) -> u8 {
    signal.min(100) / 25
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccessPoint {
    ssid: String,
    bssid: String,
    signal: u8,
    security: String,
    connected: bool,
    device: String,
}

/// One entry per network name, strongest first in coarse bands so small signal changes keep the order.
fn access_points(output: &str) -> Vec<AccessPoint> {
    let mut networks: Vec<AccessPoint> = Vec::new();
    for line in output.lines() {
        let f = fields(line);
        if f.len() != 6 || !address(&f[1]) || f[2].is_empty() {
            continue;
        }
        let point = AccessPoint {
            ssid: f[2].clone(),
            bssid: f[1].clone(),
            signal: f[3].parse().unwrap_or(0),
            security: f[4].clone(),
            connected: f[0] == "*",
            device: f[5].clone(),
        };
        match networks.iter_mut().find(|known| known.ssid == point.ssid) {
            Some(known) => {
                let connected = known.connected || point.connected;
                if point.connected || (!known.connected && point.signal > known.signal) {
                    *known = point;
                }
                known.connected = connected;
            }
            None => networks.push(point),
        }
    }
    networks.sort_by_key(|point| {
        (
            !point.connected,
            std::cmp::Reverse(signal_level(point.signal)),
            point.ssid.to_lowercase(),
        )
    });
    networks
}

fn valid_password(password: &str) -> bool {
    (8..=63).contains(&password.len()) && password.bytes().all(|b| (0x20..=0x7e).contains(&b))
        || password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit())
}

fn new_uuid() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|_| "Could not create a network profile.".to_owned())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Adds a protected Wi-Fi profile over D-Bus so the password never appears in a process list.
fn add_wifi_profile(
    ssid: &str,
    device: &str,
    sae: bool,
    password: &str,
    id: &str,
) -> Result<(), String> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .map_err(|_| "The network service isn't running.".to_owned())?;
    let section = |entries: Vec<(&str, glib::Variant)>| -> HashMap<String, glib::Variant> {
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    };
    let mut connection = vec![
        ("id", ssid.to_variant()),
        ("uuid", id.to_variant()),
        ("type", "802-11-wireless".to_variant()),
    ];
    if !device.is_empty() && device != "--" {
        connection.push(("interface-name", device.to_variant()));
    }
    let settings: HashMap<String, HashMap<String, glib::Variant>> = HashMap::from([
        ("connection".to_owned(), section(connection)),
        (
            "802-11-wireless".to_owned(),
            section(vec![
                ("ssid", ssid.as_bytes().to_variant()),
                ("mode", "infrastructure".to_variant()),
            ]),
        ),
        (
            "802-11-wireless-security".to_owned(),
            section(vec![
                ("key-mgmt", if sae { "sae" } else { "wpa-psk" }.to_variant()),
                ("psk", password.to_variant()),
            ]),
        ),
        (
            "ipv4".to_owned(),
            section(vec![("method", "auto".to_variant())]),
        ),
        (
            "ipv6".to_owned(),
            section(vec![("method", "auto".to_variant())]),
        ),
    ]);
    bus.call_sync(
        Some("org.freedesktop.NetworkManager"),
        "/org/freedesktop/NetworkManager/Settings",
        "org.freedesktop.NetworkManager.Settings",
        "AddConnection",
        Some(&(settings,).to_variant()),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        120_000,
        gio::Cancellable::NONE,
    )
    .map(|_| ())
    .map_err(|error| friendly_error("nmcli", error.message()))
}

fn connect_protected(ssid: &str, device: &str, sae: bool, password: &str) -> Result<(), String> {
    if !valid_password(password) {
        return Err("Wi-Fi passwords have 8 to 63 characters.".into());
    }
    let id = new_uuid()?;
    add_wifi_profile(ssid, device, sae, password, &id)?;
    if let Err(reason) = nm_wait("45", &["connection", "up", "uuid", &id]).run() {
        // Don't keep a profile with a rejected password; the next attempt asks again.
        let _ = nm(&["connection", "delete", "uuid", &id]).run();
        return Err(reason);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Section {
    Networks,
    Saved,
    Interfaces,
    Devices,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Action {
    Run(Vec<Operation>, &'static str),
    Password {
        ssid: String,
        device: String,
        sae: bool,
    },
    Forget(String, Operation),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    key: String,
    section: Section,
    title: String,
    detail: String,
    actions: Vec<(&'static str, Action)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    /// Radio power; `None` when there is no adapter.
    power: Option<bool>,
    summary: String,
    items: Vec<Item>,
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
    let mut items = Vec::new();
    let mut wifi = false;
    let mut connected_to = None;
    for line in devices.lines() {
        let f = fields(line);
        if f.len() != 4 || !matches!(f[1].as_str(), "wifi" | "ethernet") {
            continue;
        }
        let is_wifi = f[1] == "wifi";
        wifi |= is_wifi;
        if is_wifi && f[2] == "connected" {
            connected_to = Some(f[3].clone());
        }
        let mut detail = device_detail(&f[2], &f[3]);
        if let Ok(output) = Operation::new("ip", &["-brief", "address", "show", "dev", &f[0]]).run()
        {
            let addresses = interface_addresses(&output);
            if !addresses.is_empty() {
                detail.push_str("\nAddresses: ");
                detail.push_str(&addresses);
            }
        }
        items.push(Item {
            key: format!("if:{}", f[0]),
            section: Section::Interfaces,
            title: format!("{} · {}", if is_wifi { "Wi-Fi" } else { "Wired" }, f[0]),
            detail,
            actions: vec![],
        });
    }
    let profiles = nm(&["-t", "-f", "UUID,NAME,TYPE,DEVICE", "connection", "show"]).run()?;
    let mut saved = Vec::new();
    for line in profiles.lines() {
        let f = fields(line);
        let kind = match f.get(2).map(String::as_str) {
            Some("802-11-wireless" | "wifi") => "Wi-Fi",
            Some("802-3-ethernet" | "ethernet") => "Wired",
            _ => continue,
        };
        if f.len() != 4 || !uuid(&f[0]) {
            continue;
        }
        let active = !f[3].is_empty() && f[3] != "--";
        saved.push((f[1].clone(), f[0].clone(), kind == "Wi-Fi"));
        items.push(Item {
            key: format!("con:{}", f[0]),
            section: Section::Saved,
            title: f[1].clone(),
            detail: if active {
                format!("{kind} · Connected on {}", f[3])
            } else {
                format!("{kind} · Not connected")
            },
            actions: vec![
                if active {
                    (
                        "Disconnect",
                        Action::Run(
                            vec![nm(&["connection", "down", "uuid", &f[0]])],
                            "Disconnecting…",
                        ),
                    )
                } else {
                    (
                        "Connect",
                        Action::Run(
                            vec![nm_wait("45", &["connection", "up", "uuid", &f[0]])],
                            "Connecting…",
                        ),
                    )
                },
                (
                    "Forget",
                    Action::Forget(f[1].clone(), nm(&["connection", "delete", "uuid", &f[0]])),
                ),
            ],
        });
    }
    if wifi && enabled {
        let list = nm(&[
            "-t",
            "-f",
            "IN-USE,BSSID,SSID,SIGNAL,SECURITY,DEVICE",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ])
        .run()?;
        for point in access_points(&list) {
            let security = security_kind(&point.security);
            let profile = saved
                .iter()
                .find(|(name, _, is_wifi)| *is_wifi && *name == point.ssid)
                .map(|(_, id, _)| id.clone());
            let mut detail = format!(
                "{} · {}",
                signal_label(point.signal),
                if security == Security::Open {
                    "Open"
                } else {
                    "Secured"
                }
            );
            let actions = if point.connected {
                detail = format!("Connected · {detail}");
                vec![(
                    "Disconnect",
                    Action::Run(
                        vec![nm(&["device", "disconnect", &point.device])],
                        "Disconnecting…",
                    ),
                )]
            } else if let Some(id) = profile {
                vec![(
                    "Connect",
                    Action::Run(
                        vec![nm_wait("45", &["connection", "up", "uuid", &id])],
                        "Connecting…",
                    ),
                )]
            } else {
                match security {
                    Security::Open => vec![(
                        "Connect",
                        Action::Run(
                            vec![nm_wait("45", &["device", "wifi", "connect", &point.bssid])],
                            "Connecting…",
                        ),
                    )],
                    Security::Personal { sae } => vec![(
                        "Connect…",
                        Action::Password {
                            ssid: point.ssid.clone(),
                            device: point.device.clone(),
                            sae,
                        },
                    )],
                    Security::Unsupported => {
                        detail.push_str(" · Needs a sign-in method that isn't supported here");
                        vec![]
                    }
                }
            };
            items.push(Item {
                key: format!("ap:{}", point.ssid),
                section: Section::Networks,
                title: point.ssid,
                detail,
                actions,
            });
        }
    }
    let summary = match (wifi, enabled, connected_to) {
        (false, _, _) => "No Wi-Fi adapter found".to_owned(),
        (true, false, _) => "Off".to_owned(),
        (true, true, Some(name)) => format!("Connected to {name}"),
        (true, true, None) => "On, not connected".to_owned(),
    };
    Ok(Snapshot {
        power: wifi.then_some(enabled),
        summary,
        items,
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
        power: None,
        summary: "No Bluetooth adapter found".into(),
        items: vec![],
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
    let powered = show.lines().any(|s| s.trim() == "Powered: yes");
    let mut items = Vec::new();
    if powered {
        let paired = bt(&["devices", "Paired"]).run()?;
        let connected = bt(&["devices", "Connected"]).run()?;
        let devices = bt(&["devices"]).run()?;
        let listed = |list: &str, mac: &str| {
            list.lines().any(|line| {
                line.strip_prefix("Device ")
                    .and_then(|rest| rest.split_once(' '))
                    .is_some_and(|(address, _)| address == mac)
            })
        };
        for line in devices.lines() {
            let Some((mac, name)) = line
                .strip_prefix("Device ")
                .and_then(|rest| rest.split_once(' '))
            else {
                continue;
            };
            if !address(mac) {
                continue;
            }
            let (is_paired, is_connected) = (listed(&paired, mac), listed(&connected, mac));
            let actions = if is_paired {
                vec![
                    if is_connected {
                        (
                            "Disconnect",
                            Action::Run(vec![bt(&["disconnect", mac])], "Disconnecting…"),
                        )
                    } else {
                        (
                            "Connect",
                            Action::Run(vec![bt_wait("20", &["connect", mac])], "Connecting…"),
                        )
                    },
                    (
                        "Forget",
                        Action::Forget(name.to_owned(), bt(&["remove", mac])),
                    ),
                ]
            } else {
                vec![(
                    "Pair",
                    Action::Run(
                        vec![
                            Operation::new(
                                "bluetoothctl",
                                &["--agent", "NoInputNoOutput", "--timeout", "30", "pair", mac],
                            ),
                            bt(&["trust", mac]),
                            bt_wait("20", &["connect", mac]),
                        ],
                        "Pairing…",
                    ),
                )]
            };
            items.push(Item {
                key: format!("bt:{mac}"),
                section: Section::Devices,
                title: name.into(),
                detail: if is_connected {
                    "Connected"
                } else if is_paired {
                    "Paired"
                } else {
                    "Not paired"
                }
                .into(),
                actions,
            });
        }
        items.sort_by_key(|item| (item.detail != "Connected", item.detail == "Not paired"));
    }
    Ok(Snapshot {
        power: Some(powered),
        summary: if powered { "On" } else { "Off" }.into(),
        items,
    })
}

struct ItemRow {
    row: Row,
    actions: Vec<(&'static str, Action)>,
    buttons: Vec<gtk::Button>,
}

struct Page {
    bluetooth: bool,
    power_row: Row,
    power: gtk::Switch,
    scan: gtk::Button,
    groups: HashMap<Section, gtk::ListBox>,
    rows: RefCell<HashMap<String, ItemRow>>,
    busy: RefCell<HashSet<String>>,
    updating: Cell<bool>,
    refreshing: Cell<bool>,
    again: Cell<bool>,
    scanning: Cell<bool>,
    last: RefCell<Option<Snapshot>>,
    refreshed: Cell<Option<Instant>>,
}

const POWER: &str = "power";

pub(super) fn page(bluetooth_page: bool) -> gtk::Box {
    let content = widgets::page(if bluetooth_page {
        "Bluetooth"
    } else {
        "Network"
    });
    let top = widgets::group(&content, None);
    let power_row = widgets::row(
        &top,
        if bluetooth_page { "Bluetooth" } else { "Wi-Fi" },
        Some("Checking…"),
    );
    let scan = widgets::button(if bluetooth_page {
        "Search for devices"
    } else {
        "Scan"
    });
    scan.set_visible(false);
    let power = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .sensitive(false)
        .build();
    power_row.label_control(&power);
    power_row.add(&scan);
    power_row.add(&power);
    let mut groups = HashMap::new();
    let sections: &[(Section, &str, &str)] = if bluetooth_page {
        &[(
            Section::Devices,
            "Devices",
            "No devices yet. Choose Search for devices and put the device in pairing mode.",
        )]
    } else {
        &[
            (Section::Networks, "Wi-Fi networks", "No networks found."),
            (Section::Saved, "Saved networks", "No saved networks."),
            (
                Section::Interfaces,
                "Adapters",
                "No network adapters found.",
            ),
        ]
    };
    for &(section, title, empty) in sections {
        let list = widgets::group(&content, Some(title));
        let placeholder = widgets::label(empty);
        placeholder.add_css_class("settings-row-subtitle");
        placeholder.set_margin_top(16);
        placeholder.set_margin_bottom(16);
        placeholder.set_margin_start(16);
        placeholder.set_margin_end(16);
        list.set_placeholder(Some(&placeholder));
        list.parent().inspect(|frame| frame.set_visible(false));
        groups.insert(section, list);
    }
    if bluetooth_page {
        let extra = widgets::group(&content, None);
        let manager = widgets::row(
            &extra,
            "Bluetooth Manager",
            Some("For devices that ask for a PIN or code during pairing."),
        );
        let open = widgets::button("Open");
        manager.add(&open);
        open.connect_clicked({
            let status = manager.status.clone();
            move |_| match Command::new("blueman-manager").spawn() {
                Ok(mut child) => {
                    status.clear();
                    std::thread::spawn(move || child.wait());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    status.error(Some("Bluetooth Manager needs the blueman package."))
                }
                Err(_) => status.error(Some("Could not open Bluetooth Manager.")),
            }
        });
    } else {
        widgets::group_note(
            &groups[&Section::Interfaces],
            "Virtual machines usually provide only a wired connection.",
        );
    }

    let page = Rc::new(Page {
        bluetooth: bluetooth_page,
        power_row,
        power,
        scan,
        groups,
        rows: RefCell::default(),
        busy: RefCell::default(),
        updating: Cell::new(false),
        refreshing: Cell::new(false),
        again: Cell::new(false),
        scanning: Cell::new(false),
        last: RefCell::default(),
        refreshed: Cell::new(None),
    });
    page.power.connect_active_notify({
        let page = Rc::downgrade(&page);
        move |power| {
            let Some(page) = page.upgrade() else { return };
            if page.updating.get() {
                return;
            }
            let state = if power.is_active() { "on" } else { "off" };
            let operation = if page.bluetooth {
                bt(&["power", state])
            } else {
                nm(&["radio", "wifi", state])
            };
            let pending = if power.is_active() {
                "Turning on…"
            } else {
                "Turning off…"
            };
            page.start(POWER.into(), pending, move || operation.run().map(|_| ()));
        }
    });
    page.scan.connect_clicked({
        let page = Rc::downgrade(&page);
        move |_| {
            let Some(page) = page.upgrade() else { return };
            let (operation, pending) = if page.bluetooth {
                (bt_wait("20", &["scan", "on"]), "Searching for devices…")
            } else {
                (nm(&["device", "wifi", "rescan"]), "Scanning…")
            };
            page.scanning.set(true);
            page.start(POWER.into(), pending, move || operation.run().map(|_| ()));
        }
    });
    page.refresh();
    let weak = Rc::downgrade(&page);
    let alive = content.downgrade();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let (Some(page), Some(content)) = (weak.upgrade(), alive.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        let interval = if page.scanning.get() { 3 } else { 6 };
        if content.is_mapped()
            && page
                .refreshed
                .get()
                .is_none_or(|time| time.elapsed() >= Duration::from_secs(interval))
        {
            page.refresh();
        }
        glib::ControlFlow::Continue
    });
    super::keep_alive(&content, page);
    content
}

impl Page {
    fn refresh(self: &Rc<Self>) {
        if self.refreshing.replace(true) {
            self.again.set(true);
            return;
        }
        let page = self.clone();
        glib::spawn_future_local(async move {
            loop {
                page.again.set(false);
                let is_bluetooth = page.bluetooth;
                let result =
                    gio::spawn_blocking(move || if is_bluetooth { bluetooth() } else { network() })
                        .await
                        .unwrap_or_else(|_| Err("Could not read the device status.".into()));
                page.refreshed.set(Some(Instant::now()));
                page.show(result);
                if !page.again.get() {
                    break;
                }
            }
            page.refreshing.set(false);
        });
    }

    fn show(self: &Rc<Self>, result: Result<Snapshot, String>) {
        let snapshot = match result {
            Ok(snapshot) => snapshot,
            Err(reason) => {
                self.power_row.set_subtitle("Unavailable");
                if !self.busy.borrow().contains(POWER) {
                    self.power_row.status.error(Some(&reason));
                }
                self.power.set_sensitive(false);
                self.last.replace(None);
                return;
            }
        };
        if self.last.borrow().as_ref() == Some(&snapshot) {
            return;
        }
        let power_busy = self.busy.borrow().contains(POWER);
        self.power_row.set_subtitle(&snapshot.summary);
        if !power_busy {
            self.power_row.status.clear();
        }
        self.updating.set(true);
        self.power.set_active(snapshot.power == Some(true));
        self.updating.set(false);
        self.power.set_visible(snapshot.power.is_some());
        self.power
            .set_sensitive(snapshot.power.is_some() && !power_busy);
        self.scan.set_visible(snapshot.power == Some(true));
        self.scan.set_sensitive(!power_busy);
        for (section, list) in &self.groups {
            let visible = match section {
                Section::Networks | Section::Devices => snapshot.power == Some(true),
                Section::Saved => snapshot.items.iter().any(|item| item.section == *section),
                Section::Interfaces => true,
            };
            if let Some(frame) = list.parent() {
                frame.set_visible(visible);
            }
        }
        self.update_rows(&snapshot.items);
        self.last.replace(Some(snapshot));
    }

    fn update_rows(self: &Rc<Self>, items: &[Item]) {
        let wanted: HashSet<_> = items.iter().map(|item| item.key.as_str()).collect();
        let mut rows = self.rows.borrow_mut();
        rows.retain(|key, entry| {
            let keep = wanted.contains(key.as_str());
            if !keep && let Some(list) = entry.row.row.parent().and_downcast::<gtk::ListBox>() {
                list.remove(&entry.row.row);
            }
            keep
        });
        let mut positions: HashMap<Section, i32> = HashMap::new();
        for item in items {
            let Some(list) = self.groups.get(&item.section) else {
                continue;
            };
            let position = positions.entry(item.section).or_default();
            let entry = rows.entry(item.key.clone()).or_insert_with(|| ItemRow {
                row: widgets::row(list, &item.title, Some(&item.detail)),
                actions: Vec::new(),
                buttons: Vec::new(),
            });
            if list.row_at_index(*position).as_ref() != Some(&entry.row.row) {
                list.remove(&entry.row.row);
                list.insert(&entry.row.row, *position);
            }
            *position += 1;
            entry.row.set_title(&item.title);
            entry.row.set_subtitle(&item.detail);
            if entry.actions != item.actions {
                for button in entry.buttons.drain(..) {
                    entry.row.suffix.remove(&button);
                }
                for (title, action) in &item.actions {
                    let button = widgets::button(title);
                    let page = Rc::downgrade(self);
                    let (key, action) = (item.key.clone(), action.clone());
                    button.connect_clicked(move |button| {
                        if let Some(page) = page.upgrade() {
                            page.trigger(&key, action.clone(), button);
                        }
                    });
                    entry.row.add(&button);
                    entry.buttons.push(button);
                }
                entry.actions = item.actions.clone();
            }
            let busy = self.busy.borrow().contains(&item.key);
            for button in &entry.buttons {
                button.set_sensitive(!busy);
            }
        }
    }

    fn status_row(&self, key: &str) -> Option<Row> {
        if key == POWER {
            return Some(self.power_row.clone());
        }
        self.rows.borrow().get(key).map(|entry| entry.row.clone())
    }

    fn set_busy(&self, key: &str, busy: bool) {
        if busy {
            self.busy.borrow_mut().insert(key.to_owned());
        } else {
            self.busy.borrow_mut().remove(key);
        }
        if key == POWER {
            self.power.set_sensitive(!busy && self.power.is_visible());
            self.scan.set_sensitive(!busy);
        } else if let Some(entry) = self.rows.borrow().get(key) {
            for button in &entry.buttons {
                button.set_sensitive(!busy);
            }
        }
    }

    fn start(
        self: &Rc<Self>,
        key: String,
        pending: &str,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        if self.busy.borrow().contains(&key) {
            return;
        }
        self.set_busy(&key, true);
        if let Some(row) = self.status_row(&key) {
            row.status.pending(pending);
        }
        let page = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(work)
                .await
                .unwrap_or_else(|_| Err("The change could not be completed.".into()));
            page.set_busy(&key, false);
            if key == POWER {
                page.scanning.set(false);
            }
            if let Some(row) = page.status_row(&key) {
                match &result {
                    Ok(()) => row.status.clear(),
                    Err(reason) => row.status.error(Some(reason)),
                }
            }
            page.last.replace(None);
            page.refresh();
        });
    }

    fn trigger(self: &Rc<Self>, key: &str, action: Action, button: &gtk::Button) {
        let parent = button.root().and_downcast::<gtk::Window>();
        match action {
            Action::Run(operations, pending) => {
                self.start(key.to_owned(), pending, move || {
                    for operation in operations {
                        operation.run()?;
                    }
                    Ok(())
                });
            }
            Action::Password { ssid, device, sae } => {
                let page = Rc::downgrade(self);
                let key = key.to_owned();
                ask_password(parent.as_ref(), &ssid.clone(), move |password| {
                    if let Some(page) = page.upgrade() {
                        let (ssid, device) = (ssid.clone(), device.clone());
                        page.start(key.clone(), "Connecting…", move || {
                            connect_protected(&ssid, &device, sae, &password)
                        });
                    }
                });
            }
            Action::Forget(label, operation) => {
                let detail = if self.bluetooth {
                    "You'll need to pair it again to use it."
                } else {
                    "You'll need the password to connect again."
                };
                let dialog = gtk::AlertDialog::builder()
                    .message(format!("Forget “{label}”?"))
                    .detail(detail)
                    .buttons(["Cancel", "Forget"])
                    .cancel_button(0)
                    .default_button(0)
                    .modal(true)
                    .build();
                let page = Rc::downgrade(self);
                let key = key.to_owned();
                dialog.choose(parent.as_ref(), gio::Cancellable::NONE, move |choice| {
                    if matches!(choice, Ok(1))
                        && let Some(page) = page.upgrade()
                    {
                        page.start(key, "Forgetting…", move || operation.run().map(|_| ()));
                    }
                });
            }
        }
    }
}

fn ask_password(parent: Option<&gtk::Window>, ssid: &str, done: impl Fn(String) + 'static) {
    let dialog = gtk::Window::builder()
        .title("Wi-Fi password")
        .modal(true)
        .resizable(false)
        .default_width(420)
        .css_classes(["settings-surface"])
        .build();
    dialog.set_transient_for(parent);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.set_margin_top(24);
    content.set_margin_bottom(20);
    content.set_margin_start(24);
    content.set_margin_end(24);
    let heading = widgets::label(&format!("Enter the password for “{ssid}”"));
    heading.add_css_class("settings-group-title");
    let entry = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .activates_default(true)
        .hexpand(true)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label("Wi-Fi password")]);
    let hint = widgets::label("Wi-Fi passwords have 8 to 63 characters.");
    hint.add_css_class("settings-row-subtitle");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel = widgets::button("Cancel");
    let connect = widgets::button("Connect");
    connect.add_css_class("suggested-action");
    connect.set_sensitive(false);
    actions.append(&cancel);
    actions.append(&connect);
    content.append(&heading);
    content.append(&entry);
    content.append(&hint);
    content.append(&actions);
    dialog.set_child(Some(&content));
    dialog.set_default_widget(Some(&connect));
    entry.connect_changed({
        let connect = connect.downgrade();
        move |entry| {
            if let Some(connect) = connect.upgrade() {
                connect.set_sensitive(valid_password(&entry.text()));
            }
        }
    });
    cancel.connect_clicked({
        let dialog = dialog.downgrade();
        move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        }
    });
    connect.connect_clicked({
        let (dialog, entry) = (dialog.downgrade(), entry.downgrade());
        move |_| {
            let (Some(dialog), Some(entry)) = (dialog.upgrade(), entry.upgrade()) else {
                return;
            };
            let password = entry.text().to_string();
            if valid_password(&password) {
                entry.set_text("");
                dialog.close();
                done(password);
            }
        }
    });
    super::close_on_escape(&dialog);
    dialog.present();
    entry.grab_focus();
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
    fn command_failures_are_explained() {
        assert_eq!(
            friendly_error(
                "nmcli",
                "Error: Connection activation failed: Secrets were required, but not provided."
            ),
            "The password was not accepted. Check it and try again."
        );
        assert_eq!(
            friendly_error("nmcli", "Error: No network with SSID 'Cafe' found."),
            "The network is out of range."
        );
        assert_eq!(
            friendly_error("nmcli", "Error: Insufficient privileges."),
            "You don't have permission to change this setting."
        );
        assert_eq!(
            friendly_error(
                "bluetoothctl",
                "Failed to pair: org.bluez.Error.AuthenticationFailed"
            ),
            "Pairing failed. Put the device in pairing mode and try again."
        );
        assert_eq!(
            friendly_error(
                "bluetoothctl",
                "Failed to connect: org.bluez.Error.Failed br-connection-page-timeout"
            ),
            "Could not reach the device. Make sure it's turned on and nearby."
        );
        assert_eq!(
            friendly_error("nmcli", "Error: something odd"),
            "The network service didn't complete the change: something odd"
        );
        assert_eq!(
            friendly_error("bluetoothctl", ""),
            "Bluetooth didn't complete the change."
        );
    }

    #[test]
    fn device_states_read_naturally() {
        assert!(device_detail("unmanaged", "--").contains("another network service"));
        assert_eq!(device_detail("connected", "Wired"), "Connected · Wired");
        assert_eq!(device_detail("disconnected", "--"), "Disconnected");
        assert_eq!(
            device_detail("connecting (getting IP configuration)", "--"),
            "Connecting…"
        );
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
    fn access_points_merge_by_name_and_keep_order_through_small_signal_changes() {
        let list = "\
 :AA\\:AA\\:AA\\:AA\\:AA\\:01:Home:52:WPA2:wlan0
 :AA\\:AA\\:AA\\:AA\\:AA\\:02:Home:81:WPA2:wlan0
 :AA\\:AA\\:AA\\:AA\\:AA\\:03:Cafe:78:--:wlan0
*:AA\\:AA\\:AA\\:AA\\:AA\\:04:Office:40:WPA3:wlan0
 :AA\\:AA\\:AA\\:AA\\:AA\\:05::90:WPA2:wlan0
";
        let points = access_points(list);
        let names: Vec<_> = points.iter().map(|point| point.ssid.as_str()).collect();
        assert_eq!(names, ["Office", "Cafe", "Home"]);
        assert_eq!(points[2].bssid, "AA:AA:AA:AA:AA:02");
        assert!(points[0].connected);
        let jitter = list.replace(":81:", ":77:").replace(":78:", ":83:");
        let names: Vec<_> = access_points(&jitter)
            .into_iter()
            .map(|point| point.ssid)
            .collect();
        assert_eq!(names, ["Office", "Cafe", "Home"]);
    }

    #[test]
    fn security_and_passwords_are_classified() {
        assert_eq!(security_kind("--"), Security::Open);
        assert_eq!(
            security_kind("WPA1 WPA2"),
            Security::Personal { sae: false }
        );
        assert_eq!(security_kind("WPA3"), Security::Personal { sae: true });
        assert_eq!(
            security_kind("WPA2 WPA3"),
            Security::Personal { sae: false }
        );
        assert_eq!(security_kind("WPA2 802.1X"), Security::Unsupported);
        assert!(valid_password("correct horse"));
        assert!(!valid_password("short"));
        assert!(!valid_password("tab\tinside"));
        assert!(valid_password(&"a".repeat(64)));
        assert!(!valid_password(&"z".repeat(64)));
        assert!(uuid(&new_uuid().unwrap()));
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
