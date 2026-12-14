use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::PathBuf,
    rc::Rc,
    time::{Duration, SystemTime},
};

use vte4::gtk::{self, gio, glib, prelude::*};

use crate::preferences;

mod about;
pub(super) mod appearance;
mod clamp;
mod connectivity;
mod date_time;
mod desktop_controls;
mod display;
mod lock;
mod power;
mod preset_preview;
mod sound;
mod theme_sharing;
mod thumbnails;
pub(super) mod widgets;

pub(super) use widgets::{error_label, label, set_error};

const SIDEBAR_BREAKPOINT: i32 = 820;
const NO_RESULTS: &str = "no-results";

pub(super) const PAGES: [(&str, &str, &str, &str); 11] = [
    (
        "appearance",
        "Appearance",
        "preferences-desktop-appearance-symbolic",
        "theme dark light colors palette wallpaper glass effects presets import export sharing",
    ),
    (
        "display",
        "Display",
        "video-display-symbolic",
        "brightness backlight dimming resolution refresh rate screen monitor scaling desktop scale size text",
    ),
    (
        "desktop-controls",
        "Desktop Controls",
        "view-grid-symbolic",
        "control center tiles order overview hot corner gestures touchpad mouse pointer sensitivity speed swipe pinch dock taskbar position size restore defaults reset undo",
    ),
    (
        "lock",
        "Lock Screen",
        "system-lock-screen-symbolic",
        "aod always-on display clock wake oled burn-in pixel shift ambient",
    ),
    (
        "accessibility",
        "Accessibility",
        "preferences-desktop-accessibility-symbolic",
        "motion animation transparency text size larger",
    ),
    (
        "sound",
        "Sound",
        "audio-volume-high-symbolic",
        "audio output speakers headphones mixer volume mute",
    ),
    (
        "network",
        "Network",
        "network-wireless-symbolic",
        "wifi wi-fi wireless ethernet wired internet password",
    ),
    (
        "bluetooth",
        "Bluetooth",
        "bluetooth-active-symbolic",
        "devices pair wireless headphones mouse keyboard",
    ),
    (
        "power",
        "Power",
        "battery-symbolic",
        "battery charge saver profile idle automatic lock",
    ),
    (
        "date-time",
        "Date & Time",
        "preferences-system-time-symbolic",
        "clock battery pill taskbar timezone time zone automatic 12-hour 24-hour seconds",
    ),
    (
        "about",
        "About",
        "help-about-symbolic",
        "system version debian kernel processor memory graphics hostname computer",
    ),
];

pub(super) fn page_id(id: &str) -> Option<&'static str> {
    PAGES.iter().find(|page| page.0 == id).map(|page| page.0)
}

fn page_title(id: &str) -> &'static str {
    PAGES
        .iter()
        .find(|page| page.0 == id)
        .map_or("Settings", |page| page.1)
}

// Navigation groups label related pages; the labels are not selectable.
fn navigation_group(id: &str) -> &'static str {
    match id {
        "appearance" | "display" | "desktop-controls" | "lock" | "accessibility" => "Personalize",
        "sound" | "network" | "bluetooth" => "Devices",
        "power" | "date-time" | "about" => "System",
        _ => "System",
    }
}

/// Raises the existing Settings window, switching to `page` when given, or opens one.
pub(super) fn present(app: &gtk::Application, page: Option<&str>) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find(|window| window.has_css_class("vantage-settings"))
    {
        if let Some(page) = page {
            let _ = WidgetExt::activate_action(&window, "win.show-page", Some(&page.to_variant()));
        }
        window.present();
        return;
    }
    show(app, page.unwrap_or(PAGES[0].0));
}

