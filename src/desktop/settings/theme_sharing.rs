use std::{cell::Cell, rc::Rc};

use vte4::gtk::{self, gio, glib, prelude::*};

use crate::preferences::{self, Appearance, AppearancePreset, LockClock, theme_file::ThemeParts};

use super::{
    io_message, label, thumbnails,
    widgets::{self, Status},
};

const PARTS: [&str; 4] = [
    "Color palette",
    "Desktop wallpaper",
    "Lock wallpaper",
    "Lock clock",
];

fn selected(options: &[gtk::CheckButton; 4]) -> [bool; 4] {
    std::array::from_fn(|index| options[index].is_active())
}

fn current() -> AppearancePreset {
    preferences::appearance().into()
}

fn apply(parts: ThemeParts) -> Result<(), String> {
    preferences::update_appearance(|appearance| {
        parts.merge((*appearance).into()).apply(appearance);
        Ok(())
    })
    .map_err(|error| io_message(&error))
}

fn describe(parts: ThemeParts) -> String {
    let mut details = Vec::new();
    if let Some(theme) = parts.theme {
        details.push(if theme.mode == crate::palette::Mode::Dark {
            crate::palette::DARK_COLORS[theme.dark_index()].name
        } else {
            crate::palette::LIGHT_COLORS[theme.light_index()].name
        });
    }
    if parts.desktop.is_some() || parts.lock.is_some() {
        details.push("wallpaper");
    }
    if let Some(clock) = parts.clock
        && let Some(index) = LockClock::ALL.iter().position(|&style| style == clock)
    {
        details.push(LockClock::LABELS[index]);
    }
    if details.is_empty() {
        "Theme loaded.".into()
    } else {
        format!("Loaded {}.", details.join(", "))
    }
}

fn preview(parts: ThemeParts, pictures: &[gtk::Picture; 2]) {
    let result = parts.merge(current());
    for ((picture, chosen), wallpaper) in pictures
        .iter()
        .zip([parts.desktop, parts.lock])
        .zip([result.desktop, result.lock])
    {
        picture.set_visible(chosen.is_some());
        if chosen.is_some() {
            thumbnails::load(picture, wallpaper, result.theme.mode, 240);
        }
    }
}

