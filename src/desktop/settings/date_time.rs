use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    rc::Rc,
};

use vte4::gtk::{self, gio, glib, prelude::*};

use super::{follow_appearance, save_appearance, widgets};
use crate::preferences;

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("Date & Time");
    let system = widgets::group(&content, Some("System clock"));
    let automatic = widgets::row(
        &system,
        "Automatic time",
        Some("Keeps the clock set using network time servers."),
    );
    let ntp = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .sensitive(false)
        .build();
    automatic.label_control(&ntp);
    automatic.add(&ntp);
    let updating = Rc::new(Cell::new(true));
    ntp.connect_active_notify({
        let (updating, status) = (updating.clone(), automatic.status.clone());
        move |ntp| {
            if updating.get() {
                return;
            }
            let enabled = ntp.is_active();
            ntp.set_sensitive(false);
            status.pending("Applying…");
            let (ntp, updating, status) = (ntp.downgrade(), updating.clone(), status.clone());
            glib::spawn_future_local(async move {
                let result =
                    timedatectl(&["set-ntp", if enabled { "true" } else { "false" }]).await;
                let Some(ntp) = ntp.upgrade() else { return };
                match result {
                    Ok(_) => status.clear(),
                    Err(reason) => {
                        status.error(Some(&reason));
                        updating.set(true);
                        ntp.set_active(!enabled);
                        updating.set(false);
                    }
                }
                ntp.set_sensitive(true);
            });
        }
    });

    let zone_row = widgets::row(&system, "Time zone", Some("Reading the system time zone…"));
    let zone_name = gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<&gtk::Expression>,
        "string",
    );
    let zones = gtk::DropDown::builder()
        .expression(&zone_name)
        .enable_search(true)
        .search_match_mode(gtk::StringFilterMatchMode::Substring)
        .valign(gtk::Align::Center)
        .sensitive(false)
        .build();
    zone_row.label_control(&zones);
    let apply = widgets::button("Apply");
    apply.set_sensitive(false);
    zone_row.add(&zones);
    zone_row.add(&apply);
    widgets::group_note(
        &system,
        "The time zone sets the desktop and lock screen clocks for everyone on this computer.",
    );

    let active = Rc::new(RefCell::new(String::new()));
    zones.connect_selected_item_notify({
        let active = Rc::clone(&active);
        let apply = apply.downgrade();
        move |zones| {
            let Some(apply) = apply.upgrade() else { return };
            apply.set_sensitive(
                selected_zone(zones).is_some_and(|zone| zone.as_str() != active.borrow().as_str()),
            )
        }
    });
    apply.connect_clicked({
        let zones = zones.clone();
        let row = zone_row.clone();
        let active = Rc::clone(&active);
        move |apply| {
            let Some(zone) = selected_zone(&zones) else {
                return;
            };
            apply.set_sensitive(false);
            zones.set_sensitive(false);
            row.status.pending("Applying…");
            let (zones, row, active, apply) = (
                zones.clone(),
                row.clone(),
                Rc::clone(&active),
                apply.downgrade(),
            );
            glib::spawn_future_local(async move {
                match timedatectl(&["set-timezone", zone.as_str()]).await {
                    Ok(_) => {
                        row.set_subtitle(&format!("Currently {zone}"));
                        row.status.clear();
                        active.replace(zone.into());
                    }
                    Err(reason) => row.status.error(Some(&reason)),
                }
                zones.set_sensitive(true);
                if let Some(apply) = apply.upgrade() {
                    apply.set_sensitive(
                        selected_zone(&zones)
                            .is_some_and(|zone| zone.as_str() != active.borrow().as_str()),
                    );
                }
            });
        }
    });

    let clock = widgets::group(&content, Some("Clock"));
    let prefs = preferences::appearance();
    let (_, format) = widgets::dropdown_row(
        &clock,
        "Time format",
        None,
        &["24-hour", "12-hour (AM/PM)"],
        u32::from(prefs.clock_12_hour),
        |index| save_appearance(|appearance| appearance.clock_12_hour = index == 1),
    );
    let (_, seconds) = widgets::switch_row(
        &clock,
        "Show seconds",
        Some("In the taskbar clock."),
        prefs.clock_seconds,
        |active| save_appearance(|appearance| appearance.clock_seconds = active),
    );
    let (_, date) = widgets::switch_row(
        &clock,
        "Show date in the taskbar",
        None,
        prefs.clock_date,
        |active| save_appearance(|appearance| appearance.clock_date = active),
    );
    use crate::preferences::BatteryPosition;
    let (_, battery) = widgets::dropdown_row(
        &clock,
        "Battery pill",
        Some("Shows charge and percentage beside the taskbar clock."),
        &["Right of clock", "Left of clock", "Hidden"],
        prefs.battery_position as u32,
        |index| {
            save_appearance(|appearance| {
                appearance.battery_position = BatteryPosition::ALL[index as usize]
            })
        },
    );
    follow_appearance(&content, {
        let battery = battery.downgrade();
        let (format, seconds, date) = (format.downgrade(), seconds.downgrade(), date.downgrade());
        move |appearance| {
            if let (Some(format), Some(seconds), Some(date)) =
                (format.upgrade(), seconds.upgrade(), date.upgrade())
            {
                format.set_selected(u32::from(appearance.clock_12_hour));
                seconds.set_active(appearance.clock_seconds);
                date.set_active(appearance.clock_date);
                if let Some(battery) = battery.upgrade() {
                    battery.set_selected(appearance.battery_position as u32);
                }
            }
        }
    });

    glib::spawn_future_local(async move {
        match timedatectl(&["show", "--property=NTP", "--value"]).await {
            Ok(value) => {
                ntp.set_active(value.trim() == "yes");
                ntp.set_sensitive(true);
                updating.set(false);
            }
            Err(reason) => automatic.status.error(Some(&reason)),
        }
        match load_zones().await {
            Ok((system_zone, names)) => {
                zone_row.set_subtitle(&format!("Currently {system_zone}"));
                let selected = names.iter().position(|zone| *zone == system_zone);
                active.replace(system_zone);
                let values: Vec<_> = names.iter().map(String::as_str).collect();
                zones.set_model(Some(&gtk::StringList::new(&values)));
                zones.set_selected(
                    selected.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32),
                );
                zones.set_sensitive(!names.is_empty());
                apply.set_sensitive(false);
            }
            Err(reason) => {
                zone_row.set_subtitle("Unavailable");
                zone_row.status.error(Some(&reason));
            }
        }
    });
    content
}

