use vte4::gtk::{self, glib, graphene, gsk, prelude::*, subclass::prelude::*};

pub(super) const MAX_WIDTH: i32 = 840;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Clamp;

    #[glib::object_subclass]
    impl ObjectSubclass for Clamp {
        const NAME: &'static str = "VantageSettingsClamp";
        type Type = super::Clamp;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Clamp {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Clamp {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let Some(child) = self.obj().first_child() else {
                return (0, 0, -1, -1);
            };
            if orientation == gtk::Orientation::Horizontal {
                let (minimum, natural, _, _) = child.measure(orientation, -1);
                return (minimum, natural.min(MAX_WIDTH).max(minimum), -1, -1);
            }
            let width = if for_size < 0 {
                -1
            } else {
                let (minimum, _, _, _) = child.measure(gtk::Orientation::Horizontal, -1);
                for_size.min(MAX_WIDTH).max(minimum)
            };
            let (minimum, natural, _, _) = child.measure(orientation, width);
            (minimum, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let Some(child) = self.obj().first_child() else {
                return;
            };
            let (minimum, _, _, _) = child.measure(gtk::Orientation::Horizontal, -1);
            let column = width.min(MAX_WIDTH).max(minimum);
            let offset = ((width - column) / 2).max(0) as f32;
            let transform = gsk::Transform::new().translate(&graphene::Point::new(offset, 0.0));
            child.allocate(column, height, baseline, Some(transform));
        }
    }
}

glib::wrapper! {
    /// Centers one child and limits it to the Settings content column width.
    pub struct Clamp(ObjectSubclass<imp::Clamp>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Clamp {
    pub(super) fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let clamp: Self = glib::Object::new();
        child.set_parent(&clamp);
        clamp
    }
}
