//! Costume editor hooks for onion skins, vector transforms and tool defaults.

use egui::{Button, Color32, DragValue, Image, Pos2, Rect, Ui, Vec2, pos2, vec2};

use crate::{Addons, SettingsStore};

macro_rules! icon {
    ($name:literal) => {
        Image::from_bytes(
            concat!("bytes://onion-skinning/", $name, ".svg"),
            include_bytes!(concat!("../assets/paint/", $name, ".svg")).as_slice(),
        )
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

#[derive(Default)]
pub struct PaintAddons {
    onion: Option<OnionSettings>,
}

struct OnionSettings {
    show: bool,
    previous: usize,
    next: usize,
    opacity: f32,
    step: f32,
    behind: bool,
    tint: bool,
}

impl Addons {
    pub fn paint(&mut self) -> (&SettingsStore, &mut PaintAddons) {
        (&self.active, &mut self.paint)
    }
}

impl PaintAddons {
    pub fn show_onion_controls(
        &mut self,
        ui: &mut Ui,
        settings: &SettingsStore,
        theme: &rw_theme::Theme,
    ) {
        if !settings.enabled("onion-skinning") {
            return;
        }
        let onion = self
            .onion
            .get_or_insert_with(|| OnionSettings::new(settings));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let color = if onion.show {
                Color32::WHITE
            } else {
                theme.text_primary
            };
            let mut toggle = Button::image(icon!("toggle").tint(color)).min_size(vec2(31.2, 31.2));
            if onion.show {
                toggle = toggle.fill(theme.looks_secondary);
            }
            if ui
                .add(toggle)
                .on_hover_text("Toggle Onion Skinning")
                .clicked()
            {
                onion.show = !onion.show;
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
                        .min_size(vec2(31.2, 31.2)),
                )
                .on_hover_text("Onion Skinning Settings");
            egui::Popup::menu(&setup)
                .align(egui::RectAlign::TOP)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Previous costumes");
                        ui.add(DragValue::new(&mut onion.previous).range(0..=100));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Next costumes");
                        ui.add(DragValue::new(&mut onion.next).range(0..=100));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Opacity (%)");
                        ui.add(DragValue::new(&mut onion.opacity).range(0.0..=100.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Opacity step (%)");
                        ui.add(DragValue::new(&mut onion.step).range(0.0..=100.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Mode");
                        ui.selectable_value(&mut onion.tint, false, "Merge");
                        ui.selectable_value(&mut onion.tint, true, "Tint");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Layering");
                        ui.selectable_value(&mut onion.behind, false, "Front");
                        ui.selectable_value(&mut onion.behind, true, "Behind");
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
        let onion = self
            .onion
            .get_or_insert_with(|| OnionSettings::new(settings));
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
            stroke_width: self.number_setting(addon, "strokeSize").max(0.0) as f32,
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
        Some(Color32::from_rgb(
            channel("r")?,
            channel("g")?,
            channel("b")?,
        ))
    }
}

impl SettingsStore {
    pub fn copy_selected_bitmap(&self, png: &[u8]) -> bool {
        self.enabled("bitmap-copy") && crate::platform::Platform::new().copy_png(png)
    }
}
