use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    rc::Rc,
    time::Duration,
};

use serde_json::Value;
use vte4::gtk::{self, gdk, gio, glib, prelude::*};

use super::Tool;

pub(super) mod appearance;
mod connectivity;
mod date_time;
mod desktop_controls;
mod preset_preview;
mod theme_sharing;

const SIDEBAR_BREAKPOINT: i32 = 820;
const MAX_PAGE_WIDTH: i32 = 840;

pub(super) const PAGES: [(&str, &str, &str, &str); 10] = [
    (
        "appearance",
        "Appearance",
        "preferences-desktop-theme-symbolic",
        "theme colors wallpaper glass effects import export sharing",
    ),
    (
        "display",
        "Display",
        "video-display-symbolic",
        "brightness resolution refresh screen",
    ),
    (
        "desktop-controls",
        "Desktop Controls",
        "preferences-desktop-peripherals-symbolic",
        "control center tiles order overview hot corners gestures touchpad swipe pinch dock position size",
    ),
    (
        "sound",
        "Sound",
        "audio-volume-high-symbolic",
        "audio output mixer volume mute",
    ),
    (
        "network",
        "Network",
        "network-wireless-symbolic",
        "wifi wi-fi ethernet internet",
    ),
    (
        "bluetooth",
        "Bluetooth",
        "bluetooth-active-symbolic",
        "devices pair wireless",
    ),
    (
        "lock",
        "Lock Screen",
        "system-lock-screen-symbolic",
        "aod always-on display clock wake oled burn-in pixel shift",
    ),
    (
        "power",
        "Power",
        "battery-symbolic",
        "battery charge idle auto lock backlight power",
    ),
    (
        "accessibility",
        "Accessibility",
        "preferences-desktop-accessibility-symbolic",
        "motion animation transparency contrast app text size",
    ),
    (
        "date-time",
        "Date & Time",
        "preferences-system-time-symbolic",
        "clock timezone time zone region",
    ),
];

pub(super) fn page_id(id: &str) -> Option<&'static str> {
    PAGES.iter().find(|page| page.0 == id).map(|page| page.0)
}

