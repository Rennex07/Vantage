use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use vte4::gtk::{self, gdk, gio, glib, prelude::*};

use super::{on_preferences_changed, widgets};
use crate::{display_control as control, preferences, system_controls};

pub(super) fn page(window: &gtk::ApplicationWindow) -> gtk::Box {
    let content = widgets::page("Display");
    let size = widgets::group(&content, Some("Size and readability"));
    scale_control(&size, window);
    widgets::group_note(
        &size,
        "Desktop scale adjusts the size of Vantage controls without changing the display resolution. A scale change automatically reverts after 15 seconds unless you keep it.",
    );
    let screens = widgets::group(&content, Some("Screens"));
    let monitors = WidgetExt::display(window).monitors();
    show_monitors(&screens, &monitors);
    let screens_ref = screens.downgrade();
    monitors.connect_items_changed(move |monitors, _, _, _| {
        if let Some(screens) = screens_ref.upgrade() {
            show_monitors(&screens, monitors);
        }
    });
    let brightness = widgets::group(&content, Some("Brightness"));
    match system_controls::backlight_level() {
        Some(level) => hardware_brightness(&brightness, level),
        None => desktop_dimming(&brightness),
    }
    display_modes(&content);
    content
}

// Aim for about 116 physical pixels per logical inch on laptop panels.
fn recommended_scale(pixels: i32, mm: i32) -> Option<u16> {
    if pixels <= 0 || !(160..=1600).contains(&mm) {
        return None;
    }
    let dpi = f64::from(pixels) * 25.4 / f64::from(mm);
    if !(65.0..=400.0).contains(&dpi) {
        return None;
    }
    let target = (dpi * 100.0 / 116.0).round() as u16;
    preferences::DESKTOP_SCALES
        .into_iter()
        .min_by_key(|n| n.abs_diff(target))
}

fn scale_control(group: &gtk::ListBox, window: &gtk::ApplicationWindow) {
    use preferences::DESKTOP_SCALES as SCALES;
    let suggested = WidgetExt::display(window)
        .monitors()
        .item(0)
        .and_downcast::<gdk::Monitor>()
        .and_then(|m| recommended_scale(m.geometry().width() * m.scale_factor(), m.width_mm()));
    let names = SCALES.map(|n| {
        if Some(n) == suggested {
            format!("{n}% (recommended)")
        } else {
            format!("{n}%")
        }
    });
    let index = |value| {
        SCALES
            .iter()
            .position(|&n| n == value)
            .expect("validated desktop scale") as u32
    };
    let row = widgets::row(
        group,
        "Desktop scale",
        Some(
            "Make the taskbar and Vantage app text larger or smaller. Reopen Files to refresh it.",
        ),
    );
    let picker = gtk::DropDown::from_strings(&names.each_ref().map(String::as_str));
    picker.set_selected(index(preferences::appearance().desktop_scale));
    picker.set_valign(gtk::Align::Center);
    row.label_control(&picker);
    row.add(&picker);
    let window = window.downgrade();
    picker.connect_selected_notify(move |picker| {
        let Some(window) = window.upgrade() else {
            return;
        };
        let Some(&next) = SCALES.get(picker.selected() as usize) else {
            return;
        };
        let old = preferences::appearance().desktop_scale;
        if next == old {
            return;
        }
        if let Err(error) = super::save_appearance(|a| a.desktop_scale = next) {
            row.status.error(Some(&error));
            picker.set_selected(index(old));
            return;
        }
        row.status.clear();
        let dialog = gtk::AlertDialog::builder()
            .message(format!("Keep {next}% scale?"))
            .detail(format!("Revert to {old}% automatically in 15 seconds."))
            .buttons(["Revert", "Keep"])
            .cancel_button(0)
            .default_button(0)
            .modal(true)
            .build();
        let cancel = gio::Cancellable::new();
        let finished = Rc::new(Cell::new(false));
        let remaining = Rc::new(Cell::new(15_u8));
        let timeout = cancel.clone();
        let countdown = dialog.clone();
        let stopped = finished.clone();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            if stopped.get() {
                return glib::ControlFlow::Break;
            }
            let seconds = remaining.get().saturating_sub(1);
            remaining.set(seconds);
            if seconds == 0 {
                timeout.cancel();
                return glib::ControlFlow::Break;
            }
            countdown.set_detail(&format!(
                "Revert to {old}% automatically in {seconds} seconds."
            ));
            glib::ControlFlow::Continue
        });
        let picker = picker.downgrade();
        let status = row.status.clone();
        dialog.choose(Some(&window), Some(&cancel), move |result| {
            finished.set(true);
            if matches!(result, Ok(1)) {
                status.pending(&format!("Kept {next}% scale."));
                return;
            }
            match super::save_appearance(|a| {
                if a.desktop_scale == next {
                    a.desktop_scale = old;
                }
            }) {
                Ok(()) => status.pending(&format!("Returned to {old}% scale.")),
                Err(error) => status.error(Some(&error)),
            }
            if let Some(picker) = picker.upgrade() {
                picker.set_selected(index(preferences::appearance().desktop_scale));
            }
        });
    });
    widgets::row(
        group,
        "The quick brown fox   0123456789",
        Some("Adjust text separately in Accessibility."),
    );
}

