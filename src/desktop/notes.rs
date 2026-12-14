use std::{
    cell::{Cell, RefCell},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use vte4::gtk::{self, gio, glib, prelude::*};

struct Note {
    path: PathBuf,
    title: String,
}

fn title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || "Untitled note".into(),
            |line| line.chars().take(100).collect(),
        )
}

fn load_notes(dir: &Path) -> io::Result<Vec<Note>> {
    let mut notes = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if !entry.file_type()?.is_file()
            || !name
                .to_str()
                .is_some_and(|name| name.starts_with("note-") && name.ends_with(".txt"))
        {
            continue;
        }
        let path = entry.path();
        let title = fs::read_to_string(&path)
            .map_or_else(|_| "Unreadable note".into(), |text| title(&text));
        notes.push((entry.metadata()?.modified()?, Note { path, title }));
    }
    notes.sort_unstable_by(|(a_time, a), (b_time, b)| (b_time, &b.path).cmp(&(a_time, &a.path)));
    Ok(notes.into_iter().map(|(_, note)| note).collect())
}

fn notes_dir() -> PathBuf {
    glib::user_data_dir().join("vantage").join("notes")
}

pub(super) fn launcher_titles() -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir(notes_dir()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !entry.file_type().ok()?.is_file() || !valid_id(&name) {
                return None;
            }
            let mut prefix = Vec::new();
            fs::File::open(entry.path())
                .ok()?
                .take(4096)
                .read_to_end(&mut prefix)
                .ok()?;
            Some((name, title(&String::from_utf8_lossy(&prefix))))
        })
        .collect()
}