pub(super) fn show(app: &gtk::Application, initial_page: &str) {
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_icon_theme_name(Some("Adwaita"));
    }
    let pages = gtk::Stack::builder()
        .transition_duration(vantage::ui_motion::NAVIGATION_MS)
        .build();
    let title = gtk::Label::builder()
        .label("Vantage Settings")
        .css_classes(["title", "heading"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let header = gtk::HeaderBar::builder()
        .title_widget(&title)
        .decoration_layout(":minimize,maximize,close")
        .build();
    let category_menu = gtk::Popover::new();
    let menu_button = gtk::MenuButton::builder()
        .label("Categories")
        .tooltip_text("Back to Settings categories")
        .popover(&category_menu)
        .primary(true)
        .visible(false)
        .build();
    menu_button.update_property(&[gtk::accessible::Property::Label("Settings categories")]);
    header.pack_start(&menu_button);

    let navigation = gtk::Box::new(gtk::Orientation::Vertical, 10);
    navigation.add_css_class("settings-navigation");
    navigation.add_css_class("body");
    navigation.set_width_request(244);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search settings")
        .search_delay(0)
        .build();
    let categories = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .activate_on_single_click(true)
        .build();
    categories.update_property(&[gtk::accessible::Property::Label("Settings categories")]);
    let category_scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&categories)
        .build();
    navigation.append(&search);
    navigation.append(&category_scroll);
    category_menu.connect_map({
        let button = menu_button.downgrade();
        let navigation = navigation.downgrade();
        move |menu| {
            if let (Some(button), Some(navigation)) = (button.upgrade(), navigation.upgrade()) {
                let (_, width, _, _) = navigation.measure(gtk::Orientation::Horizontal, -1);
                // The popover is centered on a button at the window's leading edge.
                // Keep its full content inside the window, including the popover inset.
                let offset = (width + 24 - button.width()).max(0) / 2;
                menu.set_offset(offset, 0);
            }
        }
    });

    let page_area = gtk::Overlay::builder().hexpand(true).build();
    page_area.add_overlay(&pages);
    // Keep the stack's minimum size and limit only the space it receives.
    page_area.set_measure_overlay(&pages, true);
    page_area.connect_get_child_position(|area, _| {
        let width = area.width().min(MAX_PAGE_WIDTH);
        Some(gdk::Rectangle::new(
            (area.width() - width) / 2,
            0,
            width,
            area.height(),
        ))
    });
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&navigation);
    content.append(&page_area);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Settings")
        .titlebar(&header)
        .default_width(900)
        .default_height(610)
        .child(&content)
        .build();
    window.add_css_class("vantage-settings");
    window.maximize();
    window.connect_realize({
        let content = content.downgrade();
        let navigation = navigation.downgrade();
        let category_scroll = category_scroll.downgrade();
        let menu_button = menu_button.downgrade();
        let category_menu = category_menu.downgrade();
        move |window| {
            let Some(surface) = window.surface() else {
                return;
            };
            let (content, navigation, category_scroll, menu_button, category_menu) = (
                content.clone(),
                navigation.clone(),
                category_scroll.clone(),
                menu_button.clone(),
                category_menu.clone(),
            );
            surface.connect_layout(move |_, width, height| {
                let (Some(content), Some(navigation), Some(scroll), Some(button), Some(menu)) = (
                    content.upgrade(),
                    navigation.upgrade(),
                    category_scroll.upgrade(),
                    menu_button.upgrade(),
                    category_menu.upgrade(),
                ) else {
                    return;
                };
                let compact = width < SIDEBAR_BREAKPOINT;
                if compact {
                    scroll.set_max_content_height((height - 128).clamp(100, 420));
                }
                if compact == button.get_visible() {
                    return;
                }
                // Move the same navigation widgets so filtering and selection survive a resize.
                if compact {
                    content.remove(&navigation);
                    scroll.set_propagate_natural_height(true);
                    menu.set_child(Some(&navigation));
                } else {
                    menu.popdown();
                    menu.set_child(None::<&gtk::Widget>);
                    scroll.set_propagate_natural_height(false);
                    content.prepend(&navigation);
                }
                button.set_visible(compact);
            });
        }
    });
    let mut keywords = Vec::new();
    for (id, title, icon, terms) in PAGES {
        let widget = match id {
            "appearance" => appearance::page(),
            "display" => display_page(&window),
            "desktop-controls" => desktop_controls::page(),
            "sound" => Sound::page(),
            "network" => connectivity::page(false),
            "bluetooth" => connectivity::page(true),
            "lock" => appearance::lock_page(&window),
            "power" => power_page(),
            "accessibility" => appearance::accessibility_page(),
            "date-time" => date_time::page(),
            _ => unreachable!("settings catalog contains an unknown page"),
        };
        let row = gtk::ListBoxRow::new();
        row.set_widget_name(id);
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        item.append(&gtk::Image::from_icon_name(icon));
        item.append(&label(title));
        row.set_child(Some(&item));
        categories.append(&row);
        keywords.push(format!("{} {terms}", title.to_lowercase()));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&widget)
            .build();
        pages.add_named(&scroll, Some(id));
    }
    let empty = label("No settings match your search.");
    empty.add_css_class("body");
    empty.set_margin_top(24);
    empty.set_margin_start(24);
    empty.set_valign(gtk::Align::Start);
    pages.add_named(&empty, Some("no-results"));
    let query = Rc::new(RefCell::new(String::new()));
    categories.set_filter_func({
        let query = query.clone();
        move |row| {
            let query = query.borrow();
            let terms = &keywords[row.index() as usize];
            query.split_whitespace().all(|word| terms.contains(word))
        }
    });
    categories.connect_row_selected({
        let pages = pages.clone();
        move |_, row| {
            if let Some(row) = row {
                show_page(&pages, row.widget_name().as_str());
            }
        }
    });
    categories.connect_row_activated({
        let category_menu = category_menu.downgrade();
        let pages = pages.downgrade();
        move |_, _| {
            if let Some(menu) = category_menu.upgrade() {
                menu.popdown();
            }
            if let Some(pages) = pages.upgrade() {
                pages.child_focus(gtk::DirectionType::TabForward);
            }
        }
    });
    search.connect_activate({
        let categories = categories.downgrade();
        move |_| {
            if let Some(list) = categories.upgrade()
                && let Some(row) = list.selected_row().filter(|row| row.is_child_visible())
            {
                list.emit_by_name::<()>("row-activated", &[&row]);
            }
        }
    });
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Managed);
    shortcuts.add_shortcut(gtk::Shortcut::new(
        Some(gtk::KeyvalTrigger::new(
            gdk::Key::f,
            gdk::ModifierType::CONTROL_MASK,
        )),
        Some(gtk::CallbackAction::new({
            let search = search.downgrade();
            let menu = category_menu.downgrade();
            let menu_button = menu_button.downgrade();
            move |_, _| {
                if let (Some(search), Some(menu), Some(button)) =
                    (search.upgrade(), menu.upgrade(), menu_button.upgrade())
                {
                    if button.get_visible() {
                        menu.popup();
                    }
                    search.grab_focus();
                }
                glib::Propagation::Stop
            }
        })),
    ));
    window.add_controller(shortcuts);
    search.connect_search_changed({
        let categories = categories.clone();
        let pages = pages.clone();
        move |search| {
            query.replace(search.text().to_lowercase());
            categories.invalidate_filter();
            if categories
                .selected_row()
                .is_some_and(|row| row.is_child_visible())
            {
                return;
            }
            let first = (0..)
                .map_while(|index| categories.row_at_index(index))
                .find(|row| row.is_child_visible());
            categories.select_row(first.as_ref());
            if first.is_none() {
                show_page(&pages, "no-results");
            }
        }
    });
    let initial = (0..)
        .map_while(|i| categories.row_at_index(i))
        .find(|row| row.widget_name().as_str() == initial_page);
    categories.select_row(initial.as_ref());
    super::install_style(&window, true);
    window.present();
}

