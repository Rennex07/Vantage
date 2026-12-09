use std::{cell::RefCell, collections::HashMap};

use vte4::gtk::{self, gdk, gio, glib, prelude::*};

use crate::{palette::Mode, preferences::WallpaperChoice};

thread_local! {
    static CACHE: RefCell<HashMap<String, gdk::Texture>> = RefCell::new(HashMap::new());
}

struct Pixels {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn decode(choice: WallpaperChoice, mode: Mode, size: u32) -> Option<Pixels> {
    let art = crate::wallpaper::art_for(choice, mode);
    let image = crate::preferences::wallpaper_asset::decode_png(&art).ok()?;
    let image = image.thumbnail(size, size).into_rgba8();
    Some(Pixels {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

pub(super) fn texture(width: u32, height: u32, rgba: Vec<u8>) -> gdk::Texture {
    gdk::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(rgba),
        width as usize * 4,
    )
    .upcast()
}

/// Shows a downscaled wallpaper in `picture`, decoding it off the main thread.
pub(super) fn load(picture: &gtk::Picture, choice: WallpaperChoice, mode: Mode, size: u32) {
    let key = format!("{}-{}-{size}", choice.key(), mode.key());
    // The latest request wins when several decodes finish out of order.
    picture.set_widget_name(&key);
    if let Some(texture) = CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        picture.set_paintable(Some(&texture));
        return;
    }
    let picture = picture.downgrade();
    glib::spawn_future_local(async move {
        let pixels = gio::spawn_blocking(move || decode(choice, mode, size))
            .await
            .ok()
            .flatten();
        let Some(pixels) = pixels else { return };
        let texture = texture(pixels.width, pixels.height, pixels.rgba);
        CACHE.with(|cache| cache.borrow_mut().insert(key.clone(), texture.clone()));
        if let Some(picture) = picture.upgrade()
            && picture.widget_name().as_str() == key
        {
            picture.set_paintable(Some(&texture));
        }
    });
}