fn valid_id(name: &str) -> bool {
    name.strip_prefix("note-")
        .and_then(|name| name.strip_suffix(".txt"))
        .is_some_and(|id| {
            !id.is_empty()
                && id.len() <= 96
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn write_note(path: &Path, text: &str) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing note directory"))?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

pub(super) fn run(note: Option<&str>) -> glib::ExitCode {
    let app = gtk::Application::new(
        Some("org.vantage.Notes"),
        gio::ApplicationFlags::HANDLES_COMMAND_LINE,
    );
    app.connect_command_line(|app, command| {
        let arguments = command.arguments();
        let note = arguments
            .get(1)
            .and_then(|id| id.to_str())
            .filter(|id| valid_id(id));
        let window = app.active_window().unwrap_or_else(|| show(app).upcast());
        if let Some(note) = note {
            let _ = gtk::prelude::WidgetExt::activate_action(
                &window,
                "win.open-note",
                Some(&note.to_variant()),
            );
        }
        window.present();
        glib::ExitCode::SUCCESS
    });
    if let Some(note) = note {
        app.run_with_args(&["vantage-notes", note])
    } else {
        app.run_with_args(&["vantage-notes"])
    }
}

struct Notebook {
    dir: PathBuf,
    _lock: Option<fs::File>,
    notes: RefCell<Vec<Note>>,
    active: Cell<Option<usize>>,
    loading: Cell<bool>,
    dirty: Cell<bool>,
    save_timer: RefCell<Option<glib::SourceId>>,
    list: gtk::ListBox,
    editor: gtk::TextView,
    empty_editor: gtk::Label,
    status: gtk::Label,
    export: gtk::Button,
    delete: gtk::Button,
}

impl Notebook {
    fn append_row(&self, title: &str) -> gtk::ListBoxRow {
        let label = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .margin_start(12)
            .margin_end(12)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&label));
        self.list.append(&row);
        row
    }

    fn message(&self, text: &str, error: bool) {
        self.status.set_label(text);
        if error {
            self.status.add_css_class("error");
        } else {
            self.status.remove_css_class("error");
        }
        self.status.set_visible(!text.is_empty());
    }

    fn open(&self, index: usize) -> io::Result<()> {
        if self.active.get() == Some(index) {
            return Ok(());
        }
        self.save()?;
        let text = fs::read_to_string(&self.notes.borrow()[index].path)?;
        self.loading.set(true);
        self.active.set(Some(index));
        self.editor.buffer().set_text(&text);
        self.loading.set(false);
        self.editor.set_editable(true);
        self.editor.set_focusable(true);
        self.empty_editor.set_visible(false);
        self.export.set_sensitive(true);
        self.delete.set_sensitive(true);
        self.message("", false);
        Ok(())
    }

    fn trash_active(&self, expected: &Path) -> io::Result<()> {
        let Some(index) = self.active.get() else {
            return Ok(());
        };
        if self.notes.borrow()[index].path != expected {
            return Err(io::Error::other("The selected note changed."));
        }
        self.save()?;
        // Never fall back to permanent deletion if Trash is unavailable.
        gio::File::for_path(expected)
            .trash(gio::Cancellable::NONE)
            .map_err(io::Error::other)?;
        self.active.set(None);
        self.loading.set(true);
        self.editor.buffer().set_text("");
        self.loading.set(false);
        self.editor.set_editable(false);
        self.editor.set_focusable(false);
        self.empty_editor.set_visible(true);
        self.export.set_sensitive(false);
        self.delete.set_sensitive(false);
        self.notes.borrow_mut().remove(index);
        if let Some(row) = self.list.row_at_index(index as i32) {
            self.list.remove(&row);
        }
        self.message(
            "Note moved to Trash. Restore it in Files and reopen Notes.",
            false,
        );
        Ok(())
    }

    fn create(&self) -> io::Result<()> {
        self.save()?;
        let (_, path) = tempfile::Builder::new()
            .prefix("note-")
            .suffix(".txt")
            .tempfile_in(&self.dir)?
            .keep()?;
        let index = self.notes.borrow().len();
        self.notes.borrow_mut().push(Note {
            path,
            title: title(""),
        });
        let row = self.append_row("Untitled note");
        self.open(index)?;
        self.list.select_row(Some(&row));
        self.editor.grab_focus();
        Ok(())
    }

    fn text(&self) -> glib::GString {
        let buffer = self.editor.buffer();
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), true)
    }

    fn save(&self) -> io::Result<()> {
        if let Some(timer) = self.save_timer.borrow_mut().take() {
            timer.remove();
        }
        let Some(index) = self.active.get().filter(|_| self.dirty.get()) else {
            return Ok(());
        };
        let text = self.text();
        let new_title = title(&text);
        {
            let mut notes = self.notes.borrow_mut();
            let note = &mut notes[index];
            write_note(&note.path, &text)?;
            note.title.clone_from(&new_title);
        }
        if let Some(row) = self.list.row_at_index(index as i32) {
            if let Some(label) = row.child().and_downcast::<gtk::Label>() {
                label.set_label(&new_title);
            }
            row.changed();
        }
        self.dirty.set(false);
        self.message("Saved", false);
        Ok(())
    }

    fn schedule_save(self: &Rc<Self>) {
        if self.loading.get() || self.active.get().is_none() {
            return;
        }
        self.dirty.set(true);
        self.message("Saving…", false);
        if let Some(previous) = self.save_timer.borrow_mut().take() {
            previous.remove();
        }
        let book = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if let Some(book) = book.upgrade() {
                book.save_timer.borrow_mut().take();
                if let Err(error) = book.save() {
                    book.message(&format!("Could not save this note. {error}"), true);
                }
            }
        });
        self.save_timer.replace(Some(timer));
    }
}

fn notes_empty_message(query: &str) -> &'static str {
    if query.trim().is_empty() {
        "No notes yet. Create one to get started."
    } else {
        "No notes match your search."
    }
}

