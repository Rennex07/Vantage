use std::{cell::RefCell, rc::Rc};

use vte4::gtk::{self, prelude::*};

use crate::preferences::{self, ControlTile, DesktopControls, DockAlignment, DockSize, HotCorner};

use super::{io_message, on_preferences_changed, widgets};

/// Saves a change to the latest stored controls, skipping the write when nothing changes.
fn save(change: impl Fn(&mut DesktopControls)) -> Result<(), String> {
    let mut controls = preferences::desktop_controls();
    let before = controls.clone();
    change(&mut controls);
    if controls == before {
        return Ok(());
    }
    preferences::set_desktop_controls(&controls)
        .map_err(|error| format!("Could not save this setting. {}", io_message(&error)))
}

fn move_tile(tiles: &mut [(ControlTile, bool)], tile: ControlTile, offset: isize) -> bool {
    let Some(from) = tiles.iter().position(|(entry, _)| *entry == tile) else {
        return false;
    };
    let Some(to) = from
        .checked_add_signed(offset)
        .filter(|to| *to < tiles.len())
    else {
        return false;
    };
    tiles.swap(from, to);
    true
}

fn index_of<T: PartialEq>(items: &[T], value: &T, fallback: usize) -> u32 {
    items
        .iter()
        .position(|item| item == value)
        .unwrap_or(fallback) as u32
}

