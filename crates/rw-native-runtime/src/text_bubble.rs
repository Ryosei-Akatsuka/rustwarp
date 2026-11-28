// SPDX-License-Identifier: GPL-3.0-only
// Bubble geometry ported from TurboWarp scratch-render/src/TextBubbleSkin.js,
// copyright Scratch Foundation and TurboWarp contributors.

use std::fmt::Write as _;
use std::sync::{Arc, LazyLock};

use resvg::{tiny_skia, usvg};
use rw_stage_render::{RasterizedImage, TextBubbleKind, TextRasterizer};

pub(crate) struct NativeTextRasterizer;

// scratch-render/src/TextBubbleSkin.js DEFAULT_BUBBLE_STYLE.
const FONT_SIZE: f32 = 14.0;
const FONT_HEIGHT_RATIO: f32 = 0.9;
const LINE_HEIGHT: f32 = 16.0;
const MAX_LINE_WIDTH: f32 = 170.0;
const MIN_WIDTH: f32 = 50.0;
const PADDING: f32 = 10.0;
const RADIUS: f32 = 16.0;
const STROKE: f32 = 4.0;
const TAIL_HEIGHT: f32 = 12.0;
const FONT: &str = "Helvetica, Arial, Liberation Sans, DejaVu Sans, Ubuntu, sans-serif";

// The embedded font is the same fallback shipped with egui. It also serves CI
// systems where the OS has no sans-serif font installed.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
    db.set_sans_serif_family("Ubuntu");
    Arc::new(db)
});

fn options() -> usvg::Options<'static> {
    usvg::Options {
        fontdb: Arc::clone(&FONTS),
        ..Default::default()
    }
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|&c| c >= ' ' || c == '\t')
        .fold(String::new(), |mut out, ch| {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                _ => out.push(ch),
            }
            out
        })
}

fn line_svg(line: &str, x: f32, y: f32) -> String {
    let escaped = escape(line);
    format!(
        r##"<text x="{x}" y="{y}" font-family="{FONT}" font-size="{FONT_SIZE}" fill="#575E75" xml:space="preserve">{escaped}</text>"##
    )
}

fn measure(line: &str, options: &usvg::Options<'_>) -> f32 {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="360">{}</svg>"#,
        line_svg(line, 0.0, FONT_SIZE)
    );
    usvg::Tree::from_str(&svg, options).map_or(0.0, |tree| tree.root().bounding_box().width())
}

fn wrap(text: &str, options: &usvg::Options<'_>) -> Vec<(String, f32)> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut rest = paragraph;
        while measure(rest, options) > MAX_LINE_WIDTH {
            let mut fit = 0;
            let mut word_end = 0;
            for (index, character) in rest.char_indices() {
                let end = index + character.len_utf8();
                if fit > 0 && measure(&rest[..end], options) > MAX_LINE_WIDTH {
                    break;
                }
                if character.is_whitespace() {
                    word_end = index;
                }
                fit = end;
            }
            let end = if word_end > 0 { word_end } else { fit };
            let (line, remaining) = rest.split_at(end);
            lines.push((line.to_owned(), measure(line, options)));
            rest = remaining.trim_start();
        }
        lines.push((rest.to_owned(), measure(rest, options)));
    }
    lines
}

