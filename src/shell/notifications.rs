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

use super::{
    status::{self, Action},
    theme,
};

pub const SIZE: (i32, i32) = (status::PANEL_WIDTH, status::CENTER_HEIGHT);
pub const BANNER_SIZE: (i32, i32) = (342, 88);
type Rect = (f64, f64, f64, f64);
const FIRST_ROW: f64 = 86.0;
const ROW_HEIGHT: f64 = 79.0;
const SWITCH: Rect = (224.0, 8.0, 106.0, 31.0);
const QUIET: Rect = (12.0, 45.0, 194.0, 32.0);
const CLEAR: Rect = (212.0, 45.0, 118.0, 32.0);
const NEWER: Rect = (12.0, 412.0, 78.0, 30.0);
const OLDER: Rect = (252.0, 412.0, 78.0, 30.0);
const UNMUTE: Rect = (100.0, 412.0, 142.0, 30.0);

fn row_buttons(y: f64, actions: usize) -> [Rect; 5] {
    [
        (296.0, y + 4.0, 30.0, 29.0),
        (232.0, y + 4.0, 60.0, 29.0),
        (154.0, y + 4.0, 74.0, 29.0),
        (
            18.0,
            y + 46.0,
            if actions == 1 { 306.0 } else { 149.0 },
            25.0,
        ),
        (175.0, y + 46.0, 149.0, 25.0),
    ]
}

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
    renderer: &mut GlesRenderer,
    appearance: (Theme, bool, Option<Action>, Option<Action>),
    center: &Center,
    page: usize,
) -> Result<GlesTexture, Box<dyn Error>> {
    let (theme, solid, focused, hovered) = appearance;
    let colors = theme.colors();
    let empty = center.visible(page).next().is_none();
    let (w, h) = SIZE;
    theme::texture(renderer, (w * 2, h * 2).into(), |context| {
        context.scale(2.0, 2.0);
        theme::frost_surface(
            context,
            (1.0, 1.0, f64::from(w - 2), f64::from(h - 2)),
            22.0,
            colors.base,
            colors.text,
            if solid { 1.0 } else { 0.26 },
        )?;
        theme::font(context, 19.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        context.move_to(17.0, 29.0);
        context.show_text("Alerts")?;
        status::switch_button(
            context,
            theme,
            "Control Center",
            focused == Some(Action::ControlsFromAlerts),
            hovered == Some(Action::ControlsFromAlerts),
        )?;
        let draw_button = |rect, label: &str, action| {
            button(context, colors, rect, label)?;
            if focused == Some(action) {
                status::focus_ring(context, rect, colors.accent)?;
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
                250.0,
            );
            context.show_text(title)?;
        }
        for (row, entry) in center.visible(page).take(VISIBLE_ROWS).enumerate() {
            let y = FIRST_ROW + row as f64 * ROW_HEIGHT;
            theme::rounded(context, (12.0, y, 318.0, ROW_HEIGHT - 4.0), 11.0);
            theme::ink(context, colors.surface, if solid { 1.0 } else { 0.88 });
            context.fill()?;
            let hidden = center.preview_hidden(&entry.app);
            text(
                context,
                colors,
                if hidden { &entry.app } else { &entry.summary },
                (19.0, y + 22.0),
                if entry.app.is_empty() { 265.0 } else { 130.0 },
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
            text(context, colors, &detail, (19.0, y + 42.0), 302.0, false)?;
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
    renderer: &mut GlesRenderer,
    colors: Theme,
    entry: &Entry,
    hide_preview: bool,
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
                text(context, colors, &entry.summary, (16.0, 42.0), 306.0, true)?;
                text(context, colors, &entry.body, (16.0, 61.0), 306.0, false)
            }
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
    fn alerts_share_control_center_geometry_and_hit_only_visible_actions() {
        let bar = status::bounds(1280, 1.0);
        let output = (1280, 720).into();
        assert_eq!(
            status::panel_bounds(output, bar, status::Panel::Settings),
            status::panel_bounds(output, bar, status::Panel::Notifications)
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
        hits.rows.push((11, 1, true));
        assert_eq!(
            hits.action_at(popup, point(270.0, FIRST_ROW + 54.0)),
            Some(Action::NotificationInvoke(11, 0, 0))
        );
    }
}
