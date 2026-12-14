//! Shared GTK 4 controls for built-in apps. GTK owns input and the frame clock.
use crate::{
    palette::{Palette, hex},
    ui_motion,
};

pub const CONTROL_RADIUS: u8 = 6;
pub const CONTROL_HEIGHT: u8 = 36;
pub const PANEL_RADIUS: u8 = 10;
pub const GRID: u8 = 4;

pub fn stylesheet(colors: Palette, reduced: bool) -> String {
    let [
        base,
        surface,
        raised,
        selected,
        text,
        muted,
        accent,
        warning,
    ] = [
        colors.base,
        colors.surface,
        colors.raised,
        colors.selected,
        colors.text,
        colors.muted,
        colors.accent,
        colors.warning,
    ]
    .map(hex);
    let hover = ui_motion::feedback_ms(reduced);
    let press = if reduced { 0 } else { ui_motion::PRESS_MS };
    let toggle = if reduced { 0 } else { ui_motion::TOGGLE_MS };
    let radius = CONTROL_RADIUS;
    let panel = PANEL_RADIUS;
    let grid = GRID;
    // Exclude the one-pixel border and two pixels of padding on each side.
    let inner = CONTROL_HEIGHT - 6;
    format!(
        include_str!("ui_controls.css"),
        base = base,
        surface = surface,
        raised = raised,
        selected = selected,
        text = text,
        muted = muted,
        accent = accent,
        warning = warning,
        hover = hover,
        press = press,
        toggle = toggle,
        radius = radius,
        panel = panel,
        grid = grid,
        inner = inner
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Theme;

    #[test]
    fn reduced_motion_disables_every_control_transition() {
        let css = stylesheet(Theme::default().colors(), true);
        for line in css.lines().filter(|line| line.contains("ms")) {
            assert!(!line.replace(" 0ms", "").contains("ms"), "{line}");
        }
    }
}
