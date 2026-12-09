use std::{cell::Cell, rc::Rc};

use vte4::gtk::{self, gdk, glib, prelude::*};

use super::settings::{
    appearance::{TEXT_SIZE_LABELS, TEXT_SIZES, text_size_index},
    error_label, label, set_error, widgets,
};
use crate::{palette::Mode, preferences};

pub(super) fn run() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.vantage.FirstRun")
        .build();
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
        } else {
            show(app);
        }
    });
    app.run_with_args(&["vantage-first-run"])
}

fn show(app: &gtk::Application) {
    let current = preferences::appearance();
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Welcome to Vantage")
        .default_width(520)
        .default_height(520)
        .css_classes(["settings-surface"])
        .build();
    let header = gtk::HeaderBar::builder()
        .decoration_layout(":close")
        .build();
    window.set_titlebar(Some(&header));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 20);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(24);
    content.set_margin_end(24);
    let intro = label("Choose a few basics. You can change them later in Settings.");
    intro.add_css_class("settings-row-subtitle");
    content.append(&intro);

    let appearance = widgets::group(&content, Some("Appearance"));
    let mode_row = widgets::row(&appearance, "Color mode", None);
    let mode = gtk::DropDown::from_strings(&["Dark", "Light"]);
    mode.set_valign(gtk::Align::Center);
    mode.set_selected(u32::from(current.theme.mode == Mode::Light));
    mode_row.label_control(&mode);
    mode_row.add(&mode);

    let accessibility = widgets::group(&content, Some("Accessibility"));
    let text_row = widgets::row(&accessibility, "Text size", None);
    let text = gtk::DropDown::from_strings(&TEXT_SIZE_LABELS);
    text.set_valign(gtk::Align::Center);
    text.set_selected(text_size_index(current.text_size));
    text_row.label_control(&text);
    text_row.add(&text);
    let motion_row = widgets::row(
        &accessibility,
        "Reduce motion",
        Some("Turns off animations and pauses the live wallpaper."),
    );
    let motion = gtk::Switch::builder()
        .active(current.reduce_motion)
        .valign(gtk::Align::Center)
        .build();
    motion_row.label_control(&motion);
    motion_row.add(&motion);

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&content)
        .build();
    let error = error_label();
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.set_halign(gtk::Align::End);
    let skip = gtk::Button::with_label("Skip");
    let finish = gtk::Button::with_label("Continue");
    finish.add_css_class("suggested-action");
    controls.append(&skip);
    controls.append(&finish);
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    footer.set_margin_start(24);
    footer.set_margin_end(24);
    footer.set_margin_bottom(16);
    footer.append(&error);
    footer.append(&controls);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&scroll);
    body.append(&footer);
    window.set_child(Some(&body));
    // A second close goes through even when setup can't be recorded, so the window never traps.
    let warned = Rc::new(Cell::new(false));
    window.connect_close_request({
        let error = error.clone();
        move |_| match preferences::complete_first_run() {
            Ok(()) => glib::Propagation::Proceed,
            Err(_) if warned.get() => glib::Propagation::Proceed,
            Err(reason) => {
                warned.set(true);
                set_error(
                    &error,
                    Some(&format!(
                        "Setup could not be marked as finished, so this window may open again. {}",
                        super::settings::io_message(&reason)
                    )),
                );
                glib::Propagation::Stop
            }
        }
    });
    skip.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    finish.connect_clicked({
        let window = window.downgrade();
        let error = error.clone();
        move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let mode = if mode.selected() == 1 {
                Mode::Light
            } else {
                Mode::Dark
            };
            let size = TEXT_SIZES.get(text.selected() as usize).copied();
            let reduce_motion = motion.is_active();
            let saved = preferences::update_appearance(|appearance| {
                if appearance.theme.mode != mode {
                    appearance.theme = preferences::saved_theme(mode);
                }
                appearance.reduce_motion = reduce_motion;
                if let Some(size) = size {
                    appearance.text_size = size;
                }
                Ok(())
            });
            match saved {
                Ok(()) => window.close(),
                Err(reason) => set_error(
                    &error,
                    Some(&format!(
                        "Could not save your choices. {}",
                        super::settings::io_message(&reason)
                    )),
                ),
            }
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed({
        let window = window.downgrade();
        move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(window) = window.upgrade()
            {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
    super::install_style(&window, false);
    window.present();
}