fn show(app: &gtk::Application) -> gtk::ApplicationWindow {
    let new_note = gtk::Button::with_label("New note");
    let export = gtk::Button::with_label("Export text");
    export.set_sensitive(false);
    let delete = gtk::Button::with_label("Delete");
    delete.set_sensitive(false);
    delete.set_tooltip_text(Some("Move the current note to Trash"));
    let heading = gtk::HeaderBar::new();
    heading.pack_start(&new_note);
    heading.pack_end(&delete);
    heading.pack_end(&export);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search notes")
        .build();
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    let empty = gtk::Label::new(Some(notes_empty_message("")));
    empty.add_css_class("dim-label");
    empty.set_wrap(true);
    empty.set_max_width_chars(22);
    empty.set_justify(gtk::Justification::Center);
    empty.set_margin_start(12);
    empty.set_margin_end(12);
    list.set_placeholder(Some(&empty));
    let note_scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    let navigation = gtk::Box::new(gtk::Orientation::Vertical, 10);
    navigation.set_width_request(200);
    navigation.add_css_class("settings-navigation");
    navigation.append(&search);
    navigation.append(&note_scroll);
    let editor = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .editable(false)
        .focusable(false)
        .left_margin(18)
        .right_margin(18)
        .top_margin(18)
        .bottom_margin(18)
        .build();
    editor.update_property(&[gtk::accessible::Property::Label("Note text")]);
    let paper = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .child(&editor)
        .build();
    let empty_editor = gtk::Label::builder()
        .label("Select a note on the left, or press Ctrl+N to create one.")
        .wrap(true)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .margin_start(22)
        .margin_end(22)
        .css_classes(["dim-label"])
        .build();
    empty_editor.set_can_target(false);
    let editor_overlay = gtk::Overlay::new();
    editor_overlay.set_child(Some(&paper));
    editor_overlay.add_overlay(&empty_editor);
    let status = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .margin_start(16)
        .margin_end(16)
        .margin_bottom(8)
        .visible(false)
        .build();
    let writing = gtk::Box::new(gtk::Orientation::Vertical, 0);
    writing.append(&editor_overlay);
    writing.append(&status);
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&navigation);
    body.append(&writing);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Notes")
        .titlebar(&heading)
        .default_width(740)
        .default_height(535)
        .child(&body)
        .build();
    super::install_style(&window, false);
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
    let dir = notes_dir();
    let notes = (|| -> io::Result<_> {
        fs::create_dir_all(&dir)?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("notebook.lock"))?;
        lock.try_lock().map_err(io::Error::from)?;
        Ok((lock, load_notes(&dir)?))
    })();
    let (lock, notes) = match notes {
        Ok((lock, notes)) => (Some(lock), Ok(notes)),
        Err(error) => (None, Err(error)),
    };
    let book = Rc::new(Notebook {
        dir,
        _lock: lock,
        notes: RefCell::new(Vec::new()),
        active: Cell::new(None),
        loading: Cell::new(false),
        dirty: Cell::new(false),
        save_timer: RefCell::new(None),
        list,
        editor,
        empty_editor,
        status,
        export,
        delete,
    });
    match notes {
        Ok(notes) => {
            for note in &notes {
                book.append_row(&note.title);
            }
            book.notes.replace(notes);
        }
        Err(error) => {
            book.message(&format!("Could not open your notes. {error}"), true);
            new_note.set_sensitive(false);
        }
    }
    book.list.connect_row_selected({
        let book = Rc::downgrade(&book);
        move |list, row| {
            let Some(book) = book.upgrade() else { return };
            if let Some(row) = row
                && let Err(error) = book.open(row.index() as usize)
            {
                book.message(&format!("Could not switch notes. {error}"), true);
                if let Some(index) = book.active.get() {
                    list.select_row(list.row_at_index(index as i32).as_ref());
                }
            }
        }
    });
    book.list.set_filter_func({
        let search = search.downgrade();
        move |row| {
            let query = search
                .upgrade()
                .map_or_else(String::new, |search| search.text().to_lowercase());
            row.child()
                .and_downcast::<gtk::Label>()
                .is_some_and(|label| label.label().to_lowercase().contains(query.trim()))
        }
    });
    search.connect_changed({
        let list = book.list.downgrade();
        let empty = empty.downgrade();
        move |search| {
            if let Some(empty) = empty.upgrade() {
                empty.set_text(notes_empty_message(search.text().as_str()));
            }
            if let Some(list) = list.upgrade() {
                list.invalidate_filter();
            }
        }
    });
    new_note.connect_clicked({
        let book = Rc::downgrade(&book);
        let search = search.downgrade();
        move |_| {
            let Some(book) = book.upgrade() else { return };
            if let Some(search) = search.upgrade() {
                search.set_text("");
            }
            if let Err(error) = book.create() {
                book.message(&format!("Could not create a note. {error}"), true);
            }
        }
    });
    let create = gio::SimpleAction::new("new-note", None);
    create.connect_activate({
        let new_note = new_note.downgrade();
        move |_, _| {
            if let Some(button) = new_note.upgrade().filter(|button| button.is_sensitive()) {
                button.emit_clicked();
            }
        }
    });
    window.add_action(&create);
    let open = gio::SimpleAction::new("open-note", Some(glib::VariantTy::STRING));
    open.connect_activate({
        let book = Rc::downgrade(&book);
        let search = search.downgrade();
        move |_, value| {
            let (Some(book), Some(id)) = (book.upgrade(), value.and_then(glib::Variant::str))
            else {
                return;
            };
            let index =
                book.notes.borrow().iter().position(|note| {
                    note.path.file_name().and_then(|name| name.to_str()) == Some(id)
                });
            if let Some(index) = index {
                if let Some(search) = search.upgrade() {
                    search.set_text("");
                }
                book.list
                    .select_row(book.list.row_at_index(index as i32).as_ref());
                book.editor.grab_focus();
            } else {
                book.message("This note is no longer available.", true);
            }
        }
    });
    window.add_action(&open);
    app.set_accels_for_action("win.new-note", &["<Control>n"]);
    book.editor.buffer().connect_changed({
        let book = Rc::downgrade(&book);
        move |_| {
            if let Some(book) = book.upgrade() {
                book.schedule_save();
            }
        }
    });
    book.delete.connect_clicked({
        let window = window.downgrade();
        let book = Rc::downgrade(&book);
        move |_| {
            let (Some(window), Some(notebook)) = (window.upgrade(), book.upgrade()) else {
                return;
            };
            let Some(index) = notebook.active.get() else {
                return;
            };
            let path = notebook.notes.borrow()[index].path.clone();
            let dialog = gtk::AlertDialog::builder()
                .message(format!("Move “{}” to Trash?", title(&notebook.text())))
                .detail("You can restore this note from Trash in Files.")
                .buttons(["Cancel", "Move to Trash"])
                .cancel_button(0)
                .default_button(0)
                .modal(true)
                .build();
            let book = book.clone();
            dialog.choose(Some(&window), gio::Cancellable::NONE, move |choice| {
                if matches!(choice, Ok(1))
                    && let Some(book) = book.upgrade()
                    && let Err(error) = book.trash_active(&path)
                {
                    book.message(&format!("Could not move this note to Trash. {error}"), true);
                }
            });
        }
    });
    book.export.connect_clicked({
        let window = window.downgrade();
        let book = Rc::downgrade(&book);
        move |_| {
            let (Some(window), Some(book)) = (window.upgrade(), book.upgrade()) else {
                return;
            };
            let text = book.text();
            let dialog = gtk::FileDialog::builder()
                .title("Export note as text")
                .initial_name("Note.txt")
                .build();
            let book = Rc::downgrade(&book);
            dialog.save(Some(&window), gio::Cancellable::NONE, move |result| {
                let Some(book) = book.upgrade() else { return };
                match result {
                    Ok(file) => {
                        let result = file.replace_contents(
                            text.as_bytes(),
                            None,
                            false,
                            gio::FileCreateFlags::PRIVATE,
                            gio::Cancellable::NONE,
                        );
                        match result {
                            Ok(_) => book.message("Exported", false),
                            Err(error) => {
                                book.message(&format!("Could not export this note. {error}"), true)
                            }
                        }
                    }
                    Err(error) if !error.matches(gtk::DialogError::Dismissed) => {
                        book.message(&format!("Could not open the export dialog. {error}"), true);
                    }
                    Err(_) => (),
                }
            });
        }
    });
    book.list.select_row(book.list.row_at_index(0).as_ref());
    window.connect_close_request(move |_| match book.save() {
        Ok(()) => glib::Propagation::Proceed,
        Err(error) => {
            book.message(&format!("Could not save this note. {error}"), true);
            glib::Propagation::Stop
        }
    });
    window
}

#[cfg(test)]
#[test]
fn notes_empty_state_explains_search_and_first_use() {
    assert_eq!(
        notes_empty_message(""),
        "No notes yet. Create one to get started."
    );
    assert_eq!(
        notes_empty_message("  "),
        "No notes yet. Create one to get started."
    );
    assert_eq!(
        notes_empty_message("project"),
        "No notes match your search."
    );
}

#[cfg(test)]
#[test]
fn notes_keep_their_text_and_title_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note-example.txt");
    let text = "\nA note about Contours\n\nKeep these lines.\n";
    write_note(&path, text).unwrap();
    let notes = load_notes(dir.path()).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "A note about Contours");
    assert_eq!(fs::read_to_string(&notes[0].path).unwrap(), text);
}