fn monitor_summary(monitor: &gdk::Monitor) -> (String, String) {
    let area = monitor.geometry();
    let scale = monitor.scale_factor();
    let name = monitor
        .model()
        .or_else(|| monitor.connector())
        .map_or_else(|| "Display".to_owned(), |name| name.to_string());
    let refresh = f64::from(monitor.refresh_rate()) / 1000.0;
    let mut detail = format!("{} × {}", area.width() * scale, area.height() * scale);
    if refresh > 0.0 {
        detail.push_str(&format!(" · {refresh:.0} Hz"));
    }

    (name, detail)
}

fn show_monitors(list: &gtk::ListBox, monitors: &gio::ListModel) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
    for monitor in monitors.iter::<gdk::Monitor>().flatten() {
        let (name, detail) = monitor_summary(&monitor);
        let row = widgets::row(list, &name, Some(&detail));
        let update = {
            let row = row.clone();
            move |monitor: &gdk::Monitor| {
                let (name, detail) = monitor_summary(monitor);
                row.set_title(&name);
                row.set_subtitle(&detail);
            }
        };
        monitor.connect_geometry_notify(update.clone());
        monitor.connect_refresh_rate_notify(update.clone());
        monitor.connect_scale_factor_notify(update);
    }
    if list.row_at_index(0).is_none() {
        widgets::row(list, "No screen information", None);
    }
}

fn brightness_slider(low: f64) -> gtk::Scale {
    let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, low, 100.0, 1.0);
    slider.set_draw_value(true);
    slider.set_value_pos(gtk::PositionType::Right);
    slider.set_hexpand(true);
    slider.set_format_value_func(|_, percent| format!("{percent:.0}%"));
    slider
}