fn show_page(pages: &gtk::Stack, name: &str) {
    let transition = if crate::preferences::appearance().reduce_motion {
        gtk::StackTransitionType::None
    } else {
        gtk::StackTransitionType::Crossfade
    };
    pages.set_visible_child_full(name, transition);
}

fn page(title: &str) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 16);
    page.add_css_class("body");
    page.set_margin_top(24);
    page.set_margin_bottom(22);
    page.set_margin_start(24);
    page.set_margin_end(24);
    let heading = label(title);
    heading.add_css_class("title-1");
    page.append(&heading);
    page
}

pub(super) fn section(parent: &gtk::Box, title: &str) -> gtk::Box {
    let heading = label(title);
    heading.add_css_class("title-4");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.add_css_class("settings-section");
    content.append(&heading);
    parent.append(&content);
    content
}

pub(super) fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}

pub(super) fn error_label() -> gtk::Label {
    let label = label("");
    label.add_css_class("error");
    label.set_visible(false);
    label
}

pub(super) fn set_error(label: &gtk::Label, error: Option<&str>) {
    label.set_label(error.unwrap_or_default());
    label.set_visible(error.is_some());
}

fn tool_button(title: &str, icon: &str, tool: Tool, error: &gtk::Label) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    content.append(&gtk::Image::from_icon_name(icon));
    let title = label(title);
    title.set_hexpand(true);
    content.append(&title);
    content.append(&gtk::Image::from_icon_name("go-next-symbolic"));
    let button = gtk::Button::builder()
        .child(&content)
        .css_classes(["settings-row"])
        .build();
    let error = error.clone();
    button.connect_clicked(move |_| {
        let launched = std::env::var_os("WAYLAND_DISPLAY")
            .ok_or_else(|| std::io::Error::other("Wayland display is unavailable"))
            .and_then(|socket| tool.open(&socket));
        set_error(
            &error,
            launched.err().map(|reason| reason.to_string()).as_deref(),
        );
    });
    button
}

fn slider(low: f64) -> gtk::Scale {
    let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, low, 100.0, 1.0);
    slider.set_draw_value(true);
    slider.set_format_value_func(|_, percent| format!("{percent:.0}%"));
    slider
}

