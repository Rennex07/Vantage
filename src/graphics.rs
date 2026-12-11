#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Auto,
    Full,
    Safe,
}

impl Profile {
    pub fn from_environment() -> Self {
        match std::env::var("VANTAGE_GRAPHICS").as_deref() {
            Ok("full") => Self::Full,
            Ok("safe") => Self::Safe,
            Ok("auto") | Err(std::env::VarError::NotPresent) => Self::Auto,
            _ => {
                eprintln!("Ignoring invalid VANTAGE_GRAPHICS (expected auto, full or safe)");
                Self::Auto
            }
        }
    }

    pub fn safe(self, driver: &str, renderer: &str) -> bool {
        match self {
            Self::Safe => true,
            Self::Full => false,
            Self::Auto => {
                let renderer = renderer.to_ascii_lowercase();
                (driver == "vmwgfx" && renderer.contains("unknown"))
                    || [
                        "llvmpipe",
                        "lavapipe",
                        "softpipe",
                        "swrast",
                        "software rasterizer",
                    ]
                    .iter()
                    .any(|name| renderer.contains(name))
            }
        }
    }
}

pub fn drm_driver(path: &std::path::Path) -> Option<String> {
    let card = path.file_name()?;
    let driver = std::fs::read_link(
        std::path::Path::new("/sys/class/drm")
            .join(card)
            .join("device/driver"),
    )
    .ok()?;
    Some(driver.file_name()?.to_str()?.to_owned())
}

pub fn virtual_display_driver(driver: &str) -> bool {
    matches!(driver, "vmwgfx" | "vboxvideo")
}

#[cfg(feature = "native-vulkan")]
pub fn exec_virtual_gpu_backend(argument: &str) -> std::io::Result<()> {
    use smithay::backend::udev::primary_gpu;
    use std::{io::ErrorKind, os::unix::process::CommandExt, process::Command};

    let seat = std::env::var("XDG_SEAT").unwrap_or_else(|_| "seat0".into());
    let use_gles = match std::env::var("VANTAGE_RENDERER").as_deref() {
        Ok("vulkan") => return Ok(()),
        Ok("gles") => true,
        _ => primary_gpu(&seat)
            .ok()
            .flatten()
            .as_deref()
            .and_then(drm_driver)
            .as_deref()
            .is_some_and(|driver| driver == "vmwgfx"),
    };
    if use_gles {
        let helper = std::env::current_exe()?.with_file_name("vantage-gles");
        let error = Command::new(helper).arg(argument).exec();
        if error.kind() != ErrorKind::NotFound
            || std::env::var("VANTAGE_RENDERER").as_deref() == Ok("gles")
        {
            return Err(error);
        }
        eprintln!("Vantage GLES executable is missing; starting Vulkan");
    }
    Ok(())
}

/// Work around GTK4 rendering defects on VMware-compatible virtual graphics
/// without disabling the compositor's independent Vulkan acceleration.
pub fn configure_client(command: &mut std::process::Command) {
    if std::env::var_os("GSK_RENDERER").is_some() {
        return;
    }
    let virtual_gpu = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("card")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                && std::fs::read_link(entry.path().join("device/driver"))
                    .ok()
                    .is_some_and(|driver| driver.file_name().is_some_and(|name| name == "vmwgfx"))
        });
    if virtual_gpu {
        command.env("GSK_RENDERER", "cairo");
    }
}

fn status_path(socket: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    let name = socket.to_str()?;
    if !name.starts_with("wayland-")
        || name.len() > 40
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let dir = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    dir.is_absolute()
        .then(|| dir.join(format!("vantage-{name}-effects")))
}

pub struct EffectsStatus {
    path: Option<std::path::PathBuf>,
    last: Option<(&'static str, crate::preferences::Effects)>,
}
impl EffectsStatus {
    pub fn new(socket: &std::ffi::OsStr) -> Self {
        let path = status_path(socket);
        if let Some(path) = &path {
            let _ = std::fs::remove_file(path);
        }
        Self { path, last: None }
    }
    pub fn publish(&mut self, value: &'static str, appearance: crate::preferences::Appearance) {
        let effective = effective_effects(value, appearance);
        let report = (value, effective);
        if self.last == Some(report) {
            return;
        }
        if let Some(path) = &self.path {
            let result = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut file = tempfile::NamedTempFile::new_in(
                    path.parent()
                        .ok_or_else(|| std::io::Error::other("No runtime directory"))?,
                )?;
                writeln!(file, "{value}\n{}", effects_key(effective))?;
                file.persist(path)?;
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("Cannot publish effects status: {error}");
                return;
            }
        }
        self.last = Some(report);
    }
}
impl Drop for EffectsStatus {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}
fn effective_effects(
    capability: &str,
    appearance: crate::preferences::Appearance,
) -> crate::preferences::Effects {
    if capability != "available" || appearance.reduce_transparency {
        crate::preferences::Effects::Reduced
    } else {
        appearance.effects
    }
}

fn effects_key(effects: crate::preferences::Effects) -> &'static str {
    use crate::preferences::Effects;
    match effects {
        Effects::Full => "full",
        Effects::Balanced => "balanced",
        Effects::Reduced => "reduced",
    }
}

pub fn effects_status() -> Option<(String, crate::preferences::Effects)> {
    use crate::preferences::Effects;
    let path = status_path(&std::env::var_os("WAYLAND_DISPLAY")?)?;
    let value = std::fs::read_to_string(path).ok()?;
    let (capability, effective) = value.trim().split_once('\n')?;
    let effects = match effective {
        "full" => Effects::Full,
        "balanced" => Effects::Balanced,
        "reduced" => Effects::Reduced,
        _ => return None,
    };
    Some((capability.into(), effects))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_effects_respect_renderer_and_accessibility() {
        use crate::preferences::{Appearance, Effects};
        let mut appearance = Appearance {
            effects: Effects::Full,
            ..Appearance::default()
        };
        assert_eq!(effective_effects("available", appearance), Effects::Full);
        assert_eq!(effective_effects("failed", appearance), Effects::Reduced);
        assert_eq!(
            effective_effects("unavailable", appearance),
            Effects::Reduced
        );
        appearance.reduce_transparency = true;
        assert_eq!(effective_effects("available", appearance), Effects::Reduced);
    }

    #[test]
    fn automatic_profile_handles_virtual_and_software_renderers() {
        assert!(!Profile::Auto.safe("vmwgfx", "SVGA3D"));
        assert!(Profile::Auto.safe("vmwgfx", "unknown GLES renderer"));
        assert!(Profile::Auto.safe("vmwgfx", "llvmpipe"));
        assert!(Profile::Auto.safe("virtio_gpu", "Mesa LLVMpipe"));
        assert!(!Profile::Auto.safe("i915", "Mesa Intel"));
        assert!(!Profile::Full.safe("vmwgfx", "llvmpipe"));
        assert!(Profile::Safe.safe("i915", "Mesa Intel"));
    }
}
