use vte4::gtk::{self, gdk, glib, prelude::*};

use super::{error_label, label, section, set_error};
use crate::palette::{DARK_COLORS, LIGHT_COLORS, Mode, Theme};
use crate::preferences::{
    self, Aod, AppearancePreset, Effects, LockClock, TextSize, WallpaperChoice,
};

pub(in crate::desktop) const TEXT_SIZES: [TextSize; 3] =
    [TextSize::Default, TextSize::Large, TextSize::ExtraLarge];

pub(in crate::desktop) fn text_size_choices(current: TextSize) -> gtk::DropDown {
    let choices =
        gtk::DropDown::from_strings(&["Default (100%)", "Large (125%)", "Extra large (150%)"]);
    choices.update_property(&[gtk::accessible::Property::Label("App text size")]);
    choices.set_selected(
        TEXT_SIZES
            .iter()
            .position(|size| *size == current)
            .unwrap_or(0) as u32,
    );
    choices
}

pub(super) fn page() -> gtk::Box {
    let content = super::page("Appearance");
    let effects = gtk::DropDown::from_strings(&["Full", "Balanced", "Reduced"]);
    effects.update_property(&[gtk::accessible::Property::Label("Effects")]);
    let current = preferences::appearance();
    effects.set_selected(match current.effects {
        Effects::Full => 0,
        Effects::Balanced => 1,
        Effects::Reduced => 2,
    });
    let error = error_label();
    let mode = gtk::DropDown::from_strings(&["Dark", "Light"]);
    mode.update_property(&[gtk::accessible::Property::Label("Color mode")]);
    mode.set_selected(u32::from(current.theme.mode == Mode::Light));
    let dark_colors = color_grid(Mode::Dark, &error);
    let light_colors = color_grid(Mode::Light, &error);
    let palettes = gtk::Stack::builder().vhomogeneous(false).build();
    palettes.add_named(&dark_colors, Some(Mode::Dark.key()));
    palettes.add_named(&light_colors, Some(Mode::Light.key()));
    show_palette(&palettes, current.theme);
    let looks = section(&content, "Presets");
    let presets = gtk::StringList::new(&["Contours", "Opal"]);
    if preferences::personal_preset().is_some() {
        presets.append("Personal preset");
    }
    let preset = gtk::DropDown::builder().model(&presets).build();
    preset.update_property(&[gtk::accessible::Property::Label("Appearance preset")]);
    preset.set_selected(u32::from(current.theme.mode == Mode::Light));
    let preview = gtk::Picture::new();
    preview.set_content_fit(gtk::ContentFit::Cover);
    preview.set_can_shrink(true);
    preview.set_hexpand(true);
    preview.set_vexpand(true);
    let frame = gtk::Overlay::new();
    frame.set_height_request(112);
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.add_overlay(&preview);
    let refresh_preview = |preset: &gtk::DropDown, preview: &gtk::Picture| {
        let choice = selected_preset(preset.selected());
        let bytes =
            glib::Bytes::from_static(crate::wallpaper::art_for(choice.desktop, choice.theme.mode));
        if let Ok(image) = gdk::Texture::from_bytes(&bytes) {
            preview.set_paintable(Some(&image));
            preview.set_alternative_text(Some("Preset desktop wallpaper"));
        }
    };
    refresh_preview(&preset, &preview);
    preset.connect_selected_notify({
        let preview = preview.clone();
        move |preset| refresh_preview(preset, &preview)
    });
    let apply = gtk::Button::with_label("Apply preset");
    let undo = gtk::Button::with_label("Undo preset");
    undo.set_sensitive(false);
    let previous = std::rc::Rc::new(std::cell::Cell::new(None));
    let sync_mode = {
        let mode = mode.clone();
        let palettes = palettes.clone();
        move |theme: Theme| {
            mode.set_selected(u32::from(theme.mode == Mode::Light));
            show_palette(&palettes, theme);
        }
    };
    apply.connect_clicked({
        let (previous, sync_mode, error, undo) = (
            previous.clone(),
            sync_mode.clone(),
            error.clone(),
            undo.clone(),
        );
        let preset = preset.clone();
        move |_| {
            let old = AppearancePreset::from(preferences::appearance());
            let next = selected_preset(preset.selected());
            if old != next && apply_preset_parts(next, &error) {
                previous.set(Some((old, next)));
                undo.set_sensitive(true);
                sync_mode(next.theme);
            }
        }
    });
    undo.connect_clicked({
        let error = error.clone();
        let preset = preset.clone();
        move |undo| {
            let Some((old, applied)) = previous.get() else {
                return;
            };
            if AppearancePreset::from(preferences::appearance()) == applied
                && apply_preset_parts(old, &error)
            {
                sync_mode(old.theme);
                preset.set_selected(u32::from(old.theme.mode == Mode::Light));
            }
            if AppearancePreset::from(preferences::appearance()) != applied {
                previous.set(None);
                undo.set_sensitive(false);
            }
        }
    });
    looks.append(&preset);
    looks.append(&frame);
    let preset_actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    preset_actions.append(&apply);
    preset_actions.append(&undo);
    let save_preset = gtk::Button::with_label("Save personal preset");
    save_preset.connect_clicked({
        let (error, preset, preview) = (error.clone(), preset.clone(), preview.clone());
        move |_| {
            let value = AppearancePreset::from(preferences::appearance());
            match preferences::save_personal_preset(value) {
                Ok(()) => {
                    if presets.n_items() == 2 {
                        presets.append("Personal preset");
                    }
                    preset.set_selected(2);
                    refresh_preview(&preset, &preview);
                    set_error(&error, None);
                }
                Err(reason) => set_error(&error, Some(&reason.to_string())),
            }
        }
    });
    preset_actions.append(&save_preset);
    looks.append(&preset_actions);
    let wallpapers = section(&content, "Wallpaper");
    wallpaper_setting(&wallpapers, false);
    wallpaper_setting(&wallpapers, true);
    mode.connect_selected_notify({
        let palettes = palettes.clone();
        let error = error.clone();
        move |control| {
            let next = if control.selected() == 1 {
                Mode::Light
            } else {
                Mode::Dark
            };
            let mut value = preferences::appearance();
            if value.theme.mode == next {
                return;
            }
            value.theme = preferences::saved_theme(next);
            if save(value, &error) {
                show_palette(&palettes, value.theme);
            } else {
                control.set_selected(u32::from(next == Mode::Dark));
            }
        }
    });
    let colors = section(&content, "Color mode");
    colors.append(&mode);
    let palette_heading = label("Color palette");
    palette_heading.add_css_class("heading");
    colors.append(&palette_heading);
    colors.append(&palettes);
    effects.connect_selected_notify({
        let error = error.clone();
        move |control| {
            let mut value = preferences::appearance();
            if !crate::graphics::effects_status().is_some_and(|(status, _)| status == "available")
                || value.reduce_transparency
                || !control.is_sensitive()
            {
                return;
            }
            value.effects = match control.selected() {
                0 => Effects::Full,
                1 => Effects::Balanced,
                _ => Effects::Reduced,
            };
            save(value, &error);
        }
    });
    let visual_effects = section(&content, "Effects");
    visual_effects.append(&effects);
    let availability = label("");
    availability.add_css_class("dim-label");
    visual_effects.append(&availability);
    let update = |effects: &gtk::DropDown, availability: &gtk::Label| {
        let current = preferences::appearance();
        let status = crate::graphics::effects_status();
        let reason = match status.as_ref().map(|(capability, _)| capability.as_str()) {
            Some("available") if current.reduce_transparency => {
                Some("Solid surfaces: Reduce transparency is enabled in Accessibility.")
            }
            Some("available") => None,
            Some("failed") => Some("Solid surfaces: glass rendering failed in this session."),
            Some("unavailable") => Some(
                "Solid surfaces: graphics compatibility mode or glass initialization prevents blur.",
            ),
            _ => Some("Graphics capabilities are unavailable for this session."),
        };
        let selected = if reason.is_some() {
            2
        } else {
            match current.effects {
                Effects::Full => 0,
                Effects::Balanced => 1,
                Effects::Reduced => 2,
            }
        };
        if effects.selected() != selected {
            effects.set_sensitive(false);
            effects.set_selected(selected);
        }
        let pending = status
            .as_ref()
            .is_some_and(|(_, effective)| *effective != current.effects);
        let message = reason.or_else(|| pending.then_some("Applying effects to the compositor..."));
        if availability.label().as_str() != message.unwrap_or("") {
            availability.set_label(message.unwrap_or(""));
        }
        availability.set_visible(message.is_some());
        effects.set_sensitive(reason.is_none());
    };
    update(&effects, &availability);
    let weak = effects.downgrade();
    let hint = availability.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        let (Some(effects), Some(hint)) = (weak.upgrade(), hint.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        update(&effects, &hint);
        glib::ControlFlow::Continue
    });
    content.append(&error);
    content
}