fn power_page() -> gtk::Box {
    let page = page("Power");
    let hardware = label(&crate::power::hardware_summary());
    page.append(&hardware);
    let weak = hardware.downgrade();
    glib::timeout_add_local(Duration::from_secs(5), move || {
        let Some(hardware) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if hardware.is_mapped() {
            let summary = crate::power::hardware_summary();
            if hardware.label().as_str() != summary {
                hardware.set_label(&summary);
            }
        }
        glib::ControlFlow::Continue
    });
    let inactivity = section(&page, "Automatically lock after inactivity");
    let timeout = gtk::DropDown::from_strings(&[
        "Never",
        "1 minute",
        "5 minutes",
        "10 minutes",
        "30 minutes",
    ]);
    timeout.update_property(&[gtk::accessible::Property::Label("Automatic lock timeout")]);
    timeout.set_selected(
        crate::preferences::IDLE_LOCK_MINUTES
            .iter()
            .position(|&n| n == crate::preferences::idle_lock_minutes())
            .unwrap_or(0) as u32,
    );
    let error = error_label();
    let issue = error.clone();
    timeout.connect_selected_notify(move |control| {
        if let Some(&minutes) =
            crate::preferences::IDLE_LOCK_MINUTES.get(control.selected() as usize)
        {
            let failure = crate::preferences::set_idle_lock_minutes(minutes)
                .err()
                .map(|e| e.to_string());
            set_error(&issue, failure.as_deref());
        }
    });
    inactivity.append(&timeout);
    inactivity.append(&label(
        "Requires a native Vantage session and a working local password.",
    ));
    inactivity.append(&error);
    page
}

fn display_page(window: &gtk::ApplicationWindow) -> gtk::Box {
    let page = page("Display");
    let details = label("");
    details.add_css_class("dim-label");
    let monitors = WidgetExt::display(window).monitors();
    watch_monitor_details(&monitors, &details, 0, monitors.n_items());
    update_monitor_details(&monitors, &details);
    let details_ref = details.downgrade();
    monitors.connect_items_changed(move |monitors, position, _, added| {
        if let Some(details) = details_ref.upgrade() {
            watch_monitor_details(monitors, &details, position, added);
            update_monitor_details(monitors, &details);
        }
    });
    page.append(&details);
    append_display_modes(&page);
    let brightness = section(&page, "Desktop brightness");
    let control = slider(35.0);
    control.update_property(&[gtk::accessible::Property::Label("Desktop brightness")]);
    control.set_value(f64::from(crate::preferences::brightness()));
    let description = label("Dims the desktop in software.");
    description.add_css_class("dim-label");
    let error = error_label();
    let error_ref = error.clone();
    let change = control.connect_value_changed(move |control| {
        let failure = crate::preferences::set_brightness(control.value().round() as u8).err();
        set_error(
            &error_ref,
            failure
                .map(|reason| format!("Could not save brightness. {reason}"))
                .as_deref(),
        );
    });
    let brightness_ref = control.downgrade();
    glib::timeout_add_local(Duration::from_millis(350), move || {
        let Some(control) = brightness_ref.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if control.is_mapped() {
            let current = f64::from(crate::preferences::brightness());
            if control.value() != current {
                control.block_signal(&change);
                control.set_value(current);
                control.unblock_signal(&change);
            }
        }
        glib::ControlFlow::Continue
    });
    brightness.append(&control);
    brightness.append(&description);
    brightness.append(&error);
    page
}

