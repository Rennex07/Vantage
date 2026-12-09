use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    rc::Rc,
    time::{Duration, Instant},
};

use serde_json::Value;
use vte4::gtk::{self, gio, glib, prelude::*};

use super::widgets::{self, Row};
use crate::desktop::Tool;

#[derive(Debug, PartialEq)]
struct Sink {
    name: String,
    description: String,
    volume: f64,
    muted: bool,
}

struct Sound {
    output_row: Row,
    volume_row: Row,
    mute_row: Row,
    outputs: gtk::DropDown,
    volume: gtk::Scale,
    mute: gtk::Switch,
    sinks: RefCell<Vec<Sink>>,
    updating: Cell<bool>,
    loading: Cell<bool>,
    stale: Cell<bool>,
    change: RefCell<Option<glib::SourceId>>,
    touched: Cell<Option<Instant>>,
}

pub(super) fn page() -> gtk::Box {
    let content = widgets::page("Sound");
    let output = widgets::group(&content, Some("Output"));
    let output_row = widgets::row(&output, "Output device", None);
    let outputs = gtk::DropDown::from_strings(&[]);
    outputs.set_valign(gtk::Align::Center);
    output_row.label_control(&outputs);
    output_row.add(&outputs);
    let volume_row = widgets::row(&output, "Volume", None);
    volume_row.expand_control();
    let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    volume.set_draw_value(true);
    volume.set_value_pos(gtk::PositionType::Right);
    volume.set_hexpand(true);
    volume.set_format_value_func(|_, percent| format!("{percent:.0}%"));
    volume_row.label_control(&volume);
    volume_row.add(&volume);
    let (mute_row, mute) = widgets::switch_row(&output, "Mute", None, false, |_| Ok(()));

    let advanced = widgets::group(&content, None);
    let mixer = widgets::row(
        &advanced,
        "Advanced mixer",
        Some("Per-app volume, inputs and device profiles."),
    );
    let open_mixer = widgets::button("Open");
    mixer.add(&open_mixer);
    open_mixer.connect_clicked({
        let status = mixer.status.clone();
        move |_| {
            let opened = std::env::var_os("WAYLAND_DISPLAY")
                .ok_or_else(|| std::io::Error::other("no display"))
                .and_then(|socket| Tool::Mixer.open(&socket));
            match opened {
                Ok(()) => status.clear(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    status.error(Some("The advanced mixer needs the pavucontrol package."))
                }
                Err(_) => status.error(Some("Could not open the advanced mixer.")),
            }
        }
    });

    let panel = Rc::new(Sound {
        output_row,
        volume_row,
        mute_row,
        outputs,
        volume,
        mute,
        sinks: RefCell::default(),
        updating: Cell::new(false),
        loading: Cell::new(false),
        stale: Cell::new(false),
        change: RefCell::default(),
        touched: Cell::new(None),
    });
    panel.enable_controls(false);
    panel.output_row.status.pending("Checking audio outputs…");
    panel.outputs.connect_selected_notify({
        let panel = Rc::downgrade(&panel);
        move |_| {
            if let Some(panel) = panel.upgrade()
                && !panel.updating.get()
                && let Some(name) = panel.sink_name()
            {
                panel.cancel_volume_change();
                panel.run(vec!["set-default-sink".into(), name], 0);
            }
        }
    });
    panel.mute.connect_active_notify({
        let panel = Rc::downgrade(&panel);
        move |mute| {
            if let Some(panel) = panel.upgrade()
                && !panel.updating.get()
                && let Some(name) = panel.sink_name()
            {
                panel.touched.set(Some(Instant::now()));
                let value = u8::from(mute.is_active()).to_string();
                panel.run(vec!["set-sink-mute".into(), name, value], 2);
            }
        }
    });
    panel.volume.connect_value_changed({
        let panel = Rc::downgrade(&panel);
        move |_| {
            if let Some(panel) = panel.upgrade()
                && !panel.updating.get()
            {
                panel.touched.set(Some(Instant::now()));
                panel.schedule_volume_change();
            }
        }
    });
    panel.refresh();
    subscribe(&content, Rc::downgrade(&panel));
    let alive = content.downgrade();
    let weak = Rc::downgrade(&panel);
    // A slow poll backs up the event stream if it stops.
    glib::timeout_add_local(Duration::from_secs(5), move || {
        let (Some(content), Some(panel)) = (alive.upgrade(), weak.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        if content.is_mapped() {
            panel.refresh();
        }
        glib::ControlFlow::Continue
    });
    super::keep_alive(&content, panel);
    content
}

/// Follows PipeWire's PulseAudio events so outside volume and device changes show here.
fn subscribe(content: &gtk::Box, panel: std::rc::Weak<Sound>) {
    // pactl buffers its output when writing to a pipe; stdbuf makes each event arrive at once.
    let command = ["stdbuf", "-oL", "pactl", "subscribe"].map(OsStr::new);
    let Ok(process) = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    ) else {
        return;
    };
    let Some(stdout) = process.stdout_pipe() else {
        return;
    };
    content.connect_destroy({
        let process = process.clone();
        move |_| process.force_exit()
    });
    let lines = gio::DataInputStream::new(&stdout);
    glib::spawn_future_local(async move {
        while let Ok(Some(line)) = lines.read_line_utf8_future(glib::Priority::DEFAULT).await {
            let Some(panel) = panel.upgrade() else {
                break;
            };
            if line.contains("sink") || line.contains("server") {
                panel.refresh();
            }
        }
        process.force_exit();
    });
}

