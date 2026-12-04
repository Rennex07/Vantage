pub const CHROME_SCALE: f64 = 1.12;

pub mod app_identity;
pub mod dock;
pub mod dock_menu;
#[cfg(not(feature = "native-vulkan"))]
pub mod glass;
#[cfg(feature = "native-vulkan")]
#[path = "glass_vulkan.rs"]
pub mod glass;
pub mod launch;
pub mod lockscreen;
pub mod motion;
pub mod notifications;
pub mod theme;
pub mod timeline;

pub mod status;
pub mod workspaces;