fn selected_preset(index: u32) -> AppearancePreset {
    if index == 2
        && let Some(personal) = preferences::personal_preset()
    {
        return personal;
    }
    AppearancePreset {
        theme: if index == 1 {
            Theme::light(0)
        } else {
            Theme::dark(0)
        },
        desktop: WallpaperChoice::Palette,
        lock: WallpaperChoice::Palette,
        clock: LockClock::Contours,
    }
}

fn apply_preset_parts(parts: AppearancePreset, error: &gtk::Label) -> bool {
    let mut appearance = preferences::appearance();
    parts.apply(&mut appearance);
    save(appearance, error)
}

fn wallpaper_setting(parent: &gtk::Box, lock: bool) {
    let name = if lock {
        "Lock screen and AOD wallpaper"
    } else {
        "Desktop wallpaper"
    };
    let choices = gtk::DropDown::from_strings(&WallpaperChoice::LABELS);
    let title = label(name);
    title.set_mnemonic_widget(Some(&choices));
    choices.update_property(&[gtk::accessible::Property::Label(name)]);
    let preview = gtk::Picture::new();
    preview.set_content_fit(gtk::ContentFit::Cover);
    preview.set_hexpand(true);
    preview.set_vexpand(true);
    let frame = gtk::Overlay::new();
    frame.set_height_request(78);
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.add_overlay(&preview);
    let result = error_label();
    let updating = std::rc::Rc::new(std::cell::Cell::new(false));
    let selected_wallpaper = move |appearance: preferences::Appearance| {
        if lock {
            appearance.lock_wallpaper
        } else {
            appearance.desktop_wallpaper
        }
    };
    let refresh = {
        let updating = updating.clone();
        move |choices: &gtk::DropDown,
              preview: &gtk::Picture,
              appearance: preferences::Appearance| {
            let choice = selected_wallpaper(appearance);
            let index = WallpaperChoice::ALL
                .iter()
                .position(|item| *item == choice)
                .unwrap_or_default();
            updating.set(true);
            choices.set_selected(index as u32);
            updating.set(false);
            let bytes =
                glib::Bytes::from_static(crate::wallpaper::art_for(choice, appearance.theme.mode));
            if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
                preview.set_paintable(Some(&texture));
                preview.set_alternative_text(Some(WallpaperChoice::LABELS[index]));
            }
        }
    };
    let mut previous = preferences::appearance();
    refresh(&choices, &preview, previous);
    choices.connect_selected_notify({
        let (preview, result, refresh) = (preview.clone(), result.clone(), refresh.clone());
        move |choices| {
            if updating.get() {
                return;
            }
            let Some(&choice) = WallpaperChoice::ALL.get(choices.selected() as usize) else {
                return;
            };
            let mut appearance = preferences::appearance();
            if lock {
                appearance.lock_wallpaper = choice;
            } else {
                appearance.desktop_wallpaper = choice;
            }
            save(appearance, &result);
            refresh(choices, &preview, preferences::appearance());
        }
    });
    let (select_ref, preview_ref) = (choices.downgrade(), preview.downgrade());
    glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        let (Some(choices), Some(preview)) = (select_ref.upgrade(), preview_ref.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        let current = preferences::appearance();
        if current.theme.mode != previous.theme.mode
            || selected_wallpaper(current) != selected_wallpaper(previous)
        {
            refresh(&choices, &preview, current);
            previous = current;
        }
        glib::ControlFlow::Continue
    });
    parent.append(&title);
    parent.append(&choices);
    parent.append(&frame);
    parent.append(&result);
}

