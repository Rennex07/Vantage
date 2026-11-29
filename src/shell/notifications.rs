use std::error::Error;

use smithay::{
    backend::renderer::gles::{GlesRenderer, GlesTexture},
    utils::{Logical, Physical, Point, Rectangle},
};
use vte4::gtk::cairo::{Context, Error as CairoError, FontWeight};

use crate::{
    notifications::{Center, Entry, VISIBLE_ROWS},
    palette::{Palette, Theme},
};

use super::{status::Action, theme};

pub const SIZE: (i32, i32) = (342, 360);
pub const BANNER_SIZE: (i32, i32) = (342, 88);
const EMPTY_HEIGHT: i32 = 146;

pub fn panel_size(empty: bool, any_muted: bool) -> (i32, i32) {
    (
        SIZE.0,
        if empty && !any_muted {
            EMPTY_HEIGHT
        } else {
            SIZE.1
        },
    )
}

const FIRST_ROW: f64 = 61.0;
const ROW_HEIGHT: f64 = 64.0;
const QUIET: (f64, f64, f64, f64) = (138.0, 13.0, 116.0, 32.0);
const CLEAR: (f64, f64, f64, f64) = (262.0, 13.0, 65.0, 32.0);
const NEWER: (f64, f64, f64, f64) = (16.0, 322.0, 72.0, 26.0);
const OLDER: (f64, f64, f64, f64) = (254.0, 322.0, 72.0, 26.0);
const UNMUTE: (f64, f64, f64, f64) = (100.0, 322.0, 142.0, 26.0);

#[derive(Default)]
pub struct Hits {
    pub banner: Option<Rectangle<i32, Physical>>,
    pub rows: Vec<(u32, usize, bool)>,
    pub any_muted: bool,
    pub revision: u64,
    pub page: usize,
    pub pages: usize,
}

impl Hits {
    pub fn banner_contains(&self, point: Point<f64, Logical>) -> bool {
        self.banner
            .is_some_and(|rect| rect.to_f64().to_logical(1.0).contains(point))
    }

    pub fn action_at(
        &self,
        popup: Rectangle<i32, Physical>,
        point: Point<f64, Logical>,
    ) -> Option<Action> {
        if !popup.to_f64().to_logical(1.0).contains(point) {
            return None;
        }
        let x = (point.x - f64::from(popup.loc.x)) * f64::from(SIZE.0) / f64::from(popup.size.w);
        let height = panel_size(self.rows.is_empty(), self.any_muted).1;
        let y = (point.y - f64::from(popup.loc.y)) * f64::from(height) / f64::from(popup.size.h);
        let contains =
            |(left, top, w, h)| (left..left + w).contains(&x) && (top..top + h).contains(&y);
        if contains(QUIET) {
            return Some(Action::NotificationQuiet);
        }
        if contains(CLEAR) {
            return Some(Action::NotificationClear);
        }
        if self.page > 0 && contains(NEWER) {
            return Some(Action::NotificationPage(-1));
        }
        if self.page + 1 < self.pages && contains(OLDER) {
            return Some(Action::NotificationPage(1));
        }
        if self.any_muted && contains(UNMUTE) {
            return Some(Action::NotificationUnmuteAll);
        }
        if y < FIRST_ROW {
            return None;
        }
        let row = ((y - FIRST_ROW) / ROW_HEIGHT) as usize;
        let (id, actions, can_mute) = *self.rows.get(row)?;
        let y = y - row as f64 * ROW_HEIGHT - FIRST_ROW;
        if (296.0..326.0).contains(&x) && (1.0..32.0).contains(&y) {
            return Some(Action::NotificationDismiss(id));
        }
        if can_mute && (232.0..292.0).contains(&x) && (1.0..32.0).contains(&y) {
            return Some(Action::NotificationMute(id, self.revision));
        }
        if (38.0..60.0).contains(&y) && (18.0..292.0).contains(&x) && actions > 0 {
            let action = usize::from(x >= 156.0 && actions > 1);
            return Some(Action::NotificationInvoke(id, action, self.revision));
        }
        None
    }
}