fn show(app: &gtk::Application, initial_page: &str) {
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_icon_theme_name(Some("Adwaita"));
    }
    let pages = gtk::Stack::builder()
        .transition_duration(vantage::ui_motion::NAVIGATION_MS)
        .hexpand(true)
        .vexpand(true)
        .build();
    let title = gtk::Label::builder()
        .label("Settings")
        .css_classes(["title"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let header = gtk::HeaderBar::builder()
        .title_widget(&title)
        .decoration_layout(":minimize,maximize,close")
        .build();
    let category_menu = gtk::Popover::new();
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Settings categories")
        .popover(&category_menu)
        .primary(true)
        .visible(false)
        .build();
    menu_button.update_property(&[gtk::accessible::Property::Label("Settings categories")]);
    header.pack_start(&menu_button);

    let navigation = gtk::Box::new(gtk::Orientation::Vertical, 10);
    navigation.add_css_class("settings-navigation");
    navigation.set_width_request(248);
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

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&navigation);
    content.append(&pages);
    let (width, height) = default_size();
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Settings")
        .titlebar(&header)
        .default_width(width)
        .default_height(height)
        .child(&content)
        .build();
    window.add_css_class("vantage-settings");
    window.add_css_class("settings-surface");

    let current = Rc::new(Cell::new(initial_page_id(initial_page)));
    let compact = Rc::new(Cell::new(false));
    let update_title = {
        let title = title.downgrade();
        let current = current.clone();
        let compact = compact.clone();
        move || {
            if let Some(title) = title.upgrade() {
                title.set_label(if compact.get() {
                    page_title(current.get())
                } else {
                    "Settings"
                });
            }
        }
    };
    window.connect_realize({
        let content = content.downgrade();
        let navigation = navigation.downgrade();
        let category_scroll = category_scroll.downgrade();
        let menu_button = menu_button.downgrade();
        let category_menu = category_menu.downgrade();
        let update_title = update_title.clone();
        let compact = compact.clone();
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
            let update_title = update_title.clone();
            let compact_state = compact.clone();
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
                compact_state.set(compact);
                update_title();
            });
        }
    });

    categories.set_header_func(|row, previous| {
        let group = navigation_group(row.widget_name().as_str());
        let starts_group =
            previous.is_none_or(|before| navigation_group(before.widget_name().as_str()) != group);
        if starts_group {
            if row.header().is_none() {
                let heading = label(group);
                heading.add_css_class("settings-group-title");
                heading.set_margin_top(12);
                heading.set_margin_bottom(6);
                heading.set_margin_start(12);
                row.set_header(Some(&heading));
            }
        } else if row.header().is_some() {
            row.set_header(None::<&gtk::Widget>);
        }
    });

    let mut keywords = Vec::new();
    for (id, title, icon, terms) in PAGES {
        let row = gtk::ListBoxRow::new();
        row.set_widget_name(id);
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        item.append(&gtk::Image::from_icon_name(icon));
        item.append(&label(title));
        row.set_child(Some(&item));
        categories.append(&row);
        keywords.push(format!("{} {terms}", title.to_lowercase()));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        pages.add_named(&scroll, Some(id));
    }
    let empty = gtk::Box::new(gtk::Orientation::Vertical, 8);
    empty.set_halign(gtk::Align::Center);
    empty.set_valign(gtk::Align::Center);
    empty.add_css_class("empty-state");
    let heading = label("No matching settings");
    heading.set_halign(gtk::Align::Center);
    heading.add_css_class("title-2");
    empty.append(&heading);
    let clear = gtk::Button::with_label("Clear search");
    let field = search.downgrade();
    clear.connect_clicked(move |_| {
        if let Some(field) = field.upgrade() {
            field.set_text("");
            field.grab_focus();
        }
    });
    empty.append(&clear);
    pages.add_named(&empty, Some(NO_RESULTS));

    let open_page: Rc<dyn Fn(&str)> = Rc::new({
        let pages = pages.downgrade();
        let window = window.downgrade();
        let current = current.clone();
        let update_title = update_title.clone();
        move |id: &str| {
            let (Some(pages), Some(window)) = (pages.upgrade(), window.upgrade()) else {
                return;
            };
            if let Some(scroll) = pages
                .child_by_name(id)
                .and_downcast::<gtk::ScrolledWindow>()
                && scroll.child().is_none()
            {
                let page = build_page(id, &window);
                scroll.set_child(Some(&clamp::Clamp::new(&page)));
            }
            let transition = if crate::console::gtk_appearance().reduce_motion {
                gtk::StackTransitionType::None
            } else {
                gtk::StackTransitionType::SlideUpDown
            };
            pages.set_visible_child_full(id, transition);
            if let Some(id) = page_id(id) {
                current.set(id);
                update_title();
            }
        }
    });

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
        let open_page = open_page.clone();
        move |_, row| {
            if let Some(row) = row {
                open_page(row.widget_name().as_str());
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
        gtk::ShortcutTrigger::parse_string("<Control>f"),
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
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>w|<Control>q"),
        Some(gtk::CallbackAction::new({
            let window = window.downgrade();
            move |_, _| {
                if let Some(window) = window.upgrade() {
                    window.close();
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
                pages.set_visible_child_name(NO_RESULTS);
            }
        }
    });

    let select = {
        let categories = categories.downgrade();
        let search = search.downgrade();
        move |id: &str| {
            let (Some(categories), Some(search)) = (categories.upgrade(), search.upgrade()) else {
                return;
            };
            if !search.text().is_empty() {
                search.set_text("");
            }
            let row = (0..)
                .map_while(|index| categories.row_at_index(index))
                .find(|row| row.widget_name().as_str() == id);
            categories.select_row(row.as_ref());
        }
    };
    let show_page = gio::SimpleAction::new("show-page", Some(glib::VariantTy::STRING));
    show_page.connect_activate({
        let select = select.clone();
        move |_, parameter| {
            if let Some(id) = parameter.and_then(|value| value.str()).and_then(page_id) {
                select(id);
            }
        }
    });
    window.add_action(&show_page);
    select(current.get());
    watch_preferences(&window);
    super::install_style(&window, true);
    window.present();
}

fn initial_page_id(id: &str) -> &'static str {
    page_id(id).unwrap_or(PAGES[0].0)
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn grouped_pages_are_unique_and_deep_links_remain_valid() {
        let ids: Vec<_> = PAGES.iter().map(|page| page.0).collect();
        assert_eq!(ids.len(), 11);
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(page_id(id), Some(*id));
            assert!(!ids[..index].contains(id));
        }
        assert_eq!(
            ids,
            [
                "appearance",
                "display",
                "desktop-controls",
                "lock",
                "accessibility",
                "sound",
                "network",
                "bluetooth",
                "power",
                "date-time",
                "about",
            ]
        );
        let section_starts = ids
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                (index == 0 || navigation_group(ids[index - 1]) != navigation_group(id))
                    .then_some((*id, navigation_group(id)))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            section_starts,
            [
                ("appearance", "Personalize"),
                ("sound", "Devices"),
                ("power", "System")
            ]
        );
    }
}

