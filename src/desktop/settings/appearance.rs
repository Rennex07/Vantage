use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use vte4::gtk::{self, gdk, gdk_pixbuf, gio, glib, prelude::*};

use super::{
    follow_appearance as follow, label, on_preferences_changed, save_appearance, thumbnails,
    widgets::{self, Row, Status},
};
use crate::palette::{DARK_COLORS, LIGHT_COLORS, Mode, Theme};
use crate::preferences::{
    self, Appearance, AppearancePreset, Effects, LockClock, TextSize, WallpaperChoice,
    WallpaperMotion, theme_file::ThemeParts, wallpaper_asset,
};

pub(in crate::desktop) const TEXT_SIZES: [TextSize; 3] =
    [TextSize::Default, TextSize::Large, TextSize::ExtraLarge];
pub(in crate::desktop) const TEXT_SIZE_LABELS: [&str; 3] =
    ["Default (100%)", "Large (125%)", "Extra large (150%)"];
const EFFECTS: [Effects; 3] = [Effects::Full, Effects::Balanced, Effects::Reduced];
const PRESET_PARTS: [&str; 4] = [
    "Color palette",
    "Desktop wallpaper",
    "Lock wallpaper",
    "Lock clock",
];

pub(in crate::desktop) fn text_size_index(current: TextSize) -> u32 {
    TEXT_SIZES
        .iter()
        .position(|size| *size == current)
        .unwrap_or(0) as u32
}

fn mode_index(mode: Mode) -> u32 {
    u32::from(mode == Mode::Light)
}

fn effects_index(effects: Effects) -> u32 {
    EFFECTS
        .iter()
        .position(|item| *item == effects)
        .unwrap_or(1) as u32
}

fn motion_index(motion: WallpaperMotion) -> u32 {
    WallpaperMotion::ALL
        .iter()
        .position(|item| *item == motion)
        .unwrap_or_default() as u32
}

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("Appearance");
    let current = preferences::appearance();

    let presets = presets(&content);
    let style = widgets::group(&content, Some("Customize colors"));
    let (mode_row, mode) = widgets::dropdown_row(
        &style,
        "Color mode",
        None,
        &["Dark", "Light"],
        mode_index(current.theme.mode),
        |index| {
            let next = if index == 1 { Mode::Light } else { Mode::Dark };
            save_appearance(|appearance| {
                if appearance.theme.mode != next {
                    appearance.theme = preferences::saved_theme(next);
                }
            })
        },
    );
    let palettes = Palettes::new();
    widgets::wide_row(&style, &palettes.widget);
    let matching = widgets::row(
        &style,
        "Match wallpaper",
        Some("Picks the palette closest to the desktop wallpaper colors."),
    );
    let match_button = widgets::button("Match");
    matching.add(&match_button);
    match_button.connect_clicked({
        let status = matching.status.clone();
        move |button| match_wallpaper(button, &status)
    });

    let wallpapers = widgets::group(&content, Some("Wallpaper"));
    let desktop = WallpaperRow::new(&wallpapers, false);
    let lock = WallpaperRow::new(&wallpapers, true);
    let (_, motion) = widgets::dropdown_row(
        &wallpapers,
        "Live wallpaper",
        Some(
            "Animates the Contours wallpaper. Pauses in fullscreen, with Battery Saver and with Reduce motion.",
        ),
        &WallpaperMotion::LABELS,
        motion_index(current.wallpaper_motion),
        |index| {
            let Some(&choice) = WallpaperMotion::ALL.get(index as usize) else {
                return Ok(());
            };
            save_appearance(|appearance| {
                appearance.wallpaper_motion = choice;
                if choice != WallpaperMotion::Off {
                    appearance.desktop_wallpaper = WallpaperChoice::Contours;
                }
            })
        },
    );

    let effects_group = widgets::group(&content, Some("Effects"));
    let (effects_row, effects) = widgets::dropdown_row(
        &effects_group,
        "Glass effects",
        Some("Blur and translucency on panels and windows."),
        &["Full", "Balanced", "Reduced"],
        effects_index(current.effects),
        |index| {
            if effects_reason(&preferences::appearance()).is_some() {
                return Ok(());
            }
            let choice = EFFECTS[(index as usize).min(2)];
            save_appearance(|appearance| appearance.effects = choice)
        },
    );

    let advanced_label = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let advanced_title = label("Advanced");
    advanced_title.add_css_class("settings-group-title");
    let advanced_hint = label("Automatic color mode and theme files");
    advanced_hint.add_css_class("settings-row-subtitle");
    advanced_label.append(&advanced_title);
    advanced_label.append(&advanced_hint);
    let advanced = gtk::Expander::builder()
        .label_widget(&advanced_label)
        .css_classes(["settings-advanced"])
        .build();
    let advanced_content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    advanced_content.set_margin_top(12);
    advanced.set_child(Some(&advanced_content));
    content.append(&advanced);
    let schedule = color_schedule(&advanced_content);

    super::theme_sharing::append(&advanced_content);

    follow(&content, {
        let (mode, palettes, mode_row, motion) = (
            mode.downgrade(),
            palettes.clone(),
            mode_row.clone(),
            motion.downgrade(),
        );
        move |appearance| {
            if let Some(mode) = mode.upgrade() {
                mode.set_selected(mode_index(appearance.theme.mode));
                mode.set_sensitive(appearance.color_schedule.is_none());
            }
            mode_row.set_subtitle(&match appearance.color_schedule {
                Some((light, dark)) => format!(
                    "Light from {light:02}:00 and dark from {dark:02}:00. Change this under Advanced."
                ),
                None => String::new(),
            });
            palettes.sync(&appearance);
            desktop.sync(appearance);
            lock.sync(appearance);
            if let Some(motion) = motion.upgrade() {
                motion.set_selected(motion_index(appearance.wallpaper_motion));
            }
            schedule(appearance);
            presets(appearance);
        }
    });
    let update_effects = {
        let (effects, row) = (effects.downgrade(), effects_row);
        move || {
            let Some(effects) = effects.upgrade() else {
                return false;
            };
            sync_effects(&effects, &row);
            true
        }
    };
    update_effects();
    let effects_ref = effects.downgrade();
    on_preferences_changed(update_effects.clone());
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(effects) = effects_ref.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if effects.is_mapped() {
            update_effects();
        }
        glib::ControlFlow::Continue
    });
    content
}

