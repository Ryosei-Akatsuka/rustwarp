//! `components/waveform/waveform.jsx` のパス生成と描画。
//!
//! JS 側は 600x160 の SVG viewBox に Q（二次ベジェ）で波形の輪郭を描く。
//! ここでは同じ点列・同じ制御点から折れ線にサンプリングして egui で塗りつぶす。
//! 色は waveform.css の `hsl(300, 54%, 72%)`（塗り）と `$sound-tertiary`（線）。

use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

/// waveform.css の塗り色 `hsl(300, 54%, 72%)`。
pub const WAVEFORM_FILL: Color32 = Color32::from_rgb(0xDE, 0x91, 0xDE);
/// `$sound-tertiary` = `hsla(300, 48%, 50%, 1)`。
pub const WAVEFORM_STROKE: Color32 = Color32::from_rgb(0xBD, 0x42, 0xBD);

/// SVG の viewBox サイズ（sound-editor.jsx の `<Waveform width={600} height={160} />`）。
pub const VIEWBOX_WIDTH: f32 = 600.0;
pub const VIEWBOX_HEIGHT: f32 = 160.0;

/// サンプリング済みの波形の輪郭（viewBox 座標、y は下向き）。
#[derive(Clone, Debug, Default)]
pub struct Waveform {
    pub points: Vec<Pos2>,
}

impl Waveform {
    /// `data`（1024 サンプルごとの RMS）から JS と同じ点列を作る。
    pub fn from_levels(levels: &[f32], width: f32, height: f32) -> Self {
        let filtered = filter_levels(levels, width);
        let mut outline = outline_points(&filtered, width, height);
        outline.push(Pos2::new(0.0, 0.0)); // パスの `M0 0` と閉路
        let points = sample_quadratics(&outline);
        Self { points }
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// 波形を `rect` に描く。`rect` は SVG のビューポート（waveform-container の内側）。
    pub fn paint(&self, painter: &egui::Painter, rect: Rect) {
        if self.points.len() < 3 || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let scale = Vec2::new(rect.width() / VIEWBOX_WIDTH, rect.height() / VIEWBOX_HEIGHT);
        let points: Vec<Pos2> = self
            .points
            .iter()
            .map(|p| Pos2::new(rect.left() + p.x * scale.x, rect.top() + p.y * scale.y))
            .collect();
        // Each edge above or below the baseline bounds a strip. Using those
        // strips also fills concave waveforms, which egui's polygon fill cannot.
        let center_y = rect.center().y;
        let mut fill = Mesh::default();
        for &point in &points {
            fill.colored_vertex(point, WAVEFORM_FILL);
            fill.colored_vertex(Pos2::new(point.x, center_y), WAVEFORM_FILL);
        }
        for vertex in 0..points.len() as u32 - 1 {
            let a = 2 * vertex;
            fill.add_triangle(a, a + 1, a + 2);
            fill.add_triangle(a + 1, a + 3, a + 2);
        }
        painter.add(Shape::mesh(fill));
        painter.add(Shape::Path(egui::epaint::PathShape {
            points,
            closed: true,
            fill: Color32::TRANSPARENT,
            stroke: Stroke::new(scale.x, WAVEFORM_STROKE).into(),
        }));
    }
}

/// `takeEveryN = Math.ceil(data.length / width)` で間引く。
fn filter_levels(levels: &[f32], width: f32) -> Vec<f32> {
    if levels.is_empty() || width <= 0.0 {
        return Vec::new();
    }
    let take_every_n = (levels.len() as f64 / width as f64).ceil() as usize;
    let mut filtered: Vec<f32> = if take_every_n <= 1 {
        levels.to_vec()
    } else {
        levels.iter().step_by(take_every_n).copied().collect()
    };
    if filtered.len() == 1 {
        filtered.push(filtered[0]);
    }
    filtered
}

/// JS の points 配列（上辺 → 折り返し → 下辺）。y は +下 / -上、中心は 0。
fn outline_points(filtered: &[f32], width: f32, height: f32) -> Vec<Pos2> {
    if filtered.is_empty() {
        return Vec::new();
    }
    let max_index = filtered.len() - 1;
    let mut points = Vec::with_capacity(filtered.len() * 2);
    for (i, &v) in filtered.iter().enumerate() {
        let x = if max_index == 0 { 0.0 } else { width * (i as f32 / max_index as f32) };
        points.push(Pos2::new(x, height * v / 2.0));
    }
    for (i, &v) in filtered.iter().rev().enumerate() {
        let x = if max_index == 0 { width } else { width * (1.0 - (i as f32 / max_index as f32)) };
        points.push(Pos2::new(x, -height * v / 2.0));
    }
    points
}

/// JS の `Q x y midX midY` 列を折れ線に展開する。
/// `outline` の最後の点 (0,0) が `Z` 前の暗黙の始点。
fn sample_quadratics(outline: &[Pos2]) -> Vec<Pos2> {
    if outline.len() < 2 {
        return Vec::new();
    }
    const STEPS: usize = 8;
    let n = outline.len() - 1; // 最後の 1 点は始点 (0,0)
    let mut out = Vec::with_capacity(n * STEPS + 2);
    out.push(Pos2::new(outline[n].x, transform_y(outline[n].y)));
    for i in 0..n {
        let control = outline[i];
        let next = outline[(i + 1) % n];
        let end = Pos2::new((control.x + next.x) / 2.0, (control.y + next.y) / 2.0);
        let start = out[out.len() - 1];
        let control = Pos2::new(control.x, transform_y(control.y));
        let end = Pos2::new(end.x, transform_y(end.y));
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let mt = 1.0 - t;
            let x = mt * mt * start.x + 2.0 * mt * t * control.x + t * t * end.x;
            let y = mt * mt * start.y + 2.0 * mt * t * control.y + t * t * end.y;
            out.push(Pos2::new(x, y));
        }
    }
    out
}

