mod processes;

use std::{cell::RefCell, rc::Rc, time::Duration};

use vte4::gtk::{self, gio, glib, prelude::*};

use processes::{EndTask, Identity, Process, Snapshot};

pub(super) fn run() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id(super::TASK_MANAGER_APP_ID)
        .build();
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
        } else {
            show(app);
        }
    });
    app.run_with_args(&["vantage-task-manager"])
}

struct Row {
    identity: Identity,
    name: String,
    search: String,
    cpu: Option<u16>,
    resident: u64,
    can_end: bool,
}

impl From<&Process> for Row {
    fn from(process: &Process) -> Self {
        Self {
            identity: process.identity,
            name: process.name.clone(),
            search: format!("{} {}", process.name.to_lowercase(), process.identity.pid),
            cpu: process
                .cpu
                .map(|fraction| (fraction * 1000.0).round() as u16),
            resident: process.resident,
            can_end: process.can_end,
        }
    }
}

#[derive(Clone, Copy)]
enum Column {
    Name,
    Pid,
    Cpu,
    Memory,
}

impl Column {
    fn text(self, row: &Row) -> String {
        match self {
            Self::Name => row.name.clone(),
            Self::Pid => row.identity.pid.to_string(),
            Self::Cpu => row.cpu.map_or_else(
                || "—".into(),
                |tenths| format!("{}.{:01}%", tenths / 10, tenths % 10),
            ),
            Self::Memory => memory_size(row.resident).to_string(),
        }
    }

    fn widget(self, title: &str) -> gtk::ColumnViewColumn {
        let factory = gtk::SignalListItemFactory::new();
        let name_column = matches!(self, Self::Name);
        factory.connect_setup(move |_, item| {
            let label = gtk::Label::builder()
                .xalign(if name_column { 0.0 } else { 1.0 })
                .width_chars(match self {
                    Self::Name => 12,
                    Self::Pid => 7,
                    Self::Cpu => 7,
                    Self::Memory => 11,
                })
                .ellipsize(if name_column {
                    gtk::pango::EllipsizeMode::End
                } else {
                    gtk::pango::EllipsizeMode::None
                })
                .margin_start(8)
                .margin_end(8)
                .build();
            label.set_css_classes(if name_column { &[] } else { &["numeric"] });
            item.downcast_ref::<gtk::ListItem>()
                .unwrap()
                .set_child(Some(&label));
        });
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let row = item.item().and_downcast::<glib::BoxedAnyObject>().unwrap();
            let label = item.child().and_downcast::<gtk::Label>().unwrap();
            let text = self.text(&row.borrow::<Row>());
            label.set_text(&text);
            if name_column {
                label.set_tooltip_text(Some(&text));
            }
        });
        let sorter = gtk::CustomSorter::new(move |left, right| {
            let left = left
                .downcast_ref::<glib::BoxedAnyObject>()
                .unwrap()
                .borrow::<Row>();
            let right = right
                .downcast_ref::<glib::BoxedAnyObject>()
                .unwrap()
                .borrow::<Row>();
            match self {
                Self::Name => left.search.cmp(&right.search),
                Self::Pid => left.identity.pid.cmp(&right.identity.pid),
                Self::Cpu => left.cpu.cmp(&right.cpu),
                Self::Memory => left.resident.cmp(&right.resident),
            }
            .into()
        });
        gtk::ColumnViewColumn::builder()
            .title(title)
            .factory(&factory)
            .sorter(&sorter)
            .expand(name_column)
            .resizable(true)
            .build()
    }
}

fn memory_size(bytes: u64) -> glib::GString {
    glib::format_size_full(bytes, glib::FormatSizeFlags::IEC_UNITS)
}

struct Meter {
    value: gtk::Label,
    bar: gtk::ProgressBar,
}

impl Meter {
    fn new(title: &str) -> (Self, gtk::Frame) {
        let value = gtk::Label::new(Some("Sampling…"));
        value.set_halign(gtk::Align::End);
        let label = gtk::Label::new(Some(title));
        label.add_css_class("heading");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        label.set_hexpand(true);
        label.set_halign(gtk::Align::Start);
        header.append(&label);
        header.append(&value);
        let bar = gtk::ProgressBar::new();
        bar.update_property(&[gtk::accessible::Property::Label(title)]);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(&header);
        content.append(&bar);
        let frame = gtk::Frame::builder().hexpand(true).child(&content).build();
        (Self { value, bar }, frame)
    }