fn append_display_modes(page: &gtk::Box) {
    use crate::display_control as control;
    let Some(status) = control::status() else {
        page.append(&label(
            "Live mode selection is available in native Vantage sessions.",
        ));
        return;
    };
    let modes: Vec<_> = status["modes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(control::key)
        .collect();
    if modes.is_empty() {
        return;
    }
    let names: Vec<_> = modes
        .iter()
        .map(|mode| {
            format!(
                "{} x {} @ {:.2} Hz",
                mode[0],
                mode[1],
                f64::from(mode[2]) / 1000.0
            )
        })
        .collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let choices = gtk::DropDown::from_strings(&names);
    choices.update_property(&[gtk::accessible::Property::Label(
        "Display resolution and refresh rate",
    )]);
    if let Some(index) = control::key(&status["current"])
        .and_then(|current| modes.iter().position(|mode| *mode == current))
    {
        choices.set_selected(index as u32);
    }
    let resolution = section(page, "Resolution and refresh rate");
    resolution.append(&choices);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let apply = gtk::Button::with_label("Preview");
    let keep = gtk::Button::with_label("Keep");
    let revert = gtk::Button::with_label("Revert");
    keep.set_sensitive(false);
    revert.set_sensitive(false);
    let notice =
        label("Changes last only for this session. Unconfirmed previews revert after 15 seconds.");
    let error = error_label();
    let displayed_modes = Rc::new(RefCell::new(modes));
    let selected_modes = displayed_modes.clone();
    let selected = choices.clone();
    let feedback = error.clone();
    apply.connect_clicked(move |_| {
        if let Some(mode) = selected_modes.borrow().get(selected.selected() as usize) {
            let failure = control::request(&format!("preview {} {} {}", mode[0], mode[1], mode[2]))
                .err()
                .map(|error| error.to_string());
            set_error(&feedback, failure.as_deref());
        }
    });
    for (button, command) in [(&keep, "keep"), (&revert, "revert")] {
        let feedback = error.clone();
        button.connect_clicked(move |_| {
            let failure = control::request(command)
                .err()
                .map(|error| error.to_string());
            set_error(&feedback, failure.as_deref());
        });
    }
    buttons.append(&apply);
    buttons.append(&keep);
    buttons.append(&revert);
    resolution.append(&buttons);
    resolution.append(&notice);
    resolution.append(&error);
    let refs = (
        apply.downgrade(),
        keep.downgrade(),
        revert.downgrade(),
        notice.downgrade(),
        choices.downgrade(),
    );
    let mut previous_current = control::key(&status["current"]);
    glib::timeout_add_local(Duration::from_millis(250), move || {
        let (Some(apply), Some(keep), Some(revert), Some(notice), Some(choices)) = (
            refs.0.upgrade(),
            refs.1.upgrade(),
            refs.2.upgrade(),
            refs.3.upgrade(),
            refs.4.upgrade(),
        ) else {
            return glib::ControlFlow::Break;
        };
        if !notice.is_mapped() {
            return glib::ControlFlow::Continue;
        }
        if let Some(status) = control::status() {
            let preview = status["preview"].as_bool().unwrap_or(false);
            let current = control::key(&status["current"]);
            let next_modes: Vec<_> = status["modes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(control::key)
                .collect();
            let changed = *displayed_modes.borrow() != next_modes;
            if changed {
                let names: Vec<_> = next_modes
                    .iter()
                    .map(|mode| {
                        format!(
                            "{} x {} @ {:.2} Hz",
                            mode[0],
                            mode[1],
                            f64::from(mode[2]) / 1000.0
                        )
                    })
                    .collect();
                let names: Vec<_> = names.iter().map(String::as_str).collect();
                choices.set_model(Some(&gtk::StringList::new(&names)));
                displayed_modes.replace(next_modes);
            }
            if changed || current != previous_current {
                let index = current.and_then(|mode| {
                    displayed_modes
                        .borrow()
                        .iter()
                        .position(|entry| *entry == mode)
                });
                choices
                    .set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32));
                previous_current = current;
            }
            choices.set_sensitive(!preview && !displayed_modes.borrow().is_empty());
            apply.set_sensitive(!preview && choices.selected() != gtk::INVALID_LIST_POSITION);
            keep.set_sensitive(preview);
            revert.set_sensitive(preview);
            if let Some(message) = status["notice"].as_str()
                && notice.label().as_str() != message
            {
                notice.set_label(message);
            }
        } else {
            apply.set_sensitive(false);
            keep.set_sensitive(false);
            revert.set_sensitive(false);
            choices.set_sensitive(false);
            notice.set_label("Native display control is unavailable.");
        }
        glib::ControlFlow::Continue
    });
}

fn watch_monitor_details(monitors: &gio::ListModel, label: &gtk::Label, start: u32, count: u32) {
    for index in start..start + count {
        if let Some(monitor) = monitors.item(index).and_downcast::<gdk::Monitor>() {
            let monitors = monitors.downgrade();
            let label = label.downgrade();
            let update = move |_: &gdk::Monitor| {
                if let (Some(monitors), Some(label)) = (monitors.upgrade(), label.upgrade()) {
                    update_monitor_details(&monitors, &label);
                }
            };
            monitor.connect_geometry_notify(update.clone());
            monitor.connect_refresh_rate_notify(update.clone());
            monitor.connect_scale_factor_notify(update);
        }
    }
}

