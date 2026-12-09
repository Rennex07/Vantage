use std::{rc::Rc, time::Duration};

use vte4::gtk::{self, gio, glib, prelude::*};

use super::{io_message, on_preferences_changed, widgets};
use crate::{power, preferences, system_controls};

const LOCK_LABELS: [&str; 5] = [
    "Never",
    "After 1 minute",
    "After 5 minutes",
    "After 10 minutes",
    "After 30 minutes",
];

fn lock_index(minutes: u64) -> u32 {
    preferences::IDLE_LOCK_MINUTES
        .iter()
        .position(|&value| value == minutes)
        .unwrap_or(0) as u32
}

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("Power");

    let battery = widgets::group(&content, Some("Battery"));
    let battery_rows = Rc::new(std::cell::RefCell::new(Vec::<widgets::Row>::new()));
    let show_battery = {
        let (battery, rows) = (battery.downgrade(), battery_rows.clone());
        move || -> bool {
            let Some(list) = battery.upgrade() else {
                return false;
            };
            let status = power::power_status();
            let mut rows = rows.borrow_mut();
            while rows.len() > status.batteries.len() {
                if let Some(row) = rows.pop() {
                    list.remove(&row.row);
                }
            }
            for (index, battery) in status.batteries.iter().enumerate() {
                let title = if status.batteries.len() > 1 {
                    format!("Battery {}", index + 1)
                } else {
                    "Battery".to_owned()
                };
                if rows.len() <= index {
                    rows.push(widgets::row(&list, &title, None));
                }
                let row = &rows[index];
                row.set_title(&title);
                row.set_subtitle(&power::battery_text(battery, status.plugged_in));
                match power::battery_warning(battery) {
                    Some(warning) => row.status.pending(&warning),
                    None => row.status.clear(),
                }
            }
            if let Some(frame) = list.parent() {
                frame.set_visible(!status.batteries.is_empty());
            }
            true
        }
    };
    show_battery();
    let alive = content.downgrade();
    glib::timeout_add_local(Duration::from_secs(10), move || {
        let Some(content) = alive.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if content.is_mapped() {
            show_battery();
        }
        glib::ControlFlow::Continue
    });

    let mode = widgets::group(&content, Some("Power mode"));
    let saver_row = widgets::row(
        &mode,
        "Battery Saver",
        Some("Uses the power-saver profile to make the battery last longer."),
    );
    let saver = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .sensitive(false)
        .build();
    saver_row.label_control(&saver);
    saver_row.add(&saver);
    let updating = Rc::new(std::cell::Cell::new(true));
    saver.connect_active_notify({
        let (updating, status) = (updating.clone(), saver_row.status.clone());
        move |saver| {
            if updating.get() {
                return;
            }
            let enabled = saver.is_active();
            saver.set_sensitive(false);
            let (saver, updating, status) = (saver.downgrade(), updating.clone(), status.clone());
            glib::spawn_future_local(async move {
                let applied =
                    gio::spawn_blocking(move || system_controls::set_battery_saver(enabled))
                        .await
                        .unwrap_or(false);
                let Some(saver) = saver.upgrade() else { return };
                if applied {
                    status.clear();
                } else {
                    status.error(Some("Could not change the power mode."));
                    updating.set(true);
                    saver.set_active(!enabled);
                    updating.set(false);
                }
                saver.set_sensitive(true);
            });
        }
    });
    glib::spawn_future_local({
        let (saver, row) = (saver.downgrade(), saver_row.clone());
        async move {
            let state = gio::spawn_blocking(system_controls::battery_saver)
                .await
                .ok()
                .flatten();
            let Some(saver) = saver.upgrade() else { return };
            match state {
                Some(active) => {
                    saver.set_active(active);
                    saver.set_sensitive(true);
                    updating.set(false);
                }
                None => {
                    row.set_subtitle("Power modes need power-profiles-daemon, which isn't running.")
                }
            }
        }
    });

    let lock = widgets::group(&content, Some("Automatic lock"));
    let (_, timeout) = widgets::dropdown_row(
        &lock,
        "Lock the screen",
        Some("When the computer is idle. Your account needs a password to unlock."),
        &LOCK_LABELS,
        lock_index(preferences::idle_lock_minutes()),
        |index| {
            let Some(&minutes) = preferences::IDLE_LOCK_MINUTES.get(index as usize) else {
                return Ok(());
            };
            if preferences::idle_lock_minutes() == minutes {
                return Ok(());
            }
            preferences::set_idle_lock_minutes(minutes)
                .map_err(|error| format!("Could not save this setting. {}", io_message(&error)))
        },
    );
    let timeout = timeout.downgrade();
    on_preferences_changed(move || {
        let Some(timeout) = timeout.upgrade() else {
            return false;
        };
        timeout.set_selected(lock_index(preferences::idle_lock_minutes()));
        true
    });
    content
}