fn effects_reason(appearance: &Appearance) -> Option<&'static str> {
    let status = crate::graphics::effects_status();
    match status.as_ref().map(|(capability, _)| capability.as_str()) {
        Some("available") if appearance.reduce_transparency => {
            Some("Off because Reduce transparency is on in Accessibility.")
        }
        Some("available") => None,
        Some("failed") => Some("Glass rendering failed in this session, so surfaces stay solid."),
        Some("unavailable") => Some("This graphics mode can't draw glass, so surfaces stay solid."),
        _ => Some("Glass effects are available in a Vantage session."),
    }
}

fn sync_effects(effects: &gtk::DropDown, row: &Row) {
    let appearance = preferences::appearance();
    let reason = effects_reason(&appearance);
    let selected = if reason.is_some() {
        2
    } else {
        effects_index(appearance.effects)
    };
    effects.set_sensitive(reason.is_none());
    if effects.selected() != selected {
        effects.set_selected(selected);
    }
    let pending = reason.is_none()
        && crate::graphics::effects_status()
            .is_some_and(|(_, effective)| effective != appearance.effects);
    match (reason, pending) {
        (Some(reason), _) => row.status.pending(reason),
        (None, true) => row.status.pending("Applying…"),
        (None, false) => row.status.clear(),
    }
}

fn match_wallpaper(button: &gtk::Button, status: &Status) {
    let appearance = preferences::appearance();
    button.set_sensitive(false);
    status.pending("Reading wallpaper colors…");
    let (button, status) = (button.downgrade(), status.clone());
    glib::spawn_future_local(async move {
        let (wallpaper, mode) = (appearance.desktop_wallpaper, appearance.theme.mode);
        let result = gio::spawn_blocking(move || {
            crate::wallpaper::matching_palette(wallpaper, mode).map_err(|error| error.to_string())
        })
        .await
        .unwrap_or_else(|_| Err("The wallpaper could not be read.".into()));
        let saved = result.and_then(|theme| save_appearance(|appearance| appearance.theme = theme));
        match saved {
            Ok(()) => status.clear(),
            Err(reason) => status.error(Some(&format!("Could not match the wallpaper. {reason}"))),
        }
        if let Some(button) = button.upgrade() {
            button.set_sensitive(true);
        }
    });
}

#[derive(Clone)]
struct Palettes {
    widget: gtk::Box,
    dark: gtk::FlowBox,
    light: gtk::FlowBox,
    dark_title: gtk::Label,
    light_title: gtk::Label,
    updating: Rc<Cell<bool>>,
}

impl Palettes {
    fn new() -> Self {
        let updating = Rc::new(Cell::new(false));
        let error = widgets::error_label();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let dark_title = label("Dark palette");
        let light_title = label("Light palette");
        for title in [&dark_title, &light_title] {
            title.add_css_class("settings-row-subtitle");
        }
        let dark = color_grid(Mode::Dark, &error, &updating);
        let light = color_grid(Mode::Light, &error, &updating);
        widget.append(&light_title);
        widget.append(&light);
        widget.append(&dark_title);
        widget.append(&dark);
        widget.append(&error);
        Self {
            widget,
            dark,
            light,
            dark_title,
            light_title,
            updating,
        }
    }