impl TextRasterizer for NativeTextRasterizer {
    fn rasterize_text_bubble(
        &self,
        kind: TextBubbleKind,
        text: &str,
        points_left: bool,
        scale: f32,
    ) -> Result<RasterizedImage, String> {
        let options = options();
        let lines = wrap(text, &options);
        // Round the logical canvas dimensions before scaling, so bitmap skins
        // retain the same logical size at different rasterization densities.
        let body_w = lines
            .iter()
            .map(|(_, width)| *width)
            .fold(MIN_WIDTH, f32::max)
            .ceil()
            + 2.0 * PADDING;
        let body_h = (lines.len() as f32) * LINE_HEIGHT + 2.0 * PADDING;
        let width = body_w + STROKE;
        let height = body_h + STROKE + TAIL_HEIGHT;
        let inset = STROKE / 2.0;
        let right = body_w - RADIUS;
        let bottom = body_h - RADIUS;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><g transform="translate({inset} {inset})">"#
        );
        if points_left {
            let _ = write!(svg, r#"<g transform="translate({body_w} 0) scale(-1 1)">"#);
        }
        // _renderTextBubble draws the stroke first, then the fill over its inner half.
        let outline = format!(
            "M {RADIUS} {body_h} A {RADIUS} {RADIUS} 0 0 1 0 {bottom} V {RADIUS} A {RADIUS} {RADIUS} 0 0 1 {RADIUS} 0 H {right} A {RADIUS} {RADIUS} 0 0 1 {body_w} {RADIUS} V {bottom} A {RADIUS} {RADIUS} 0 0 1 {right} {body_h}"
        );
        let tail = match kind {
            TextBubbleKind::Say => "c 0 4 4 8 4 10 a 2 2 0 0 1 -2 2 c -3 0 -13 -4 -18 -12 Z",
            TextBubbleKind::Think => "h -12 a 4 4 0 0 1 -8 0 Z",
        };
        let _ = write!(
            svg,
            r#"<g fill="white" stroke="black" stroke-opacity="0.15" stroke-width="{STROKE}" paint-order="stroke fill"><path d="{outline} {tail}"/>"#
        );
        if kind == TextBubbleKind::Think {
            let _ = write!(
                svg,
                r#"<circle cx="{}" cy="{}" r="2.25"/><circle cx="{}" cy="{}" r="1.5"/>"#,
                right - 9.25,
                body_h + 7.25,
                right - 1.5,
                body_h + 9.5
            );
        }
        svg.push_str("</g>");
        if points_left {
            svg.push_str("</g>");
        }
        for (i, (line, _)) in lines.iter().enumerate() {
            svg.push_str(&line_svg(
                line,
                PADDING,
                PADDING + FONT_HEIGHT_RATIO * FONT_SIZE + i as f32 * LINE_HEIGHT,
            ));
        }
        svg.push_str("</g></svg>");

        let tree = usvg::Tree::from_str(&svg, &options).map_err(|err| err.to_string())?;
        let width_px = (width * scale).ceil() as u32;
        let height_px = (height * scale).ceil() as u32;
        let mut image =
            tiny_skia::Pixmap::new(width_px, height_px).ok_or("Invalid text bubble dimensions")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut image.as_mut(),
        );
        Ok(RasterizedImage {
            width: width_px,
            height: height_px,
            rgba8: image.take(),
            premultiplied: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_and_thought_rasterize_text_wrap_and_mirror_only_the_tail() {
        let text = "Scratch <&>\nThe quick brown fox jumps over the lazy dog.";
        let render = |kind, left| {
            NativeTextRasterizer
                .rasterize_text_bubble(kind, text, left, 2.0)
                .unwrap()
        };
        let say = render(TextBubbleKind::Say, false);
        let left = render(TextBubbleKind::Say, true);
        let think = render(TextBubbleKind::Think, false);
        assert!(say.height > 2 * (LINE_HEIGHT + 2.0 * PADDING + STROKE + TAIL_HEIGHT) as u32);
        assert!(
            say.rgba8
                .chunks_exact(4)
                .any(|p| p == [0x57, 0x5e, 0x75, 255])
        );
        let body_bytes =
            (say.height - 2 * (TAIL_HEIGHT + STROKE) as u32 - 4) as usize * say.width as usize * 4;
        assert_eq!(say.rgba8[..body_bytes], left.rgba8[..body_bytes]);
        assert_ne!(say.rgba8[body_bytes..], left.rgba8[body_bytes..]);
        assert_ne!(say.rgba8[body_bytes..], think.rgba8[body_bytes..]);
    }
}
