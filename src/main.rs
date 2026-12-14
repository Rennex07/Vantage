mod console;
mod desktop;
mod display_control;
mod frame_metrics;
mod graphics;
mod lock_auth;
mod native;
#[cfg(feature = "native-vulkan")]
mod nested;
#[cfg(not(feature = "native-vulkan"))]
#[path = "nested_gles.rs"]
mod nested;
#[cfg(feature = "native-vulkan")]
mod nested_host;
mod notification_bus;
mod notifications;
mod power;
mod render_backend;
mod session;
mod shell;
mod system_controls;
mod wallpaper;
mod wayland;

use vantage::{palette, preferences};

fn run_compositor(
    argument: &str,
    run: fn() -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "native-vulkan")]
    graphics::exec_virtual_gpu_backend(argument)?;
    #[cfg(not(feature = "native-vulkan"))]
    let _ = argument;
    run()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let backend = arguments.next();
    if backend.as_deref() == Some(std::ffi::OsStr::new("--render-boot-wordmark")) {
        let path = arguments.next().ok_or("Missing wordmark PNG path")?;
        if arguments.next().is_some() {
            return Err("Expected one wordmark PNG path".into());
        }
        return shell::lockscreen::boot_wordmark(std::path::Path::new(&path));
    }
    if backend.as_deref() == Some(std::ffi::OsStr::new("--launch-pinned")) {
        let id = arguments.next().ok_or("Missing desktop entry ID")?;
        if arguments.next().is_some() {
            return Err("Expected one desktop entry ID".into());
        }
        return desktop::launch_pinned(id.to_str().ok_or("Invalid desktop entry ID")?);
    }
    if backend.as_deref() == Some(std::ffi::OsStr::new("--settings-page")) {
        let id = arguments.next().ok_or("Missing Settings page")?;
        if arguments.next().is_some() {
            return Err("Expected one Settings page".into());
        }
        let page = id
            .to_str()
            .and_then(desktop::settings_page)
            .ok_or("Unknown Settings page")?;
        std::process::exit(i32::from(desktop::run_settings(Some(page)).get()));
    }
    if backend.as_deref() == Some(std::ffi::OsStr::new("--open-note")) {
        let id = arguments.next().ok_or("Missing note ID")?;
        if arguments.next().is_some() {
            return Err("Expected one note ID".into());
        }
        let note = id.to_str().ok_or("Invalid note ID")?;
        std::process::exit(i32::from(desktop::run_notes(Some(note)).get()));
    }
    if arguments.next().is_some() {
        return Err("Usage: vantage [--nested | --tty]".into());
    }
    match backend.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--tty") => run_compositor("--tty", native::run),
        Some("--authenticate-lock") => std::process::exit(lock_auth::run_helper()),
        Some("--console") => std::process::exit(i32::from(console::run(false).get())),
        Some("--files") => {
            let code = match shell::launch::run_files() {
                Ok(status) => status.code().unwrap_or(1),
                Err(error) => {
                    eprintln!("Could not open Files: {error}");
                    if error.kind() == std::io::ErrorKind::NotFound {
                        127
                    } else {
                        1
                    }
                }
            };
            std::process::exit(code);
        }
        Some("--network") => {
            std::process::exit(i32::from(desktop::run_settings(Some("network")).get()))
        }
        Some("--bluetooth") => {
            std::process::exit(i32::from(desktop::run_settings(Some("bluetooth")).get()))
        }
        Some("--apps") => std::process::exit(i32::from(desktop::run_launcher(false).get())),
        Some("--start") => std::process::exit(i32::from(desktop::run_launcher(true).get())),
        Some("--notes") => std::process::exit(i32::from(desktop::run_notes(None).get())),
        Some("--task-manager") => std::process::exit(i32::from(desktop::run_task_manager().get())),
        Some("--first-run") => std::process::exit(i32::from(desktop::run_first_run().get())),
        Some("--settings") => std::process::exit(i32::from(desktop::run_settings(None).get())),
        Some("--sound") => {
            std::process::exit(i32::from(desktop::run_settings(Some("sound")).get()))
        }
        Some("--nested") => run_compositor("--nested", nested::run),
        None if backend.is_none() => run_compositor("--nested", nested::run),
        Some("--help" | "-h") => {
            println!("Usage: vantage [--nested | --tty]");
            Ok(())
        }
        _ => Err("Usage: vantage [--nested | --tty]".into()),
    }
}
