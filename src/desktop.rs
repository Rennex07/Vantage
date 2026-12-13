use std::{
    cell::{Cell, RefCell},
    env,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    rc::Rc,
    thread,
};

use vte4::gtk::{self, gio, glib, prelude::*};

use crate::{
    console::{app_chrome_css, configure_gtk_appearance},
    preferences::{self, DockPin, SETTINGS_APP_ID},
};

mod first_run;
mod notes;
mod settings;
mod task_manager;
pub mod x11;

pub const TASK_MANAGER_APP_ID: &str = "org.vantage.TaskManager";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Apps,
    Network,
    Bluetooth,
    Sound,
    Mixer,
    Settings,
    TaskManager,
    FirstRun,
}

impl Tool {
    pub fn open(self, socket: &OsStr) -> io::Result<()> {
        self.open_with_x11(socket, None)
    }

    pub fn open_with_x11(self, socket: &OsStr, x11: Option<&x11::X11>) -> io::Result<()> {
        let mut command = match self {
            Self::Apps
            | Self::Network
            | Self::Bluetooth
            | Self::Settings
            | Self::TaskManager
            | Self::Sound
            | Self::FirstRun => {
                let mut command = Command::new(env::current_exe()?);
                command.arg(match self {
                    Self::Apps => "--apps",
                    Self::Network => "--network",
                    Self::Bluetooth => "--bluetooth",
                    Self::Sound => "--sound",
                    Self::TaskManager => "--task-manager",
                    Self::FirstRun => "--first-run",
                    _ => "--settings",
                });
                command
            }
            Self::Mixer => Command::new("pavucontrol"),
        };
        wayland(&mut command, socket);
        if let Some(x11) = x11 {
            x11.configure(&mut command);
        }
        let mut child = command.spawn()?;
        thread::spawn(move || {
            if let Ok(status) = child.wait()
                && !status.success()
            {
                eprintln!("{self:?} exited with {status}");
            }
        });
        Ok(())
    }
}

fn wayland(command: &mut Command, socket: &OsStr) {
    crate::graphics::configure_client(command);
    command
        .env("WAYLAND_DISPLAY", socket)
        .env("GDK_BACKEND", "wayland")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY");
}

pub struct Services(Option<Child>);

impl Services {
    pub fn start(socket: &OsStr, x11: Option<&x11::X11>) -> Self {
        let mut activation = Command::new("dbus-update-activation-environment");
        activation
            .args([
                "--systemd",
                "WAYLAND_DISPLAY",
                "XDG_CURRENT_DESKTOP",
                "XDG_SESSION_TYPE",
            ])
            .env("WAYLAND_DISPLAY", socket)
            .env("XDG_CURRENT_DESKTOP", "Vantage")
            .env("XDG_SESSION_TYPE", "wayland");
        if let Some(x11) = x11 {
            x11.configure(&mut activation);
            activation.args(["DISPLAY", "XAUTHORITY"]);
        } else {
            activation.args(["DISPLAY=", "XAUTHORITY="]);
        }
        match activation.status() {
            Ok(status) if status.success() => (),
            result => eprintln!("Could not publish the Wayland session environment: {result:?}"),
        }
        let mut agent = Command::new("lxpolkit");
        wayland(&mut agent, socket);
        Self(
            agent
                .spawn()
                .map_err(|error| {
                    eprintln!("Could not start the authentication agent: {error}");
                })
                .ok(),
        )
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        if let Some(agent) = &mut self.0 {
            let _ = agent.kill();
            let _ = agent.wait();
        }
    }
}

pub fn run_launcher() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.vantage.Apps")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(show_launcher);
    app.run_with_args(&["vantage-apps"])
}

/// Opens Settings, or raises the running window. `None` keeps its current page.
pub fn run_settings(page: Option<&'static str>) -> glib::ExitCode {
    let flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    let mut app = gtk::Application::builder()
        .application_id("org.vantage.Settings")
        .flags(flags)
        .build();
    if let Err(error) = app.register(gio::Cancellable::NONE) {
        eprintln!("Settings could not register as a single window: {error}");
        app = gtk::Application::builder()
            .application_id("org.vantage.Settings")
            .flags(flags | gio::ApplicationFlags::NON_UNIQUE)
            .build();
    }
    // A second launch forwards its page to the running Settings window.
    app.connect_command_line(|app, command| {
        let page = command
            .arguments()
            .get(1)
            .and_then(|page| page.to_str())
            .and_then(settings::page_id);
        settings::present(app, page);
        glib::ExitCode::SUCCESS
    });
    let mut args = vec!["vantage-settings"];
    args.extend(page);
    app.run_with_args(&args)
}

