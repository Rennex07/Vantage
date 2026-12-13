use std::{cell::Cell, rc::Rc};

use vte4::gtk::{self, glib, prelude::*};

use super::{follow_appearance, label, save_appearance, thumbnails, widgets};
use crate::preferences::{self, Aod, AodTiming, Appearance, LockClock, LockClockPlacement};

const AOD: [Aod; 3] = [Aod::Off, Aod::Classic, Aod::Wallpaper];
const AOD_LABELS: [&str; 3] = ["Off", "Clock only", "Full-screen wallpaper"];

fn index_of<T: PartialEq>(items: &[T], value: &T) -> u32 {
    items.iter().position(|item| item == value).unwrap_or(0) as u32
}

pub(super) fn page(parent: &gtk::ApplicationWindow) -> gtk::Box {
    install_preview_style(parent);
    let content = widgets::page("Lock Screen");
    let current = preferences::appearance();

    let clock = widgets::group(&content, Some("Clock"));
    let (_, face) = widgets::dropdown_row(
        &clock,
        "Clock face",
        None,
        &LockClock::LABELS,
        index_of(&LockClock::ALL, &current.lock_clock),
        |index| {
            let Some(&style) = LockClock::ALL.get(index as usize) else {
                return Ok(());
            };
            save_appearance(|appearance| appearance.lock_clock = style)
        },
    );
    let (_, placement) = widgets::dropdown_row(
        &clock,
        "Clock position",
        None,
        &LockClockPlacement::LABELS,
        index_of(&LockClockPlacement::ALL, &current.lock_clock_placement),
        |index| {
            let Some(&choice) = LockClockPlacement::ALL.get(index as usize) else {
                return Ok(());
            };
            save_appearance(|appearance| appearance.lock_clock_placement = choice)
        },
    );
    let (_, date) = widgets::switch_row(&clock, "Show date", None, current.lock_date, |active| {
        save_appearance(|appearance| appearance.lock_date = active)
    });
    let (_, battery) = widgets::switch_row(
        &clock,
        "Battery pill",
        Some("On the lock screen and always-on display."),
        current.lock_battery,
        |active| save_appearance(|appearance| appearance.lock_battery = active),
    );

    let ambient = widgets::group(&content, Some("Always-on display"));
    let (_, aod) = widgets::dropdown_row(
        &ambient,
        "After the screen dims",
        Some("Choose what stays visible on the locked screen."),
        &AOD_LABELS,
        index_of(&AOD, &current.aod),
        |index| {
            let choice = AOD[(index as usize).min(2)];
            save_appearance(|appearance| appearance.aod = choice)
        },
    );
    let (pixel_row, pixel_shift) = widgets::switch_row(
        &ambient,
        "Protect OLED screens",
        Some(
            "Alternates which pixels draw the clock and date to spread wear. It can't prevent all burn-in.",
        ),
        current.aod_pixel_shift,
        |active| save_appearance(|appearance| appearance.aod_pixel_shift = active),
    );
    let preview_row = widgets::row(
        &ambient,
        "Preview",
        Some("Shows a sample of the always-on display."),
    );
    for (title, wallpaper) in [("Clock only", false), ("Full-screen wallpaper", true)] {
        let button = widgets::button(title);
        let parent = parent.downgrade();
        button.connect_clicked(move |_| {
            if let Some(parent) = parent.upgrade() {
                preview(&parent, wallpaper);
            }
        });
        preview_row.add(&button);
    }
    let timing = ambient_timing(&content, current.aod_timing);

    follow_appearance(&content, {
        let (face, placement, date, battery, aod, pixel_shift, pixel_row) = (
            face.downgrade(),
            placement.downgrade(),
            date.downgrade(),
            battery.downgrade(),
            aod.downgrade(),
            pixel_shift.downgrade(),
            pixel_row.row.downgrade(),
        );
        move |appearance| {
            let (
                Some(face),
                Some(placement),
                Some(date),
                Some(battery),
                Some(aod),
                Some(pixel_shift),
                Some(pixel_row),
            ) = (
                face.upgrade(),
                placement.upgrade(),
                date.upgrade(),
                battery.upgrade(),
                aod.upgrade(),
                pixel_shift.upgrade(),
                pixel_row.upgrade(),
            )
            else {
                return;
            };
            face.set_selected(index_of(&LockClock::ALL, &appearance.lock_clock));
            placement.set_selected(index_of(
                &LockClockPlacement::ALL,
                &appearance.lock_clock_placement,
            ));
            date.set_active(appearance.lock_date);
            battery.set_active(appearance.lock_battery);
            aod.set_selected(index_of(&AOD, &appearance.aod));
            pixel_shift.set_active(appearance.aod_pixel_shift);
            pixel_row.set_sensitive(appearance.aod != Aod::Off);
            timing(appearance);
        }
    });
    content
}

