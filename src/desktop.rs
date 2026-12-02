use std::{
    env,
    ffi::OsStr,
    io,
    process::{Child, Command},
    thread,
};

use vte4::gtk::{self, gio, glib, prelude::*};

use crate::{
    console::{app_chrome_css, configure_gtk_appearance},
    preferences::{self, DockPin, SETTINGS_APP_ID},
};

mod settings;
pub mod x11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Apps,
    Network,
    Bluetooth,
    Sound,
    Mixer,
    Settings,
}

impl Tool {
    pub fn open(self, socket: &OsStr) -> io::Result<()> {
        self.open_with_x11(socket, None)
    }

    pub fn open_with_x11(self, socket: &OsStr, x11: Option<&x11::X11>) -> io::Result<()> {
        let mut command = match self {
            Self::Apps | Self::Network | Self::Bluetooth | Self::Settings | Self::Sound => {
                let mut command = Command::new(env::current_exe()?);
                command.arg(match self {
                    Self::Apps => "--apps",
                    Self::Network => "--network",
                    Self::Bluetooth => "--bluetooth",
                    Self::Sound => "--sound",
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

pub fn run_settings(page: &'static str) -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.vantage.Settings")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| settings::show(app, page));
    app.run_with_args(&["vantage-settings"])
}

fn show_launcher(app: &gtk::Application) {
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
    install_style(&window);

    let mut apps: Vec<_> = gio::AppInfo::all()
        .into_iter()
        .filter(|app| {
            app.should_show() && !app.id().is_some_and(|id| id == "vantage-current.desktop")
        })
        .map(|app| (app.id().map(|id| id.to_string()), Some(app)))
        .collect();
    if let Ok(executable) = env::current_exe()
        && let Ok(settings) = gio::AppInfo::create_from_commandline(
            format!(
                "{} --settings",
                glib::shell_quote(executable).to_string_lossy()
            ),
            Some("Settings"),
            gio::AppInfoCreateFlags::NONE,
        )
    {
        apps.push((Some(SETTINGS_APP_ID.into()), Some(settings)));
    }
    let pins = preferences::dock_pins();
    for pin in &pins {
        if !apps.iter().any(|(id, _)| id.as_deref() == Some(&pin.id)) {
            apps.push((Some(pin.id.clone()), None));
        }
    }
    let title_for = |(id, app): &(Option<String>, Option<gio::AppInfo>)| {
        app.as_ref().map_or_else(
            || {
                id.as_deref()
                    .unwrap_or_default()
                    .trim_end_matches(".desktop")
                    .into()
            },
            app_name,
        )
    };
    apps.sort_by_cached_key(|entry| title_for(entry).to_lowercase());
    let theme = gtk::IconTheme::for_display(&WidgetExt::display(&window));
    for entry in &apps {
        let (id, app) = entry;
        let name = title_for(entry);
        let settings = id.as_deref() == Some(SETTINGS_APP_ID);
        let app_icon = if settings {
            Some(gio::ThemedIcon::new("emblem-system-symbolic").upcast())
        } else {
            app.as_ref().and_then(|app| app.icon())
        };
        let icon = app_icon.as_ref().map_or_else(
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
        if let Some(id) = id.as_deref().filter(|id| preferences::valid_dock_id(id)) {
            let pin = DockPin {
                id: id.to_owned(),
                icon: app_icon.as_ref().and_then(|icon| {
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
            let installed = app.is_some();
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
        list.append(&row);
    }
    let search_for_filter = search.downgrade();
    let names: Vec<_> = apps
        .iter()
        .map(|entry| {
            let (id, app) = entry;
            let name = title_for(entry);
            app.as_ref().map_or_else(
                || name.to_lowercase(),
                |app| {
                    format!(
                        "{name} {} {}",
                        app.display_name(),
                        id.as_deref().unwrap_or_default()
                    )
                    .to_lowercase()
                },
            )
        })
        .collect();
    list.set_filter_func(move |row| {
        search_for_filter.upgrade().is_some_and(|search| {
            names[row.index() as usize].contains(&search.text().trim().to_lowercase())
        })
    });
    let search_list = list.downgrade();
    search.connect_search_changed(move |_| {
        if let Some(list) = search_list.upgrade() {
            list.invalidate_filter();
            let first = (0..)
                .map_while(|index| list.row_at_index(index))
                .find(|row| row.is_child_visible());
            list.select_row(first.as_ref());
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
    let launcher = window.downgrade();
    search.connect_stop_search(move |_| {
        if let Some(window) = launcher.upgrade() {
            window.close();
        }
    });
    let launcher = window.downgrade();
    list.connect_row_activated(move |_, row| {
        let Some(window) = launcher.upgrade() else {
            return;
        };
        let (_, Some(app)) = &apps[row.index() as usize] else {
            error.set_label("This application is no longer available.");
            error.set_visible(true);
            return;
        };
        let context = WidgetExt::display(&window).app_launch_context();
        context.unsetenv("GDK_BACKEND");
        let result = if is_files(app) {
            env::current_exe()
                .and_then(|program| Command::new(program).arg("--files").spawn())
                .map(|mut child| {
                    thread::spawn(move || {
                        let _ = child.wait();
                    });
                })
                .map_err(|failure| failure.to_string())
        } else {
            app.launch(&[], Some(&context))
                .map_err(|failure| failure.to_string())
        };
        match result {
            Ok(()) => window.close(),
            Err(failure) => {
                error.set_label(&format!("Could not open {}. {failure}", app_name(app)));
                error.set_visible(true);
            }
        }
    });
    list.select_row(list.row_at_index(0).as_ref());
    window.present();
    search.grab_focus();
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

fn install_style(window: &gtk::ApplicationWindow) {
    let display = WidgetExt::display(window);
    let style = gtk::CssProvider::new();
    window.add_css_class("vantage-backdrop");
    let mut current = preferences::appearance();
    let mut glass = use_backdrop(current);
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
        let next_glass = use_backdrop(next);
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
    let duration = if appearance.reduce_motion { 0 } else { 120 };
    // The compositor already tints the blurred backdrop. A second nearly
    // opaque fill here hides the material, even when the blur pass succeeds.
    let backdrop = if glass {
        format!(
            "window.vantage-backdrop:not(.fullscreen) {{ background: transparent; }}
             window.vantage-backdrop:not(.fullscreen) .settings-navigation,
             window.vantage-backdrop:not(.fullscreen) .boxed-list {{
                 background: alpha({surface}, 0.43);
             }}"
        )
    } else {
        String::new()
    };
    style.load_from_string(&format!(
        "{chrome}
         window {{ background: {base}; color: {text}; }}
         .title-1, .title-2 {{ font-weight: 700; }}
         popover contents, dropdown listview, .boxed-list {{ background: {surface}; color: {text}; }}
         button, entry, searchentry {{
             background: {surface}; color: {text}; border: 1px solid alpha({text}, 0.20);
             border-radius: 8px; box-shadow: none; text-shadow: none;
         }}
         entry, searchentry {{ border-color: alpha({text}, 0.55); }}
         button, row, flowboxchild {{ transition: background-color {duration}ms ease-out; }}
         button.flat {{ background: transparent; border-color: transparent; }}
         button:hover, .boxed-list row:hover, dropdown row:hover {{
             background-color: {raised};
         }}
         button:active, button:checked {{ background-color: {selected}; }}
         button:disabled, entry:disabled, searchentry:disabled {{ color: {muted}; opacity: 0.65; }}
         button:focus-visible, entry:focus-within, searchentry:focus-within,
         .boxed-list row:focus:focus-visible, .settings-navigation row:focus:focus-visible,
         .color-grid flowboxchild:focus-visible,
         .vantage-settings scale:focus-visible {{
             outline: 2px solid {accent}; outline-offset: -2px;
         }}
         checkbutton:focus-visible check {{ outline: 2px solid {accent}; outline-offset: 2px; }}
         .settings-row {{ padding: 10px 12px; }}
         .settings-navigation {{
             background: {surface}; padding: 12px; border-right: 1px solid alpha({text}, 0.16);
         }}
         .settings-navigation list {{ background: transparent; color: {text}; }}
         .settings-navigation row {{
             padding: 8px 10px; margin: 2px 0; border-radius: 8px;
         }}
         .settings-navigation row:hover {{ background-color: {raised}; }}
         .boxed-list row:selected, .settings-navigation row:selected, dropdown row:selected {{
             background-color: {selected}; color: {text};
         }}
         .color-grid flowboxchild {{
             background: {surface}; color: {text}; border: 1px solid alpha({text}, 0.20);
             border-radius: 8px; padding: 8px;
         }}
         .color-grid flowboxchild:hover {{ background-color: {raised}; }}
         .color-grid flowboxchild:selected {{ background-color: {selected}; border-color: {accent}; }}
         checkbutton check {{
             background: {surface}; color: {text}; border-color: alpha({text}, 0.55);
             box-shadow: none;
         }}
         checkbutton:hover check {{ background-color: {raised}; }}
         checkbutton check:checked, checkbutton check:indeterminate {{
             background-color: {accent}; color: {base}; border-color: {accent};
         }}
         checkbutton:disabled {{ color: {muted}; opacity: 0.65; }}
         .vantage-settings scale trough {{ background: {raised}; }}
         .vantage-settings scale highlight, .vantage-settings scale slider {{ background: {accent}; }}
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