fn update_monitor_details(monitors: &gio::ListModel, label: &gtk::Label) {
    let details = monitors
        .iter::<gdk::Monitor>()
        .flatten()
        .map(|monitor| {
            let area = monitor.geometry();
            let scale = monitor.scale_factor();
            let name = monitor.model().unwrap_or_else(|| "Display".into());
            let refresh = f64::from(monitor.refresh_rate()) / 1000.0;
            format!(
                "{name}   |   {} x {}   |   {refresh:.2} Hz",
                area.width() * scale,
                area.height() * scale
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    if label.label().as_str() != details {
        label.set_label(&details);
    }
}

struct Sink {
    name: String,
    description: String,
    volume: f64,
    muted: bool,
}

struct Sound {
    outputs: gtk::DropDown,
    volume: gtk::Scale,
    mute: gtk::CheckButton,
    error: gtk::Label,
    pending: gtk::Label,
    sinks: RefCell<Vec<Sink>>,
    updating: Cell<bool>,
    busy: Cell<bool>,
    change: RefCell<Option<glib::SourceId>>,
}

impl Sound {
    fn page() -> gtk::Box {
        let page = page("Sound");
        let outputs = gtk::DropDown::from_strings(&[]);
        let volume = slider(0.0);
        let mute = gtk::CheckButton::with_label("Mute");
        let refresh = gtk::Button::with_label("Refresh devices");
        refresh.add_css_class("refresh");
        let error = error_label();
        let pending = label("");
        pending.add_css_class("dim-label");
        pending.set_visible(false);
        let panel = Rc::new(Self {
            outputs,
            volume,
            mute,
            error,
            pending,
            sinks: RefCell::default(),
            updating: Cell::new(false),
            busy: Cell::new(false),
            change: RefCell::default(),
        });
        panel
            .outputs
            .update_property(&[gtk::accessible::Property::Label("Output device")]);
        panel
            .volume
            .update_property(&[gtk::accessible::Property::Label("Volume")]);
        let output_group = section(&page, "Output device");
        output_group.append(&panel.outputs);
        output_group.append(&panel.pending);
        let volume_group = section(&page, "Volume");
        volume_group.append(&panel.volume);
        volume_group.append(&panel.mute);
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        footer.append(&refresh);
        footer.append(&tool_button(
            "Advanced mixer",
            "audio-volume-high-symbolic",
            Tool::Mixer,
            &panel.error,
        ));
        page.append(&footer);
        page.append(&panel.error);
        // Keep the controller for the page lifetime; individual widgets hold weak references.
        page.connect_map({
            let panel = panel.clone();
            move |_| panel.refresh()
        });
        refresh.connect_clicked({
            let panel = Rc::downgrade(&panel);
            move |_| {
                if let Some(panel) = panel.upgrade() {
                    panel.refresh();
                }
            }
        });
        panel.outputs.connect_selected_notify({
            let panel = Rc::downgrade(&panel);
            move |_| {
                if let Some(panel) = panel.upgrade()
                    && !panel.updating.get()
                    && let Some(name) = panel.sink_name()
                {
                    panel.cancel_volume_change();
                    panel.run_change(vec!["set-default-sink".into(), name], true);
                }
            }
        });
        panel.mute.connect_toggled({
            let panel = Rc::downgrade(&panel);
            move |mute| {
                if let Some(panel) = panel.upgrade()
                    && !panel.updating.get()
                    && let Some(name) = panel.sink_name()
                {
                    panel.run_change(
                        vec![
                            "set-sink-mute".into(),
                            name,
                            u8::from(mute.is_active()).to_string(),
                        ],
                        false,
                    );
                }
            }
        });
        panel.volume.connect_value_changed({
            let panel = Rc::downgrade(&panel);
            move |_| {
                if let Some(panel) = panel.upgrade()
                    && !panel.updating.get()
                {
                    panel.schedule_volume_change();
                }
            }
        });
        panel.enable_controls(false);
        page
    }

    fn sink_name(&self) -> Option<String> {
        self.sinks
            .borrow()
            .get(self.outputs.selected() as usize)
            .map(|sink| sink.name.clone())
    }

    fn enable_controls(&self, enabled: bool) {
        self.outputs.set_sensitive(enabled);
        self.volume.set_sensitive(enabled);
        self.mute.set_sensitive(enabled);
    }

    fn cancel_volume_change(&self) {
        if let Some(previous) = self.change.borrow_mut().take() {
            previous.remove();
        }
    }

    fn schedule_volume_change(self: &Rc<Self>) {
        self.cancel_volume_change();
        let Some(name) = self.sink_name() else { return };
        let command = vec![
            "set-sink-volume".into(),
            name,
            format!("{:.0}%", self.volume.value()),
        ];
        let panel = Rc::downgrade(self);
        let update = glib::timeout_add_local_once(Duration::from_millis(110), move || {
            if let Some(panel) = panel.upgrade() {
                panel.change.borrow_mut().take();
                panel.run_change(command, false);
            }
        });
        self.change.replace(Some(update));
    }

    fn refresh(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        self.enable_controls(false);
        self.pending.set_label("Checking audio outputs…");
        self.pending.set_visible(true);
        let panel = self.clone();
        glib::spawn_future_local(async move {
            panel.reload().await;
        });
    }

    async fn reload(&self) {
        let result = read_sinks().await;
        self.updating.set(true);
        match result {
            Ok((sinks, selected)) => {
                let names: Vec<_> = sinks.iter().map(|sink| sink.description.as_str()).collect();
                self.outputs.set_model(Some(&gtk::StringList::new(&names)));
                if let Some(sink) = sinks.get(selected) {
                    self.outputs.set_selected(selected as u32);
                    self.volume.set_value(sink.volume);
                    self.mute.set_active(sink.muted);
                    self.enable_controls(true);
                } else {
                    self.outputs.set_selected(gtk::INVALID_LIST_POSITION);
                }
                set_error(
                    &self.error,
                    sinks.is_empty().then_some("No audio output is available."),
                );
                self.sinks.replace(sinks);
            }
            Err(reason) => set_error(&self.error, Some(&reason)),
        }
        self.updating.set(false);
        self.busy.set(false);
        self.pending.set_visible(false);
    }

    fn run_change(self: &Rc<Self>, args: Vec<String>, reload: bool) {
        if reload {
            if self.busy.replace(true) {
                return;
            }
            self.enable_controls(false);
            self.pending.set_label("Switching audio output…");
            self.pending.set_visible(true);
        }
        let panel = self.clone();
        glib::spawn_future_local(async move {
            let result = pactl(&args.iter().map(String::as_str).collect::<Vec<_>>()).await;
            if reload {
                panel.reload().await;
            }
            if let Err(reason) = result {
                set_error(&panel.error, Some(&reason));
            } else if !reload {
                set_error(&panel.error, None);
            }
        });
    }
}

async fn pactl(args: &[&str]) -> Result<String, String> {
    let command: Vec<_> = ["pactl", "-f", "json", "--"]
        .iter()
        .copied()
        .chain(args.iter().copied())
        .map(OsStr::new)
        .collect();
    let process = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|reason| format!("Could not open audio controls. {reason}"))?;
    let (out, err) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|reason| reason.to_string())?;
    if !process.is_successful() {
        let message = err
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("Audio service is unavailable.");
        return Err(message.to_string());
    }
    Ok(out.unwrap_or_default().into())
}

async fn read_sinks() -> Result<(Vec<Sink>, usize), String> {
    let preferred = pactl(&["get-default-sink"]).await?;
    // The default name is plain text even with the JSON output option.
    let preferred = preferred.trim();
    let data = pactl(&["list", "sinks"]).await?;
    let data: Vec<Value> = serde_json::from_str(&data).map_err(|reason| reason.to_string())?;
    let sinks: Vec<_> = data
        .iter()
        .filter_map(|sink| {
            let name = sink.get("name")?.as_str()?;
            let description = sink
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or(name);
            let volume = sink
                .get("volume")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|channels| channels.values())
                .filter_map(|channel| {
                    channel
                        .get("value_percent")?
                        .as_str()?
                        .trim_end_matches('%')
                        .parse::<u32>()
                        .ok()
                })
                .max()
                .unwrap_or(0);
            Some(Sink {
                name: name.into(),
                description: description.into(),
                volume: f64::from(volume.min(100)),
                muted: sink
                    .get("mute")
                    .and_then(Value::as_bool)
                    .unwrap_or_default(),
            })
        })
        .collect();
    let selected = sinks
        .iter()
        .position(|sink| sink.name == preferred)
        .unwrap_or(0);
    Ok((sinks, selected))
}