fn ambient_timing(content: &gtk::Box, current: AodTiming) -> impl Fn(Appearance) + 'static {
    let list = widgets::group(content, Some("Always-on timing"));
    let seconds = Rc::new(Cell::new(current.glance_seconds.unwrap_or(30)));
    let hours = Rc::new(Cell::new(current.hours.unwrap_or((7, 23))));
    let (_, timed) = widgets::switch_row(
        &list,
        "Turn off after a glance",
        Some("Blanks the always-on display a short time after it appears."),
        current.glance_seconds.is_some(),
        {
            let seconds = seconds.clone();
            move |active| {
                let value = active.then(|| seconds.get());
                save_appearance(|appearance| appearance.aod_timing.glance_seconds = value)
            }
        },
    );
    let duration_row = widgets::row(&list, "Glance length", Some("In seconds."));
    let duration = gtk::SpinButton::with_range(5.0, 300.0, 5.0);
    duration.set_valign(gtk::Align::Center);
    duration.set_value(f64::from(seconds.get()));
    duration_row.label_control(&duration);
    duration_row.add(&duration);
    duration.connect_value_changed({
        let (seconds, status) = (seconds.clone(), duration_row.status.clone());
        move |control| {
            let value = control.value_as_int().clamp(5, 300) as u16;
            seconds.set(value);
            let result = save_appearance(|appearance| {
                if appearance.aod_timing.glance_seconds.is_some() {
                    appearance.aod_timing.glance_seconds = Some(value);
                }
            });
            status.error(result.err().as_deref());
        }
    });
    timed
        .bind_property("active", &duration_row.row, "sensitive")
        .sync_create()
        .build();

    let (_, scheduled) = widgets::switch_row(
        &list,
        "Only during set hours",
        Some("Outside these hours the always-on display stays off. The hours can cross midnight."),
        current.hours.is_some(),
        {
            let hours = hours.clone();
            move |active| {
                let value = active.then(|| hours.get());
                save_appearance(|appearance| appearance.aod_timing.hours = value)
            }
        },
    );
    let mut controls = Vec::new();
    for start in [true, false] {
        let hours = hours.clone();
        let (initial_start, initial_end) = hours.get();
        let (row, choice) = widgets::hour_row(
            &list,
            if start { "From" } else { "Until" },
            if start { initial_start } else { initial_end },
            move |hour| {
                let (from, until) = hours.get();
                let next = if start { (hour, until) } else { (from, hour) };
                if next.0 == next.1 {
                    return Err("Choose different start and end hours.".into());
                }
                hours.set(next);
                save_appearance(|appearance| {
                    if appearance.aod_timing.hours.is_some() {
                        appearance.aod_timing.hours = Some(next);
                    }
                })
            },
        );
        scheduled
            .bind_property("active", &row.row, "sensitive")
            .sync_create()
            .build();
        controls.push(choice.downgrade());
    }
    let (timed, duration, scheduled) = (
        timed.downgrade(),
        duration.downgrade(),
        scheduled.downgrade(),
    );
    move |appearance| {
        let (Some(timed), Some(duration), Some(scheduled)) =
            (timed.upgrade(), duration.upgrade(), scheduled.upgrade())
        else {
            return;
        };
        let timing = appearance.aod_timing;
        timed.set_active(timing.glance_seconds.is_some());
        if let Some(value) = timing.glance_seconds {
            seconds.set(value);
            if duration.value_as_int() != i32::from(value) {
                duration.set_value(f64::from(value));
            }
        }
        scheduled.set_active(timing.hours.is_some());
        if let Some((from, until)) = timing.hours {
            hours.set((from, until));
            for (control, hour) in controls.iter().zip([from, until]) {
                if let Some(control) = control.upgrade() {
                    control.set_selected(u32::from(hour));
                }
            }
        }
    }
}