fn default_size() -> (i32, i32) {
    let monitor = gtk::gdk::Display::default()
        .and_then(|display| display.monitors().item(0))
        .and_downcast::<gtk::gdk::Monitor>()
        .map(|monitor| monitor.geometry());
    let (width, height) = monitor.map_or((1000, 720), |area| (area.width(), area.height()));
    (1000.min(width - 64).max(360), 720.min(height - 96).max(360))
}

fn percent_control<const N: usize>(
    group: &gtk::ListBox,
    title: &str,
    hint: &str,
    values: [u16; N],
    current: u16,
    default: u16,
    change: fn(&mut preferences::Appearance, u16),
) {
    let names = values.map(|n| {
        if n == default {
            format!("{n}% (default)")
        } else {
            format!("{n}%")
        }
    });
    let labels = names.each_ref().map(String::as_str);
    let selected = values.iter().position(|&n| n == current).unwrap_or(0);
    widgets::dropdown_row(
        group,
        title,
        Some(hint),
        &labels,
        selected as u32,
        move |index| save_appearance(|prefs| change(prefs, values[index as usize])),
    );
}

fn build_page(id: &str, window: &gtk::ApplicationWindow) -> gtk::Box {
    match id {
        "appearance" => appearance::page(),
        "display" => display::page(window),
        "sound" => sound::page(),
        "network" => connectivity::page(false),
        "bluetooth" => connectivity::page(true),
        "desktop-controls" => desktop_controls::page(),
        "lock" => lock::page(window),
        "power" => power::page(),
        "accessibility" => appearance::accessibility_page(),
        "date-time" => date_time::page(),
        "about" => about::page(),
        _ => unreachable!("settings catalog contains an unknown page"),
    }
}