    fn update(&self, value: &str, fraction: Option<f64>) {
        self.value.set_text(value);
        self.bar.set_fraction(fraction.unwrap_or_default());
    }
}

fn selected_row(selection: &gtk::SingleSelection) -> Option<glib::BoxedAnyObject> {
    selection.selected_item().and_downcast()
}

fn replace_rows(
    store: &gio::ListStore,
    selection: &gtk::SingleSelection,
    rows: &[glib::BoxedAnyObject],
) {
    let selected = selected_row(selection).map(|row| row.borrow::<Row>().identity);
    store.splice(0, store.n_items(), rows);
    if let Some(identity) = selected {
        let position = (0..selection.n_items()).find(|&position| {
            selection
                .item(position)
                .and_downcast::<glib::BoxedAnyObject>()
                .is_some_and(|item| item.borrow::<Row>().identity == identity)
        });
        selection.set_selected(position.unwrap_or(gtk::INVALID_LIST_POSITION));
    }
}

fn show(app: &gtk::Application) {
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search processes by name or PID")
        .hexpand(true)
        .build();
    let end = gtk::Button::with_label("End Task");
    end.add_css_class("destructive-action");
    end.set_sensitive(false);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    controls.append(&search);
    controls.append(&end);

    let query = Rc::new(RefCell::new(String::new()));
    let filter = gtk::CustomFilter::new({
        let query = query.clone();
        move |item| {
            let row = item
                .downcast_ref::<glib::BoxedAnyObject>()
                .unwrap()
                .borrow::<Row>();
            query
                .borrow()
                .split_whitespace()
                .all(|word| row.search.contains(word))
        }
    });
    search.connect_search_changed({
        let filter = filter.clone();
        move |search| {
            query.replace(search.text().to_lowercase());
            filter.changed(gtk::FilterChange::Different);
        }
    });
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter));
    let sorted = gtk::SortListModel::new(Some(filtered), None::<gtk::Sorter>);
    let selection = gtk::SingleSelection::new(Some(sorted.clone()));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);
    let table = gtk::ColumnView::new(Some(selection.clone()));
    table.set_show_row_separators(true);
    let cpu_column = Column::Cpu.widget("CPU");
    table.append_column(&Column::Name.widget("Process"));
    table.append_column(&Column::Pid.widget("PID"));
    table.append_column(&cpu_column);
    table.append_column(&Column::Memory.widget("Memory"));
    sorted.set_sorter(table.sorter().as_ref());
    table.sort_by_column(Some(&cpu_column), gtk::SortType::Descending);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .has_frame(true)
        .child(&table)
        .build();
    let no_matches = gtk::Label::builder()
        .label("No matching processes. Try a different name or PID.")
        .wrap(true)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .visible(false)
        .css_classes(["dim-label"])
        .build();
    let process_view = gtk::Overlay::new();
    process_view.set_child(Some(&scroll));
    process_view.add_overlay(&no_matches);
    search.connect_search_changed({
        let no_matches = no_matches.clone();
        let selection = selection.clone();
        let store = store.clone();
        move |search| {
            no_matches.set_visible(no_matching_processes(
                search.text().as_str(),
                store.n_items(),
                selection.n_items(),
            ));
        }
    });

    let (cpu, cpu_frame) = Meter::new("CPU");
    let (memory, memory_frame) = Meter::new("Memory");
    let meters = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    meters.set_homogeneous(true);
    meters.append(&cpu_frame);
    meters.append(&memory_frame);

    let count = gtk::Label::new(Some("Loading processes…"));
    count.add_css_class("dim-label");
    count.set_halign(gtk::Align::Start);
    let message = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.append(&meters);
    content.append(&controls);
    content.append(&process_view);
    content.append(&count);
    content.append(&message);

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Task Manager")
        .titlebar(&gtk::HeaderBar::new())
        .default_width(820)
        .default_height(580)
        .css_classes(["task-manager"])
        .child(&content)
        .build();
    super::install_style(&window, true);
    search.set_key_capture_widget(Some(&window));
    let focus_search = gio::SimpleAction::new("focus-search", None);
    focus_search.connect_activate({
        let search = search.downgrade();
        move |_, _| {
            if let Some(search) = search.upgrade() {
                search.grab_focus();
            }
        }
    });
    window.add_action(&focus_search);
    app.set_accels_for_action("win.focus-search", &["<Control>f"]);

    selection.connect_selected_item_notify({
        let end = end.downgrade();
        move |selection| {
            if let Some(end) = end.upgrade() {
                end.set_sensitive(
                    selected_row(selection).is_some_and(|item| item.borrow::<Row>().can_end),
                );
            }
        }
    });
    selection.connect_items_changed({
        let count = count.clone();
        let no_matches = no_matches.clone();
        let search = search.downgrade();
        let store = store.clone();
        move |selection, _, _, _| {
            update_count(&count, selection.n_items());
            let query = search.upgrade().map(|search| search.text().to_string());
            no_matches.set_visible(query.is_some_and(|query| {
                no_matching_processes(&query, store.n_items(), selection.n_items())
            }));
        }
    });
    end.connect_clicked({
        let window = window.downgrade();
        let message = message.clone();
        let selection = selection.clone();
        move |_| {
            if let (Some(window), Some(item)) = (window.upgrade(), selected_row(&selection)) {
                confirm_end(&window, &message, &item.borrow::<Row>());
            }
        }
    });

    let window_ref = window.downgrade();
    glib::spawn_future_local(async move {
        let mut previous = None;
        while window_ref.upgrade().is_some() {
            let result = gio::spawn_blocking(move || Snapshot::read(previous.as_ref())).await;
            if window_ref.upgrade().is_none() {
                break;
            }
            previous = match result {
                Ok(Ok(snapshot)) => {
                    let cpu_text = snapshot.cpu.map_or_else(
                        || "Sampling…".to_owned(),
                        |value| format!("{:.0}%", value * 100.0),
                    );
                    cpu.update(&cpu_text, snapshot.cpu);
                    if let Some(usage) = &snapshot.memory {
                        memory.update(
                            &format!("{} / {}", memory_size(usage.used), memory_size(usage.total)),
                            Some(usage.used as f64 / usage.total as f64),
                        );
                    } else {
                        memory.update("Unavailable", None);
                    }
                    let rows: Vec<_> = snapshot
                        .processes
                        .values()
                        .map(|process| glib::BoxedAnyObject::new(Row::from(process)))
                        .collect();
                    replace_rows(&store, &selection, &rows);
                    update_count(&count, selection.n_items());
                    Some(snapshot)
                }
                _ => {
                    replace_rows(&store, &selection, &[]);
                    count.set_text("Could not read the process list.");
                    cpu.update("Unavailable", None);
                    memory.update("Unavailable", None);
                    None
                }
            };
            glib::timeout_future(Duration::from_secs(2)).await;
        }
    });
    window.present();
}