pub(super) fn append(content: &gtk::Box) {
    let list = widgets::group(content, Some("Theme sharing"));
    widgets::group_note(
        &list,
        "Theme files can carry wallpapers, the color palette and the lock clock.",
    );
    let parts_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let parts_title = label("Components");
    parts_title.add_css_class("settings-row-subtitle");
    let flow = gtk::FlowBox::builder()
        .max_children_per_line(4)
        .selection_mode(gtk::SelectionMode::None)
        .build();
    let options = PARTS.map(gtk::CheckButton::with_label);
    for option in &options {
        option.set_active(true);
        flow.append(option);
    }
    parts_box.append(&parts_title);
    parts_box.append(&flow);
    widgets::wide_row(&list, &parts_box);

    let export_row = widgets::row(
        &list,
        "Export",
        Some("Saves the selected components of your current look to a file."),
    );
    let export = widgets::button("Export…");
    export_row.add(&export);

    let open_row = widgets::row(
        &list,
        "Open a theme",
        Some("Preview a theme file before applying it."),
    );
    let import = widgets::button("Open…");
    open_row.add(&import);
    let previews = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let pictures = ["Theme desktop wallpaper", "Theme lock wallpaper"].map(|name| {
        gtk::Picture::builder()
            .alternative_text(name)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Cover)
            .height_request(92)
            .width_request(150)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["settings-thumbnail"])
            .visible(false)
            .build()
    });
    for picture in &pictures {
        previews.append(picture);
    }
    let preview_row = widgets::wide_row(&list, &previews);
    preview_row.set_visible(false);

    let apply_row = widgets::row(
        &list,
        "Apply",
        Some("Uses the selected components from the opened theme."),
    );
    let use_import = widgets::button("Apply");
    use_import.set_sensitive(false);
    let undo = widgets::button("Undo");
    undo.set_sensitive(false);
    apply_row.add(&undo);
    apply_row.add(&use_import);

    let reset_row = widgets::row(
        &list,
        "Reset",
        Some("Returns the selected components to the Vantage defaults."),
    );
    let reset = widgets::button("Reset");
    reset_row.add(&reset);

    let loaded = Rc::new(Cell::new(ThemeParts::default()));
    import.connect_clicked({
        let (loaded, pictures, status, use_import, preview_row) = (
            loaded.clone(),
            pictures.clone(),
            open_row.status.clone(),
            use_import.clone(),
            preview_row.clone(),
        );
        move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let dialog = gtk::FileDialog::builder()
                .title("Open Vantage theme")
                .build();
            let (loaded, pictures, status, use_import, preview_row, button) = (
                loaded.clone(),
                pictures.clone(),
                status.clone(),
                use_import.clone(),
                preview_row.clone(),
                button.downgrade(),
            );
            dialog.open(
                parent.as_ref(),
                gio::Cancellable::NONE,
                move |result| match result {
                    Ok(file) => {
                        let Some(path) = file.path() else {
                            status.error(Some("Choose a theme file stored on this computer."));
                            return;
                        };
                        status.pending("Opening the theme…");
                        if let Some(button) = button.upgrade() {
                            button.set_sensitive(false);
                        }
                        glib::spawn_future_local(async move {
                            let parts = gio::spawn_blocking(move || {
                                ThemeParts::read(&path).map_err(|error| error.to_string())
                            })
                            .await
                            .unwrap_or_else(|_| Err("The theme could not be read.".into()));
                            if let Some(button) = button.upgrade() {
                                button.set_sensitive(true);
                            }
                            match parts {
                                Ok(parts) => {
                                    loaded.set(parts);
                                    preview(parts, &pictures);
                                    preview_row.set_visible(
                                        parts.desktop.is_some() || parts.lock.is_some(),
                                    );
                                    use_import.set_sensitive(true);
                                    status.pending(&describe(parts));
                                }
                                Err(reason) => {
                                    loaded.set(ThemeParts::default());
                                    use_import.set_sensitive(false);
                                    preview_row.set_visible(false);
                                    status.error(Some(&format!(
                                        "Could not open the theme. {reason}"
                                    )));
                                }
                            }
                        });
                    }
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        status.error(Some("Could not open the file chooser."));
                    }
                    Err(_) => (),
                },
            );
        }
    });
    export.connect_clicked({
        let (options, status) = (options.clone(), export_row.status.clone());
        move |button| export_theme(button, selected(&options), &status)
    });

    let previous = Rc::new(Cell::new(None));
    for (button, from_import, status) in [
        (use_import, true, apply_row.status.clone()),
        (reset, false, reset_row.status.clone()),
    ] {
        let (options, loaded, undo, previous) = (
            options.clone(),
            loaded.clone(),
            undo.clone(),
            previous.clone(),
        );
        button.connect_clicked(move |_| {
            let selection = selected(&options);
            let parts = if from_import {
                loaded.get().selected(selection)
            } else {
                ThemeParts::from_preset(Appearance::default().into(), selection)
            };
            let before = parts.matching(current());
            if parts == ThemeParts::default() {
                status.error(Some(
                    "Select at least one component that the theme contains.",
                ));
            } else if parts == before {
                status.pending("These components are already in use.");
            } else {
                match apply(parts) {
                    Ok(()) => {
                        previous.set(Some((before, parts)));
                        undo.set_sensitive(true);
                        status.pending("Applied.");
                    }
                    Err(reason) => {
                        status.error(Some(&format!("Could not apply the theme. {reason}")))
                    }
                }
            }
        });
    }
    let status = apply_row.status.clone();
    undo.connect_clicked(move |button| {
        let Some((before, applied)) = previous.get() else {
            return;
        };
        if applied.matching(current()) == applied {
            if let Err(reason) = apply(before) {
                status.error(Some(&format!("Could not undo. {reason}")));
                return;
            }
            status.pending("Restored your previous look.");
        } else {
            status.pending("The look changed after this action, so nothing was undone.");
        }
        previous.set(None);
        button.set_sensitive(false);
    });
}

fn export_theme(button: &gtk::Button, selection: [bool; 4], status: &Status) {
    let parent = button.root().and_downcast::<gtk::Window>();
    let dialog = gtk::FileDialog::builder()
        .title("Export Vantage theme")
        .initial_name("Vantage-theme.json")
        .build();
    let (status, button) = (status.clone(), button.downgrade());
    dialog.save(
        parent.as_ref(),
        gio::Cancellable::NONE,
        move |result| match result {
            Ok(file) => {
                status.pending("Exporting…");
                if let Some(button) = button.upgrade() {
                    button.set_sensitive(false);
                }
                glib::spawn_future_local(async move {
                    let preset = current();
                    let bytes = gio::spawn_blocking(move || {
                        ThemeParts::from_preset(preset, selection)
                            .encode()
                            .map_err(|error| error.to_string())
                    })
                    .await
                    .unwrap_or_else(|_| Err("The theme could not be prepared.".into()));
                    let written = match bytes {
                        Ok(bytes) => file
                            .replace_contents_future(
                                bytes,
                                None,
                                false,
                                gio::FileCreateFlags::PRIVATE,
                            )
                            .await
                            .map(|_| ())
                            .map_err(|(_, error)| error.message().to_owned()),
                        Err(reason) => Err(reason),
                    };
                    match written {
                        Ok(()) => status.pending("Theme exported."),
                        Err(reason) => {
                            status.error(Some(&format!("Could not export the theme. {reason}")))
                        }
                    }
                    if let Some(button) = button.upgrade() {
                        button.set_sensitive(true);
                    }
                });
            }
            Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                status.error(Some("Could not open the file chooser."));
            }
            Err(_) => (),
        },
    );
}