pub fn run_notes(note: Option<&str>) -> glib::ExitCode {
    notes::run(note)
}

pub fn run_task_manager() -> glib::ExitCode {
    task_manager::run()
}

pub fn run_first_run() -> glib::ExitCode {
    first_run::run()
}

pub fn settings_page(id: &str) -> Option<&'static str> {
    settings::page_id(id)
}

struct LauncherEntry {
    id: Option<String>,
    app: Option<gio::AppInfo>,
    page: Option<&'static str>,
    note: Option<String>,
    file: Option<gio::File>,
    title: String,
    terms: String,
    icon: Option<gio::Icon>,
}

fn launcher_entries() -> Vec<LauncherEntry> {
    let executable = env::current_exe().ok();
    let mut apps: Vec<_> = gio::AppInfo::all()
        .into_iter()
        .filter(|app| {
            app.should_show() && !app.id().is_some_and(|id| id == "vantage-current.desktop")
        })
        .map(|app| (app.id().map(|id| id.to_string()), app))
        .collect();
    if let Some(executable) = &executable
        && let Ok(app) = gio::AppInfo::create_from_commandline(
            format!(
                "{} --settings",
                glib::shell_quote(executable).to_string_lossy()
            ),
            Some("Settings"),
            gio::AppInfoCreateFlags::NONE,
        )
    {
        apps.push((Some(SETTINGS_APP_ID.to_owned()), app));
    }
    let mut entries: Vec<_> = apps
        .into_iter()
        .map(|(id, app)| {
            let title = app_name(&app).to_string();
            let terms = format!(
                "{} {}",
                app.display_name(),
                id.as_deref().unwrap_or_default()
            );
            let icon = if id.as_deref() == Some(SETTINGS_APP_ID) {
                Some(gio::ThemedIcon::new("preferences-system-symbolic").upcast())
            } else {
                app.icon()
            };
            LauncherEntry {
                id,
                app: Some(app),
                page: None,
                note: None,
                file: None,
                title,
                terms: terms.to_lowercase(),
                icon,
            }
        })
        .collect();
    entries.extend(
        settings::PAGES
            .iter()
            .map(|&(id, title, icon, terms)| LauncherEntry {
                id: None,
                app: None,
                page: Some(id),
                note: None,
                file: None,
                title: title.into(),
                terms: format!("settings {terms}"),
                icon: Some(gio::ThemedIcon::new(icon).upcast()),
            }),
    );
    for pin in preferences::dock_pins() {
        if !entries
            .iter()
            .any(|entry| entry.id.as_deref() == Some(&pin.id))
        {
            entries.push(LauncherEntry {
                title: pin.id.trim_end_matches(".desktop").into(),
                terms: pin.id.to_lowercase(),
                id: Some(pin.id),
                app: None,
                page: None,
                note: None,
                file: None,
                icon: None,
            });
        }
    }
    entries
}

fn folder_entries(path: &Path) -> io::Result<Vec<LauncherEntry>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let title = name.to_string_lossy();
        if title.starts_with('.') || !entry.file_type()?.is_file() {
            continue;
        }
        if files.len() == 2048 {
            return Err(io::Error::other("Choose a folder with up to 2,048 files."));
        }
        files.push(LauncherEntry {
            id: None,
            app: None,
            page: None,
            note: None,
            file: Some(gio::File::for_path(entry.path())),
            title: title.into_owned(),
            terms: String::new(),
            icon: Some(gio::ThemedIcon::new("text-x-generic-symbolic").upcast()),
        });
    }
    Ok(files)
}