    fn sync(&self, appearance: &Appearance) {
        let scheduled = appearance.color_schedule.is_some();
        let dark = scheduled || appearance.theme.mode == Mode::Dark;
        let light = scheduled || appearance.theme.mode == Mode::Light;
        self.dark.set_visible(dark);
        self.light.set_visible(light);
        self.dark_title.set_visible(scheduled);
        self.light_title.set_visible(scheduled);
        self.updating.set(true);
        for (grid, mode) in [(&self.dark, Mode::Dark), (&self.light, Mode::Light)] {
            let theme = if appearance.theme.mode == mode {
                appearance.theme
            } else {
                preferences::saved_theme(mode)
            };
            select_color(grid, theme);
        }
        self.updating.set(false);
    }
}

/// Marks the chosen palette without using FlowBox selection, which follows keyboard focus.
fn select_color(grid: &gtk::FlowBox, theme: Theme) {
    let chosen = match theme.mode {
        Mode::Dark => theme.dark_index(),
        Mode::Light => theme.light_index(),
    } as i32;
    let mut index = 0;
    while let Some(child) = grid.child_at_index(index) {
        let selected = index == chosen;
        if selected {
            child.add_css_class("chosen");
        } else {
            child.remove_css_class("chosen");
        }
        child.update_state(&[gtk::accessible::State::Selected(Some(selected))]);
        index += 1;
    }
}

fn color_grid(mode: Mode, error: &gtk::Label, updating: &Rc<Cell<bool>>) -> gtk::FlowBox {
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .activate_on_single_click(true)
        .homogeneous(true)
        .min_children_per_line(2)
        .max_children_per_line(4)
        .column_spacing(8)
        .row_spacing(8)
        .css_classes(["color-grid"])
        .build();
    let (choices, theme_for_index, accessible_label): (&[_], fn(usize) -> Theme, _) = match mode {
        Mode::Dark => (&DARK_COLORS, Theme::dark, "Dark color palette"),
        Mode::Light => (&LIGHT_COLORS, Theme::light, "Light color palette"),
    };
    grid.update_property(&[gtk::accessible::Property::Label(accessible_label)]);
    for (index, choice) in choices.iter().enumerate() {
        let theme = theme_for_index(index);
        let accent = theme.colors().accent;
        let card = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        let chip = gtk::DrawingArea::builder()
            .content_width(24)
            .content_height(24)
            .valign(gtk::Align::Center)
            .build();
        chip.set_draw_func(move |_, context, w, h| {
            use crate::shell::theme;
            theme::rounded(
                context,
                (1.0, 1.0, f64::from(w) - 2.0, f64::from(h) - 2.0),
                12.0,
            );
            theme::ink(context, accent, 1.0);
            let _ = context.fill();
        });
        card.append(&chip);
        let name = gtk::Label::new(Some(choice.name));
        name.set_xalign(0.0);
        card.append(&name);
        let entry = gtk::FlowBoxChild::new();
        entry.update_property(&[gtk::accessible::Property::Label(choice.name)]);
        entry.set_child(Some(&card));
        grid.append(&entry);
    }
    // Click, Enter or Space chooses a palette; moving focus never saves.
    let error = error.clone();
    let updating = updating.clone();
    grid.connect_child_activated(move |grid, child| {
        if updating.get() {
            return;
        }
        let theme = theme_for_index(child.index() as usize);
        let failure = save_appearance(|appearance| appearance.theme = theme).err();
        super::set_error(&error, failure.as_deref());
        select_color(
            grid,
            if failure.is_some() {
                preferences::saved_theme(mode)
            } else {
                theme
            },
        );
    });
    grid
}

struct WallpaperRow {
    row: Row,
    choices: gtk::DropDown,
    names: gtk::StringList,
    picture: gtk::Picture,
    imported: Rc<Cell<Option<wallpaper_asset::AssetId>>>,
    updating: Rc<Cell<bool>>,
    lock: bool,
}