pub(super) fn accessibility_page() -> gtk::Box {
    let content = super::page("Accessibility");
    let current = preferences::appearance();
    let transparency = gtk::CheckButton::with_label("Reduce transparency");
    transparency.set_active(current.reduce_transparency);
    let motion = gtk::CheckButton::with_label("Reduce motion");
    motion.set_active(current.reduce_motion);
    let error = error_label();
    transparency.connect_toggled({
        let error = error.clone();
        move |control| {
            let mut value = preferences::appearance();
            let previous = value.reduce_transparency;
            if previous != control.is_active() {
                value.reduce_transparency = control.is_active();
                if !save(value, &error) {
                    control.set_active(previous);
                }
            }
        }
    });
    motion.connect_toggled({
        let error = error.clone();
        move |control| {
            let mut value = preferences::appearance();
            let previous = value.reduce_motion;
            if previous != control.is_active() {
                value.reduce_motion = control.is_active();
                if !save(value, &error) {
                    control.set_active(previous);
                }
            }
        }
    });
    let effects = section(&content, "Visual effects");
    effects.append(&transparency);
    effects.append(&motion);
    effects.append(&error);
    let text = section(&content, "App text size");
    let choices = text_size_choices(current.text_size);
    let text_error = error_label();
    choices.connect_selected_notify({
        let text_error = text_error.clone();
        move |control| {
            let Some(&size) = TEXT_SIZES.get(control.selected() as usize) else {
                return;
            };
            let mut value = preferences::appearance();
            if value.text_size != size {
                let previous = value.text_size;
                value.text_size = size;
                if !save(value, &text_error) {
                    let index = TEXT_SIZES
                        .iter()
                        .position(|size| *size == previous)
                        .unwrap_or(0);
                    control.set_selected(index as u32);
                }
            }
        }
    });
    text.append(&choices);
    text.append(&label("Adjusts text in built-in Vantage apps."));
    text.append(&text_error);
    content
}

