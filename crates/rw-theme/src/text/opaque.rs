//! Paint text over an opaque background through the browser's LCD text rasterizer.
//!
//! `text::paint` reads back premultiplied glyph coverage from a transparent 2D canvas, which
//! always yields grayscale antialiasing. Chromium only enables LCD (subpixel) coverage when the
//! glyphs are drawn onto an *opaque* canvas, which is what the reference GUI does for every
//! label drawn on a solid panel (`.sprite-info` over `$ui-white`, `label.css` labels, input
//! values over `$input-background`). Painting those runs through here reproduces the reference's
//! colored glyph fringes instead of flat gray ones.
//!
//! Copied from `crates/rw-blocks/src/browser_text.rs` (`paint_opaque_label`), which already
//! matches Chromium for the toolbox category rail.

use egui::{Color32, Pos2, Rect, TextureHandle, TextureOptions, Vec2, cache::FramePublisher, pos2};
use wasm_bindgen::{JsCast as _, JsValue};
use js_sys::{Array, Function, Reflect, Uint8ClampedArray};

use super::{TextLayout, TextStyle};

fn tile_rect(rect: Rect, pixels_per_point: f32) -> Rect {
    let min = rect.min.to_vec2() * pixels_per_point;
    let max = rect.max.to_vec2() * pixels_per_point;
    Rect::from_min_max(
        pos2(min.x.floor(), min.y.floor()),
        pos2(max.x.ceil(), max.y.ceil()),
    )
}

fn property(target: &JsValue, name: &str) -> Option<JsValue> {
    Reflect::get(target, &JsValue::from_str(name)).ok()
}

fn call(
    target: &JsValue,
    name: &str,
    args: impl IntoIterator<Item = JsValue>,
) -> Option<JsValue> {
    let method: Function = property(target, name)?.dyn_into().ok()?;
    method.apply(target, &Array::from_iter(args)).ok()
}

fn set(target: &JsValue, name: &str, value: impl Into<JsValue>) -> Option<()> {
    Reflect::set(target, &name.into(), &value.into()).ok()?.then_some(())
}

type TileCache = FramePublisher<egui::Id, TextureHandle>;

/// Paint `layout` (positioned by its CSS line box) onto an opaque `background` tile using the
/// browser's LCD text rasterizer. Returns `None` when the caller must fall back to [`super::paint`].
///
/// `rect` must be the CSS line box (`layout.size`), and `background` must be fully opaque: a
/// translucent fill would force Chromium back to grayscale coverage and change the fringe colors.
pub fn paint_opaque(
    painter: &egui::Painter,
    rect: Rect,
    layout: &TextLayout,
    style: TextStyle,
    foreground: Color32,
    background: Color32,
) -> Option<()> {
    if background.a() != u8::MAX || rect.is_negative() || !rect.is_finite() {
        return None;
    }
    let ppp = painter.pixels_per_point();
    let tile = tile_rect(rect, ppp);
    let size = [tile.width() as usize, tile.height() as usize];
    if size.contains(&0) || size.into_iter().max()? > painter.ctx().input(|i| i.max_texture_side) {
        return None;
    }
    // `layout` is laid out from its line-box top-left, so the offset only carries the
    // sub-pixel phase of `rect` inside the integer-aligned tile.
    let offset = rect.min.to_vec2() * ppp - tile.min.to_vec2();
    let font = style.canvas_font();
    let rtl = super::is_rtl();
    let mut id = egui::Id::new((&font, rtl, foreground, background, size, ppp.to_bits()));
    id = id.with((offset.x.to_bits(), offset.y.to_bits()));
    for line in &layout.lines {
        id = id.with((&line.text, line.baseline.to_bits(), line.height.to_bits()));
    }
    let ctx = painter.ctx();
    let cached = ctx.memory_mut(|mem| mem.caches.cache::<TileCache>().get(&id).cloned());
    let texture = match cached {
        Some(texture) => texture,
        None => {
            let document = property(&js_sys::global(), "document")?;
            let canvas = call(&document, "createElement", ["canvas".into()])?;
            let [w, h] = size.map(|edge| edge as u32);
            set(&canvas, "width", w)?;
            set(&canvas, "height", h)?;
            let options = js_sys::Object::new();
            // `alpha: false` is what selects Chromium's LCD rasterizer; `willReadFrequently`
            // keeps the same rasterizer across repeated readbacks.
            set(&options, "alpha", false)?;
            set(&options, "willReadFrequently", true)?;
            let context = call(&canvas, "getContext", ["2d".into(), options.into()])?;
            let css_color = |color: Color32| {
                let [r, g, b, a] = color.to_srgba_unmultiplied();
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
            };
            set(&context, "fillStyle", css_color(background))?;
            call(&context, "fillRect", [0.into(), 0.into(), w.into(), h.into()])?;
            call(
                &context,
                "setTransform",
                [ppp, 0.0, 0.0, ppp, offset.x, offset.y].map(JsValue::from),
            )?;
            set(&context, "font", font)?;
            set(&context, "direction", if rtl { "rtl" } else { "ltr" })?;
            set(&context, "textAlign", "left")?;
            set(&context, "textBaseline", "alphabetic")?;
            set(&context, "fillStyle", css_color(foreground))?;
            let mut line_top = 0.0;
            for line in &layout.lines {
                call(
                    &context,
                    "fillText",
                    [
                        line.text.as_str().into(),
                        0.into(),
                        (line_top + line.baseline).into(),
                    ],
                )?;
                line_top += line.height;
            }
            let data = call(&context, "getImageData", [0.into(), 0.into(), w.into(), h.into()])?;
            let pixels = property(&data, "data")?.dyn_into::<Uint8ClampedArray>().ok()?;
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels.to_vec());
            ctx.load_texture("opaque text", image, TextureOptions::NEAREST)
        }
    };
    ctx.memory_mut(|mem| mem.caches.cache::<TileCache>().set(id, texture.clone()));
    let to_points = |point: Pos2| (point.to_vec2() / ppp).to_pos2();
    painter.image(
        texture.id(),
        Rect::from_min_max(to_points(tile.min), to_points(tile.max)),
        Rect::from_min_max(Pos2::ZERO, Vec2::splat(1.0).to_pos2()),
        Color32::WHITE,
    );
    Some(())
}
