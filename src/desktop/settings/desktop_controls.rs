use std::{cell::RefCell, rc::Rc};

use vte4::gtk::{self, prelude::*};

use crate::preferences::{self, DesktopControls, DockAlignment, DockSize, HotCorner};

use super::{label, section};

fn show_tiles(list: &gtk::ListBox, controls: &Rc<RefCell<DesktopControls>>, selected: i32) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
    for (tile, visible) in controls.borrow().tiles {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(6);
        row.set_margin_bottom(6);
        row.set_margin_start(8);
        row.set_margin_end(8);
        let title = label(tile.label());
        title.set_hexpand(true);
        row.append(&title);
        let toggle = gtk::Switch::builder()
            .active(visible)
            .sensitive(!tile.required())
            .valign(gtk::Align::Center)
            .build();
        toggle.update_property(&[gtk::accessible::Property::Label(tile.label())]);
        toggle.connect_active_notify({
            let controls = controls.clone();
            move |toggle| {
                if let Some((_, visible)) = controls
                    .borrow_mut()
                    .tiles
                    .iter_mut()
                    .find(|(entry, _)| *entry == tile)
                {
                    *visible = toggle.is_active();
                }
            }
        });
        row.append(&toggle);
        list.append(&row);
    }
    list.select_row(list.row_at_index(selected).as_ref());
}

pub(super) fn page() -> gtk::Box {
    let content = super::page("Desktop Controls");
    let controls = Rc::new(RefCell::new(preferences::desktop_controls()));
    let tiles = section(&content, "Control Center tiles");
    tiles.append(&label(
        "Select a tile to move it. Turn off tiles you want to hide.",
    ));
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["boxed-list"])
        .build();
    list.update_property(&[gtk::accessible::Property::Label(
        "Control Center tile order",
    )]);
    tiles.append(&list);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (title, offset) in [("Move up", -1), ("Move down", 1)] {
        let button = gtk::Button::with_label(title);
        button.connect_clicked({
            let list = list.clone();
            let controls = controls.clone();
            move |_| {
                let Some(row) = list.selected_row() else {
                    return;
                };
                let to = row.index() + offset;
                if (0..controls.borrow().tiles.len() as i32).contains(&to) {
                    controls
                        .borrow_mut()
                        .tiles
                        .swap(row.index() as usize, to as usize);
                    show_tiles(&list, &controls, to);
                }
            }
        });
        buttons.append(&button);
    }
    tiles.append(&buttons);
    show_tiles(&list, &controls, 0);

    let gestures = section(&content, "Touchpad gestures");
    let current = controls.borrow();
    let workspace = gtk::CheckButton::with_label("Three-finger swipe between workspaces");
    workspace.set_active(current.workspace_swipe);
    let pinch = gtk::CheckButton::with_label("Pinch for window overview");
    pinch.set_active(current.overview_pinch);
    let panel =
        gtk::CheckButton::with_label("Three-finger swipe between Control Center and Alerts");
    panel.set_active(current.panel_swipe);
    gestures.append(&workspace);
    gestures.append(&pinch);
    gestures.append(&panel);

    let corners = section(&content, "Window overview hot corner");
    let corner = gtk::DropDown::from_strings(&HotCorner::LABELS);
    corner.update_property(&[gtk::accessible::Property::Label(
        "Window overview hot corner",
    )]);
    corner.set_selected(
        HotCorner::ALL
            .iter()
            .position(|&value| value == current.overview_corner)
            .unwrap_or(0) as u32,
    );
    let dock = section(&content, "Dock");
    let alignment = gtk::DropDown::from_strings(&DockAlignment::LABELS);
    let size = gtk::DropDown::from_strings(&DockSize::LABELS);
    for (title, choices) in [("Dock position", &alignment), ("Dock size", &size)] {
        choices.update_property(&[gtk::accessible::Property::Label(title)]);
        dock.append(&label(title));
        dock.append(choices);
    }
    alignment.set_selected(
        DockAlignment::ALL
            .iter()
            .position(|&item| item == current.dock_alignment)
            .unwrap_or(1) as u32,
    );
    size.set_selected(
        DockSize::ALL
            .iter()
            .position(|&item| item == current.dock_size)
            .unwrap_or(1) as u32,
    );
    drop(current);
    corners.append(&corner);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let reset = gtk::Button::with_label("Restore defaults");
    let apply = gtk::Button::with_label("Apply controls");
    apply.add_css_class("suggested-action");
    actions.append(&apply);
    actions.append(&reset);
    let status = label("");
    status.update_property(&[gtk::accessible::Property::Label("Desktop controls status")]);
    apply.connect_clicked({
        let (controls, workspace, pinch, panel, corner, alignment, size, status) = (
            controls.clone(),
            workspace.clone(),
            pinch.clone(),
            panel.clone(),
            corner.clone(),
            alignment.clone(),
            size.clone(),
            status.clone(),
        );
        move |_| {
            let mut controls = controls.borrow_mut();
            controls.workspace_swipe = workspace.is_active();
            controls.overview_pinch = pinch.is_active();
            controls.panel_swipe = panel.is_active();
            controls.overview_corner = HotCorner::ALL
                .get(corner.selected() as usize)
                .copied()
                .unwrap_or_default();
            controls.dock_alignment = DockAlignment::ALL
                .get(alignment.selected() as usize)
                .copied()
                .unwrap_or_default();
            controls.dock_size = DockSize::ALL
                .get(size.selected() as usize)
                .copied()
                .unwrap_or_default();
            match preferences::set_desktop_controls(&controls) {
                Ok(()) => status.set_label("Desktop controls saved."),
                Err(error) => {
                    status.set_label(&format!("Could not save desktop controls. {error}"))
                }
            }
        }
    });
    reset.connect_clicked({
        let status = status.clone();
        move |_| {
            let defaults = DesktopControls::default();
            workspace.set_active(defaults.workspace_swipe);
            pinch.set_active(defaults.overview_pinch);
            panel.set_active(defaults.panel_swipe);
            corner.set_selected(0);
            alignment.set_selected(1);
            size.set_selected(1);
            *controls.borrow_mut() = defaults;
            show_tiles(&list, &controls, 0);
            status.set_label("Apply controls to save the defaults.");
        }
    });
    content.append(&actions);
    content.append(&status);
    content
}