impl WallpaperRow {
    fn new(list: &gtk::ListBox, lock: bool) -> Rc<Self> {
        let row = widgets::row(
            list,
            if lock { "Lock screen" } else { "Desktop" },
            lock.then_some("Also used by the always-on display."),
        );
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .width_request(104)
            .height_request(58)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["settings-thumbnail"])
            .valign(gtk::Align::Center)
            .build();
        let names = gtk::StringList::new(&WallpaperChoice::LABELS);
        let choices = gtk::DropDown::builder()
            .model(&names)
            .valign(gtk::Align::Center)
            .build();
        row.label_control(&choices);
        let import = widgets::button("Import…");
        import.set_tooltip_text(Some("Use your own PNG or JPEG image"));
        row.add(&picture);
        row.add(&choices);
        row.add(&import);
        let this = Rc::new(Self {
            row,
            choices,
            names,
            picture,
            imported: Rc::new(Cell::new(None)),
            updating: Rc::new(Cell::new(false)),
            lock,
        });
        this.choices.connect_selected_notify({
            let this = Rc::downgrade(&this);
            move |choices| {
                let Some(this) = this.upgrade() else { return };
                if this.updating.get() {
                    return;
                }
                let choice = WallpaperChoice::ALL
                    .get(choices.selected() as usize)
                    .copied()
                    .or_else(|| this.imported.get().map(WallpaperChoice::Custom));
                let Some(choice) = choice else { return };
                let lock = this.lock;
                let result = save_appearance(|appearance| {
                    if lock {
                        appearance.lock_wallpaper = choice;
                    } else {
                        appearance.desktop_wallpaper = choice;
                    }
                });
                this.row.status.error(result.err().as_deref());
                this.sync(preferences::appearance());
            }
        });
        import.connect_clicked({
            let status = this.row.status.clone();
            move |button| import_wallpaper(button, lock, &status)
        });
        this
    }

    fn sync(&self, appearance: Appearance) {
        let choice = if self.lock {
            appearance.lock_wallpaper
        } else {
            appearance.desktop_wallpaper
        };
        let index = if let WallpaperChoice::Custom(id) = choice {
            self.imported.set(Some(id));
            if self.names.n_items() == WallpaperChoice::ALL.len() as u32 {
                self.names.append("Imported image");
            }
            WallpaperChoice::ALL.len() as u32
        } else {
            WallpaperChoice::ALL
                .iter()
                .position(|item| *item == choice)
                .unwrap_or_default() as u32
        };
        if self.choices.selected() != index {
            self.updating.set(true);
            self.choices.set_selected(index);
            self.updating.set(false);
        }
        self.picture
            .set_alternative_text(self.names.string(index).as_deref());
        thumbnails::load(&self.picture, choice, appearance.theme.mode, 240);
    }
}

struct LoadedImage {
    image: image::DynamicImage,
    preview: image::DynamicImage,
}

fn load_image(path: &Path) -> Result<LoadedImage, String> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff];
    let bytes = wallpaper_asset::read_image_file(path).map_err(|error| error.to_string())?;
    let image = if bytes.starts_with(PNG) {
        wallpaper_asset::decode_png(&bytes).map_err(|error| error.to_string())?
    } else if bytes.starts_with(JPEG) {
        decode_with_pixbuf(&bytes)?
    } else {
        return Err("Choose a PNG or JPEG image.".into());
    };
    if image.width() == 0 || image.height() == 0 {
        return Err("The image is empty.".into());
    }
    let preview = image.thumbnail(720, 720);
    Ok(LoadedImage { image, preview })
}

fn decode_with_pixbuf(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    const MAX_EDGE: i32 = 4096;
    let loader = gdk_pixbuf::PixbufLoader::new();
    // Large photos are scaled while decoding; saved wallpapers stay at 2560 px or less.
    loader.connect_size_prepared(|loader, width, height| {
        let edge = width.max(height);
        if edge > MAX_EDGE {
            let scale = f64::from(MAX_EDGE) / f64::from(edge);
            loader.set_size(
                ((f64::from(width) * scale).round() as i32).max(1),
                ((f64::from(height) * scale).round() as i32).max(1),
            );
        }
    });
    let unreadable = |_: glib::Error| "The image could not be read.".to_owned();
    loader.write(bytes).map_err(unreadable)?;
    loader.close().map_err(unreadable)?;
    let pixbuf = loader
        .pixbuf()
        .ok_or_else(|| "The image could not be read.".to_owned())?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (width, height) = (pixbuf.width() as u32, pixbuf.height() as u32);
    let channels = pixbuf.n_channels() as usize;
    let stride = pixbuf.rowstride() as usize;
    let data = pixbuf.read_pixel_bytes();
    let row = width as usize * channels;
    let mut pixels = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        let start = y * stride;
        pixels.extend_from_slice(
            data.get(start..start + row)
                .ok_or_else(|| "The image data is incomplete.".to_owned())?,
        );
    }
    let invalid = || "The image data is incomplete.".to_owned();
    Ok(match channels {
        4 => image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(width, height, pixels).ok_or_else(invalid)?,
        ),
        3 => image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(width, height, pixels).ok_or_else(invalid)?,
        ),
        _ => return Err("This image format is unsupported.".into()),
    })
}