fn hardware_brightness(list: &gtk::ListBox, level: u8) {
    let row = widgets::row(list, "Brightness", None);
    row.expand_control();
    let slider = brightness_slider(5.0);
    slider.set_value(f64::from(level));
    row.label_control(&slider);
    row.add(&slider);
    let wanted = Rc::new(Cell::new(None::<u8>));
    let running = Rc::new(Cell::new(false));
    let changed_at = Rc::new(Cell::new(None::<Instant>));
    let change = slider.connect_value_changed({
        let (wanted, running, changed_at, status) = (
            wanted.clone(),
            running.clone(),
            changed_at.clone(),
            row.status.clone(),
        );
        move |slider| {
            wanted.set(Some(slider.value().round() as u8));
            changed_at.set(Some(Instant::now()));
            if running.replace(true) {
                return;
            }
            let (wanted, running, status) = (wanted.clone(), running.clone(), status.clone());
            glib::spawn_future_local(async move {
                while let Some(value) = wanted.take() {
                    let applied =
                        gio::spawn_blocking(move || system_controls::set_backlight_level(value))
                            .await
                            .unwrap_or(false);
                    if applied {
                        status.clear();
                    } else {
                        status.error(Some("Could not change the brightness."));
                    }
                }
                running.set(false);
            });
        }
    });
    let slider_ref = slider.downgrade();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(slider) = slider_ref.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let settled = changed_at
            .get()
            .is_none_or(|time| time.elapsed() > Duration::from_millis(1500));
        if slider.is_mapped()
            && settled
            && !running.get()
            && let Some(level) = system_controls::backlight_level()
            && (slider.value() - f64::from(level)).abs() >= 1.0
        {
            slider.block_signal(&change);
            slider.set_value(f64::from(level));
            slider.unblock_signal(&change);
        }
        glib::ControlFlow::Continue
    });

    let dimming = widgets::row(
        list,
        "Extra dimming is on",
        Some(
            "Vantage also darkens the picture in software. Turn it off to use only the backlight.",
        ),
    );
    let off = widgets::button("Turn off");
    dimming.add(&off);
    dimming.row.set_visible(preferences::brightness() < 100);
    off.connect_clicked({
        let status = dimming.status.clone();
        move |_| match preferences::set_brightness(100) {
            Ok(()) => status.clear(),
            Err(error) => status.error(Some(&format!(
                "Could not turn off dimming. {}",
                super::io_message(&error)
            ))),
        }
    });
    let dimming_row = dimming.row.downgrade();
    on_preferences_changed(move || {
        let Some(row) = dimming_row.upgrade() else {
            return false;
        };
        row.set_visible(preferences::brightness() < 100);
        true
    });
}

fn desktop_dimming(list: &gtk::ListBox) {
    let row = widgets::row(
        list,
        "Desktop dimming",
        Some("This screen has no adjustable backlight, so Vantage darkens the picture instead."),
    );
    row.expand_control();
    let slider = brightness_slider(35.0);
    slider.set_value(f64::from(preferences::brightness()));
    row.label_control(&slider);
    row.add(&slider);
    let pending = Rc::new(RefCell::new(None::<glib::SourceId>));
    let change = slider.connect_value_changed({
        let (pending, status) = (pending.clone(), row.status.clone());
        move |slider| {
            if let Some(source) = pending.borrow_mut().take() {
                source.remove();
            }
            let value = slider.value().round() as u8;
            let (pending_ref, status) = (pending.clone(), status.clone());
            let source = glib::timeout_add_local_once(Duration::from_millis(80), move || {
                pending_ref.borrow_mut().take();
                match preferences::set_brightness(value) {
                    Ok(()) => status.clear(),
                    Err(error) => status.error(Some(&format!(
                        "Could not save the brightness. {}",
                        super::io_message(&error)
                    ))),
                }
            });
            pending.replace(Some(source));
        }
    });
    let slider_ref = slider.downgrade();
    on_preferences_changed(move || {
        let Some(slider) = slider_ref.upgrade() else {
            return false;
        };
        let current = f64::from(preferences::brightness());
        if pending.borrow().is_none() && slider.value() != current {
            slider.block_signal(&change);
            slider.set_value(current);
            slider.unblock_signal(&change);
        }
        true
    });
}

fn mode_name(mode: &control::ModeKey) -> String {
    format!(
        "{} × {} at {:.2} Hz",
        mode[0],
        mode[1],
        f64::from(mode[2]) / 1000.0
    )
}

