use crate::render_backend::{SceneRenderer, SceneTexture};
use std::error::Error;

use smithay::utils::{Logical, Physical, Point, Rectangle};
use vte4::gtk::cairo::{Context, Error as CairoError, FontWeight};

use crate::{
    notifications::{Center, Entry, VISIBLE_ROWS},
    palette::{Palette, Theme},
};

use super::{
    status::{self, Action},
    theme,
};

pub const SIZE: (i32, i32) = (status::PANEL_WIDTH, status::CENTER_HEIGHT);
pub const BANNER_SIZE: (i32, i32) = (342, 88);
type Rect = status::Rect;
const WIDTH: f64 = SIZE.0 as f64;
const INSET: f64 = 16.0;
const FIRST_ROW: f64 = 108.0;
const ROW_HEIGHT: f64 = 82.0;
const ROW_WIDTH: f64 = WIDTH - 2.0 * INSET;
const SWITCH: Rect = status::SWITCH_RECT;
const CLEAR: Rect = (WIDTH - INSET - 118.0, 60.0, 118.0, 36.0);
const QUIET: Rect = (INSET, 60.0, CLEAR.0 - INSET - 8.0, 36.0);
const FOOTER: f64 = FIRST_ROW + 4.0 * ROW_HEIGHT + 12.0;
const NEWER: Rect = (INSET, FOOTER, 84.0, 32.0);
const OLDER: Rect = (WIDTH - INSET - 84.0, FOOTER, 84.0, 32.0);
const UNMUTE: Rect = (WIDTH / 2.0 - 75.0, FOOTER, 150.0, 32.0);

fn row_buttons(y: f64, actions: usize) -> [Rect; 5] {
    let right = INSET + ROW_WIDTH - 6.0;
    let half = (ROW_WIDTH - 12.0 - 6.0) / 2.0;
    [
        (right - 30.0, y + 5.0, 30.0, 29.0),
        (right - 30.0 - 4.0 - 62.0, y + 5.0, 62.0, 29.0),
        (right - 30.0 - 4.0 - 62.0 - 4.0 - 78.0, y + 5.0, 78.0, 29.0),
        (
            INSET + 6.0,
            y + 47.0,
            if actions == 1 { ROW_WIDTH - 12.0 } else { half },
            26.0,
        ),
        (INSET + 6.0 + half + 6.0, y + 47.0, half, 26.0),
    ]
}

#[derive(Default)]
pub struct Hits {
    pub banner: Option<(Rectangle<i32, Physical>, u32)>,
    pub rows: Vec<(u32, usize, bool)>,
    pub any_muted: bool,
    pub revision: u64,
    pub page: usize,
    pub pages: usize,
}

impl Hits {
    pub fn banner_contains(&self, point: Point<f64, Logical>) -> bool {
        self.banner
            .is_some_and(|(rect, _)| rect.to_f64().to_logical(1.0).contains(point))
    }

    pub fn banner_action(&self, point: Point<f64, Logical>) -> Option<Action> {
        let (rect, id) = self.banner?;
        if !self.banner_contains(point) {
            return None;
        }
        let x =
            (point.x - f64::from(rect.loc.x)) * f64::from(BANNER_SIZE.0) / f64::from(rect.size.w);
        let y =
            (point.y - f64::from(rect.loc.y)) * f64::from(BANNER_SIZE.1) / f64::from(rect.size.h);
        Some(if x >= 302. && y < 40. {
            Action::NotificationDismiss(id)
        } else {
            Action::Notifications
        })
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
        let y = (point.y - f64::from(popup.loc.y)) * f64::from(SIZE.1) / f64::from(popup.size.h);
        self.targets()
            .find(|&(_, (left, top, w, h))| {
                (left..left + w).contains(&x) && (top..top + h).contains(&y)
            })
            .map(|(action, _)| action)
    }

