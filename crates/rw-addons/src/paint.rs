//! Costume editor hooks for onion skins, paint-snap, vector transforms, stage eyedropper, and tool defaults.

use egui::{Button, Color32, DragValue, Image, Pos2, Rect, Ui, Vec2, pos2, vec2};

use crate::{Addons, SettingsStore};

macro_rules! icon {
    ($name:literal) => {
        Image::from_bytes(
            concat!("bytes://addon-paint/", $name, ".svg"),
            include_bytes!(concat!("../assets/paint/", $name, ".svg")).as_slice(),
        )
        // scratch-gui addons/onion-skinning/style.css:54 (width/height ~1rem = 16px inside 1.95rem button)
        .fit_to_exact_size(vec2(16.0, 16.0))
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnionLayer {
    pub costume: usize,
    pub opacity: f32,
    pub behind: bool,
    pub tint: Option<Color32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintDefaults {
    pub fill: Color32,
    pub stroke: Color32,
    pub stroke_width: f32,
    pub persist_last_colors: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SnapGuide {
    Point {
        x: f64,
        y: f64,
        color: Color32,
    },
    Line {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        color: Color32,
    },
}

#[derive(Clone, Debug)]
pub struct StageColorPatch {
    pub rgba: [u8; 4],
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
pub struct PaintAddons {
    onion: Option<OnionSettings>,
    onion_snapshot: Option<OnionSettings>,
    snap: Option<PaintSnapState>,
    snap_snapshot: Option<PaintSnapState>,
}

#[derive(Clone, PartialEq)]
struct OnionSettings {
    show: bool,
    previous: usize,
    next: usize,
    opacity: f32,
    step: f32,
    behind: bool,
    tint: bool,
}

#[derive(Clone, PartialEq)]
pub struct PaintSnapState {
    pub enabled: bool,
    pub threshold: f64,
    pub guide_color: Color32,
    pub page_edges: bool,
    pub page_center: bool,
    pub page_axes: bool,
    pub page_corners: bool,
    pub object_edges: bool,
    pub object_centers: bool,
    pub object_midlines: bool,
    pub object_corners: bool,
    pub box_center: bool,
    pub box_corners: bool,
    pub box_edge_mids: bool,
}

impl PaintSnapState {
    fn from_settings(settings: &SettingsStore) -> Self {
        let a = "paint-snap";
        let thresh = settings.number_setting(a, "threshold");
        // scratch-gui addons/paint-snap/_manifest_entry.js (`threshold`: min 4, max 100, default 10; `guide-color`: #ff0000)
        Self {
            enabled: settings.bool_setting(a, "enable-default"),
            threshold: if thresh.is_finite() && thresh >= 4.0 {
                thresh.clamp(4.0, 100.0)
            } else {
                10.0
            },
            guide_color: settings
                .color_setting(a, "guide-color")
                .unwrap_or(Color32::from_rgb(255, 0, 0)),
            page_edges: settings.bool_setting(a, "pageEdges"),
            page_center: settings.bool_setting(a, "pageCenter"),
            page_axes: settings.bool_setting(a, "pageAxes"),
            page_corners: settings.bool_setting(a, "pageCorners"),
            object_edges: settings.bool_setting(a, "objectEdges"),
            object_centers: settings.bool_setting(a, "objectCenters"),
            object_midlines: settings.bool_setting(a, "objectMidlines"),
            object_corners: settings.bool_setting(a, "objectCorners"),
            box_center: settings.bool_setting(a, "boxCenter"),
            box_corners: settings.bool_setting(a, "boxCorners"),
            box_edge_mids: settings.bool_setting(a, "boxEdgeMids"),
        }
    }
}

impl Addons {
    pub fn paint(&mut self) -> (&SettingsStore, &mut PaintAddons) {
        (&self.active, &mut self.paint)
    }
}

impl PaintAddons {
    fn sync_onion(&mut self, settings: &SettingsStore) -> &mut OnionSettings {
        let fresh = OnionSettings::new(settings);
        if self.onion_snapshot.as_ref() != Some(&fresh) {
            self.onion_snapshot = Some(fresh.clone());
            self.onion = Some(fresh);
        }
        self.onion
            .get_or_insert_with(|| OnionSettings::new(settings))
    }

    pub fn sync_snap(&mut self, settings: &SettingsStore) -> &mut PaintSnapState {
        let fresh = PaintSnapState::from_settings(settings);
        if self.snap_snapshot.as_ref() != Some(&fresh) {
            self.snap_snapshot = Some(fresh.clone());
            self.snap = Some(fresh);
        }
        self.snap
            .get_or_insert_with(|| PaintSnapState::from_settings(settings))
    }

    pub fn snap_active(&mut self, settings: &SettingsStore) -> Option<PaintSnapState> {
        if !settings.enabled("paint-snap") {
            return None;
        }
        let state = self.sync_snap(settings);
        state.enabled.then(|| state.clone())
    }

    pub fn show_snap_controls(
        &mut self,
        ui: &mut Ui,
        settings: &SettingsStore,
        theme: &rw_theme::Theme,
    ) {
        if !settings.enabled("paint-snap") {
            return;
        }
        let snap = self.sync_snap(settings);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let color = if snap.enabled {
                Color32::WHITE
            } else {
                theme.text_primary
            };
            // scratch-gui addons/onion-skinning/style.css:30-31 (width/height: 1.95rem = 31.2px)
            let mut toggle = Button::image(icon!("snap").tint(color)).min_size(vec2(31.2, 31.2));
            if snap.enabled {
                toggle = toggle.fill(theme.looks_secondary);
            }
            if ui
                .add(toggle)
                .on_hover_text(rw_i18n::addon_msg_or("paint-snap/toggle", "Toggle Snapping"))
                .clicked()
            {
                snap.enabled = !snap.enabled;
            }
            let setup = ui
                .add(
                    Button::image(icon!("settings").tint(theme.text_primary))
                        .min_size(vec2(31.2, 31.2)), // scratch-gui addons/onion-skinning/style.css:30-31 (1.95rem)
                )
                .on_hover_text(rw_i18n::addon_msg_or(
                    "paint-snap/settings",
                    "Snapping Settings",
                ));
            egui::Popup::menu(&setup)
                .align(egui::RectAlign::TOP)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    // scratch-gui addons/paint-snap/userstyle.css:23-24 (`min-width: 15em` ≈ 210px at 14px)
                    ui.set_min_width(210.0);
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "paint-snap/threshold",
                            "Snapping distance",
                        ));
                        ui.add(DragValue::new(&mut snap.threshold).range(4.0..=100.0));
                    });
                    ui.separator();
                    ui.label(rw_i18n::addon_msg_or("paint-snap/snapTo", "Snap to"));
                    ui.checkbox(
                        &mut snap.page_center,
                        rw_i18n::addon_msg_or("paint-snap/pageCenter", "Page center"),
                    );
                    ui.checkbox(
                        &mut snap.page_axes,
                        rw_i18n::addon_msg_or("paint-snap/pageAxes", "Page x and y axes"),
                    );
                    ui.checkbox(
                        &mut snap.page_edges,
                        rw_i18n::addon_msg_or("paint-snap/pageEdges", "Page edges"),
                    );
                    ui.checkbox(
                        &mut snap.page_corners,
                        rw_i18n::addon_msg_or("paint-snap/pageCorners", "Page corners"),
                    );
                    ui.checkbox(
                        &mut snap.object_edges,
                        rw_i18n::addon_msg_or("paint-snap/objectEdges", "Object edges"),
                    );
                    ui.checkbox(
                        &mut snap.object_centers,
                        rw_i18n::addon_msg_or("paint-snap/objectCenters", "Object centers"),
                    );
                    ui.checkbox(
                        &mut snap.object_midlines,
                        rw_i18n::addon_msg_or("paint-snap/objectMidlines", "Object midlines"),
                    );
                    ui.checkbox(
                        &mut snap.object_corners,
                        rw_i18n::addon_msg_or("paint-snap/objectCorners", "Object corners"),
                    );
                    ui.separator();
                    ui.label(rw_i18n::addon_msg_or("paint-snap/snapFrom", "Snap from"));
                    ui.checkbox(
                        &mut snap.box_center,
                        rw_i18n::addon_msg_or("paint-snap/boxCenter", "Selection center"),
                    );
                    ui.checkbox(
                        &mut snap.box_corners,
                        rw_i18n::addon_msg_or("paint-snap/boxCorners", "Selection corners"),
                    );
                    ui.checkbox(
                        &mut snap.box_edge_mids,
                        rw_i18n::addon_msg_or("paint-snap/boxEdgeMids", "Selection edge midpoints"),
                    );
                });
        });
    }

    pub fn show_onion_controls(
        &mut self,
        ui: &mut Ui,
        settings: &SettingsStore,
        theme: &rw_theme::Theme,
    ) {
        if !settings.enabled("onion-skinning") {
            return;
        }
        let onion = self.sync_onion(settings);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let color = if onion.show {
                Color32::WHITE
            } else {
                theme.text_primary
            };
            // scratch-gui addons/onion-skinning/style.css:30-31 (width/height: 1.95rem = 31.2px)
            let mut toggle = Button::image(icon!("toggle").tint(color)).min_size(vec2(31.2, 31.2));
            if onion.show {
                toggle = toggle.fill(theme.looks_secondary);
            }
            if ui
                .add(toggle)
                .on_hover_text(rw_i18n::addon_msg_or(
                    "onion-skinning/toggle",
                    "Toggle Onion Skinning",
                ))
                .clicked()
            {
                onion.show = !onion.show;
                // scratch-gui addons/onion-skinning/userscript.js: default fallback when enabling with 0
                if onion.show {
                    if onion.previous == 0 && onion.next == 0 {
                        onion.previous = 1;
                    }
                    if onion.opacity == 0.0 {
                        onion.opacity = 25.0;
                    }
                }
            }
            let setup = ui
                .add(
                    Button::image(icon!("settings").tint(theme.text_primary))
                        .min_size(vec2(31.2, 31.2)), // scratch-gui addons/onion-skinning/style.css:30-31 (1.95rem)
                )
                .on_hover_text(rw_i18n::addon_msg_or(
                    "onion-skinning/settings",
                    "Onion Skinning Settings",
                ));
            egui::Popup::menu(&setup)
                .align(egui::RectAlign::TOP)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "onion-skinning/previous",
                            "Previous costumes",
                        ));
                        ui.add(DragValue::new(&mut onion.previous).range(0..=100));
                    });
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "onion-skinning/next",
                            "Next costumes",
                        ));
                        ui.add(DragValue::new(&mut onion.next).range(0..=100));
                    });
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "onion-skinning/opacity",
                            "Opacity (%)",
                        ));
                        ui.add(DragValue::new(&mut onion.opacity).range(0.0..=100.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "onion-skinning/opacityStep",
                            "Opacity step (%)",
                        ));
                        ui.add(DragValue::new(&mut onion.step).range(0.0..=100.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or("onion-skinning/mode", "Mode"));
                        ui.selectable_value(
                            &mut onion.tint,
                            false,
                            rw_i18n::addon_msg_or("onion-skinning/merge", "Merge"),
                        );
                        ui.selectable_value(
                            &mut onion.tint,
                            true,
                            rw_i18n::addon_msg_or("onion-skinning/tint", "Tint"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(rw_i18n::addon_msg_or(
                            "onion-skinning/layering",
                            "Layering",
                        ));
                        ui.selectable_value(
                            &mut onion.behind,
                            false,
                            rw_i18n::addon_msg_or("onion-skinning/front", "Front"),
                        );
                        ui.selectable_value(
                            &mut onion.behind,
                            true,
                            rw_i18n::addon_msg_or("onion-skinning/behind", "Behind"),
                        );
                    });
                    onion.show &= (onion.previous != 0 || onion.next != 0) && onion.opacity != 0.0;
                });
        });
    }

    pub fn onion_layers(
        &mut self,
        settings: &SettingsStore,
        index: usize,
        total: usize,
    ) -> Vec<OnionLayer> {
        if !settings.enabled("onion-skinning") || index >= total {
            return Vec::new();
        }
        let onion = self.sync_onion(settings);
        if !onion.show {
            return Vec::new();
        }
        let start = index.saturating_sub(onion.previous);
        let end = index.saturating_add(onion.next).min(total - 1);
        (start..=end)
            .filter(|&costume| costume != index)
            .filter_map(|costume| {
                let distance = costume.abs_diff(index) - 1;
                let opacity = (onion.opacity - distance as f32 * onion.step) / 100.0;
                if opacity <= 0.0 {
                    return None;
                }
                let tint = onion
                    .tint
                    .then(|| {
                        let key = if costume < index {
                            "beforeTint"
                        } else {
                            "afterTint"
                        };
                        settings.color_setting("onion-skinning", key)
                    })
                    .flatten();
                Some(OnionLayer {
                    costume,
                    opacity,
                    behind: onion.behind,
                    tint,
                })
            })
            .collect()
    }
}