fn import_wallpaper(button: &gtk::Button, lock: bool, status: &Status) {
    let Some(parent) = button.root().and_downcast::<gtk::Window>() else {
        return;
    };
    let images = gtk::FileFilter::new();
    images.set_name(Some("PNG and JPEG images"));
    images.add_mime_type("image/png");
    images.add_mime_type("image/jpeg");
    let picker = gtk::FileDialog::builder()
        .title("Choose a wallpaper")
        .default_filter(&images)
        .build();
    let (window, status, button) = (parent.downgrade(), status.clone(), button.downgrade());
    picker.open(
        Some(&parent),
        gio::Cancellable::NONE,
        move |result| match result {
            Ok(file) => {
                let Some(path) = file.path() else {
                    status.error(Some("Choose an image stored on this computer."));
                    return;
                };
                status.pending("Opening the image…");
                if let Some(button) = button.upgrade() {
                    button.set_sensitive(false);
                }
                glib::spawn_future_local(async move {
                    let loaded = gio::spawn_blocking(move || load_image(&path))
                        .await
                        .unwrap_or_else(|_| Err("The image could not be read.".into()));
                    if let Some(button) = button.upgrade() {
                        button.set_sensitive(true);
                    }
                    match loaded {
                        Ok(image) => {
                            status.clear();
                            if let Some(parent) = window.upgrade() {
                                crop_wallpaper(&parent, image, lock, &status);
                            }
                        }
                        Err(reason) => {
                            status.error(Some(&format!("Could not open the image. {reason}")))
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

fn rgba_texture(image: &image::DynamicImage) -> gdk::Texture {
    let image = image.to_rgba8();
    thumbnails::texture(image.width(), image.height(), image.into_raw())
}

fn crop_wallpaper(parent: &gtk::Window, loaded: LoadedImage, lock: bool, status: &Status) {
    let ratio = parent
        .surface()
        .and_then(|surface| WidgetExt::display(parent).monitor_at_surface(&surface))
        .map(|monitor| monitor.geometry())
        .filter(|geometry| geometry.width() > 0 && geometry.height() > 0)
        .map_or(1.6, |geometry| {
            f64::from(geometry.width()) / f64::from(geometry.height())
        });
    let dialog = gtk::Window::builder()
        .title("Frame wallpaper")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(520)
        .css_classes(["settings-surface"])
        .build();
    let content = widgets::page("Frame wallpaper");
    let preview = gtk::Picture::builder()
        .height_request(220)
        .can_shrink(true)
        .alternative_text("Wallpaper crop preview")
        .content_fit(gtk::ContentFit::Contain)
        .build();
    content.append(&preview);
    let controls = widgets::group(&content, None);
    let x = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
    let y = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
    x.set_value(0.5);
    y.set_value(0.5);
    let input_ratio = f64::from(loaded.image.width()) / f64::from(loaded.image.height());
    x.set_sensitive(input_ratio > ratio);
    y.set_sensitive(input_ratio < ratio);
    let preview_source = Rc::new(loaded.preview);
    let update = {
        let (x, y, preview) = (x.downgrade(), y.downgrade(), preview.downgrade());
        move || {
            let (Some(x), Some(y), Some(preview)) = (x.upgrade(), y.upgrade(), preview.upgrade())
            else {
                return;
            };
            let cropped = wallpaper_asset::frame(&preview_source, ratio, x.value(), y.value());
            preview.set_paintable(Some(&rgba_texture(&cropped)));
        }
    };
    update();
    for (title, control) in [("Horizontal position", &x), ("Vertical position", &y)] {
        let row = widgets::row(&controls, title, None);
        row.expand_control();
        control.set_hexpand(true);
        row.label_control(control);
        row.add(control);
        control.connect_value_changed({
            let update = update.clone();
            move |_| update()
        });
    }
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel = widgets::button("Cancel");
    let apply = widgets::button("Use wallpaper");
    apply.add_css_class("suggested-action");
    actions.append(&cancel);
    actions.append(&apply);
    let result = widgets::error_label();
    content.append(&result);
    content.append(&actions);
    cancel.connect_clicked({
        let dialog = dialog.downgrade();
        move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        }
    });
    let image = Arc::new(loaded.image);
    apply.connect_clicked({
        let dialog = dialog.downgrade();
        let status = status.clone();
        move |button| {
            let (image, horizontal, vertical) = (image.clone(), x.value(), y.value());
            button.set_label("Saving…");
            button.set_sensitive(false);
            super::set_error(&result, None);
            let (dialog, status, result, button) = (
                dialog.clone(),
                status.clone(),
                result.clone(),
                button.downgrade(),
            );
            glib::spawn_future_local(async move {
                let saved = gio::spawn_blocking(move || {
                    let cropped = wallpaper_asset::frame(&image, ratio, horizontal, vertical);
                    wallpaper_asset::save(&cropped).map_err(|error| error.to_string())
                })
                .await
                .unwrap_or_else(|_| Err("The wallpaper could not be saved.".into()))
                .and_then(|id| {
                    save_appearance(|appearance| {
                        if lock {
                            appearance.lock_wallpaper = WallpaperChoice::Custom(id);
                        } else {
                            appearance.desktop_wallpaper = WallpaperChoice::Custom(id);
                        }
                    })
                });
                match saved {
                    Ok(()) => {
                        status.clear();
                        if let Some(dialog) = dialog.upgrade() {
                            dialog.close();
                        }
                    }
                    Err(reason) => {
                        super::set_error(
                            &result,
                            Some(&format!("Could not save the wallpaper. {reason}")),
                        );
                        if let Some(button) = button.upgrade() {
                            button.set_label("Use wallpaper");
                            button.set_sensitive(true);
                        }
                    }
                }
            });
        }
    });
    let scroll = gtk::ScrolledWindow::builder()
        .child(&content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    dialog.set_child(Some(&scroll));
    super::close_on_escape(&dialog);
    dialog.present();
}

fn color_schedule(parent: &gtk::Box) -> impl Fn(Appearance) + 'static {
    let list = widgets::group(parent, Some("Automatic color mode"));
    let (day, night) = preferences::appearance().color_schedule.unwrap_or((7, 19));
    let hours = Rc::new(Cell::new((day, night)));
    let (_, enabled) = widgets::switch_row(
        &list,
        "Switch automatically",
        Some("Uses your light palette by day and your dark palette at night."),
        preferences::appearance().color_schedule.is_some(),
        {
            let hours = hours.clone();
            move |on| {
                let times = on.then(|| hours.get());
                save_appearance(|appearance| appearance.color_schedule = times)
            }
        },
    );
    let mut controls = Vec::new();
    for light in [true, false] {
        let hours = hours.clone();
        let (row, choice) = widgets::hour_row(
            &list,
            if light { "Light from" } else { "Dark from" },
            if light { day } else { night },
            move |hour| {
                let (day, night) = hours.get();
                let next = if light { (hour, night) } else { (day, hour) };
                if next.0 == next.1 {
                    return Err("Light and dark need different start times.".into());
                }
                hours.set(next);
                save_appearance(|appearance| {
                    if appearance.color_schedule.is_some() {
                        appearance.color_schedule = Some(next);
                    }
                })
            },
        );
        enabled
            .bind_property("active", &row.row, "sensitive")
            .sync_create()
            .build();
        controls.push(choice);
    }
    let (enabled, controls) = (
        enabled.downgrade(),
        controls
            .iter()
            .map(|choice| choice.downgrade())
            .collect::<Vec<_>>(),
    );
    move |appearance| {
        let Some(enabled) = enabled.upgrade() else {
            return;
        };
        enabled.set_active(appearance.color_schedule.is_some());
        if let Some((day, night)) = appearance.color_schedule {
            hours.set((day, night));
            for (control, hour) in controls.iter().zip([day, night]) {
                if let Some(control) = control.upgrade() {
                    control.set_selected(u32::from(hour));
                }
            }
        }
    }
}

const THEMES: [&str; 6] = ["Contours", "Opal", "Lagoon", "Orchid", "Ember", "Mist"];
const PERSONAL: usize = THEMES.len();

fn selected_preset(index: usize) -> AppearancePreset {
    use WallpaperChoice::{Contours, Opal, Palette};
    let (theme, desktop, lock, clock) = match index {
        PERSONAL => return preferences::personal_preset().unwrap_or_else(|| selected_preset(0)),
        1 => (Theme::light(0), Palette, Palette, LockClock::Contours),
        2 => (Theme::dark(3), Palette, Contours, LockClock::Compact),
        3 => (Theme::dark(1), Palette, Opal, LockClock::Classic),
        4 => (Theme::dark(5), Palette, Palette, LockClock::Classic),
        5 => (Theme::light(2), Palette, Contours, LockClock::Compact),
        _ => (Theme::dark(0), Palette, Palette, LockClock::Contours),
    };
    AppearancePreset {
        theme,
        desktop,
        lock,
        clock,
    }
}

fn theme_card(name: &str, theme: Theme) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .css_classes(["theme-card"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(name)]);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let sample = gtk::DrawingArea::builder()
        .content_width(96)
        .content_height(54)
        .build();
    let colors = theme.colors();
    sample.set_draw_func(move |_, ctx, width, height| {
        let w = f64::from(width);
        let h = f64::from(height);
        let block = |x, y, width, height, r, color| {
            crate::shell::theme::rounded(ctx, (x, y, width, height), r);
            crate::shell::theme::ink(ctx, color, 1.);
            let _ = ctx.fill();
        };
        block(0., 0., w, h, 8., colors.base);
        block(0.08 * w, 8., 0.5 * w, 30., 5., colors.accent);
        block(0.28 * w, 14., 0.64 * w, 33., 6., colors.raised);
        block(0.35 * w, 22., 0.24 * w, 4., 2., colors.text);
        block(0.35 * w, 32., 0.45 * w, 3., 1.5, colors.muted);
        block(0.35 * w, 38., 0.33 * w, 3., 1.5, colors.accent);
    });
    content.append(&sample);
    content.append(&gtk::Label::new(Some(name)));
    button.set_child(Some(&content));
    button
}

fn presets(parent: &gtk::Box) -> impl Fn(Appearance) + 'static {
    let list = widgets::group(parent, Some("Themes"));
    widgets::group_note(
        &list,
        "A theme can change the color palette, desktop wallpaper, lock wallpaper and lock clock. Choose which parts to apply below the preview. Display scale, motion and accessibility preferences are preserved.",
    );
    let current = AppearancePreset::from(preferences::appearance());
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(6)
        .row_spacing(6)
        .build();
    let cards: Vec<_> = THEMES
        .iter()
        .enumerate()
        .map(|(i, name)| theme_card(name, selected_preset(i).theme))
        .collect();
    for (i, card) in cards.iter().enumerate() {
        if i > 0 {
            card.set_group(Some(&cards[0]));
        }
        grid.append(card);
    }
    widgets::wide_row(&list, &grid);
    let personal_button = gtk::ToggleButton::with_label("My theme");
    personal_button.set_group(Some(&cards[0]));
    personal_button.set_visible(preferences::personal_preset().is_some());
    let initial = (0..=PERSONAL).find(|&i| selected_preset(i) == current);
    if let Some(i) = initial {
        cards.get(i).unwrap_or(&personal_button).set_active(true);
    }
    let selection = Rc::new(Cell::new(initial));
    let preview = super::preset_preview::Preview::new();
    widgets::wide_row(&list, &preview.widget);
    let parts_box = gtk::Expander::new(Some("Choose which parts to apply"));
    let parts = gtk::FlowBox::builder()
        .max_children_per_line(4)
        .selection_mode(gtk::SelectionMode::None)
        .build();
    let options = PRESET_PARTS.map(gtk::CheckButton::with_label);
    for option in &options {
        option.set_active(true);
        parts.append(option);
    }
    parts_box.set_child(Some(&parts));
    let refresh_preview = {
        let selection = selection.clone();
        let options = options.each_ref().map(|option| option.downgrade());
        let preview = preview.clone();
        move || {
            let active = options
                .each_ref()
                .map(|option| option.upgrade().is_some_and(|option| option.is_active()));
            let current = preferences::appearance();
            let shown = ThemeParts::from_preset(
                selection
                    .get()
                    .map(selected_preset)
                    .unwrap_or_else(|| current.into()),
                active,
            )
            .merge(current.into());
            preview.update(shown, current.aod);
        }
    };
    for (i, card) in cards.iter().chain([&personal_button]).enumerate() {
        let refresh = refresh_preview.clone();
        let selection = selection.clone();
        card.connect_toggled(move |button| {
            if button.is_active() {
                selection.set(Some(i));
                refresh();
            }
        });
    }
    for option in &options {
        let refresh = refresh_preview.clone();
        option.connect_toggled(move |_| refresh());
    }
    let apply_row = widgets::row(
        &list,
        "Preview",
        Some("Apply the selected theme or undo your last change."),
    );
    let apply = widgets::button("Apply");
    apply.add_css_class("suggested-action");
    let undo = widgets::button("Undo");
    undo.set_sensitive(false);
    apply_row.add(&undo);
    apply_row.add(&apply);
    widgets::wide_row(&list, &parts_box);
    let previous = Rc::new(Cell::new(None::<(AppearancePreset, AppearancePreset)>));
    apply.connect_clicked({
        let (previous, undo, status, selection) = (
            previous.clone(),
            undo.clone(),
            apply_row.status.clone(),
            selection.clone(),
        );
        let options = options.clone();
        move |_| {
            let old = AppearancePreset::from(preferences::appearance());
            let active = options.each_ref().map(gtk::CheckButton::is_active);
            let next = ThemeParts::from_preset(
                selection.get().map(selected_preset).unwrap_or(old),
                active,
            )
            .merge(old);
            if old == next {
                status.pending(if selection.get().is_none() {
                    "Select a theme to preview it."
                } else {
                    "This theme is already applied."
                });
                return;
            }
            match save_appearance(|appearance| next.apply(appearance)) {
                Ok(()) => {
                    previous.set(Some((old, next)));
                    undo.set_sensitive(true);
                    status.pending("Theme applied.");
                }
                Err(reason) => status.error(Some(&reason)),
            }
        }
    });
    undo.connect_clicked({
        let status = apply_row.status.clone();
        let previous = previous.clone();
        move |undo| {
            let Some((old, applied)) = previous.get() else {
                return;
            };
            if AppearancePreset::from(preferences::appearance()) != applied {
                status.pending("The look changed after the theme was applied.");
            } else if let Err(reason) = save_appearance(|appearance| old.apply(appearance)) {
                status.error(Some(&reason));
                return;
            } else {
                status.clear();
            }
            previous.set(None);
            undo.set_sensitive(false);
        }
    });
    let personal = widgets::row(
        &list,
        "My theme",
        Some("Save your current colors, wallpapers and clock here."),
    );
    let save_preset = widgets::button("Save");
    personal.add(&personal_button);
    personal.add(&save_preset);
    save_preset.connect_clicked({
        let status = personal.status.clone();
        let refresh_preview = refresh_preview.clone();
        move |_| {
            let value = AppearancePreset::from(preferences::appearance());
            match preferences::save_personal_preset(value) {
                Ok(()) => {
                    personal_button.set_visible(true);
                    personal_button.set_active(true);
                    refresh_preview();
                    status.pending("Saved.");
                }
                Err(reason) => status.error(Some(&format!(
                    "Could not save your theme. {}",
                    super::io_message(&reason)
                ))),
            }
        }
    });
    let shown = RefCell::new(None::<Appearance>);
    let undo_watch = undo.downgrade();
    let undo_previous = previous.clone();
    let undo_status = apply_row.status.clone();
    move |appearance| {
        let changed = shown.borrow().is_none_or(|old| {
            AppearancePreset::from(old) != AppearancePreset::from(appearance)
                || old.aod != appearance.aod
        });
        if let Some((_, applied)) = undo_previous.get()
            && AppearancePreset::from(appearance) != applied
        {
            undo_previous.set(None);
            if let Some(undo) = undo_watch.upgrade() {
                undo.set_sensitive(false);
            }
            undo_status
                .pending("The appearance changed. The previous Undo is no longer available.");
        }
        if changed {
            shown.replace(Some(appearance));
            refresh_preview();
        }
    }
}

pub(super) fn accessibility_page() -> gtk::Box {
    let content = widgets::page("Accessibility");
    let current = preferences::appearance();
    let visual = widgets::group(&content, Some("Visual effects"));
    let (_, transparency) = widgets::switch_row(
        &visual,
        "Reduce transparency",
        Some("Uses solid backgrounds instead of glass."),
        current.reduce_transparency,
        |active| save_appearance(|appearance| appearance.reduce_transparency = active),
    );
    let (_, motion) = widgets::switch_row(
        &visual,
        "Reduce motion",
        Some("Turns off animations and pauses the live wallpaper."),
        current.reduce_motion,
        |active| save_appearance(|appearance| appearance.reduce_motion = active),
    );
    let text = widgets::group(&content, Some("Text"));
    let (_, size) = widgets::dropdown_row(
        &text,
        "Text size",
        Some("Applies to built-in Vantage apps."),
        &TEXT_SIZE_LABELS,
        text_size_index(current.text_size),
        |index| {
            let Some(&size) = TEXT_SIZES.get(index as usize) else {
                return Ok(());
            };
            save_appearance(|appearance| appearance.text_size = size)
        },
    );
    follow(&content, {
        let (transparency, motion, size) = (
            transparency.downgrade(),
            motion.downgrade(),
            size.downgrade(),
        );
        move |appearance| {
            if let (Some(transparency), Some(motion), Some(size)) =
                (transparency.upgrade(), motion.upgrade(), size.upgrade())
            {
                transparency.set_active(appearance.reduce_transparency);
                motion.set_active(appearance.reduce_motion);
                size.set_selected(text_size_index(appearance.text_size));
            }
        }
    });
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_distinct_and_preserve_readability() {
        for i in 0..THEMES.len() {
            let preset = selected_preset(i);
            for j in 0..i {
                assert_ne!(preset, selected_preset(j));
            }
            let mut prefs = Appearance {
                desktop_scale: 150,
                text_size: TextSize::Large,
                reduce_motion: true,
                ..Default::default()
            };
            preset.apply(&mut prefs);
            assert_eq!(AppearancePreset::from(prefs), preset);
            assert_eq!(prefs.desktop_scale, 150);
            assert_eq!(prefs.text_size, TextSize::Large);
            assert!(prefs.reduce_motion);
        }
    }
}