/// `g transform="scale(1,-1) translate(0,-height/2)"` 相当。
fn transform_y(y: f32) -> f32 {
    VIEWBOX_HEIGHT / 2.0 - y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_levels_like_waveform_jsx() {
        let levels: Vec<f32> = (0..1500).map(|i| (i % 10) as f32 / 10.0).collect();
        // ceil(1500 / 600) = 3
        let filtered = filter_levels(&levels, 600.0);
        assert_eq!(filtered.len(), 500);
        assert_eq!(filtered[0], levels[0]);
        assert_eq!(filtered[1], levels[3]);
    }

    #[test]
    fn duplicates_single_level() {
        let filtered = filter_levels(&[0.5], 600.0);
        assert_eq!(filtered, vec![0.5, 0.5]);
    }

    #[test]
    fn outline_matches_js_points() {
        let points = outline_points(&[0.0, 1.0], 600.0, 160.0);
        assert_eq!(
            points,
            vec![
                Pos2::new(0.0, 0.0),
                Pos2::new(600.0, 80.0),
                Pos2::new(600.0, -80.0),
                Pos2::new(0.0, 0.0),
            ]
        );
    }

    #[test]
    fn waveform_is_vertically_centered_and_flipped() {
        let waveform = Waveform::from_levels(&[1.0, 1.0], 600.0, 160.0);
        let min_y = waveform.points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = waveform.points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        // 振幅 1.0 -> 高さ 160 の全体。中心は 80。
        assert!((min_y - 0.0).abs() < 0.01, "min {min_y}");
        assert!((max_y - 160.0).abs() < 0.01, "max {max_y}");
        assert!(waveform.points.iter().all(|p| p.x >= -0.01 && p.x <= 600.01));
    }

    #[test]
    fn empty_levels_produce_empty_waveform() {
        assert!(Waveform::from_levels(&[], 600.0, 160.0).is_empty());
    }
}