fn read_modes(status: &serde_json::Value) -> Vec<control::ModeKey> {
    status["modes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(control::key)
        .collect()
}

fn display_modes(content: &gtk::Box) {
    let list = widgets::group(content, Some("Resolution"));
    widgets::group_note(
        &list,
        "Changes last until you sign out. A new mode reverts after 15 seconds unless you keep it.",
    );
    let choose = widgets::row(&list, "Resolution and refresh rate", None);
    let choices = gtk::DropDown::from_strings(&[]);
    choices.set_valign(gtk::Align::Center);
    choose.label_control(&choices);
    choose.add(&choices);
    let confirm = widgets::row(&list, "Try the selected mode", None);
    let apply = widgets::button("Apply");
    let revert = widgets::button("Revert");
    let keep = widgets::button("Keep");
    keep.add_css_class("suggested-action");
    for button in [&apply, &revert, &keep] {
        confirm.add(button);
    }
    let displayed = Rc::new(RefCell::new(Vec::<control::ModeKey>::new()));
    apply.connect_clicked({
        let (displayed, choices, status) = (
            displayed.clone(),
            choices.downgrade(),
            confirm.status.clone(),
        );
        move |_| {
            let Some(choices) = choices.upgrade() else {
                return;
            };
            if let Some(mode) = displayed.borrow().get(choices.selected() as usize) {
                let request = format!("preview {} {} {}", mode[0], mode[1], mode[2]);
                if control::request(&request).is_err() {
                    status.error(Some("The display service did not respond."));
                }
            }
        }
    });
    for (button, command) in [(&keep, "keep"), (&revert, "revert")] {
        let status = confirm.status.clone();
        button.connect_clicked(move |_| {
            if control::request(command).is_err() {
                status.error(Some("The display service did not respond."));
            }
        });
    }
    let previous = Rc::new(Cell::new(None::<control::ModeKey>));
    let update = {
        let (choices, apply, keep, revert) = (
            choices.downgrade(),
            apply.downgrade(),
            keep.downgrade(),
            revert.downgrade(),
        );
        let (choose, confirm) = (choose.clone(), confirm.clone());
        move || -> bool {
            let (Some(choices), Some(apply), Some(keep), Some(revert)) = (
                choices.upgrade(),
                apply.upgrade(),
                keep.upgrade(),
                revert.upgrade(),
            ) else {
                return false;
            };
            let Some(status) = control::status() else {
                choices.set_sensitive(false);
                apply.set_visible(true);
                apply.set_sensitive(false);
                keep.set_visible(false);
                revert.set_visible(false);
                choose.set_subtitle("Available in a native Vantage session.");
                return true;
            };
            choose.set_subtitle("");
            let preview = status["preview"].as_bool().unwrap_or(false);
            let current = control::key(&status["current"]);
            let modes = read_modes(&status);
            let changed = *displayed.borrow() != modes;
            if changed {
                let names: Vec<_> = modes.iter().map(mode_name).collect();
                let names: Vec<_> = names.iter().map(String::as_str).collect();
                displayed.replace(modes);
                previous.set(None);
                choices.set_model(Some(&gtk::StringList::new(&names)));
            }
            if changed || current != previous.get() {
                previous.set(current);
                let index = current
                    .and_then(|mode| displayed.borrow().iter().position(|entry| *entry == mode));
                choices
                    .set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32));
            }
            let has_modes = !displayed.borrow().is_empty();
            choices.set_sensitive(!preview && has_modes);
            if !has_modes {
                choose.set_subtitle("This screen reports no other modes.");
            }
            let selected_other = current.is_some_and(|current| {
                displayed
                    .borrow()
                    .get(choices.selected() as usize)
                    .is_some_and(|mode| *mode != current)
            });
            apply.set_visible(!preview);
            apply.set_sensitive(selected_other);
            keep.set_visible(preview);
            revert.set_visible(preview);
            match status["notice"]
                .as_str()
                .filter(|notice| !notice.is_empty())
            {
                Some(notice) if preview => confirm.status.pending(notice),
                _ => confirm.status.clear(),
            }
            true
        }
    };
    update();
    choices.connect_selected_notify({
        let update = update.clone();
        move |_| {
            update();
        }
    });
    let alive = list.downgrade();
    glib::timeout_add_local(Duration::from_millis(500), move || {
        let Some(list) = alive.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if list.is_mapped() && !update() {
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

#[test]
fn recommendations_use_panel_density_and_ignore_missing_sizes() {
    assert_eq!(recommended_scale(1920, 309), Some(135));
    assert_eq!(recommended_scale(1920, 530), Some(100));
    assert_eq!(recommended_scale(3840, 344), Some(200));
    assert_eq!(recommended_scale(1920, 0), None);
}