thread_local! {
    static WATCHERS: RefCell<Vec<Box<dyn Fn() -> bool>>> = const { RefCell::new(Vec::new()) };
}

const WATCHED_FILES: [&str; 5] = [
    "appearance.json",
    "desktop-controls.json",
    "display-brightness",
    "idle-lock-minutes",
    "personal-preset.json",
];

/// Calls `callback` after saved preferences change, until it returns false.
pub(super) fn on_preferences_changed(callback: impl Fn() -> bool + 'static) {
    WATCHERS.with(|watchers| watchers.borrow_mut().push(Box::new(callback)));
}

/// Runs `update` now and after every saved appearance change while `alive` exists.
pub(super) fn follow_appearance(
    alive: &impl IsA<glib::Object>,
    update: impl Fn(preferences::Appearance) + 'static,
) {
    update(preferences::appearance());
    let alive = alive.downgrade();
    on_preferences_changed(move || {
        if alive.upgrade().is_none() {
            return false;
        }
        update(preferences::appearance());
        true
    });
}

fn notify_preferences() {
    let current = WATCHERS.take();
    let kept: Vec<_> = current.into_iter().filter(|callback| callback()).collect();
    WATCHERS.with(|watchers| {
        let mut watchers = watchers.borrow_mut();
        let added = std::mem::replace(&mut *watchers, kept);
        watchers.extend(added);
    });
}

fn watch_preferences(window: &gtk::ApplicationWindow) {
    let Some(dir) =
        preferences::appearance_path().and_then(|path| path.parent().map(PathBuf::from))
    else {
        return;
    };
    let stamps = {
        let dir = dir.clone();
        move || -> Vec<Option<SystemTime>> {
            WATCHED_FILES
                .iter()
                .map(|name| {
                    fs::metadata(dir.join(name))
                        .and_then(|data| data.modified())
                        .ok()
                })
                .collect()
        }
    };
    let last = RefCell::new(stamps());
    let check = Rc::new(move || {
        let next = stamps();
        if *last.borrow() != next {
            last.replace(next);
            notify_preferences();
        }
    });
    let scheduled = Rc::new(Cell::new(false));
    let monitor = fs::create_dir_all(&dir).ok().and_then(|()| {
        gio::File::for_path(&dir)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
            .ok()
    });
    if let Some(monitor) = monitor {
        let check = check.clone();
        monitor.connect_changed(move |_, _, _, _| {
            if scheduled.replace(true) {
                return;
            }
            let (check, scheduled) = (check.clone(), scheduled.clone());
            glib::timeout_add_local_once(Duration::from_millis(120), move || {
                scheduled.set(false);
                check();
            });
        });
        window.connect_destroy(move |_| {
            monitor.cancel();
        });
    }
    // File monitors can coalesce atomic replacements; reconcile occasionally.
    let weak = window.downgrade();
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        check();
        glib::ControlFlow::Continue
    });
}

/// Keeps a page controller alive for as long as its widget exists.
pub(super) fn keep_alive<T: 'static>(widget: &impl IsA<gtk::Widget>, value: T) {
    widget.connect_destroy(move |_| {
        let _ = &value;
    });
}

pub(super) fn close_on_escape(window: &gtk::Window) {
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed({
        let window = window.downgrade();
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape
                && let Some(window) = window.upgrade()
            {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
}

pub(super) fn io_message(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "The settings folder is not writable.".into(),
        io::ErrorKind::StorageFull => "The disk is full.".into(),
        _ => error.to_string(),
    }
}

/// Saves an appearance change, skipping the write when nothing changes.
pub(super) fn save_appearance(change: impl Fn(&mut preferences::Appearance)) -> Result<(), String> {
    let mut next = preferences::appearance();
    let before = next;
    change(&mut next);
    if next == before {
        return Ok(());
    }
    preferences::update_appearance(|appearance| {
        change(appearance);
        Ok(())
    })
    .map_err(|error| format!("Could not save this setting. {}", io_message(&error)))
}