/// Compute `paint-snap` movement adjustment & visual guides for dragging `moving` (`[x0,y0,x1,y1]`).
pub fn compute_snap_move(
    state: &PaintSnapState,
    moving: [f64; 4],
    board: [f64; 4],
    siblings: &[[f64; 4]],
    zoom: f64,
) -> ([f64; 2], Vec<SnapGuide>) {
    let thresh = state.threshold / zoom.max(0.05);
    let mut from_pts: Vec<[f64; 2]> = Vec::new();
    let [mx0, my0, mx1, my1] = moving;
    let mcx = (mx0 + mx1) * 0.5;
    let mcy = (my0 + my1) * 0.5;
    if state.box_center {
        from_pts.push([mcx, mcy]);
    }
    if state.box_corners {
        from_pts.extend([[mx0, my0], [mx1, my0], [mx0, my1], [mx1, my1]]);
    }
    if state.box_edge_mids {
        from_pts.extend([[mcx, my0], [mcx, my1], [mx0, mcy], [mx1, mcy]]);
    }
    if from_pts.is_empty() {
        return ([0.0, 0.0], Vec::new());
    }

    let [bx0, by0, bx1, by1] = board;
    let bcx = (bx0 + bx1) * 0.5;
    let bcy = (by0 + by1) * 0.5;

    let mut point_targets: Vec<[f64; 2]> = Vec::new();
    let mut x_targets: Vec<f64> = Vec::new();
    let mut y_targets: Vec<f64> = Vec::new();

    if state.page_center {
        point_targets.push([bcx, bcy]);
    }
    if state.page_corners {
        point_targets.extend([[bx0, by0], [bx1, by0], [bx0, by1], [bx1, by1]]);
    }
    if state.page_axes {
        x_targets.push(bcx);
        y_targets.push(bcy);
    }
    if state.page_edges {
        x_targets.extend([bx0, bx1]);
        y_targets.extend([by0, by1]);
    }
    for &[sx0, sy0, sx1, sy1] in siblings {
        let scx = (sx0 + sx1) * 0.5;
        let scy = (sy0 + sy1) * 0.5;
        if state.object_centers {
            point_targets.push([scx, scy]);
        }
        if state.object_corners {
            point_targets.extend([[sx0, sy0], [sx1, sy0], [sx0, sy1], [sx1, sy1]]);
        }
        if state.object_midlines {
            x_targets.push(scx);
            y_targets.push(scy);
        }
        if state.object_edges {
            x_targets.extend([sx0, sx1]);
            y_targets.extend([sy0, sy1]);
        }
    }

    // Priority 1: point targets
    let mut best_pt: Option<(f64, [f64; 2], [f64; 2])> = None;
    for &f in &from_pts {
        for &t in &point_targets {
            let d = (t[0] - f[0]).hypot(t[1] - f[1]);
            if d <= thresh && best_pt.is_none_or(|(bd, _, _)| d < bd) {
                best_pt = Some((d, [t[0] - f[0], t[1] - f[1]], t));
            }
        }
    }
    if let Some((_, delta, target)) = best_pt {
        return (
            delta,
            vec![SnapGuide::Point {
                x: target[0],
                y: target[1],
                color: state.guide_color,
            }],
        );
    }

    // Priority 2: independent X and Y axis lines
    let mut best_x: Option<(f64, f64, f64)> = None;
    let mut best_y: Option<(f64, f64, f64)> = None;
    for &f in &from_pts {
        for &tx in &x_targets {
            let d = (tx - f[0]).abs();
            if d <= thresh && best_x.is_none_or(|(bd, _, _)| d < bd) {
                best_x = Some((d, tx - f[0], tx));
            }
        }
        for &ty in &y_targets {
            let d = (ty - f[1]).abs();
            if d <= thresh && best_y.is_none_or(|(bd, _, _)| d < bd) {
                best_y = Some((d, ty - f[1], ty));
            }
        }
    }
    let mut delta = [0.0, 0.0];
    let mut guides = Vec::new();
    if let Some((_, dx, tx)) = best_x {
        delta[0] = dx;
        guides.push(SnapGuide::Line {
            x0: tx,
            y0: by0 - 2000.0,
            x1: tx,
            y1: by1 + 2000.0,
            color: state.guide_color,
        });
    }
    if let Some((_, dy, ty)) = best_y {
        delta[1] = dy;
        guides.push(SnapGuide::Line {
            x0: bx0 - 2000.0,
            y0: ty,
            x1: bx1 + 2000.0,
            y1: ty,
            color: state.guide_color,
        });
    }
    (delta, guides)
}

