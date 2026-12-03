use vte4::gtk::{self, gdk, glib, prelude::*};

use super::settings::{
    appearance::{TEXT_SIZES, text_size_choices},
    error_label, label, section, set_error,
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
        .default_width(510)
        .default_height(510)
        .build();
    let header = gtk::HeaderBar::builder()
        .decoration_layout(":close")
        .build();
    window.set_titlebar(Some(&header));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.append(&label("You can change these choices later in Settings."));

    let appearance = section(&content, "Appearance");
    let mode = gtk::DropDown::from_strings(&["Dark", "Light"]);
    mode.update_property(&[gtk::accessible::Property::Label("Color mode")]);
    mode.set_selected(u32::from(current.theme.mode == Mode::Light));
    appearance.append(&mode);

    let accessibility = section(&content, "Accessibility");
    let text_label = label("App text size");
    let text = text_size_choices(current.text_size);
    text_label.set_mnemonic_widget(Some(&text));
    let motion = gtk::CheckButton::with_label("Reduce motion");
    motion.set_active(current.reduce_motion);
    accessibility.append(&text_label);
    accessibility.append(&text);
    accessibility.append(&motion);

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
    footer.set_margin_start(20);
    footer.set_margin_end(20);
    footer.set_margin_bottom(16);
    footer.append(&error);
    footer.append(&controls);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&scroll);
    body.append(&footer);
    window.set_child(Some(&body));
    window.connect_close_request({
        let error = error.clone();
        move |_| match preferences::complete_first_run() {
            Ok(()) => glib::Propagation::Proceed,
            Err(reason) => {
                report(&error, &reason);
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
        move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let mut appearance = preferences::appearance();
            let mode = if mode.selected() == 1 {
                Mode::Light
            } else {
                Mode::Dark
            };
            if appearance.theme.mode != mode {
                appearance.theme = preferences::saved_theme(mode);
            }
            appearance.reduce_motion = motion.is_active();
            if let Some(&size) = TEXT_SIZES.get(text.selected() as usize) {
                appearance.text_size = size;
            }
            match preferences::set_appearance(appearance) {
                Ok(()) => window.close(),
                Err(reason) => report(&error, &reason),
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

fn report(label: &gtk::Label, error: &std::io::Error) {
    set_error(
        label,
        Some(&format!("Could not save setup choices. {error}")),
    );
}
