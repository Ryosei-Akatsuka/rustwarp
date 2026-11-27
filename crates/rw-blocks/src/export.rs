use std::fmt::Write;

use egui::{Color32, Pos2};

use crate::layout::{Script, Visual};
use crate::model::escape;

pub(crate) fn script_svg(script: &Script) -> String {
    let bounds = script.bounds.expand(1.0);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}">"#,
        bounds.width(),
        bounds.height(),
        bounds.min.x,
        bounds.min.y,
        bounds.width(),
        bounds.height(),
    );
    for block in &script.blocks {
        let [fill, _, stroke] = block.measure.colors;
        let _ = write!(
            svg,
            r#"<polygon fill="{}" stroke="{}" points=""#,
            color(fill),
            color(stroke)
        );
        for point in block.measure.outline.points() {
            let Pos2 { x, y } = point + block.at.to_vec2();
            let _ = write!(svg, "{x},{y} ");
        }
        svg.push_str("\"/>");
    }
    for block in &script.blocks {
        for decoration in &block.measure.decorations {
            if let Visual::Text {
                text,
                at,
                size,
                color: foreground,
            } = decoration
            {
                let at = *at + block.at.to_vec2();
                let _ = write!(
                    svg,
                    r#"<text x="{}" y="{}" dominant-baseline="central" font-family="Helvetica Neue, Arial, sans-serif" font-weight="500" font-size="{size}" fill="{}">"#,
                    at.x,
                    at.y,
                    color(*foreground),
                );
                escape(&mut svg, text);
                svg.push_str("</text>");
            }
        }
    }
    svg.push_str("</svg>");
    svg
}

fn color(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}