impl Sound {
    fn sink_name(&self) -> Option<String> {
        self.sinks
            .borrow()
            .get(self.outputs.selected() as usize)
            .map(|sink| sink.name.clone())
    }

    fn enable_controls(&self, enabled: bool) {
        self.outputs.set_sensitive(enabled);
        self.volume.set_sensitive(enabled);
        self.mute.set_sensitive(enabled);
    }

    fn cancel_volume_change(&self) {
        if let Some(previous) = self.change.borrow_mut().take() {
            previous.remove();
        }
    }

    fn schedule_volume_change(self: &Rc<Self>) {
        self.cancel_volume_change();
        let Some(name) = self.sink_name() else { return };
        let command = vec![
            "set-sink-volume".into(),
            name,
            format!("{:.0}%", self.volume.value()),
        ];
        let panel = Rc::downgrade(self);
        let update = glib::timeout_add_local_once(Duration::from_millis(80), move || {
            if let Some(panel) = panel.upgrade() {
                panel.change.borrow_mut().take();
                panel.run(command, 1);
            }
        });
        self.change.replace(Some(update));
    }

    fn user_active(&self) -> bool {
        self.change.borrow().is_some()
            || self
                .touched
                .get()
                .is_some_and(|time| time.elapsed() < Duration::from_millis(700))
    }

    fn refresh(self: &Rc<Self>) {
        if self.loading.replace(true) {
            self.stale.set(true);
            return;
        }
        let panel = self.clone();
        glib::spawn_future_local(async move {
            loop {
                panel.stale.set(false);
                let result = read_sinks().await;
                panel.show(result);
                if !panel.stale.get() {
                    break;
                }
            }
            panel.loading.set(false);
        });
    }

    fn show(&self, result: Result<(Vec<Sink>, Option<usize>), String>) {
        let (sinks, selected) = match result {
            Ok(result) => result,
            Err(reason) => {
                self.enable_controls(false);
                self.output_row.status.error(Some(&reason));
                return;
            }
        };
        self.updating.set(true);
        if sinks.is_empty() {
            self.output_row
                .status
                .error(Some("No audio output is available."));
        } else if selected.is_none() {
            self.output_row
                .status
                .pending("The default output isn't listed. Choose an output.");
        } else {
            self.output_row.status.clear();
        }
        let names_changed = {
            let current = self.sinks.borrow();
            current.len() != sinks.len()
                || current
                    .iter()
                    .zip(&sinks)
                    .any(|(old, new)| old.name != new.name || old.description != new.description)
        };
        if names_changed {
            let names: Vec<_> = sinks.iter().map(|sink| sink.description.as_str()).collect();
            self.outputs.set_model(Some(&gtk::StringList::new(&names)));
        }
        let index = selected.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32);
        if self.outputs.selected() != index {
            self.outputs.set_selected(index);
        }
        if let Some(sink) = selected.and_then(|index| sinks.get(index))
            && !self.user_active()
        {
            if (self.volume.value() - sink.volume).abs() >= 1.0 {
                self.volume.set_value(sink.volume);
            }
            self.mute.set_active(sink.muted);
        }
        self.outputs.set_sensitive(!sinks.is_empty());
        self.volume.set_sensitive(selected.is_some());
        self.mute.set_sensitive(selected.is_some());
        self.sinks.replace(sinks);
        self.updating.set(false);
    }

    /// Runs one pactl change; `target` picks the row that shows its failure.
    fn run(self: &Rc<Self>, args: Vec<String>, target: u8) {
        let row = match target {
            0 => self.output_row.clone(),
            1 => self.volume_row.clone(),
            _ => self.mute_row.clone(),
        };
        if target == 0 {
            row.status.pending("Switching output…");
        }
        let panel = self.clone();
        glib::spawn_future_local(async move {
            let result = pactl(&args.iter().map(String::as_str).collect::<Vec<_>>()).await;
            match result {
                Ok(_) => row.status.clear(),
                Err(reason) => row.status.error(Some(&reason)),
            }
            panel.refresh();
        });
    }
}

