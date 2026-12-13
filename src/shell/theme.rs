use crate::render_backend::{SceneRenderer, SceneTexture};
use std::{
    borrow::Cow,
    error::Error,
    f64::consts::{FRAC_PI_2, PI, TAU},
};

use smithay::{
    backend::{allocator::Fourcc, renderer::ImportMem},
    utils::{Physical, Size},
};
use vte4::gtk::cairo::{Context, Error as CairoError, FontSlant, FontWeight, Format, ImageSurface};

pub fn ink(context: &Context, (r, g, b): (f64, f64, f64), alpha: f64) {
    context.set_source_rgba(r, g, b, alpha);
}

pub fn rounded(context: &Context, (x, y, w, h): (f64, f64, f64, f64), radius: f64) {
    let r = radius.min(w / 2.0).min(h / 2.0);
    context.new_sub_path();
    context.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    context.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    context.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    context.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    context.close_path();
}

pub const PILL_WIDTH: f64 = 84.0;

/// Draw a charge gauge, numeric percentage and optional lightning mark.
pub fn battery_pill(
    ctx: &Context,
    x: f64,
    y: f64,
    (level, charging): (u8, bool),
    text: (f64, f64, f64),
) -> Result<(), CairoError> {
    ctx.save()?;
    ctx.translate(x, y);
    rounded(ctx, (0., 0., PILL_WIDTH, 26.), 13.);
    ink(ctx, text, 0.14);
    ctx.fill()?;
    rounded(ctx, (7., 7., 27., 12.), 5.);
    ink(ctx, text, 0.32);
    ctx.fill()?;
    let charge = if charging {
        (0.22, 0.82, 0.49)
    } else if level <= 20 {
        (0.97, 0.34, 0.24)
    } else {
        text
    };
    if level > 0 {
        rounded(
            ctx,
            (8., 8., (25. * f64::from(level) / 100.).max(1.), 10.),
            4.,
        );
        ink(ctx, charge, 1.);
        ctx.fill()?;
    }
    if charging {
        ctx.move_to(22., 4.);
        for (x, y) in [(15., 14.), (20., 14.), (18., 22.), (26., 11.), (21., 11.)] {
            ctx.line_to(x, y);
        }
        ctx.close_path();
        ink(ctx, (0.05, 0.12, 0.09), 1.);
        ctx.set_line_width(1.6);
        ctx.stroke_preserve()?;
        ink(ctx, (1., 1., 1.), 1.);
        ctx.fill()?;
    }
    font(ctx, 14., FontWeight::Bold);
    ink(ctx, text, 1.);
    let value = format!("{level}%");
    ctx.move_to(58. - ctx.text_extents(&value)?.x_advance() / 2., 18.);
    ctx.show_text(&value)?;
    ctx.restore()
}

pub fn frost_surface(
    context: &Context,
    bounds: (f64, f64, f64, f64),
    radius: f64,
    tint: crate::palette::Color,
    edge: crate::palette::Color,
    opacity: f64,
) -> Result<(), CairoError> {
    rounded(context, bounds, radius);
    ink(context, tint, opacity);
    context.fill_preserve()?;
    ink(context, edge, 0.12);
    context.set_line_width(1.0);
    context.stroke()
}

pub fn glass_surface(
    context: &Context,
    bounds: (f64, f64, f64, f64),
    radius: f64,
    tint: crate::palette::Color,
    opacity: f64,
) -> Result<(), CairoError> {
    let (x, y, w, h) = bounds;
    let rim = crate::palette::mix(tint, (1.0, 0.99, 0.98), 0.70);
    let shoulder = crate::palette::mix(tint, (1.0, 1.0, 1.0), 0.18);
    let body = vte4::gtk::cairo::LinearGradient::new(x, y, x, y + h);
    body.add_color_stop_rgba(0.0, rim.0, rim.1, rim.2, opacity);
    body.add_color_stop_rgba(
        (6.0 / h).min(0.20),
        shoulder.0,
        shoulder.1,
        shoulder.2,
        opacity,
    );
    body.add_color_stop_rgba(0.27, tint.0, tint.1, tint.2, opacity);
    body.add_color_stop_rgba(1.0, tint.0, tint.1, tint.2, opacity);
    rounded(context, bounds, radius);
    context.set_source(body)?;
    context.fill_preserve()?;
    let edge = vte4::gtk::cairo::LinearGradient::new(x, y, x + w * 0.55, y + h);
    edge.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.91);
    edge.add_color_stop_rgba(0.48, 1.0, 1.0, 1.0, 0.33);
    edge.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.53);
    context.set_source(edge)?;
    context.set_line_width(1.0);
    context.stroke()
}

pub fn font(context: &Context, size: f64, weight: FontWeight) {
    context.select_font_face("Roboto", FontSlant::Normal, weight);
    context.set_font_size(size);
}

pub fn fit_text<'a>(
    context: &Context,
    text: &'a str,
    width: f64,
) -> Result<Cow<'a, str>, CairoError> {
    let text = if text.contains('\0') {
        Cow::Owned(text.replace('\0', "�"))
    } else {
        Cow::Borrowed(text)
    };
    let fits = |text: &str| Ok::<_, CairoError>(context.text_extents(text)?.x_advance() <= width);
    if fits(&text)? {
        return Ok(text);
    }
    let mut label = String::from("…");
    if !fits(&label)? {
        return Ok(Cow::Borrowed(""));
    }
    for ch in text.chars() {
        label.pop();
        label.push(ch);
        label.push('…');
        if !fits(&label)? {
            label.pop();
            label.pop();
            label.push('…');
            break;
        }
    }
    Ok(Cow::Owned(label))
}

pub fn display_font(context: &Context, size: f64) {
    context.select_font_face("Roboto Black", FontSlant::Normal, FontWeight::Bold);
    context.set_font_size(size);
}

pub fn dot(context: &Context, x: f64, y: f64, radius: f64) -> Result<(), CairoError> {
    context.new_sub_path();
    context.arc(x, y, radius, 0.0, TAU);
    context.fill()
}

pub fn texture(
    renderer: &mut SceneRenderer,
    size: Size<i32, Physical>,
    paint: impl FnOnce(&Context) -> Result<(), CairoError>,
) -> Result<SceneTexture, Box<dyn Error>> {
    texture_pixels(renderer, size, paint, |_| {})
}

pub fn texture_pixels(
    renderer: &mut SceneRenderer,
    size: Size<i32, Physical>,
    paint: impl FnOnce(&Context) -> Result<(), CairoError>,
    modify: impl FnOnce(&mut [u8]),
) -> Result<SceneTexture, Box<dyn Error>> {
    let mut image = ImageSurface::create(Format::ARgb32, size.w, size.h)?;
    paint(&Context::new(&image)?)?;
    modify(&mut image.data()?);
    Ok(renderer.import_memory(
        &image.data()?,
        Fourcc::Argb8888,
        (size.w, size.h).into(),
        false,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_raster_tracks_level_and_charging() {
        let draw = |level, charging| {
            let mut surface = ImageSurface::create(Format::ARgb32, PILL_WIDTH as i32, 26).unwrap();
            let ctx = Context::new(&surface).unwrap();
            battery_pill(&ctx, 0., 0., (level, charging), (1., 1., 1.)).unwrap();
            drop(ctx);
            surface.data().unwrap().to_vec()
        };
        let empty = draw(0, false);
        let low = draw(10, false);
        let full = draw(100, false);
        assert!(empty != low);
        assert!(low != full);
        assert!(full != draw(100, true));
    }
}