fn search_rank(title: &str, terms: &str, query: &str) -> Option<u8> {
    let title = title.to_lowercase();
    if query.is_empty() || title == query {
        Some(0)
    } else if title.starts_with(query) {
        Some(1)
    } else if query.split_whitespace().all(|word| title.contains(word)) {
        Some(2)
    } else if query
        .split_whitespace()
        .all(|word| title.contains(word) || terms.contains(word))
    {
        Some(3)
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn launcher_search_ranks_titles_above_settings_keywords() {
    assert_eq!(
        search_rank("Sound", "settings audio output", "sound"),
        Some(0)
    );
    assert_eq!(
        search_rank("Sound", "settings audio output", "sou"),
        Some(1)
    );
    assert_eq!(
        search_rank("Sound", "settings audio output", "audio output"),
        Some(3)
    );
    assert_eq!(
        search_rank("Sound", "settings audio output", "ethernet"),
        None
    );
    assert_eq!(settings_page("sound"), Some("sound"));
    assert_eq!(settings_page("missing"), None);
}

fn launcher_index(row: &gtk::ListBoxRow) -> usize {
    row.widget_name().parse().expect("launcher row index")
}

fn show_launcher(app: &gtk::Application) {
    let scope =
        gtk::DropDown::from_strings(&["Apps & Settings", "Note titles", "Files in a folder"]);
    scope.update_property(&[gtk::accessible::Property::Label("Search scope")]);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search apps and settings")
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    list.add_css_class("boxed-list");
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    let error = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .build();
    error.add_css_class("error");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_start(16);
    body.set_margin_end(16);
    body.set_margin_top(14);
    body.set_margin_bottom(16);
    let folder = Rc::new(RefCell::new(None::<PathBuf>));
    let choose = gtk::Button::with_label("Choose folder");
    choose.set_visible(false);
    body.append(&scope);
    body.append(&choose);
    body.append(&search);
    body.append(&scroll);
    body.append(&error);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Applications")
        .titlebar(&gtk::HeaderBar::new())
        .default_width(474)
        .default_height(460)
        .child(&body)
        .build();
    install_style(&window, true);

    let entries = Rc::new(RefCell::new(Vec::<LauncherEntry>::new()));
    let query = Rc::new(RefCell::new(String::new()));
    list.set_filter_func({
        let entries = entries.clone();
        let query = query.clone();
        move |row| {
            let entries = entries.borrow();
            let entry = &entries[launcher_index(row)];
            let query = query.borrow();
            ((entry.note.is_none() && entry.file.is_none()) || !query.is_empty())
                && search_rank(&entry.title, &entry.terms, &query).is_some()
        }
    });
    list.set_sort_func({
        let entries = entries.clone();
        let query = query.clone();
        move |left, right| {
            let entries = entries.borrow();
            let key = |row: &gtk::ListBoxRow| {
                let entry = &entries[launcher_index(row)];
                let query = query.borrow();
                (
                    search_rank(&entry.title, &entry.terms, &query).unwrap_or(u8::MAX),
                    query.is_empty() && entry.page.is_some(),
                    entry.title.to_lowercase(),
                    entry.page.is_some(),
                )
            };
            key(left).cmp(&key(right)).into()
        }
    });
    let select_first = |list: &gtk::ListBox| {
        let first = (0..)
            .map_while(|index| list.row_at_index(index))
            .find(gtk::ListBoxRow::is_child_visible);
        list.select_row(first.as_ref());
    };
    let empty = gtk::Label::new(Some("No apps or settings match your search."));
    list.set_placeholder(Some(&empty));
    let refresh = {
        let entries = entries.clone();
        let list = list.downgrade();
        let error = error.downgrade();
        let scope = scope.downgrade();
        let folder = folder.clone();
        move || {
            let Some(scope) = scope.upgrade() else { return };
            let (Some(list), Some(error)) = (list.upgrade(), error.upgrade()) else {
                return;
            };
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
            error.set_visible(false);
            let entries_next = match scope.selected() {
                1 => notes::launcher_titles()
                    .into_iter()
                    .map(|(id, title)| LauncherEntry {
                        id: None,
                        app: None,
                        page: None,
                        note: Some(id),
                        file: None,
                        title,
                        terms: String::new(),
                        icon: Some(
                            gio::ThemedIcon::new("accessories-text-editor-symbolic").upcast(),
                        ),
                    })
                    .collect(),
                2 => match folder.borrow().as_deref().map(folder_entries).transpose() {
                    Ok(files) => files.unwrap_or_default(),
                    Err(reason) => {
                        error.set_label(&format!("Could not read the folder. {reason}"));
                        error.set_visible(true);
                        Vec::new()
                    }
                },
                _ => launcher_entries(),
            };
            entries.replace(entries_next);
            populate_launcher(&list, &error, &entries.borrow());
            select_first(&list);
        }
    };
    refresh();
    scope.connect_selected_notify({
        let refresh = refresh.clone();
        let search = search.clone();
        let empty = empty.clone();
        let choose = choose.clone();
        move |scope| {
            search.set_text("");
            choose.set_visible(scope.selected() == 2);
            let (placeholder, hint) = match scope.selected() {
                1 => ("Search note titles", "Type a note title to search."),
                2 => ("Search file names", "Choose a folder and type a file name."),
                _ => (
                    "Search apps and settings",
                    "No apps or settings match your search.",
                ),
            };
            search.set_placeholder_text(Some(placeholder));
            empty.set_label(hint);
            refresh();
            if choose.is_visible() {
                choose.grab_focus();
            } else {
                search.grab_focus();
            }
        }
    });
    choose.connect_clicked({
        let refresh = refresh.clone();
        let scope = scope.downgrade();
        let search = search.clone();
        let choose = choose.downgrade();
        let error = error.clone();
        move |button| {
            let dialog = gtk::FileDialog::builder()
                .title("Choose a folder to search")
                .build();
            let parent = button.root().and_downcast::<gtk::Window>();
            let (folder, choose, refresh, search, scope, error) = (
                folder.clone(),
                choose.clone(),
                refresh.clone(),
                search.clone(),
                scope.clone(),
                error.clone(),
            );
            dialog.select_folder(parent.as_ref(), gio::Cancellable::NONE, move |result| {
                if scope.upgrade().is_none_or(|scope| scope.selected() != 2) {
                    return;
                }
                match result {
                    Ok(file) => match file.path() {
                        Some(path) => {
                            if let Some(choose) = choose.upgrade() {
                                let title = path.file_name().map_or_else(
                                    || path.display().to_string(),
                                    |name| name.to_string_lossy().into_owned(),
                                );
                                choose.set_label(&format!(
                                    "Change folder · {}",
                                    title.chars().take(30).collect::<String>()
                                ));
                            }
                            folder.replace(Some(path));
                            refresh();
                            search.grab_focus();
                        }
                        None => {
                            error.set_label("Choose a folder on this device.");
                            error.set_visible(true);
                        }
                    },
                    Err(reason) if !reason.matches(gtk::DialogError::Dismissed) => {
                        error.set_label(&format!("Could not open the folder picker. {reason}"));
                        error.set_visible(true);
                    }
                    Err(_) => (),
                }
            });
        }
    });
    let monitor = gio::AppInfoMonitor::get();
    let handler = Cell::new(Some(monitor.connect_changed(move |_| refresh())));
    window.connect_destroy(move |_| {
        if let Some(handler) = handler.take() {
            monitor.disconnect(handler);
        }
    });
    let search_list = list.downgrade();
    let search_scroll = scroll.downgrade();
    search.connect_changed(move |search| {
        if let Some(list) = search_list.upgrade() {
            query.replace(search.text().trim().to_lowercase());
            list.invalidate_filter();
            list.invalidate_sort();
            select_first(&list);
            if let Some(scroll) = search_scroll.upgrade() {
                scroll.vadjustment().set_value(0.0);
            }
        }
    });
    let search_list = list.downgrade();
    search.connect_activate(move |_| {
        if let Some(list) = search_list.upgrade()
            && let Some(row) = list.selected_row()
        {
            list.emit_by_name::<()>("row-activated", &[&row]);
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let keyboard_list = list.downgrade();
    let keyboard_scroll = scroll.downgrade();
    let launcher = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        use gtk::gdk::{Key, ModifierType};
        if modifiers.intersects(ModifierType::CONTROL_MASK | ModifierType::ALT_MASK) {
            return glib::Propagation::Proceed;
        }
        if key == Key::Escape {
            if let Some(window) = launcher.upgrade() {
                window.close();
            }
            return glib::Propagation::Stop;
        }
        let step = match key {
            Key::Down => 1,
            Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(list) = keyboard_list.upgrade() {
            let index = list.selected_row().map_or(-1, |row| row.index());
            let mut next = index + step;
            while let Some(row) = list.row_at_index(next) {
                if row.is_child_visible() {
                    list.select_row(Some(&row));
                    if let Some(scroll) = keyboard_scroll.upgrade()
                        && let Some(bounds) = row.compute_bounds(&list)
                    {
                        scroll.vadjustment().clamp_page(
                            f64::from(bounds.y()),
                            f64::from(bounds.y() + bounds.height()),
                        );
                    }
                    break;
                }
                next += step;
            }
        }
        glib::Propagation::Stop
    });
    search.add_controller(keys);
    let launcher = window.downgrade();
    list.connect_row_activated(move |_, row| {
        let Some(window) = launcher.upgrade() else {
            return;
        };
        let entries = entries.borrow();
        let entry = &entries[launcher_index(row)];
        let result = if let Some(page) = entry.page {
            spawn_launcher_app(&["--settings-page", page])
        } else if let Some(file) = &entry.file {
            let context = WidgetExt::display(&window).app_launch_context();
            context.unsetenv("GDK_BACKEND");
            gio::AppInfo::launch_default_for_uri(&file.uri(), Some(&context))
                .map_err(|reason| reason.to_string())
        } else if let Some(note) = &entry.note {
            spawn_launcher_app(&["--open-note", note])
        } else if let Some(app) = &entry.app {
            if is_files(app) {
                spawn_launcher_app(&["--files"])
            } else {
                let context = WidgetExt::display(&window).app_launch_context();
                context.unsetenv("GDK_BACKEND");
                app.launch(&[], Some(&context))
                    .map_err(|failure| failure.to_string())
            }
        } else {
            Err("This application is no longer available.".into())
        };
        match result {
            Ok(()) => window.close(),
            Err(failure) => {
                error.set_label(&format!("Could not open {}. {failure}", entry.title));
                error.set_visible(true);
            }
        }
    });
    window.present();
    search.grab_focus();
}

fn spawn_launcher_app(args: &[&str]) -> Result<(), String> {
    env::current_exe()
        .and_then(|program| Command::new(program).args(args).spawn())
        .map(|mut child| {
            thread::spawn(move || {
                let _ = child.wait();
            });
        })
        .map_err(|failure| failure.to_string())
}

fn populate_launcher(list: &gtk::ListBox, error: &gtk::Label, entries: &[LauncherEntry]) {
    let pins = preferences::dock_pins();
    let theme = gtk::IconTheme::for_display(&WidgetExt::display(list));
    for (index, entry) in entries.iter().enumerate() {
        let name = entry.title.clone();
        let icon = entry.icon.as_ref().map_or_else(
            || gtk::Image::from_icon_name("application-x-executable"),
            gtk::Image::from_gicon,
        );
        icon.set_pixel_size(30);
        let title = gtk::Label::builder()
            .label(name.as_str())
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .hexpand(true)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_start(12);
        row.set_margin_end(12);
        row.set_margin_top(8);
        row.set_margin_bottom(8);
        row.append(&icon);
        row.append(&title);
        if entry.page.is_some() || entry.note.is_some() {
            let detail = gtk::Label::new(Some(if entry.note.is_some() {
                "Note"
            } else {
                "Settings"
            }));
            detail.add_css_class("dim-label");
            row.append(&detail);
        }
        if let Some(id) = entry
            .id
            .as_deref()
            .filter(|id| preferences::valid_dock_id(id))
        {
            let pin = DockPin {
                id: id.to_owned(),
                icon: entry.icon.as_ref().and_then(|icon| {
                    theme
                        .lookup_by_gicon(
                            icon,
                            48,
                            2,
                            gtk::TextDirection::None,
                            gtk::IconLookupFlags::FORCE_REGULAR,
                        )
                        .file()
                        .and_then(|file| file.path())
                }),
            };
            let button = gtk::Button::new();
            let set_label = move |button: &gtk::Button, pinned| {
                button.set_label(if pinned { "Unpin" } else { "Pin" });
                let action = if pinned {
                    format!("Unpin {name} from the dock")
                } else {
                    format!("Pin {name} to the dock")
                };
                button.set_tooltip_text(Some(&action));
                button.update_property(&[gtk::accessible::Property::Label(&action)]);
            };
            set_label(&button, pins.iter().any(|entry| entry.id == id));
            let error = error.clone();
            let installed = entry.app.is_some();
            button.connect_clicked(move |button| {
                let pinned = button.label().as_deref() == Some("Unpin");
                if !pinned && !installed {
                    error.set_label("This application is no longer available.");
                    error.set_visible(true);
                    return;
                }
                match preferences::set_dock_pin(&pin, !pinned) {
                    Ok(()) => {
                        set_label(button, !pinned);
                        error.set_visible(false);
                    }
                    Err(failure) => {
                        error.set_label(&format!("Could not change the dock. {failure}"));
                        error.set_visible(true);
                    }
                }
            });
            row.append(&button);
        }
        let item = gtk::ListBoxRow::new();
        item.set_widget_name(&index.to_string());
        item.set_child(Some(&row));
        list.append(&item);
    }
}

pub fn launch_pinned(id: &str) -> Result<(), Box<dyn std::error::Error>> {
    if !preferences::valid_dock_id(id) {
        return Err("Invalid desktop entry ID".into());
    }
    let app = crate::shell::launch::desktop_app(id).ok_or("Application is no longer installed")?;
    app.launch(&[], None::<&gio::AppLaunchContext>)?;
    Ok(())
}

fn is_files(app: &gio::AppInfo) -> bool {
    app.id()
        .is_some_and(|id| matches!(id.as_str(), "thunar.desktop" | "org.xfce.Thunar.desktop"))
}

fn app_name(app: &gio::AppInfo) -> glib::GString {
    if is_files(app) {
        "Files".into()
    } else {
        app.display_name()
    }
}

fn install_style(window: &gtk::ApplicationWindow, allow_glass: bool) {
    let display = WidgetExt::display(window);
    let style = gtk::CssProvider::new();
    if allow_glass {
        window.add_css_class("vantage-backdrop");
    }
    let mut current = crate::console::desktop_appearance();
    let mut glass = allow_glass && use_backdrop(current);
    apply_style(&style, current, glass);
    gtk::style_context_add_provider_for_display(
        &display,
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let (cleanup_display, cleanup_style) = (display.clone(), style.clone());
    window.connect_destroy(move |_| {
        gtk::style_context_remove_provider_for_display(&cleanup_display, &cleanup_style)
    });
    crate::console::watch_appearance(window, move |next| {
        let next_glass = allow_glass && use_backdrop(next);
        if current != next || glass != next_glass {
            current = next;
            glass = next_glass;
            apply_style(&style, current, glass);
        }
    });
}

fn use_backdrop(appearance: preferences::Appearance) -> bool {
    let status = crate::graphics::effects_status();
    backdrop_is_visible(
        appearance,
        status
            .as_ref()
            .map(|(capability, effects)| (capability.as_str(), *effects)),
    )
}

fn backdrop_is_visible(
    appearance: preferences::Appearance,
    status: Option<(&str, preferences::Effects)>,
) -> bool {
    use preferences::Effects;
    !appearance.reduce_transparency
        && appearance.effects != Effects::Reduced
        && matches!(
            status,
            Some(("available", Effects::Full | Effects::Balanced))
        )
}

fn apply_style(style: &gtk::CssProvider, appearance: preferences::Appearance, glass: bool) {
    use crate::palette::hex;
    configure_gtk_appearance(appearance);
    let colors = appearance.theme.colors();
    let chrome = app_chrome_css(colors, appearance.reduce_motion);
    let base = hex(colors.base);
    let surface = hex(colors.surface);
    let raised = hex(colors.raised);
    let selected = hex(colors.selected);
    let text = hex(colors.text);
    let muted = hex(colors.muted);
    let accent = hex(colors.accent);
    let warning = hex(colors.warning);
    let duration = vantage::ui_motion::feedback_ms(appearance.reduce_motion);
    // The compositor already tints the blurred backdrop. A second nearly
    // opaque fill here hides the material, even when the blur pass succeeds.
    let backdrop = if glass {
        let group_tint = if appearance.effects == preferences::Effects::Full {
            0.24
        } else {
            0.43
        };
        format!(
            "window.vantage-backdrop:not(.fullscreen) {{ background: transparent; }}
             window.vantage-backdrop:not(.fullscreen) headerbar {{
                 background-color: alpha({surface}, {group_tint});
             }}
             window.vantage-backdrop:not(.fullscreen) .settings-navigation,
             window.vantage-backdrop:not(.fullscreen) .boxed-list,
             window.vantage-backdrop:not(.fullscreen) .settings-group,
             window.vantage-backdrop.task-manager:not(.fullscreen) columnview {{
                 background: alpha({surface}, {group_tint});
             }}"
        )
    } else {
        String::new()
    };
    style.load_from_string(&format!(
        "{chrome}
         window {{ background: {base}; color: {text}; }}
         window.settings-surface {{ font-size: 11pt; }}
         .title-1, .title-2 {{ font-weight: 700; }}
         popover contents, dropdown listview, .boxed-list {{ background: {surface}; color: {text}; }}
         button, entry, searchentry {{
             background: {surface}; color: {text}; border: 1px solid alpha({text}, 0.20);
             border-radius: 10px; box-shadow: none; text-shadow: none;
         }}
         .settings-surface button, .settings-surface entry, .settings-surface searchentry {{
             min-height: 34px;
         }}
         .settings-surface button {{ padding: 2px 14px; }}
         .settings-surface button.image-button {{ padding: 2px 8px; }}
         entry, searchentry {{ border-color: alpha({text}, 0.55); }}
         button, row, flowboxchild, switch, entry, searchentry, checkbutton check {{
             transition: background-color {duration}ms ease-out, border-color {duration}ms ease-out,
                         box-shadow {duration}ms ease-out;
         }}
         button.flat {{ background: transparent; border-color: transparent; }}
         button.suggested-action {{ background: {accent}; color: {base}; border-color: {accent}; }}
         button:hover, .boxed-list row:hover, dropdown row:hover {{
             background-color: {raised};
         }}
         button:not(.flat):hover, .color-grid flowboxchild:hover {{
             border-color: alpha({accent}, 0.64);
             box-shadow: inset 0 1px alpha({accent}, 0.18);
         }}
         button.suggested-action:hover {{ background-color: alpha({accent}, 0.85); }}
         button:active, button:checked {{ background-color: {selected}; }}
         button:disabled, entry:disabled, searchentry:disabled {{ color: {muted}; opacity: 0.65; }}
         button:focus-visible, entry:focus-within, searchentry:focus-within,
         .boxed-list row:focus:focus-visible, .settings-navigation row:focus:focus-visible,
         .color-grid flowboxchild:focus-visible,
         .settings-surface scale:focus-visible {{
             outline: 2px solid {accent}; outline-offset: -2px;
         }}
         checkbutton:focus-visible check, switch:focus-visible {{
             outline: 2px solid {accent}; outline-offset: 2px;
         }}
         switch {{ background: alpha({text}, 0.24); border: none; }}
         switch:checked {{ background: {accent}; }}
         switch > slider {{
             background: #f7f8fb; border: none; box-shadow: 0 1px 2px alpha(black, 0.35);
         }}
         switch:disabled {{ opacity: 0.5; }}
         .settings-page-title {{ font-size: 19pt; font-weight: 700; }}
         .settings-group-title {{ font-weight: 700; margin: 0 4px; }}
         .settings-group-note, .settings-row-subtitle {{ color: {muted}; font-size: 10pt; }}
         .settings-group-note {{ margin: 2px 4px 0 4px; }}
         .settings-row-status {{ font-size: 10pt; }}
         .settings-pending {{ color: {muted}; }}
         list.settings-group {{
             background: {surface}; color: {text}; border: 1px solid alpha({text}, 0.14);
             border-radius: 12px;
         }}
         list.settings-group > row {{ padding: 0; background: transparent; }}
         list.settings-group > row:first-child {{
             border-top-left-radius: 12px; border-top-right-radius: 12px;
         }}
         list.settings-group > row:last-child {{
             border-bottom-left-radius: 12px; border-bottom-right-radius: 12px;
         }}
         list.settings-group > row:not(:last-child) {{
             border-bottom: 1px solid alpha({text}, 0.16);
         }}
         .settings-row {{ min-height: 40px; padding: 7px 16px; }}
         .settings-row-wide {{ padding: 14px 16px; }}
         .settings-row-title {{ font-weight: 500; }}
         .settings-thumbnail {{ border-radius: 8px; border: 1px solid alpha({text}, 0.14); }}
         expander-widget.settings-advanced > box > title {{ padding: 6px 0; }}
         .settings-navigation {{
             background: {surface}; padding: 12px; border-right: 1px solid alpha({text}, 0.16);
         }}
         .settings-navigation list {{ background: transparent; color: {text}; }}
         .settings-navigation row {{
             padding: 9px 12px; margin: 2px 0; border-radius: 10px;
         }}
         .settings-navigation row:hover {{ background-color: {raised}; }}
         .boxed-list row:selected, .settings-navigation row:selected, dropdown row:selected {{
             background-color: {selected}; color: {text};
         }}
         .settings-navigation row:selected {{
             font-weight: 600; box-shadow: inset 3px 0 {accent};
             background-image: linear-gradient(to right, alpha({accent}, 0.16), transparent);
         }}
         button.theme-card {{
             background: {surface}; padding: 8px; color: {text};
             border: 2px solid alpha({text}, 0.14); border-radius: 14px;
         }}
         button.theme-card:hover {{ background: {raised}; border-color: alpha({accent}, 0.6); }}
         button.theme-card:checked {{ background: {selected}; border-color: {accent}; }}
         .color-grid flowboxchild {{
             background: {surface}; color: {text}; border: 1px solid alpha({text}, 0.20);
             border-radius: 10px; padding: 8px;
         }}
         .color-grid flowboxchild:hover {{ background-color: {raised}; }}
         .color-grid flowboxchild.chosen {{
             background-color: {selected}; border: 2px solid {accent}; padding: 7px;
         }}
         checkbutton check {{
             background: {surface}; color: {text}; border-color: alpha({text}, 0.55);
             box-shadow: none;
         }}
         checkbutton:hover check {{ background-color: {raised}; }}
         checkbutton check:checked, checkbutton check:indeterminate {{
             background-color: {accent}; color: {base}; border-color: {accent};
         }}
         checkbutton:disabled {{ color: {muted}; opacity: 0.65; }}
         .settings-surface scale trough {{ background: {raised}; }}
         .settings-surface scale highlight, .settings-surface scale slider {{ background: {accent}; }}
          .task-manager columnview {{ background: {surface}; color: {text}; }}
          .task-manager columnview listview {{ background: transparent; color: {text}; }}
          .task-manager columnview row:hover {{ background: alpha({raised}, 0.70); }}
          .task-manager columnview row:selected {{ background: {selected}; color: {text}; }}
          .task-manager columnview row:focus-visible {{
              outline: 2px solid {accent}; outline-offset: -2px;
          }}
          .task-manager frame > border, .task-manager scrolledwindow.frame {{
              border-color: alpha({text}, 0.16);
          }}
          .task-manager progressbar trough {{ background-color: alpha({text}, 0.14); }}
          .task-manager progressbar progress {{
              background-color: {accent}; border-color: {accent};
          }}
          .task-manager button.destructive-action:not(:disabled) {{ color: {warning}; }}
         .dim-label {{ color: {muted}; opacity: 1; }}
         .error {{ color: {warning}; }}
         {backdrop}"
    ));
}

#[cfg(test)]
mod tests {
    use super::{
        backdrop_is_visible,
        preferences::{Appearance, Effects},
    };

    #[test]
    fn keep_client_background_solid_until_backdrop_is_available() {
        let mut appearance = Appearance {
            effects: Effects::Full,
            ..Appearance::default()
        };
        assert!(!backdrop_is_visible(appearance, None));
        assert!(!backdrop_is_visible(
            appearance,
            Some(("failed", Effects::Reduced))
        ));
        assert!(!backdrop_is_visible(
            appearance,
            Some(("unavailable", Effects::Reduced))
        ));
        assert!(!backdrop_is_visible(
            appearance,
            Some(("available", Effects::Reduced))
        ));
        assert!(backdrop_is_visible(
            appearance,
            Some(("available", Effects::Full))
        ));
        assert!(backdrop_is_visible(
            appearance,
            Some(("available", Effects::Balanced))
        ));

        appearance.reduce_transparency = true;
        assert!(!backdrop_is_visible(
            appearance,
            Some(("available", Effects::Full))
        ));
        appearance.reduce_transparency = false;
        appearance.effects = Effects::Reduced;
        assert!(!backdrop_is_visible(
            appearance,
            Some(("available", Effects::Full))
        ));
    }
}