pub(super) fn lock_page(parent: &gtk::ApplicationWindow) -> gtk::Box {
    install_preview_style(parent);
    let content = super::page("Lock Screen");
    let error = error_label();
    let current = preferences::appearance();
    let clock = section(&content, "Clock face");
    let face = gtk::DropDown::from_strings(&LockClock::LABELS);
    face.update_property(&[gtk::accessible::Property::Label("Clock face")]);
    let face_index = |style| {
        LockClock::ALL
            .iter()
            .position(|item| *item == style)
            .unwrap_or_default() as u32
    };
    face.set_selected(face_index(current.lock_clock));
    face.connect_map(move |face| {
        face.set_selected(face_index(preferences::appearance().lock_clock));
    });
    let face_error = error_label();
    face.connect_selected_notify({
        let face_error = face_error.clone();
        move |face| {
            let Some(&style) = LockClock::ALL.get(face.selected() as usize) else {
                return;
            };
            let mut value = preferences::appearance();
            let previous = value.lock_clock;
            if previous != style {
                value.lock_clock = style;
                if !save(value, &face_error) {
                    face.set_selected(face_index(previous));
                }
            }
        }
    });
    clock.append(&face);
    clock.append(&face_error);
    let ambient = section(&content, "Always-on display");
    let aod = gtk::DropDown::from_strings(&["Off", "Clock only", "Full-screen wallpaper"]);
    aod.update_property(&[gtk::accessible::Property::Label("Always-on display")]);
    aod.set_selected(match current.aod {
        Aod::Off => 0,
        Aod::Classic => 1,
        Aod::Wallpaper => 2,
    });
    aod.connect_selected_notify({
        let error = error.clone();
        move |control| {
            let mut value = preferences::appearance();
            value.aod = match control.selected() {
                0 => Aod::Off,
                1 => Aod::Classic,
                _ => Aod::Wallpaper,
            };
            save(value, &error);
        }
    });
    ambient.append(&aod);
    let description = label("Choose what stays visible after the lock screen dims.");
    description.add_css_class("dim-label");
    ambient.append(&description);
    let pixel_shift = gtk::CheckButton::with_label("OLED pixel shifting");
    pixel_shift.set_active(current.aod_pixel_shift);
    pixel_shift.set_sensitive(current.aod != Aod::Off);
    pixel_shift.connect_toggled({
        let error = error.clone();
        move |control| {
            let mut value = preferences::appearance();
            let previous = value.aod_pixel_shift;
            if previous == control.is_active() {
                return;
            }
            value.aod_pixel_shift = control.is_active();
            if !save(value, &error) {
                control.set_active(previous);
            }
        }
    });
    aod.connect_selected_notify({
        let pixel_shift = pixel_shift.clone();
        move |control| pixel_shift.set_sensitive(control.selected() != 0)
    });
    ambient.append(&pixel_shift);
    let pixel_hint = label(
        "Alternates half the clock pixels and one quarter of the date pixels without moving the text. Helps distribute OLED wear but cannot prevent all burn-in.",
    );
    pixel_hint.set_wrap(true);
    pixel_hint.add_css_class("dim-label");
    ambient.append(&pixel_hint);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    for (title, wallpaper) in [("Classic", false), ("Wallpaper", true)] {
        let button = gtk::Button::with_label(title);
        button.add_css_class("settings-row");
        button.set_hexpand(true);
        let parent = parent.downgrade();
        button.connect_clicked(move |_| {
            if let Some(parent) = parent.upgrade() {
                preview(&parent, wallpaper);
            }
        });
        buttons.append(&button);
    }
    ambient.append(&buttons);
    ambient.append(&error);
    content
}