/// Compute `paint-snap` delta adjustment & guides for handle scaling.
#[allow(clippy::too_many_arguments)]
pub fn compute_snap_scale(
    state: &PaintSnapState,
    bounds: [f64; 4],
    handle_x: i8,
    handle_y: i8,
    delta: [f64; 2],
    board: [f64; 4],
    siblings: &[[f64; 4]],
    zoom: f64,
) -> ([f64; 2], Vec<SnapGuide>) {
    let thresh = state.threshold / zoom.max(0.05);
    let [bx0, by0, bx1, by1] = board;
    let bcx = (bx0 + bx1) * 0.5;
    let bcy = (by0 + by1) * 0.5;
    let mut x_targets = Vec::new();
    let mut y_targets = Vec::new();
    if state.page_axes || state.page_center {
        x_targets.push(bcx);
        y_targets.push(bcy);
    }
    if state.page_edges || state.page_corners {
        x_targets.extend([bx0, bx1]);
        y_targets.extend([by0, by1]);
    }
    for &[sx0, sy0, sx1, sy1] in siblings {
        if state.object_midlines || state.object_centers {
            x_targets.push((sx0 + sx1) * 0.5);
            y_targets.push((sy0 + sy1) * 0.5);
        }
        if state.object_edges || state.object_corners {
            x_targets.extend([sx0, sx1]);
            y_targets.extend([sy0, sy1]);
        }
    }

    let mut out = delta;
    let mut guides = Vec::new();
    if handle_x != 0 {
        let edge_x = if handle_x > 0 { bounds[2] } else { bounds[0] } + delta[0];
        if let Some((_, tx)) = x_targets
            .iter()
            .map(|&tx| ((tx - edge_x).abs(), tx))
            .filter(|&(d, _)| d <= thresh)
            .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            out[0] += tx - edge_x;
            guides.push(SnapGuide::Line {
                x0: tx,
                y0: by0 - 2000.0,
                x1: tx,
                y1: by1 + 2000.0,
                color: state.guide_color,
            });
        }
    }
    if handle_y != 0 {
        let edge_y = if handle_y > 0 { bounds[3] } else { bounds[1] } + delta[1];
        if let Some((_, ty)) = y_targets
            .iter()
            .map(|&ty| ((ty - edge_y).abs(), ty))
            .filter(|&(d, _)| d <= thresh)
            .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            out[1] += ty - edge_y;
            guides.push(SnapGuide::Line {
                x0: bx0 - 2000.0,
                y0: ty,
                x1: bx1 + 2000.0,
                y1: ty,
                color: state.guide_color,
            });
        }
    }
    (out, guides)
}