    pub fn actions(&self) -> impl Iterator<Item = Action> + '_ {
        self.targets().map(|(action, _)| action)
    }

    fn targets(&self) -> impl Iterator<Item = (Action, Rect)> + '_ {
        let header = [
            Some((Action::ControlsFromAlerts, SWITCH)),
            Some((Action::NotificationQuiet, QUIET)),
            (!self.rows.is_empty()).then_some((Action::NotificationClear, CLEAR)),
        ];
        let footer = [
            (self.page > 0).then_some((Action::NotificationPage(-1), NEWER)),
            self.any_muted
                .then_some((Action::NotificationUnmuteAll, UNMUTE)),
            (self.page + 1 < self.pages).then_some((Action::NotificationPage(1), OLDER)),
        ];
        header
            .into_iter()
            .flatten()
            .chain(
                self.rows
                    .iter()
                    .enumerate()
                    .flat_map(|(row, &(id, actions, has_app))| {
                        let rects = row_buttons(FIRST_ROW + row as f64 * ROW_HEIGHT, actions);
                        [
                            has_app.then_some((
                                Action::NotificationPreview(id, self.revision),
                                rects[2],
                            )),
                            has_app
                                .then_some((Action::NotificationMute(id, self.revision), rects[1])),
                            Some((Action::NotificationDismiss(id), rects[0])),
                            (actions > 0).then_some((
                                Action::NotificationInvoke(id, 0, self.revision),
                                rects[3],
                            )),
                            (actions > 1).then_some((
                                Action::NotificationInvoke(id, 1, self.revision),
                                rects[4],
                            )),
                        ]
                        .into_iter()
                        .flatten()
                    }),
            )
            .chain(footer.into_iter().flatten())
    }
}

pub fn panel(
    renderer: &mut SceneRenderer,
    appearance: (Theme, bool, Option<Action>, Option<Action>),
    center: &Center,
    page: usize,
) -> Result<SceneTexture, Box<dyn Error>> {
    let (theme, solid, focused, hovered) = appearance;
    let colors = theme.colors();
    let empty = center.visible(page).next().is_none();
    let (w, h) = SIZE;
    theme::texture(renderer, (w * 2, h * 2).into(), |context| {
        context.scale(2.0, 2.0);
        theme::frost_surface(
            context,
            (1.0, 1.0, f64::from(w - 2), f64::from(h - 2)),
            f64::from(status::PANEL_RADIUS),
            colors.base,
            colors.text,
            if solid { 1.0 } else { 0.26 },
        )?;
        status::panel_header(context, theme, "Notifications");
        status::switch_button(
            context,
            theme,
            "Quick settings",
            focused == Some(Action::ControlsFromAlerts),
            hovered == Some(Action::ControlsFromAlerts),
        )?;
        let draw_button = |rect: Rect, label: &str, action| {
            let active = action == Action::NotificationQuiet && center.quiet();
            button(
                context,
                colors,
                rect,
                label,
                active,
                hovered == Some(action),
            )?;
            if focused == Some(action) {
                status::focus_ring(context, rect, 9.0, colors.accent)?;
            }
            Ok::<(), CairoError>(())
        };
        draw_button(
            QUIET,
            if center.quiet() {
                "Do Not Disturb on"
            } else {
                "Do Not Disturb off"
            },
            Action::NotificationQuiet,
        )?;
        if !empty {
            draw_button(CLEAR, "Clear all", Action::NotificationClear)?;
        }
        if empty {
            theme::font(context, 16.0, FontWeight::Bold);
            theme::ink(context, colors.text, 1.0);
            let title = "No notifications";
            context.move_to(
                (f64::from(w) - context.text_extents(title)?.x_advance()) / 2.0,
                260.0,
            );
            context.show_text(title)?;
        }
        for (row, entry) in center.visible(page).take(VISIBLE_ROWS).enumerate() {
            let y = FIRST_ROW + row as f64 * ROW_HEIGHT;
            theme::rounded(context, (INSET, y, ROW_WIDTH, ROW_HEIGHT - 6.0), 9.0);
            theme::ink(context, colors.surface, if solid { 1.0 } else { 0.88 });
            context.fill()?;
            let hidden = center.preview_hidden(&entry.app);
            text(
                context,
                colors,
                if hidden { &entry.app } else { &entry.summary },
                (INSET + 10.0, y + 24.0),
                if entry.app.is_empty() {
                    ROW_WIDTH - 60.0
                } else {
                    ROW_WIDTH - 210.0
                },
                true,
            )?;
            let detail = if hidden {
                "Preview hidden".into()
            } else if entry.app.is_empty() {
                entry.body.clone()
            } else if entry.body.is_empty() {
                entry.app.clone()
            } else {
                format!("{} · {}", entry.app, entry.body)
            };
            text(
                context,
                colors,
                &detail,
                (INSET + 10.0, y + 43.0),
                ROW_WIDTH - 20.0,
                false,
            )?;
            let rects = row_buttons(y, entry.actions.len());
            draw_button(rects[0], "×", Action::NotificationDismiss(entry.id))?;
            if !entry.app.is_empty() {
                draw_button(
                    rects[1],
                    if center.app_muted(&entry.app) {
                        "Unmute"
                    } else {
                        "Mute"
                    },
                    Action::NotificationMute(entry.id, center.revision()),
                )?;
                draw_button(
                    rects[2],
                    if hidden { "Show text" } else { "Hide text" },
                    Action::NotificationPreview(entry.id, center.revision()),
                )?;
            }
            if !hidden {
                for (index, action) in entry.actions.iter().take(2).enumerate() {
                    draw_button(
                        rects[3 + index],
                        action.label.as_str(),
                        Action::NotificationInvoke(entry.id, index, center.revision()),
                    )?;
                }
            }
        }
        if center.any_muted() {
            draw_button(UNMUTE, "Unmute all", Action::NotificationUnmuteAll)?;
        }
        if page > 0 {
            draw_button(NEWER, "Newer", Action::NotificationPage(-1))?;
        }
        if page + 1 < center.pages() {
            draw_button(OLDER, "Older", Action::NotificationPage(1))?;
        }
        Ok(())
    })
}

