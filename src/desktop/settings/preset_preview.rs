use vte4::gtk::{self, gdk, glib, prelude::*};

use crate::preferences::{Aod, AppearancePreset, LockClock};

#[derive(Clone)]
pub(super) struct Preview {
    pub widget: gtk::FlowBox,
    pictures: [gtk::Picture; 3],
    clocks: [gtk::Label; 2],
    ambient_shade: gtk::DrawingArea,
}

impl Preview {
    pub fn new() -> Self {
        let widget = gtk::FlowBox::builder()
            .max_children_per_line(3)
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .column_spacing(8)
            .row_spacing(8)
            .build();
        let pictures = ["Desktop", "Lock screen", "Ambient"].map(|name| {
            gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .can_shrink(true)
                .hexpand(true)
                .vexpand(true)
                .alternative_text(name)
                .build()
        });
        let clocks = std::array::from_fn(|_| gtk::Label::new(None));
        let ambient_shade = gtk::DrawingArea::new();
        for (index, name) in ["Desktop", "Lock screen", "Ambient"]
            .into_iter()
            .enumerate()
        {
            let group = gtk::Box::new(gtk::Orientation::Vertical, 5);
            let frame = gtk::Overlay::new();
            frame.set_height_request(92);
            frame.set_width_request(105);
            frame.set_overflow(gtk::Overflow::Hidden);
            frame.add_overlay(&pictures[index]);
            if index != 0 {
                let shade = if index == 2 {
                    ambient_shade.clone()
                } else {
                    gtk::DrawingArea::new()
                };
                shade.add_css_class(if index == 2 {
                    "preset-ambient"
                } else {
                    "preset-lock"
                });
                shade.set_draw_func(move |widget, ctx, _, _| {
                    let alpha = if widget.has_css_class("preset-black") {
                        1.0
                    } else if index == 2 {
                        0.68
                    } else {
                        0.48
                    };
                    ctx.set_source_rgba(0.0, 0.0, 0.0, alpha);
                    let _ = ctx.paint();
                });
                frame.add_overlay(&shade);
                frame.add_overlay(&clocks[index - 1]);
            }
            group.append(&frame);
            group.append(&super::label(name));
            widget.append(&group);
        }
        Self {
            widget,
            pictures,
            clocks,
            ambient_shade,
        }
    }

    pub fn update(&self, preset: AppearancePreset, aod: Aod) {
        for (picture, choice) in
            self.pictures
                .iter()
                .zip([preset.desktop, preset.lock, preset.lock])
        {
            let bytes =
                glib::Bytes::from_owned(crate::wallpaper::art_for(choice, preset.theme.mode));
            let texture = gdk::Texture::from_bytes(&bytes).ok();
            picture.set_paintable(texture.as_ref());
        }
        if aod == Aod::Wallpaper {
            self.ambient_shade.remove_css_class("preset-black");
        } else {
            self.ambient_shade.add_css_class("preset-black");
        }
        self.ambient_shade.queue_draw();
        let (face, size) = match preset.clock {
            LockClock::Contours => ("Roboto Black", 22),
            LockClock::Classic => ("Sans", 22),
            LockClock::Compact => ("Roboto Black", 16),
        };
        for clock in &self.clocks {
            clock.set_markup(&format!(
                "<span foreground=\"white\" font_desc=\"{face} {size}\">10:08</span>"
            ));
        }
        if aod == Aod::Off {
            self.clocks[1].set_markup("<span foreground=\"white\">Off</span>");
        }
    }
}