impl OnionSettings {
    fn new(settings: &SettingsStore) -> Self {
        let get = |key| {
            settings
                .number_setting("onion-skinning", key)
                .clamp(0.0, 100.0)
        };
        Self {
            show: settings.bool_setting("onion-skinning", "default"),
            previous: get("previous") as usize,
            next: get("next") as usize,
            opacity: get("opacity") as f32,
            step: get("opacityStep") as f32,
            behind: settings.string_setting("onion-skinning", "layering") == "behind",
            tint: settings.string_setting("onion-skinning", "mode") == "tint",
        }
    }
}

impl SettingsStore {
    pub fn paint_defaults(&self) -> Option<PaintDefaults> {
        let addon = "default-costume-editor-color";
        if !self.enabled(addon) {
            return None;
        }
        Some(PaintDefaults {
            fill: self.color_setting(addon, "fill")?,
            stroke: self.color_setting(addon, "stroke")?,
            stroke_width: self.number_setting(addon, "strokeSize").clamp(0.0, 100.0) as f32,
            persist_last_colors: self.bool_setting(addon, "persistence"),
        })
    }

    pub fn paste_offset(&self, offset: Vec2) -> Vec2 {
        if self.enabled("disable-paste-offset") {
            Vec2::ZERO
        } else {
            offset
        }
    }

