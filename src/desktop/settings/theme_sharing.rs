use std::{cell::Cell, rc::Rc};

use vte4::gtk::{self, gdk, gio, glib, prelude::*};

use crate::preferences::{self, Appearance, AppearancePreset, LockClock, theme_file::ThemeParts};

use super::{label, section};

fn selected(options: &[gtk::CheckButton; 4]) -> [bool; 4] {
    std::array::from_fn(|index| options[index].is_active())
}

fn current() -> AppearancePreset {
    preferences::appearance().into()
}

fn apply(parts: ThemeParts) -> std::io::Result<()> {
    preferences::update_appearance(|appearance| {
        parts.merge((*appearance).into()).apply(appearance);
        Ok(())
    })
}

fn preview(parts: ThemeParts, pictures: &[gtk::Picture; 2], status: &gtk::Label) {
    let result = parts.merge(current());
    for ((picture, chosen), wallpaper) in pictures
        .iter()
        .zip([parts.desktop, parts.lock])
        .zip([result.desktop, result.lock])
    {
        picture.set_visible(chosen.is_some());
        if chosen.is_some() {
            let bytes =
                glib::Bytes::from_owned(crate::wallpaper::art_for(wallpaper, result.theme.mode));
            if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
                picture.set_paintable(Some(&texture));
            }
        }
    }
    let mut details = Vec::new();
    if let Some(theme) = parts.theme {
        let colors = if theme.mode == crate::palette::Mode::Dark {
            crate::palette::DARK_COLORS[theme.dark_index()].name
        } else {
            crate::palette::LIGHT_COLORS[theme.light_index()].name
        };
        details.push(colors);
    }
    if let Some(clock) = parts.clock
        && let Some(index) = LockClock::ALL.iter().position(|&style| style == clock)
    {
        details.push(LockClock::LABELS[index]);
    }
    status.set_label(&if details.is_empty() {
        "Theme loaded. Select components to apply.".into()
    } else {
        format!(
            "Theme loaded with {}. Select components to apply.",
            details.join(" and ")
        )
    });
}

pub(super) fn append(content: &gtk::Box) {
    let group = section(content, "Theme sharing");
    let options = [
        "Color palette",
        "Desktop wallpaper",
        "Lock wallpaper",
        "Lock clock",
    ]
    .map(gtk::CheckButton::with_label);
    for option in &options {
        option.set_active(true);
        group.append(option);
    }
    let files = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let import = gtk::Button::with_label("Open theme file");
    let export = gtk::Button::with_label("Export selected");
    files.append(&import);
    files.append(&export);
    group.append(&files);

    let previews = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let pictures = ["Imported desktop wallpaper", "Imported lock wallpaper"].map(|name| {
        gtk::Picture::builder()
            .alternative_text(name)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Cover)
            .height_request(92)
            .width_request(100)
            .hexpand(true)
            .visible(false)
            .build()
    });
    for picture in &pictures {
        previews.append(picture);
    }
    group.append(&previews);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let use_import = gtk::Button::with_label("Apply selected");
    use_import.set_sensitive(false);
    let reset = gtk::Button::with_label("Reset selected");
    let undo = gtk::Button::with_label("Undo");
    undo.set_sensitive(false);
    actions.append(&use_import);
    actions.append(&reset);
    actions.append(&undo);
    group.append(&actions);
    let status = label("Theme files can share wallpapers, the color palette, and the lock clock.");
    group.append(&status);

    let loaded = Rc::new(Cell::new(ThemeParts::default()));
    import.connect_clicked({
        let (loaded, pictures, status, use_import) = (
            loaded.clone(),
            pictures.clone(),
            status.clone(),
            use_import.clone(),
        );
        move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let dialog = gtk::FileDialog::builder()
                .title("Open Vantage theme")
                .build();
            let (loaded, pictures, status, use_import) = (
                loaded.clone(),
                pictures.clone(),
                status.clone(),
                use_import.clone(),
            );
            dialog.open(
                parent.as_ref(),
                gio::Cancellable::NONE,
                move |result| match result {
                    Ok(file) => {
                        let parts = file
                            .path()
                            .ok_or_else(|| std::io::Error::other("Choose a local theme file."))
                            .and_then(|path| ThemeParts::read(&path));
                        match parts {
                            Ok(parts) => {
                                loaded.set(parts);
                                preview(parts, &pictures, &status);
                                use_import.set_sensitive(true);
                            }
                            Err(error) => {
                                loaded.set(ThemeParts::default());
                                use_import.set_sensitive(false);
                                for picture in &pictures {
                                    picture.set_visible(false);
                                }
                                status.set_label(&format!("Could not open the theme. {error}"));
                            }
                        }
                    }
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        status.set_label(&format!("Could not open the theme picker. {error}"));
                    }
                    Err(_) => (),
                },
            );
        }
    });
    export.connect_clicked({
        let (options, status) = (options.clone(), status.clone());
        move |button| {
            let bytes = match ThemeParts::from_preset(current(), selected(&options)).encode() {
                Ok(bytes) => bytes,
                Err(error) => {
                    status.set_label(&error.to_string());
                    return;
                }
            };
            let parent = button.root().and_downcast::<gtk::Window>();
            let dialog = gtk::FileDialog::builder()
                .title("Export Vantage theme")
                .initial_name("Vantage-theme.json")
                .build();
            let status = status.clone();
            dialog.save(
                parent.as_ref(),
                gio::Cancellable::NONE,
                move |result| match result {
                    Ok(file) => match file.replace_contents(
                        &bytes,
                        None,
                        false,
                        gio::FileCreateFlags::PRIVATE,
                        gio::Cancellable::NONE,
                    ) {
                        Ok(_) => status.set_label("Theme exported."),
                        Err(error) => {
                            status.set_label(&format!("Could not export the theme. {error}"))
                        }
                    },
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        status.set_label(&format!("Could not open the export picker. {error}"));
                    }
                    Err(_) => (),
                },
            );
        }
    });

    let previous = Rc::new(Cell::new(None));
    for (button, from_import) in [(use_import, true), (reset, false)] {
        let (options, loaded, undo, previous, status) = (
            options.clone(),
            loaded.clone(),
            undo.clone(),
            previous.clone(),
            status.clone(),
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
                status.set_label("Select at least one available theme component.");
            } else if parts == before {
                status.set_label("The selected components are already applied.");
            } else {
                match apply(parts) {
                    Ok(()) => {
                        previous.set(Some((before, parts)));
                        undo.set_sensitive(true);
                        status.set_label("Theme components applied.");
                    }
                    Err(error) => status.set_label(&format!("Could not apply the theme. {error}")),
                }
            }
        });
    }
    undo.connect_clicked(move |button| {
        let Some((before, applied)) = previous.get() else {
            return;
        };
        if applied.matching(current()) == applied {
            if let Err(error) = apply(before) {
                status.set_label(&format!("Could not undo the theme. {error}"));
                return;
            }
            status.set_label("Previous theme components restored.");
        } else {
            status.set_label("Theme components changed after this action.");
        }
        previous.set(None);
        button.set_sensitive(false);
    });
}