fn show_palette(palettes: &gtk::Stack, theme: Theme) {
    palettes.set_visible_child_name(theme.mode.key());
    if let Some(grid) = palettes.visible_child().and_downcast::<gtk::FlowBox>() {
        select_color(&grid, theme);
    }
}

fn select_color(grid: &gtk::FlowBox, theme: Theme) {
    let index = match theme.mode {
        Mode::Dark => theme.dark_index(),
        Mode::Light => theme.light_index(),
    };
    if let Some(child) = grid.child_at_index(index as i32) {
        grid.select_child(&child);
    }
}

fn color_grid(mode: Mode, error: &gtk::Label) -> gtk::FlowBox {
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .activate_on_single_click(true)
        .homogeneous(true)
        .min_children_per_line(1)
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
        let tint = match mode {
            Mode::Dark => theme.dark_tint(),
            Mode::Light => theme.light_tint(),
        };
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
            let glaze = gtk::cairo::LinearGradient::new(0.0, 0.0, f64::from(w), f64::from(h));
            glaze.add_color_stop_rgb(0.0, accent.0, accent.1, accent.2);
            glaze.add_color_stop_rgb(1.0, tint.0, tint.1, tint.2);
            let _ = context.set_source(glaze);
            let _ = context.fill_preserve();
            theme::ink(context, accent, 0.85);
            context.set_line_width(1.0);
            let _ = context.stroke();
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
    // Persist selection on mouse and keyboard selection changes, rather than
    // relying solely on GTK's distinct activation signal.
    let error = error.clone();
    let updating = std::cell::Cell::new(false);
    grid.connect_selected_children_changed(move |grid| {
        if updating.get() {
            return;
        }
        let Some(child) = grid.selected_children().first().cloned() else {
            return;
        };
        let mut value = preferences::appearance();
        if value.theme.mode != mode {
            return;
        }
        let previous = value.theme;
        value.theme = theme_for_index(child.index() as usize);
        if previous.key() == value.theme.key() {
            return;
        }
        if !save(value, &error) {
            updating.set(true);
            select_color(grid, previous);
            updating.set(false);
        }
    });
    grid.connect_child_activated(|grid, child| grid.select_child(child));
    grid
}

fn save(value: preferences::Appearance, error: &gtk::Label) -> bool {
    let failure = preferences::set_appearance(value).err();
    let success = failure.is_none();
    set_error(
        error,
        failure
            .map(|reason| format!("Could not save appearance. {reason}"))
            .as_deref(),
    );
    success
}