async fn pactl(args: &[&str]) -> Result<String, String> {
    let command: Vec<_> = ["pactl", "-f", "json", "--"]
        .iter()
        .copied()
        .chain(args.iter().copied())
        .map(OsStr::new)
        .collect();
    let process = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|_| "Audio controls need the pulseaudio-utils package.".to_owned())?;
    let (out, err) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|_| "The audio service did not respond.".to_owned())?;
    if !process.is_successful() {
        let detail = err.as_deref().map(str::trim).unwrap_or_default();
        return Err(audio_failure(detail));
    }
    Ok(out.unwrap_or_default().into())
}

fn audio_failure(detail: &str) -> String {
    if detail.contains("Connection refused") || detail.contains("Connection failure") {
        "The audio service isn't running.".into()
    } else if detail.contains("No such entity") {
        "That audio device is no longer available.".into()
    } else {
        "The audio service did not accept the change.".into()
    }
}

fn parse_sinks(data: &str, preferred: &str) -> Result<(Vec<Sink>, Option<usize>), String> {
    let data: Vec<Value> =
        serde_json::from_str(data).map_err(|_| "The audio service sent unreadable data.")?;
    let sinks: Vec<_> = data
        .iter()
        .filter_map(|sink| {
            let name = sink.get("name")?.as_str()?;
            let description = sink
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or(name);
            let volume = sink
                .get("volume")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|channels| channels.values())
                .filter_map(|channel| {
                    channel
                        .get("value_percent")?
                        .as_str()?
                        .trim_end_matches('%')
                        .parse::<u32>()
                        .ok()
                })
                .max()
                .unwrap_or(0);
            Some(Sink {
                name: name.into(),
                description: description.into(),
                volume: f64::from(volume.min(100)),
                muted: sink
                    .get("mute")
                    .and_then(Value::as_bool)
                    .unwrap_or_default(),
            })
        })
        .collect();
    let selected = sinks.iter().position(|sink| sink.name == preferred);
    Ok((sinks, selected))
}

async fn read_sinks() -> Result<(Vec<Sink>, Option<usize>), String> {
    // The default name is plain text even with the JSON output option.
    let preferred = pactl(&["get-default-sink"]).await?;
    let data = pactl(&["list", "sinks"]).await?;
    parse_sinks(&data, preferred.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sink_is_matched_by_name_without_guessing() {
        let data = r#"[
            {"name":"a","description":"Speakers","mute":false,
             "volume":{"front-left":{"value_percent":"40%"},"front-right":{"value_percent":"45%"}}},
            {"name":"b","description":"Headphones","mute":true,"volume":{}}
        ]"#;
        let (sinks, selected) = parse_sinks(data, "b").unwrap();
        assert_eq!(selected, Some(1));
        assert_eq!(sinks[0].volume, 45.0);
        assert!(sinks[1].muted);
        assert_eq!(parse_sinks(data, "missing").unwrap().1, None);
        assert!(parse_sinks("not json", "a").is_err());
    }

    #[test]
    fn audio_errors_are_explained() {
        assert_eq!(
            audio_failure("Connection failure: Connection refused"),
            "The audio service isn't running."
        );
        assert_eq!(
            audio_failure("Failure: No such entity"),
            "That audio device is no longer available."
        );
    }
}