pub fn banner(
    renderer: &mut SceneRenderer,
    colors: Theme,
    entry: &Entry,
    hide_preview: bool,
) -> Result<SceneTexture, Box<dyn Error>> {
    let colors = colors.colors();
    theme::texture(
        renderer,
        (BANNER_SIZE.0 * 2, BANNER_SIZE.1 * 2).into(),
        |context| {
            context.scale(2.0, 2.0);
            theme::frost_surface(
                context,
                (1.0, 1.0, 340.0, 86.0),
                12.0,
                colors.base,
                colors.text,
                0.98,
            )?;
            text(context, colors, &entry.app, (16.0, 23.0), 280.0, false)?;
            theme::font(context, 20., FontWeight::Normal);
            theme::ink(context, colors.text, 1.);
            context.move_to(314., 27.);
            context.show_text("×")?;
            if hide_preview {
                text(
                    context,
                    colors,
                    "New notification",
                    (16.0, 46.0),
                    306.0,
                    true,
                )
            } else {
                text(context, colors, &entry.summary, (16.0, 46.0), 306.0, true)?;
                text(context, colors, &entry.body, (16.0, 68.0), 306.0, false)
            }
        },
    )
}

fn button(
    context: &Context,
    colors: Palette,
    (x, y, w, h): (f64, f64, f64, f64),
    label: &str,
    active: bool,
    hovered: bool,
) -> Result<(), CairoError> {
    theme::rounded(context, (x, y, w, h), 7.0);
    theme::ink(
        context,
        if active || hovered {
            crate::palette::mix(
                colors.selected,
                colors.accent,
                if active { 0.32 } else { 0.15 },
            )
        } else {
            colors.selected
        },
        1.0,
    );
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
    fn alerts_share_control_center_geometry_and_hit_only_visible_actions() {
        let output = (1280, 720).into();
        let bar = status::bounds(output, 1.0);
        assert_eq!(
            status::panel_bounds(output, bar, status::Panel::Settings, 1.0),
            status::panel_bounds(output, bar, status::Panel::Notifications, 1.0)
        );
        let mut hits = Hits::default();
        let popup = Rectangle::new((100, 50).into(), (SIZE.0 * 2, SIZE.1 * 2).into());
        let point = |x: f64, y: f64| (100.0 + x * 2.0, 50.0 + y * 2.0).into();
        assert_eq!(
            hits.action_at(popup, point(270.0, 20.0)),
            Some(Action::ControlsFromAlerts)
        );
        assert_eq!(
            hits.action_at(popup, point(180.0, 60.0)),
            Some(Action::NotificationQuiet)
        );
        assert_eq!(hits.action_at(popup, point(270.0, 60.0)), None);
        hits.banner = Some((Rectangle::new((100, 50).into(), (684, 176).into()), 42));
        assert_eq!(
            hits.banner_action(point(319., 20.)),
            Some(Action::NotificationDismiss(42))
        );
        assert_eq!(
            hits.banner_action(point(240., 20.)),
            Some(Action::Notifications)
        );
        assert_eq!(hits.banner_action(point(342., 20.)), None);
        hits.rows.push((11, 1, true));
        assert_eq!(
            hits.action_at(popup, point(270.0, FIRST_ROW + 54.0)),
            Some(Action::NotificationInvoke(11, 0, 0))
        );
    }
}