fn selected_zone(zones: &gtk::DropDown) -> Option<glib::GString> {
    zones
        .selected_item()
        .and_downcast::<gtk::StringObject>()
        .map(|zone| zone.string())
}

async fn load_zones() -> Result<(String, Vec<String>), String> {
    let current = timedatectl(&["show", "--property=Timezone", "--value"]).await?;
    let available = timedatectl(&["list-timezones"]).await?;
    Ok((
        current.trim().to_owned(),
        available.lines().map(str::to_owned).collect(),
    ))
}

fn time_failure(detail: &str) -> String {
    if detail.contains("Interactive authentication required")
        || detail.contains("Access denied")
        || detail.contains("not authorized")
    {
        "You don't have permission to change the system clock.".into()
    } else if detail.contains("NTP not supported") {
        "Automatic time isn't available on this system.".into()
    } else if detail.contains("Invalid or not installed time zone") {
        "That time zone isn't installed.".into()
    } else {
        "The system time service didn't accept the change.".into()
    }
}

async fn timedatectl(args: &[&str]) -> Result<String, String> {
    let command: Vec<_> = ["timedatectl", "--no-pager"]
        .into_iter()
        .chain(args.iter().copied())
        .map(OsStr::new)
        .collect();
    let process = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|_| "The system time service is unavailable.".to_owned())?;
    let (out, err) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|_| "The system time service did not respond.".to_owned())?;
    if !process.is_successful() {
        return Err(time_failure(err.as_deref().unwrap_or_default()));
    }
    Ok(out.unwrap_or_default().into())
}

#[cfg(test)]
mod tests {
    use super::time_failure;

    #[test]
    fn time_errors_are_explained() {
        assert_eq!(
            time_failure("Failed to set time zone: Interactive authentication required."),
            "You don't have permission to change the system clock."
        );
        assert_eq!(
            time_failure("Failed to set ntp: NTP not supported"),
            "Automatic time isn't available on this system."
        );
    }
}