pub fn panel(
    renderer: &mut GlesRenderer,
    colors: Theme,
    center: &Center,
    page: usize,
) -> Result<GlesTexture, Box<dyn Error>> {
    let colors = colors.colors();
    let empty = center.visible(page).next().is_none();
    let (w, h) = panel_size(empty, center.any_muted());
    theme::texture(renderer, (w * 2, h * 2).into(), |context| {
        context.scale(2.0, 2.0);
        theme::frost_surface(
            context,
            (1.0, 1.0, f64::from(w - 2), f64::from(h - 2)),
            15.0,
            colors.base,
            colors.text,
            0.98,
        )?;
        theme::font(context, 17.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        context.move_to(16.0, 34.0);
        context.show_text("Notifications")?;
        button(
            context,
            colors,
            QUIET,
            if center.quiet() { "DND on" } else { "DND off" },
        )?;
        button(context, colors, CLEAR, "Clear")?;
        if empty {
            theme::font(context, 16.0, FontWeight::Bold);
            theme::ink(context, colors.text, 1.0);
            let title = "No notifications";
            context.move_to(
                (f64::from(w) - context.text_extents(title)?.x_advance()) / 2.0,
                90.0,
            );
            context.show_text(title)?;
            theme::font(context, 13.0, FontWeight::Normal);
            theme::ink(context, colors.muted, 1.0);
            let detail = "You're all caught up.";
            context.move_to(
                (f64::from(w) - context.text_extents(detail)?.x_advance()) / 2.0,
                112.0,
            );
            context.show_text(detail)?;
        }
        for (row, entry) in center.visible(page).take(VISIBLE_ROWS).enumerate() {
            let y = FIRST_ROW + row as f64 * ROW_HEIGHT;
            theme::rounded(context, (12.0, y, 318.0, ROW_HEIGHT - 4.0), 11.0);
            theme::ink(context, colors.surface, 1.0);
            context.fill()?;
            text(
                context,
                colors,
                &entry.summary,
                (19.0, y + 17.0),
                205.0,
                true,
            )?;
            let detail = if entry.app.is_empty() {
                entry.body.clone()
            } else if entry.body.is_empty() {
                entry.app.clone()
            } else {
                format!("{} · {}", entry.app, entry.body)
            };
            text(context, colors, &detail, (19.0, y + 34.0), 302.0, false)?;
            button(context, colors, (296.0, y + 1.0, 30.0, 30.0), "×")?;
            if !entry.app.is_empty() {
                button(
                    context,
                    colors,
                    (232.0, y + 1.0, 60.0, 30.0),
                    if center.app_muted(&entry.app) {
                        "Unmute"
                    } else {
                        "Mute"
                    },
                )?;
            }
            for (index, action) in entry.actions.iter().take(2).enumerate() {
                let x = 18.0 + 138.0 * index as f64;
                button(
                    context,
                    colors,
                    (
                        x,
                        y + 38.0,
                        if entry.actions.len() == 1 {
                            274.0
                        } else {
                            136.0
                        },
                        21.0,
                    ),
                    &action.label,
                )?;
            }
        }
        if center.any_muted() {
            button(context, colors, UNMUTE, "Unmute all")?;
        }
        if page > 0 {
            button(context, colors, NEWER, "Newer")?;
        }
        if page + 1 < center.pages() {
            button(context, colors, OLDER, "Older")?;
        }
        Ok(())
    })
}

pub fn banner(
    renderer: &mut GlesRenderer,
    colors: Theme,
    entry: &Entry,
) -> Result<GlesTexture, Box<dyn Error>> {
    let colors = colors.colors();
    theme::texture(
        renderer,
        (BANNER_SIZE.0 * 2, BANNER_SIZE.1 * 2).into(),
        |context| {
            context.scale(2.0, 2.0);
            theme::frost_surface(
                context,
                (1.0, 1.0, 340.0, 86.0),
                15.0,
                colors.base,
                colors.text,
                0.98,
            )?;
            text(context, colors, &entry.app, (16.0, 22.0), 306.0, false)?;
            text(context, colors, &entry.summary, (16.0, 42.0), 306.0, true)?;
            text(context, colors, &entry.body, (16.0, 61.0), 306.0, false)
        },
    )
}

fn button(
    context: &Context,
    colors: Palette,
    (x, y, w, h): (f64, f64, f64, f64),
    label: &str,
) -> Result<(), CairoError> {
    theme::rounded(context, (x, y, w, h), 7.0);
    theme::ink(context, colors.selected, 1.0);
    context.fill()?;
    theme::font(context, 13.0, FontWeight::Normal);
    let width = (w - 8.0).max(1.0);
    if context.text_extents(label)?.x_advance() > width {
        theme::font(context, 12.0, FontWeight::Normal);
    }
    let label = theme::fit_text(context, label, width)?;
    let ext = context.text_extents(&label)?;
    theme::ink(context, colors.text, 1.0);
    context.move_to(
        x + (w - ext.x_advance()) / 2.0,
        y + h / 2.0 - ext.y_bearing() - ext.height() / 2.0,
    );
    context.show_text(&label)
}

fn text(
    context: &Context,
    colors: Palette,
    label: &str,
    (x, y): (f64, f64),
    width: f64,
    bold: bool,
) -> Result<(), CairoError> {
    theme::ink(context, if bold { colors.text } else { colors.muted }, 1.0);
    theme::font(
        context,
        if bold { 15.0 } else { 13.0 },
        if bold {
            FontWeight::Bold
        } else {
            FontWeight::Normal
        },
    );
    context.move_to(x, y);
    if context.text_extents(label)?.x_advance() <= width {
        return context.show_text(label);
    }
    let mut label = label.to_owned();
    let ellipsis = context.text_extents("…")?.x_advance();
    while context.text_extents(&label)?.x_advance() + ellipsis > width && label.pop().is_some() {}
    label.push('…');
    context.show_text(&label)
}

#[cfg(test)]
mod size_tests {
    use super::*;
    #[test]
    fn empty_center_is_compact_and_header_hits_stay_aligned() {
        assert_eq!(panel_size(true, false), (342, 146));
        assert_eq!(panel_size(false, false), SIZE);
        assert_eq!(panel_size(true, true), SIZE);
        let hits = Hits::default();
        let popup = Rectangle::new((100, 50).into(), (684, 292).into());
        assert_eq!(
            hits.action_at(popup, (100.0 + 2.0 * 180.0, 50.0 + 2.0 * 29.0).into()),
            Some(Action::NotificationQuiet)
        );
        assert_eq!(
            hits.action_at(popup, (100.0 + 2.0 * 290.0, 50.0 + 2.0 * 29.0).into()),
            Some(Action::NotificationClear)
        );
    }
}
