use vte4::gtk::{self, gdk, glib, prelude::*};

use super::{error_label, label, section, set_error};
use crate::palette::{DARK_COLORS, LIGHT_COLORS, Mode, Theme};
use crate::preferences::{self, Aod, Effects, TextSize};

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
        let bytes =
            glib::Bytes::from_static(crate::wallpaper::art(preferences::appearance().theme.mode));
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