    pub fn paint_shear(
        &self,
        bounds: Rect,
        handle: Pos2,
        delta: Vec2,
        centered: bool,
    ) -> Option<(Pos2, Vec2)> {
        if !self.enabled("paint-skew") || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return None;
        }
        let center = bounds.center();
        let relative = handle - center;
        let pivot = if centered { center } else { center - relative };
        let mult = if centered { 2.0 } else { 1.0 };
        let shear_x = if relative.y.abs() > 0.0 {
            relative.y.signum() * delta.x * mult / bounds.height()
        } else {
            0.0
        };
        let shear_y = if relative.x.abs() > 0.0 {
            relative.x.signum() * delta.y * mult / bounds.width()
        } else {
            0.0
        };
        Some((pivot, vec2(shear_x, shear_y)))
    }
}

pub fn tint_onion_rgba(pixels: &mut [u8], color: Color32) {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        let average =
            (f64::from(pixel[0]) + f64::from(pixel[1]) + f64::from(pixel[2])) / (255.0 * 3.0);
        let weight = average / 1.5 + (1.0 - 1.0 / 1.5);
        for (channel, reference) in pixel[0..3].iter_mut().zip([r, g, b]) {
            *channel = (f64::from(reference) * weight).round_ties_even() as u8;
        }
    }
}

