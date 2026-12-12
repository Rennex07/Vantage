use std::{cell::Cell, rc::Rc};

use vte4::gtk::{self, prelude::*};

pub(in crate::desktop) fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}

pub(in crate::desktop) fn error_label() -> gtk::Label {
    let label = label("");
    label.add_css_class("error");
    label.set_visible(false);
    label
}

pub(in crate::desktop) fn set_error(label: &gtk::Label, error: Option<&str>) {
    label.set_label(error.unwrap_or_default());
    label.set_visible(error.is_some());
}

pub(in crate::desktop) fn page(title: &str) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 24);
    page.add_css_class("settings-page");
    page.set_margin_top(28);
    page.set_margin_bottom(36);
    page.set_margin_start(32);
    page.set_margin_end(32);
    let heading = label(title);
    heading.add_css_class("settings-page-title");
    page.append(&heading);
    page
}

/// Appends a titled card of rows to `parent` and returns its list.
pub(in crate::desktop) fn group(parent: &gtk::Box, title: Option<&str>) -> gtk::ListBox {
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["settings-group"])
        .build();
    if let Some(title) = title {
        let heading = label(title);
        heading.add_css_class("settings-group-title");
        frame.append(&heading);
        list.update_property(&[gtk::accessible::Property::Label(title)]);
    }
    frame.append(&list);
    parent.append(&frame);
    list
}

/// Adds muted explanatory text below a group.
pub(in crate::desktop) fn group_note(list: &gtk::ListBox, text: &str) -> gtk::Label {
    let note = label(text);
    note.add_css_class("settings-group-note");
    if let Some(frame) = list.parent().and_downcast::<gtk::Box>() {
        frame.append(&note);
    }
    note
}

#[derive(Clone)]
pub(in crate::desktop) struct Status(gtk::Label);

impl Status {
    fn new() -> Self {
        let label = label("");
        label.add_css_class("settings-row-status");
        label.set_visible(false);
        Self(label)
    }

    pub(in crate::desktop) fn error(&self, message: Option<&str>) {
        match message {
            Some(message) => self.show(message, "error", "settings-pending"),
            None => self.clear(),
        }
    }

    pub(in crate::desktop) fn pending(&self, message: &str) {
        self.show(message, "settings-pending", "error");
    }

    pub(in crate::desktop) fn clear(&self) {
        self.0.set_visible(false);
        self.0.set_label("");
    }

    fn show(&self, message: &str, add: &str, remove: &str) {
        self.0.remove_css_class(remove);
        self.0.add_css_class(add);
        if self.0.label().as_str() != message {
            self.0.set_label(message);
        }
        self.0.set_visible(true);
    }
}

#[derive(Clone)]
pub(in crate::desktop) struct Row {
    pub row: gtk::ListBoxRow,
    pub text: gtk::Box,
    pub title: gtk::Label,
    pub subtitle: gtk::Label,
    pub status: Status,
    pub suffix: gtk::Box,
}

impl Row {
    pub(in crate::desktop) fn add(&self, control: &impl IsA<gtk::Widget>) {
        self.suffix.append(control);
    }

    pub(in crate::desktop) fn label_control(&self, control: &impl IsA<gtk::Accessible>) {
        control.update_relation(&[gtk::accessible::Relation::LabelledBy(&[self
            .title
            .upcast_ref()])]);
    }

    pub(in crate::desktop) fn set_title(&self, text: &str) {
        if self.title.label().as_str() != text {
            self.title.set_label(text);
        }
    }

    pub(in crate::desktop) fn set_subtitle(&self, text: &str) {
        if self.subtitle.label().as_str() != text {
            self.subtitle.set_label(text);
        }
        self.subtitle.set_visible(!text.is_empty());
    }

    /// Lets the suffix control take the remaining width, for sliders.
    pub(in crate::desktop) fn expand_control(&self) {
        self.text.set_hexpand(false);
        self.text.set_width_request(170);
        for label in [&self.title, &self.subtitle] {
            label.set_max_width_chars(34);
        }
        self.suffix.set_hexpand(true);
        self.suffix.set_width_request(200);
    }
}