fn no_matching_processes(query: &str, total: u32, visible: u32) -> bool {
    !query.trim().is_empty() && total > 0 && visible == 0
}

fn update_count(label: &gtk::Label, count: u32) {
    label.set_text(&match count {
        0 => "0 processes shown".into(),
        1 => "1 process".into(),
        _ => format!("{count} processes"),
    });
}

fn confirm_end(window: &gtk::ApplicationWindow, message: &gtk::Label, row: &Row) {
    if !row.can_end {
        return;
    }
    let task = match EndTask::open(row.identity) {
        Ok(task) => task,
        Err(error) => {
            message.set_text(&format!("Could not end the task: {error}"));
            message.set_visible(true);
            return;
        }
    };
    let name = row.name.clone();
    let dialog = gtk::AlertDialog::builder()
        .message(format!("End “{name}” (PID {})?", row.identity.pid))
        .detail("Unsaved work in this process may be lost.")
        .buttons(["Cancel", "End Task"])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    let message = message.clone();
    dialog.choose(Some(window), gio::Cancellable::NONE, move |choice| {
        if matches!(choice, Ok(1)) {
            let result = match task.request_exit() {
                Ok(()) => format!("Asked “{name}” to exit."),
                Err(error) => format!("Could not end the task: {error}"),
            };
            message.set_text(&result);
            message.set_visible(true);
        }
    });
}

#[cfg(test)]
mod empty_state_tests {
    use super::no_matching_processes;

    #[test]
    fn distinguishes_no_matches_from_empty_or_unavailable_process_data() {
        assert!(no_matching_processes("browser", 15, 0));
        assert!(!no_matching_processes("", 15, 0));
        assert!(!no_matching_processes("   ", 15, 0));
        assert!(!no_matching_processes("browser", 0, 0));
        assert!(!no_matching_processes("browser", 15, 2));
    }
}