pub fn shear_point(point: Pos2, pivot: Pos2, shear: Vec2) -> Pos2 {
    let local = point - pivot;
    pos2(point.x + shear.x * local.y, point.y + shear.y * local.x)
}

pub fn shade_gradient() -> Image<'static> {
    Image::from_bytes(
        "bytes://addon-paint/sv-gr.png",
        include_bytes!("../assets/paint/sv-gr.png").as_slice(),
    )
}

impl Addons {
    /// Copy a single selected bitmap, using its PNG bytes from the paint model.
    pub fn copy_bitmap(&self, png: &[u8]) -> bool {
        self.active.enabled("bitmap-copy") && self.platform.copy_png(png)
    }

    /// Sample the VM renderer using a position inside the stage in CSS coordinates.
    pub fn pick_stage_color(&self, stage: Rect, pointer: Pos2) -> Option<Color32> {
        if !self.active.enabled("pick-colors-from-stage") || !stage.contains(pointer) {
            return None;
        }
        let cursor = pointer - stage.min;
        let color = self.invoke(
            "stageColor",
            &serde_json::json!({ "x": cursor.x, "y": cursor.y }),
        )?;
        let channel = |name| u8::try_from(color.get(name)?.as_u64()?).ok();
        let a = channel("a").unwrap_or(255);
        Some(Color32::from_rgba_unmultiplied(
            channel("r")?,
            channel("g")?,
            channel("b")?,
            a,
        ))
    }

    /// Sample a magnifying loupe patch around `pointer` on the Stage for `pick-colors-from-stage`.
    pub fn stage_color_patch(
        &self,
        stage: Rect,
        pointer: Pos2,
        radius: u32,
    ) -> Option<StageColorPatch> {
        if !self.active.enabled("pick-colors-from-stage") || !stage.contains(pointer) {
            return None;
        }
        let cursor = pointer - stage.min;
        let val = self.invoke(
            "stageColorPatch",
            &serde_json::json!({ "x": cursor.x, "y": cursor.y, "radius": radius }),
        )?;
        let width = u32::try_from(val.get("width")?.as_u64()?).ok()?;
        let height = u32::try_from(val.get("height")?.as_u64()?).ok()?;
        let rgba_arr = val.get("rgba")?.as_array()?;
        if rgba_arr.len() != 4 {
            return None;
        }
        let rgba = [
            rgba_arr[0].as_u64()? as u8,
            rgba_arr[1].as_u64()? as u8,
            rgba_arr[2].as_u64()? as u8,
            rgba_arr[3].as_u64()? as u8,
        ];
        let pixels: Vec<u8> = val
            .get("pixels")?
            .as_array()?
            .iter()
            .filter_map(|v| v.as_u64().map(|n| n as u8))
            .collect();
        if pixels.len() != (width as usize) * (height as usize) * 4 {
            return None;
        }
        Some(StageColorPatch {
            rgba,
            width,
            height,
            pixels,
        })
    }
}

impl SettingsStore {
    pub fn copy_selected_bitmap(&self, png: &[u8]) -> bool {
        self.enabled("bitmap-copy") && crate::platform::Platform::new().copy_png(png)
    }
}