pub(in crate::desktop) fn row(list: &gtk::ListBox, title: &str, subtitle: Option<&str>) -> Row {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    content.add_css_class("settings-row");
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let title = label(title);
    title.add_css_class("settings-row-title");
    let subtitle_label = label(subtitle.unwrap_or_default());
    subtitle_label.add_css_class("settings-row-subtitle");
    subtitle_label.set_visible(subtitle.is_some_and(|text| !text.is_empty()));
    let status = Status::new();
    text.append(&title);
    text.append(&subtitle_label);
    text.append(&status.0);
    let suffix = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    suffix.set_valign(gtk::Align::Center);
    content.append(&text);
    content.append(&suffix);
    let row = gtk::ListBoxRow::builder()
        .activatable(false)
        .focusable(false)
        .child(&content)
        .build();
    list.append(&row);
    Row {
        row,
        text,
        title,
        subtitle: subtitle_label,
        status,
        suffix,
    }
}

/// A row whose child spans the full card width, for grids and previews.
pub(in crate::desktop) fn wide_row(
    list: &gtk::ListBox,
    child: &impl IsA<gtk::Widget>,
) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.add_css_class("settings-row-wide");
    content.append(child);
    let row = gtk::ListBoxRow::builder()
        .activatable(false)
        .focusable(false)
        .child(&content)
        .build();
    list.append(&row);
    row
}

pub(in crate::desktop) fn button(text: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(text)
        .valign(gtk::Align::Center)
        .build()
}

pub(in crate::desktop) fn switch_row(
    list: &gtk::ListBox,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    apply: impl Fn(bool) -> Result<(), String> + 'static,
) -> (Row, gtk::Switch) {
    let row = row(list, title, subtitle);
    let switch = gtk::Switch::builder()
        .active(active)
        .valign(gtk::Align::Center)
        .build();
    row.label_control(&switch);
    row.add(&switch);
    let reverting = Rc::new(Cell::new(false));
    let status = row.status.clone();
    switch.connect_active_notify(move |switch| {
        if reverting.get() {
            return;
        }
        match apply(switch.is_active()) {
            Ok(()) => status.clear(),
            Err(reason) => {
                status.error(Some(&reason));
                reverting.set(true);
                switch.set_active(!switch.is_active());
                reverting.set(false);
            }
        }
    });
    let click = gtk::GestureClick::new();
    click.connect_released({
        let switch = switch.downgrade();
        move |gesture, _, _, _| {
            if let Some(switch) = switch.upgrade()
                && switch.is_sensitive()
            {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                switch.set_active(!switch.is_active());
            }
        }
    });
    row.text.add_controller(click);
    (row, switch)
}

pub(in crate::desktop) fn dropdown_row(
    list: &gtk::ListBox,
    title: &str,
    subtitle: Option<&str>,
    labels: &[&str],
    selected: u32,
    apply: impl Fn(u32) -> Result<(), String> + 'static,
) -> (Row, gtk::DropDown) {
    let row = row(list, title, subtitle);
    let choices = gtk::DropDown::from_strings(labels);
    choices.set_valign(gtk::Align::Center);
    choices.set_selected(selected);
    row.label_control(&choices);
    row.add(&choices);
    let last = Rc::new(Cell::new(selected));
    let reverting = Rc::new(Cell::new(false));
    let status = row.status.clone();
    choices.connect_selected_notify(move |choices| {
        let index = choices.selected();
        if reverting.get() || index == gtk::INVALID_LIST_POSITION {
            return;
        }
        match apply(index) {
            Ok(()) => {
                last.set(index);
                status.clear();
            }
            Err(reason) => {
                status.error(Some(&reason));
                reverting.set(true);
                choices.set_selected(last.get());
                reverting.set(false);
            }
        }
    });
    (row, choices)
}

pub(in crate::desktop) fn hour_labels() -> Vec<String> {
    (0..24).map(|hour| format!("{hour:02}:00")).collect()
}

pub(in crate::desktop) fn hour_row(
    list: &gtk::ListBox,
    title: &str,
    hour: u8,
    apply: impl Fn(u8) -> Result<(), String> + 'static,
) -> (Row, gtk::DropDown) {
    let labels = hour_labels();
    let labels: Vec<_> = labels.iter().map(String::as_str).collect();
    dropdown_row(
        list,
        title,
        None,
        &labels,
        u32::from(hour.min(23)),
        move |index| apply(index as u8),
    )
}
