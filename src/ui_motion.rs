use std::time::Duration;

pub const CONTROL_FEEDBACK_MS: u32 = 120;
pub const NAVIGATION_MS: u32 = 180;
pub const NAVIGATION: Duration = Duration::from_millis(NAVIGATION_MS as u64);
pub const OVERVIEW: Duration = Duration::from_millis(215);
pub const WORKSPACE_SWITCH: Duration = Duration::from_millis(300);
pub const DOCK_REVEAL: Duration = Duration::from_millis(336);
pub const DOCK_REORDER: Duration = Duration::from_millis(150);