fn preview(parent: &gtk::ApplicationWindow, wallpaper: bool) {
    let window = gtk::Window::builder()
        .title(if wallpaper {
            "Full-screen wallpaper preview"
        } else {
            "Clock only preview"
        })
        .transient_for(parent)
        .modal(true)
        .default_width(760)
        .default_height(540)
        .build();
    window.add_css_class("aod-preview");
    let appearance = preferences::appearance();
    let scene = gtk::Overlay::new();
    let mut scrim = None;
    if wallpaper {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Cover);
        thumbnails::load(
            &picture,
            appearance.lock_wallpaper,
            appearance.theme.mode,
            1280,
        );
        scene.set_child(Some(&picture));
        let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shade.add_css_class("aod-scrim");
        scene.add_overlay(&shade);
        scrim = Some(shade);
    }
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 16);
    layout.set_margin_top(24);
    layout.set_margin_bottom(24);
    layout.set_margin_start(24);
    layout.set_margin_end(24);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let caption = label("Always-on display preview");
    caption.add_css_class("aod-caption");
    caption.set_hexpand(true);
    top.append(&caption);
    let close = gtk::Button::with_label("Close");
    close.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        }
    });
    top.append(&close);
    layout.append(&top);
    let center = gtk::Box::new(gtk::Orientation::Vertical, 6);
    center.set_valign(gtk::Align::Center);
    center.set_vexpand(true);
    let clock = gtk::Label::new(Some("10:08"));
    clock.add_css_class("aod-clock");
    match appearance.lock_clock {
        LockClock::Classic => clock.add_css_class("aod-clock-classic"),
        LockClock::Compact => clock.add_css_class("aod-clock-compact"),
        LockClock::Contours => (),
    }
    let date = gtk::Label::new(Some("Tuesday, September 17"));
    date.add_css_class("aod-date");
    center.append(&clock);
    let details = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    details.set_halign(gtk::Align::Center);
    if appearance.lock_date {
        details.append(&date);
    }
    if appearance.lock_battery {
        let battery = gtk::DrawingArea::builder()
            .content_width(crate::shell::theme::PILL_WIDTH as i32)
            .content_height(26)
            .build();
        battery.update_property(&[gtk::accessible::Property::Label(
            "Example battery level 75%",
        )]);
        battery.set_draw_func(|_, ctx, _, _| {
            let _ = crate::shell::theme::battery_pill(ctx, 0., 0., (75, false), (1., 1., 1.));
        });
        details.append(&battery);
    }
    center.append(&details);
    let wake_content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    wake_content.set_halign(gtk::Align::Center);
    wake_content.set_margin_top(20);
    wake_content.add_css_class("aod-wake");
    let account = gtk::Label::new(Some(&glib::user_name().to_string_lossy()));
    account.add_css_class("aod-account");
    let password = gtk::Box::new(gtk::Orientation::Horizontal, 100);
    password.add_css_class("aod-password");
    password.append(&gtk::Label::new(Some("Password")));
    password.append(&gtk::Image::from_icon_name("go-next-symbolic"));
    wake_content.append(&account);
    wake_content.append(&password);
    let reveal = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .child(&wake_content)
        .build();
    reveal.set_hexpand(true);
    reveal.set_vexpand(true);
    reveal.set_valign(gtk::Align::Center);
    layout.append(&center);
    let wake = gtk::Button::with_label("Preview wake");
    wake.set_halign(gtk::Align::Center);
    let sign_preview = reveal.clone();
    wake.connect_clicked(move |button| {
        let active = !sign_preview.reveals_child();
        sign_preview.set_transition_duration(if preferences::appearance().reduce_motion {
            0
        } else {
            250
        });
        sign_preview.set_reveal_child(active);
        center.set_opacity(f64::from(!active));
        if let Some(scrim) = &scrim {
            if active {
                scrim.add_css_class("aod-awake");
            } else {
                scrim.remove_css_class("aod-awake");
            }
        }
        button.set_label(if active {
            "Back to always-on"
        } else {
            "Preview wake"
        });
    });
    layout.append(&wake);
    scene.add_overlay(&reveal);
    scene.add_overlay(&layout);
    window.set_child(Some(&scene));
    super::close_on_escape(&window);
    window.present();
}

fn install_preview_style(parent: &gtk::ApplicationWindow) {
    let style = gtk::CssProvider::new();
    style.load_from_string(
        ".aod-preview { background: #030509; color: white; }
         .aod-scrim { background: rgba(0, 0, 0, 0.67); }
         .aod-scrim.aod-awake { background: rgba(0, 0, 0, 0.26); }
         .aod-clock { font-family: 'Inter Variable', sans-serif; font-size: 76px; font-weight: 900; color: #f5f7ff; }
         .aod-clock.aod-clock-classic { font-weight: 400; }
         .aod-clock.aod-clock-compact { font-size: 57px; }
         .aod-date { font-size: 17px; color: #d7deec; }
         .aod-caption { color: #d7deec; }
         .aod-wake { background: rgba(32, 33, 36, 0.94);
                     border: 1px solid alpha(white, 0.40); border-radius: 12px; padding: 20px; }
         .aod-account { font-size: 20px; font-weight: 700; color: white; }
         .aod-password { border-radius: 8px; background: rgba(8, 16, 28, 0.82);
                         padding: 9px 15px; color: white; }",
    );
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(parent),
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
