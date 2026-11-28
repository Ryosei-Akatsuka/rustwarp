//! Browser Canvas2D text rasterizer for CJK, Arabic/RTL, Emoji, System fonts, and bold `<text>`.
//!
//! On `wasm32`, `usvg::fontdb` only contains Latin-only embedded Scratch fonts and has no access
//! to OS system fonts. Rasterizing `<text>` via HTML5 Canvas2D gives zero-tofu CJK/Arabic/Emoji
//! fallback, BiDi shaping, `font-weight: bold`, and 100% WYSIWYG parity with the Stage.

use image::RgbaImage;
use kurbo::Rect;

use crate::{
    fonts::ProjectFonts,
    vector::{Element, Paint},
};

#[cfg(target_arch = "wasm32")]
pub(crate) fn register_web_font(family: &str, bytes: &[u8]) {
    use std::cell::RefCell;
    use std::collections::HashSet;
    thread_local! {
        static REGISTERED: RefCell<HashSet<(String, usize)>> = RefCell::new(HashSet::new());
    }
    let key = (family.to_owned(), bytes.len());
    let already = REGISTERED.with_borrow(|set| set.contains(&key));
    if already {
        return;
    }
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Ok(face) = web_sys::FontFace::new_with_u8_array(family, bytes) {
        let _ = document.fonts().add(&face);
        let _ = face.load();
        REGISTERED.with_borrow_mut(|set| {
            set.insert(key);
        });
    }
}

/// Returns true when a `<text>` element should be rasterized via browser Canvas2D instead of
/// `usvg`'s embedded Latin-only fontdb (CJK/Arabic/non-Latin, system fonts, bold weight).
pub(crate) fn needs_browser_text(elem: &Element, project: &ProjectFonts) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (elem, project);
        false
    }
    #[cfg(target_arch = "wasm32")]
    {
        if elem.tag_name() != "text" {
            return false;
        }
        let text = elem.text_content_pub();
        if text.chars().any(|c| (c as u32) > 0x024F) {
            return true;
        }
        if let Some(weight) = elem.property_pub("font-weight")
            && is_bold_weight(weight)
        {
            return true;
        }
        if let Some(family) = elem.property_pub("font-family") {
            let trimmed = family.trim().trim_matches(|c| c == '"' || c == '\'');
            if project.is_system_font(trimmed)
                || crate::fonts::CJK_FAMILIES
                    .iter()
                    .any(|&(_, f)| f == family || f == trimmed)
            {
                return true;
            }
        }
        false
    }
}