fn preview(parent: &gtk::ApplicationWindow, wallpaper: bool) {
    let window = gtk::Window::builder()
        .title(if wallpaper {
            "Wallpaper AOD preview"
        } else {
            "Classic AOD preview"
        })
        .transient_for(parent)
        .modal(true)
        .default_width(760)
        .default_height(540)
        .build();
    window.add_css_class("aod-preview");
    let scene = gtk::Overlay::new();
    let mut scrim = None;
    if wallpaper {
        let appearance = preferences::appearance();
        let bytes = glib::Bytes::from_static(crate::wallpaper::art_for(
            appearance.lock_wallpaper,
            appearance.theme.mode,
        ));
        if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
            let picture = gtk::Picture::for_paintable(&texture);
            picture.set_content_fit(gtk::ContentFit::Cover);
            scene.set_child(Some(&picture));
            let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
            shade.add_css_class("aod-scrim");
            scene.add_overlay(&shade);
            scrim = Some(shade);
        }
    }
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 16);
    layout.set_margin_top(24);
    layout.set_margin_bottom(24);
    layout.set_margin_start(24);
    layout.set_margin_end(24);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let caption = label("Always-on display preview");
    caption.add_css_class("aod-caption");
    caption.set_hexpand(true);
    top.append(&caption);
    let close = gtk::Button::with_label("Close");
    close.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    top.append(&close);
    layout.append(&top);
    let center = gtk::Box::new(gtk::Orientation::Vertical, 6);
    center.set_valign(gtk::Align::Center);
    center.set_vexpand(true);
    let clock = gtk::Label::new(Some("10:08"));
    clock.add_css_class("aod-clock");
    match preferences::appearance().lock_clock {
        LockClock::Classic => clock.add_css_class("aod-clock-classic"),
        LockClock::Compact => clock.add_css_class("aod-clock-compact"),
        LockClock::Contours => (),
    }
    let date = gtk::Label::new(Some("Tuesday, September 17"));
    date.add_css_class("aod-date");
    center.append(&clock);
    center.append(&date);
    let wake_content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    wake_content.set_halign(gtk::Align::Center);
    wake_content.set_margin_top(20);
    wake_content.add_css_class("aod-wake");
    let account = gtk::Label::new(Some(&glib::user_name().to_string_lossy()));
    account.add_css_class("aod-account");
    let password = gtk::Box::new(gtk::Orientation::Horizontal, 100);
    password.add_css_class("aod-password");
    password.append(&gtk::Label::new(Some("Password")));
    password.append(&gtk::Image::from_icon_name("go-next-symbolic"));
    wake_content.append(&account);
    wake_content.append(&password);
    let reveal = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .child(&wake_content)
        .build();
    reveal.set_hexpand(true);
    reveal.set_vexpand(true);
    reveal.set_valign(gtk::Align::Center);
    layout.append(&center);
    let wake = gtk::Button::with_label("Preview wake");
    wake.set_halign(gtk::Align::Center);
    let sign_preview = reveal.clone();
    wake.connect_clicked(move |button| {
        let active = !sign_preview.reveals_child();
        sign_preview.set_transition_duration(if preferences::appearance().reduce_motion {
            0
        } else {
            250
        });
        sign_preview.set_reveal_child(active);
        center.set_opacity(f64::from(!active));
        if let Some(scrim) = &scrim {
            if active {
                scrim.add_css_class("aod-awake");
            } else {
                scrim.remove_css_class("aod-awake");
            }
        }
        button.set_label(if active {
            "Back to AOD"
        } else {
            "Preview wake"
        });
    });
    layout.append(&wake);
    scene.add_overlay(&reveal);
    scene.add_overlay(&layout);
    window.set_child(Some(&scene));
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed({
        let window = window.downgrade();
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(window) = window.upgrade() {
                    window.close();
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    });
    window.add_controller(keys);
    window.present();
}

fn install_preview_style(parent: &gtk::ApplicationWindow) {
    let style = gtk::CssProvider::new();
    style.load_from_string(
        ".aod-preview { background: #030509; color: white; }
         .aod-scrim { background: rgba(0, 0, 0, 0.67); }
         .aod-scrim.aod-awake { background: rgba(0, 0, 0, 0.26); }
         .aod-clock { font-family: Roboto, sans-serif; font-size: 76px; font-weight: 900; color: #f5f7ff; }
         .aod-clock.aod-clock-classic { font-weight: 400; }
         .aod-clock.aod-clock-compact { font-size: 57px; }
         .aod-date { font-size: 17px; color: #d7deec; }
         .aod-caption { color: #d7deec; }
         .aod-wake { background: linear-gradient(rgba(90, 102, 128, 0.88), rgba(18, 28, 46, 0.88) 18%);\n                     border: 1px solid alpha(white, 0.40); border-radius: 27px; padding: 20px; }\n         .aod-account { font-size: 20px; font-weight: 700; color: white; }\n         .aod-password { border-radius: 18px; background: rgba(8, 16, 28, 0.82);\n                         padding: 9px 15px; color: white; }",
    );
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(parent),
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