struct TileRow {
    tile: ControlTile,
    row: widgets::Row,
    visible: gtk::Switch,
    up: gtk::Button,
    down: gtk::Button,
}

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("Desktop Controls");
    let pointer = widgets::group(&content, Some("Mouse and touchpad"));
    super::percent_control(
        &pointer,
        "Pointer speed",
        "100% uses the normal device speed with acceleration.",
        preferences::POINTER_SPEEDS,
        preferences::appearance().pointer_speed,
        115,
        |prefs, value| prefs.pointer_speed = value,
    );
    let current = preferences::desktop_controls();

    let tiles_list = widgets::group(&content, Some("Quick settings tiles"));
    widgets::group_note(
        &tiles_list,
        "Turn off tiles you don't need and use the arrows to change their order.",
    );
    let mut tile_rows = Vec::new();
    for (tile, visible) in current.tiles {
        let row = widgets::row(
            &tiles_list,
            tile.label(),
            tile.required().then_some("Always shown"),
        );
        let up = gtk::Button::builder()
            .icon_name("go-up-symbolic")
            .tooltip_text(format!("Move {} up", tile.label()))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let down = gtk::Button::builder()
            .icon_name("go-down-symbolic")
            .tooltip_text(format!("Move {} down", tile.label()))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let switch = gtk::Switch::builder()
            .active(visible || tile.required())
            .sensitive(!tile.required())
            .valign(gtk::Align::Center)
            .build();
        row.label_control(&switch);
        row.add(&up);
        row.add(&down);
        row.add(&switch);
        tile_rows.push(TileRow {
            tile,
            row,
            visible: switch,
            up,
            down,
        });
    }
    let tile_rows = Rc::new(tile_rows);
    let sync_tiles = {
        let tile_rows = Rc::downgrade(&tile_rows);
        let list = tiles_list.downgrade();
        move |controls: &DesktopControls| {
            let (Some(rows), Some(list)) = (tile_rows.upgrade(), list.upgrade()) else {
                return false;
            };
            let last = controls.tiles.len().saturating_sub(1);
            for (index, (tile, visible)) in controls.tiles.iter().enumerate() {
                let Some(entry) = rows.iter().find(|entry| entry.tile == *tile) else {
                    continue;
                };
                if entry.row.row.index() != index as i32 {
                    let focused = [&entry.up, &entry.down]
                        .into_iter()
                        .find(|button| button.has_focus())
                        .cloned();
                    list.remove(&entry.row.row);
                    list.insert(&entry.row.row, index as i32);
                    if let Some(button) = focused {
                        button.grab_focus();
                    }
                }
                entry.visible.set_active(*visible || tile.required());
                entry.up.set_sensitive(index > 0);
                entry.down.set_sensitive(index < last);
            }
            if let Some(focus) = rows
                .iter()
                .flat_map(|entry| [&entry.up, &entry.down])
                .find(|button| button.has_focus() && !button.is_sensitive())
            {
                let sibling = rows
                    .iter()
                    .find(|entry| entry.up == *focus || entry.down == *focus)
                    .map(|entry| {
                        if entry.up == *focus {
                            &entry.down
                        } else {
                            &entry.up
                        }
                    });
                if let Some(sibling) = sibling {
                    sibling.grab_focus();
                }
            }
            true
        }
    };
    for entry in tile_rows.iter() {
        let tile = entry.tile;
        let status = entry.row.status.clone();
        entry.visible.connect_active_notify({
            let status = status.clone();
            move |switch| {
                let visible = switch.is_active();
                let result = save(|controls| {
                    if let Some((_, shown)) =
                        controls.tiles.iter_mut().find(|(entry, _)| *entry == tile)
                    {
                        *shown = visible || tile.required();
                    }
                });
                if result.is_err() {
                    switch.set_active(!visible);
                }
                status.error(result.err().as_deref());
            }
        });
        for (button, offset) in [(&entry.up, -1), (&entry.down, 1)] {
            let (status, sync) = (status.clone(), sync_tiles.clone());
            button.connect_clicked(move |_| {
                let result = save(|controls| {
                    move_tile(&mut controls.tiles, tile, offset);
                });
                status.error(result.err().as_deref());
                sync(&preferences::desktop_controls());
            });
        }
    }
    sync_tiles(&current);

    let gestures = widgets::group(&content, Some("Touchpad gestures"));
    let (_, workspace) = widgets::switch_row(
        &gestures,
        "Three-finger swipes",
        Some(
            "Swipe sideways to switch workspaces, up for overview, or down to leave overview or toggle the desktop.",
        ),
        current.workspace_swipe,
        |active| save(|controls| controls.workspace_swipe = active),
    );
    let (_, pinch) = widgets::switch_row(
        &gestures,
        "Show all windows",
        Some("Spread three fingers to open overview. Pinch to close it."),
        current.overview_pinch,
        |active| save(|controls| controls.overview_pinch = active),
    );
    let (_, panel) = widgets::switch_row(
        &gestures,
        "Switch panels",
        Some(
            "Use Super+A for Quick settings and Super+N for notifications. Swipe with three fingers to switch between them.",
        ),
        current.panel_swipe,
        |active| save(|controls| controls.panel_swipe = active),
    );

    let overview = widgets::group(&content, Some("Window overview"));
    let (_, corner) = widgets::dropdown_row(
        &overview,
        "Hot corner",
        Some("Move the pointer into this corner to show all windows."),
        &HotCorner::LABELS,
        index_of(&HotCorner::ALL, &current.overview_corner, 0),
        |index| {
            let choice = HotCorner::ALL
                .get(index as usize)
                .copied()
                .unwrap_or_default();
            save(|controls| controls.overview_corner = choice)
        },
    );

    let dock = widgets::group(&content, Some("Taskbar"));
    let (_, alignment) = widgets::dropdown_row(
        &dock,
        "App alignment",
        None,
        &DockAlignment::LABELS,
        index_of(&DockAlignment::ALL, &current.dock_alignment, 1),
        |index| {
            let choice = DockAlignment::ALL
                .get(index as usize)
                .copied()
                .unwrap_or_default();
            save(|controls| controls.dock_alignment = choice)
        },
    );
    let (_, size) = widgets::dropdown_row(
        &dock,
        "Size",
        None,
        &DockSize::LABELS,
        index_of(&DockSize::ALL, &current.dock_size, 1),
        |index| {
            let choice = DockSize::ALL
                .get(index as usize)
                .copied()
                .unwrap_or_default();
            save(|controls| controls.dock_size = choice)
        },
    );

    let (_, compact_tray) = widgets::switch_row(
        &dock,
        "Compact system tray",
        Some("Hide USB and Bluetooth icons. Their controls stay in Quick settings."),
        current.compact_tray,
        |active| save(|controls| controls.compact_tray = active),
    );
    let (_, auto_hide) = widgets::switch_row(
        &dock,
        "Automatically hide the taskbar",
        Some("Move the pointer to the bottom edge to show it."),
        current.auto_hide,
        |active| save(|controls| controls.auto_hide = active),
    );
    let reset_group = widgets::group(&content, None);
    let reset_row = widgets::row(
        &reset_group,
        "Restore defaults",
        Some("Shows every tile in the original order and resets gestures and the taskbar."),
    );
    let reset = widgets::button("Restore");
    let undo = widgets::button("Undo");
    undo.set_sensitive(false);
    reset_row.add(&undo);
    reset_row.add(&reset);
    let previous = Rc::new(RefCell::new(None::<(DesktopControls, DesktopControls)>));
    reset.connect_clicked({
        let status = reset_row.status.clone();
        let previous = previous.clone();
        let undo = undo.clone();
        move |_| {
            let old = preferences::desktop_controls();
            let defaults = DesktopControls::default();
            if old == defaults {
                status.pending("Desktop Controls already use the defaults.");
                return;
            }
            match preferences::set_desktop_controls(&defaults) {
                Ok(()) => {
                    previous.replace(Some((old, defaults)));
                    undo.set_sensitive(true);
                    status.pending("Defaults restored. Undo is available.");
                }
                Err(error) => status.error(Some(&format!(
                    "Could not restore the defaults. {}",
                    io_message(&error)
                ))),
            }
        }
    });
    undo.connect_clicked({
        let status = reset_row.status.clone();
        let previous = previous.clone();
        move |undo| {
            let Some((old, applied)) = previous.borrow().as_ref().cloned() else {
                return;
            };
            if preferences::desktop_controls() != applied {
                status.pending(
                    "Desktop Controls changed after the reset; the old values were not restored.",
                );
            } else if let Err(error) = preferences::set_desktop_controls(&old) {
                status.error(Some(&format!(
                    "Could not undo the reset. {}",
                    io_message(&error)
                )));
                return;
            } else {
                status.pending("Previous Desktop Controls restored.");
            }
            previous.replace(None);
            undo.set_sensitive(false);
        }
    });

    let sync_all = {
        let auto_hide = auto_hide.downgrade();
        let compact_tray = compact_tray.downgrade();
        let undo = undo.downgrade();
        let previous = previous.clone();
        let (workspace, pinch, panel, corner, alignment, size) = (
            workspace.downgrade(),
            pinch.downgrade(),
            panel.downgrade(),
            corner.downgrade(),
            alignment.downgrade(),
            size.downgrade(),
        );
        move || {
            let controls = preferences::desktop_controls();
            if previous
                .borrow()
                .as_ref()
                .is_some_and(|(_, applied)| *applied != controls)
            {
                previous.replace(None);
                if let Some(undo) = undo.upgrade() {
                    undo.set_sensitive(false);
                }
            }
            if !sync_tiles(&controls) {
                return false;
            }
            if let (
                Some(workspace),
                Some(pinch),
                Some(panel),
                Some(corner),
                Some(alignment),
                Some(size),
            ) = (
                workspace.upgrade(),
                pinch.upgrade(),
                panel.upgrade(),
                corner.upgrade(),
                alignment.upgrade(),
                size.upgrade(),
            ) {
                if let Some(toggle) = compact_tray.upgrade() {
                    toggle.set_active(controls.compact_tray);
                }
                if let Some(toggle) = auto_hide.upgrade() {
                    toggle.set_active(controls.auto_hide);
                }
                workspace.set_active(controls.workspace_swipe);
                pinch.set_active(controls.overview_pinch);
                panel.set_active(controls.panel_swipe);
                corner.set_selected(index_of(&HotCorner::ALL, &controls.overview_corner, 0));
                alignment.set_selected(index_of(&DockAlignment::ALL, &controls.dock_alignment, 1));
                size.set_selected(index_of(&DockSize::ALL, &controls.dock_size, 1));
            }
            true
        }
    };
    on_preferences_changed(sync_all);
    super::keep_alive(&content, tile_rows);
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_move_within_bounds() {
        let mut tiles = DesktopControls::default().tiles;
        assert!(move_tile(&mut tiles, ControlTile::Brightness, -1));
        assert_eq!(tiles[0].0, ControlTile::Brightness);
        assert!(!move_tile(&mut tiles, ControlTile::Brightness, -1));
        let last = tiles[tiles.len() - 1].0;
        assert!(!move_tile(&mut tiles, last, 1));
    }
}