#[cfg(target_arch = "wasm32")]
fn is_bold_weight(weight: &str) -> bool {
    let w = weight.trim();
    w.eq_ignore_ascii_case("bold")
        || w.eq_ignore_ascii_case("bolder")
        || w.parse::<u16>().is_ok_and(|n| n >= 600)
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn css_font_family(family: &str) -> String {
    const CJK_FALLBACK: &str =
        "\"Noto Sans CJK JP\", \"Noto Sans CJK SC\", \"Noto Sans CJK KR\", sans-serif";
    let trimmed = family.trim();
    if trimmed.is_empty() {
        return format!(
            "\"Sans Serif\", \"Helvetica Neue\", Helvetica, Arial, {CJK_FALLBACK}"
        );
    }
    // If already a comma-separated fallback list (e.g. JAPANESE/CHINESE), append CJK + sans-serif fallback.
    if trimmed.contains(',') {
        return format!("{trimmed}, {CJK_FALLBACK}");
    }
    let clean = trimmed.trim_matches(|c| c == '"' || c == '\'');
    format!("\"{clean}\", \"Helvetica Neue\", Helvetica, Arial, {CJK_FALLBACK}")
}

#[cfg(target_arch = "wasm32")]
fn has_rtl_chars(s: &str) -> bool {
    s.chars().any(|c| {
        let cp = c as u32;
        matches!(cp, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    })
}

/// Rasterize an SVG `<text>` element into a PNG data URL + tight logical `Rect` (cached in LRU).
#[cfg(target_arch = "wasm32")]
pub(crate) fn rasterize_text_data_url(
    elem: &Element,
    resources: &[Element],
    scale: f64,
    project: &ProjectFonts,
) -> Option<(String, Rect)> {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    thread_local! {
        static CACHE: RefCell<VecDeque<(String, String, Rect)>> = RefCell::new(VecDeque::new());
    }

    let mut key = String::new();
    elem.write_pub(&mut key);
    let scale_bucket = (scale.clamp(1.0, 4.0) * 4.0).round() as u32;
    key.push_str(&format!("@{scale_bucket}"));
    // Include referenced gradient resource if any
    for prop in ["fill", "stroke"] {
        if let Some(val) = elem.property_pub(prop)
            && let Some(id) = extract_url_id(val)
            && let Some(res) = resources.iter().find(|r| r.id_matches(id))
        {
            res.write_pub(&mut key);
        }
    }

    if let Some((url, rect)) = CACHE.with_borrow(|c| {
        c.iter()
            .find(|(k, _, _)| k == &key)
            .map(|(_, url, rect)| (url.clone(), *rect))
    }) {
        return Some((url, rect));
    }

    let (img, rect) = rasterize_text_element(elem, resources, scale, project)?;
    let png = crate::bitmap::png_bytes(&img).ok()?;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));

    CACHE.with_borrow_mut(|c| {
        if c.len() >= 64 {
            c.pop_front();
        }
        c.push_back((key, url.clone(), rect));
    });

    Some((url, rect))
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub(crate) fn rasterize_text_data_url(
    _elem: &Element,
    _resources: &[Element],
    _scale: f64,
    _project: &ProjectFonts,
) -> Option<(String, Rect)> {
    None
}

#[cfg(target_arch = "wasm32")]
fn extract_url_id(value: &str) -> Option<&str> {
    let inner = value.trim().strip_prefix("url(")?.strip_suffix(')')?.trim();
    inner
        .trim_matches(|c| c == '"' || c == '\'')
        .strip_prefix('#')
}

/// Rasterize a Bitmap text entry directly via browser Canvas2D (on wasm32) or `None` on native
/// (where native falls back to `usvg` with `load_system_fonts()`).
#[cfg(target_arch = "wasm32")]
pub(crate) fn rasterize_bitmap_text(
    point: kurbo::Point,
    text: &str,
    font: &str,
    size: f64,
    paint: Paint,
    project: &ProjectFonts,
) -> Option<(RgbaImage, Rect)> {
    let mut node = Element::text(point, text, font);
    node.set("font-size", size.to_string());
    let mut dummy_resources = Vec::new();
    match paint.gradient {
        crate::vector::Gradient::Solid => {
            if let Some(c) = paint.colors[0] {
                node.set("fill", crate::vector::color_hex(c));
                if c.a() < 255 {
                    node.set("fill-opacity", (f64::from(c.a()) / 255.0).to_string());
                }
            } else {
                node.set("fill", "none");
            }
        }
        _ => {
            let mut vec = crate::vector::Vector::default();
            let fill_ref = vec.paint(paint);
            node.set("fill", fill_ref);
            dummy_resources = vec.resources_clone();
        }
    }
    rasterize_text_element(&node, &dummy_resources, 1.0, project)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn rasterize_bitmap_text(
    _point: kurbo::Point,
    _text: &str,
    _font: &str,
    _size: f64,
    _paint: Paint,
    _project: &ProjectFonts,
) -> Option<(RgbaImage, Rect)> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn rasterize_text_element(
    elem: &Element,
    resources: &[Element],
    scale: f64,
    _project: &ProjectFonts,
) -> Option<(RgbaImage, Rect)> {
    use wasm_bindgen::JsCast as _;
    use web_sys::{CanvasRenderingContext2d, ContextAttributes2d, HtmlCanvasElement};

    let text = elem.text_content_pub();
    if text.is_empty() {
        return None;
    }
    let x: f64 = elem
        .get_pub("x")
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(0.0);
    let y: f64 = elem
        .get_pub("y")
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(0.0);
    let font_size: f64 = elem
        .property_pub("font-size")
        .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
        .unwrap_or(40.0)
        .max(1.0);
    let family = elem
        .property_pub("font-family")
        .unwrap_or(crate::fonts::FAMILIES[0]);
    let css_family = css_font_family(family);
    let weight = elem
        .property_pub("font-weight")
        .filter(|w| !w.is_empty())
        .unwrap_or("normal");
    let font_style = elem
        .property_pub("font-style")
        .filter(|s| !s.is_empty())
        .unwrap_or("normal");
    let text_anchor = elem.property_pub("text-anchor").unwrap_or("start");
    let canvas_align = match text_anchor {
        "middle" => "center",
        "end" => "right",
        _ => "left",
    };

    let css_font = format!("{font_style} {weight} {font_size}px {css_family}");
    let line_height = font_size * 1.15375;

    let document = web_sys::window()?.document()?;
    let canvas = document
        .create_element("canvas")
        .ok()?
        .dyn_into::<HtmlCanvasElement>()
        .ok()?;
    let attrs = ContextAttributes2d::new();
    attrs.set_will_read_frequently(true);
    let ctx = canvas
        .get_context_with_context_options("2d", &attrs)
        .ok()??
        .dyn_into::<CanvasRenderingContext2d>()
        .ok()?;

    ctx.set_font(&css_font);
    ctx.set_text_baseline("alphabetic");
    ctx.set_text_align(canvas_align);

    let lines: Vec<&str> = text.split('\n').collect();
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for (i, line) in lines.iter().enumerate() {
        let ly = y + (i as f64) * line_height;
        let probe = if line.is_empty() { " " } else { *line };
        let m = ctx.measure_text(probe).ok()?;
        let left = m.actual_bounding_box_left().max(0.0);
        let right = m.actual_bounding_box_right().max(m.width());
        let ascent = m
            .actual_bounding_box_ascent()
            .max(m.font_bounding_box_ascent())
            .max(font_size * 0.85);
        let descent = m
            .actual_bounding_box_descent()
            .max(m.font_bounding_box_descent())
            .max(font_size * 0.25);

        let (lx0, lx1) = match text_anchor {
            "middle" => (x - left.max(m.width() / 2.0), x + right.max(m.width() / 2.0)),
            "end" => (x - left.max(m.width()), x + right.max(0.0)),
            _ => (x - left, x + right),
        };
        min_x = min_x.min(lx0);
        max_x = max_x.max(lx1);
        min_y = min_y.min(ly - ascent);
        max_y = max_y.max(ly + descent);
    }

    if !min_x.is_finite() || !max_x.is_finite() || max_x <= min_x || max_y <= min_y {
        return None;
    }

    let stroke_width: f64 = elem
        .property_pub("stroke-width")
        .and_then(|v| v.trim_end_matches("px").parse().ok())
        .unwrap_or(0.0);
    let has_stroke = elem
        .property_pub("stroke")
        .is_some_and(|s| !s.eq_ignore_ascii_case("none") && !s.is_empty())
        && stroke_width > 0.0;
    let pad = (if has_stroke { stroke_width } else { 0.0 }) + 2.0;

    let rect = Rect::new(
        (min_x - pad).floor(),
        (min_y - pad).floor(),
        (max_x + pad).ceil(),
        (max_y + pad).ceil(),
    );
    let scale = scale.clamp(1.0, 4.0);
    let px_w = (rect.width() * scale).ceil().clamp(1.0, 4096.0) as u32;
    let px_h = (rect.height() * scale).ceil().clamp(1.0, 4096.0) as u32;
    canvas.set_width(px_w);
    canvas.set_height(px_h);

    ctx.set_transform(scale, 0.0, 0.0, scale, -rect.x0 * scale, -rect.y0 * scale)
        .ok()?;
    ctx.set_font(&css_font);
    ctx.set_text_baseline("alphabetic");
    ctx.set_text_align(canvas_align);
    if has_rtl_chars(&text) {
        let _ = js_sys::Reflect::set(
            ctx.as_ref(),
            &wasm_bindgen::JsValue::from_str("direction"),
            &wasm_bindgen::JsValue::from_str("rtl"),
        );
    }

    let fill_str = elem.property_pub("fill").unwrap_or("#000000");
    let fill_opacity: f64 = elem
        .property_pub("fill-opacity")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let elem_opacity: f64 = elem
        .property_pub("opacity")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);

    if has_stroke {
        let stroke_str = elem.property_pub("stroke").unwrap_or("#000000");
        let stroke_opacity: f64 = elem
            .property_pub("stroke-opacity")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        ctx.set_global_alpha((stroke_opacity * elem_opacity).clamp(0.0, 1.0));
        ctx.set_line_width(stroke_width);
        ctx.set_line_join("round");
        ctx.set_line_cap("round");
        apply_canvas_style(&ctx, stroke_str, resources, rect, true);
        for (i, line) in lines.iter().enumerate() {
            let ly = y + (i as f64) * line_height;
            let _ = ctx.stroke_text(line, x, ly);
        }
    }

    if !fill_str.eq_ignore_ascii_case("none") {
        ctx.set_global_alpha((fill_opacity * elem_opacity).clamp(0.0, 1.0));
        apply_canvas_style(&ctx, fill_str, resources, rect, false);
        for (i, line) in lines.iter().enumerate() {
            let ly = y + (i as f64) * line_height;
            let _ = ctx.fill_text(line, x, ly);
        }
    }

    let data = ctx
        .get_image_data(0.0, 0.0, f64::from(px_w), f64::from(px_h))
        .ok()?
        .data()
        .0;
    let img = RgbaImage::from_raw(px_w, px_h, data)?;
    Some((img, rect))
}

#[cfg(target_arch = "wasm32")]
fn apply_canvas_style(
    ctx: &web_sys::CanvasRenderingContext2d,
    paint_str: &str,
    resources: &[Element],
    rect: Rect,
    is_stroke: bool,
) {
    if let Some(id) = extract_url_id(paint_str)
        && let Some(grad) = resources.iter().find(|r| r.id_matches(id))
    {
        let canvas_grad = if grad.tag_name() == "radialGradient" {
            let cx = rect.center().x;
            let cy = rect.center().y;
            let r = (rect.width().max(rect.height()) / 2.0).max(1.0);
            ctx.create_radial_gradient(cx, cy, 0.0, cx, cy, r).ok()
        } else {
            let vertical = grad.get_pub("y2").is_some_and(|v| v != "0%" && v != "0");
            if vertical {
                Some(ctx.create_linear_gradient(rect.x0, rect.y0, rect.x0, rect.y1))
            } else {
                Some(ctx.create_linear_gradient(rect.x0, rect.y0, rect.x1, rect.y0))
            }
        };
        if let Some(canvas_grad) = canvas_grad {
            for (offset, color) in grad.gradient_stops_pub() {
                let _ = canvas_grad.add_color_stop(offset as f32, &color);
            }
            if is_stroke {
                ctx.set_stroke_style_canvas_gradient(&canvas_grad);
            } else {
                ctx.set_fill_style_canvas_gradient(&canvas_grad);
            }
            return;
        }
    }
    if is_stroke {
        ctx.set_stroke_style_str(paint_str);
    } else {
        ctx.set_fill_style_str(paint_str);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_font_family_includes_cjk_fallbacks() {
        for family in ["", "Sans Serif", "\"Hiragino Sans\", sans-serif"] {
            let stack = css_font_family(family);
            assert!(
                stack.contains("Noto Sans CJK JP"),
                "missing Noto Sans CJK JP fallback for {family:?}: {stack}"
            );
            assert!(
                stack.ends_with("sans-serif"),
                "missing sans-serif fallback for {family:?}: {stack}"
            );
        }
    }
}
