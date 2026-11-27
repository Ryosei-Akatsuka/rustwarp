//! Palette and style hooks for addons that alter editor rendering.

use egui::{Color32, ImageSource};

use crate::{SettingsStore, settings_ui::color_from_json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuLabels {
    Both,
    Icons,
    Labels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Sprite,
    Costume,
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackAppearance {
    Script,
    Orphan,
    Flyout,
    Dragging,
}

#[derive(Clone, Copy, Debug)]
pub struct BlockColors {
    pub primary: Color32,
    pub secondary: Color32,
    pub tertiary: Color32,
    pub quaternary: Color32,
    pub text: Color32,
    pub icon_background: Color32,
    pub icon_border: Color32,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldColors {
    pub input: Color32,
    pub input_text: Color32,
    pub comment: Color32,
    pub comment_text: Color32,
    pub comment_border: Color32,
    pub dark_icons: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ShapeScale {
    pub padding: f32,
    pub corner: f32,
    pub notch: f32,
}

impl SettingsStore {
    pub fn bool_setting(&self, addon: &str, setting: &str) -> bool {
        self.setting(addon, setting)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    pub fn number_setting(&self, addon: &str, setting: &str) -> f64 {
        self.setting(addon, setting)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or_default()
    }

    pub fn string_setting(&self, addon: &str, setting: &str) -> &str {
        self.setting(addon, setting)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    }

    pub fn color_setting(&self, addon: &str, setting: &str) -> Option<Color32> {
        color_from_json(self.setting(addon, setting)?)
    }

    pub fn menu_labels(&self, viewport_width: f32) -> MenuLabels {
        if !self.enabled("custom-menu-bar") {
            return MenuLabels::Both;
        }
        match self.string_setting("custom-menu-bar", "menu-labels") {
            "icons" => MenuLabels::Icons,
            "labels" if viewport_width <= 1024.0 => MenuLabels::Both,
            "labels" => MenuLabels::Labels,
            _ => MenuLabels::Both,
        }
    }

    pub fn show_asset_delete(&self, kind: AssetKind) -> bool {
        let setting = match kind {
            AssetKind::Sprite => "sprites",
            AssetKind::Costume => "costumes",
            AssetKind::Sound => "sounds",
        };
        !self.enabled("hide-delete-button") || !self.bool_setting("hide-delete-button", setting)
    }

    pub fn stage_radius(&self, original: f32) -> f32 {
        if self.enabled("remove-curved-stage-border") {
            0.0
        } else {
            original
        }
    }

    pub fn block_opacity(&self, appearance: StackAppearance) -> f32 {
        if !self.enabled("transparent-orphans") {
            return 1.0;
        }
        let key = match appearance {
            StackAppearance::Script | StackAppearance::Flyout => "block",
            StackAppearance::Orphan => "orphan",
            StackAppearance::Dragging => "dragged",
        };
        1.0 - (self
            .number_setting("transparent-orphans", key)
            .clamp(0.0, 100.0)
            / 100.0) as f32
    }

    pub fn palette_icon(&self, category: &str) -> Option<ImageSource<'static>> {
        if !self.enabled("block-palette-icons") {
            return None;
        }
        macro_rules! icon {
            ($name:literal) => {
                ImageSource::Bytes {
                    uri: concat!("bytes://block-palette/", $name, "_icon.svg").into(),
                    bytes: egui::load::Bytes::Static(include_bytes!(concat!(
                        "../assets/block-palette/",
                        $name,
                        "_icon.svg",
                    ))),
                }
            };
        }
        Some(match category {
            "motion" => icon!("motion"),
            "looks" => icon!("looks"),
            "sound" | "sounds" => icon!("sound"),
            "events" | "event" => icon!("events"),
            "control" => icon!("control"),
            "sensing" => icon!("sensing"),
            "operators" => icon!("operators"),
            "variables" | "data" => icon!("variables"),
            "lists" | "data_lists" => icon!("list"),
            "myBlocks" | "more" => icon!("block"),
            _ => return None,
        })
    }

    pub fn block_colors(
        &self,
        category: &str,
        extension_color: Option<Color32>,
    ) -> Option<BlockColors> {
        if !self.enabled("editor-theme3") {
            return None;
        }
        let key = match category {
            "motion" => "motion-color",
            "looks" => "looks-color",
            "sound" | "sounds" => "sounds-color",
            "events" | "event" => "events-color",
            "control" => "control-color",
            "sensing" => "sensing-color",
            "operators" => "operators-color",
            "variables" | "data" => "data-color",
            "lists" | "data_lists" => "data-lists-color",
            "myBlocks" | "more" => "custom-color",
            "addons" | "a-b" => "sa-color",
            _ => "Pen-color",
        };
        let color = extension_color.or_else(|| self.color_setting("editor-theme3", key))?;
        let mode = self.string_setting("editor-theme3", "text");
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let rgb = [r, g, b];
        let normal = if mode == "black" {
            BlockColors {
                primary: color,
                secondary: toward_white(rgb, a, 0.6),
                tertiary: multiply(rgb, a, 0.65),
                quaternary: toward_white(rgb, a, 0.4),
                text: Color32::BLACK,
                icon_background: color,
                icon_border: multiply(rgb, a, 0.65),
            }
        } else {
            BlockColors {
                primary: color,
                secondary: multiply(rgb, a, 0.9),
                tertiary: multiply(rgb, a, 0.8),
                quaternary: multiply(rgb, a, 0.8),
                text: Color32::WHITE,
                icon_background: color,
                icon_border: multiply(rgb, a, 0.8),
            }
        };
        let background = match mode {
            "colorOnWhite" => Color32::WHITE,
            "colorOnBlack" => Color32::from_gray(40),
            _ => return Some(normal),
        };
        let shade = |weight: f64| {
            let bg = background.r() as f64;
            let mix =
                |channel: u8| ((1.0 - weight) * bg + weight * f64::from(channel)).round() as u8;
            Color32::from_rgb(mix(r), mix(g), mix(b))
        };
        let alpha = f64::from(a) / 255.0;
        let quaternary = shade(0.25 * alpha);
        Some(BlockColors {
            primary: background,
            secondary: shade(0.15 * alpha),
            tertiary: color,
            quaternary,
            text: color,
            icon_background: quaternary,
            icon_border: color,
        })
    }

    pub fn field_colors(&self) -> Option<FieldColors> {
        if !self.enabled("editor-theme3") {
            return None;
        }
        let input = self.color_setting("editor-theme3", "input-color")?;
        let comment = self.color_setting("editor-theme3", "comment-color")?;
        let mode = self.string_setting("editor-theme3", "text");
        let [r, g, b, a] = comment.to_srgba_unmultiplied();
        Some(FieldColors {
            input,
            input_text: contrast(input, mode == "black"),
            comment,
            comment_text: contrast(comment, false),
            comment_border: multiply([r, g, b], a, 0.7),
            dark_icons: matches!(mode, "black" | "colorOnWhite"),
        })
    }

    pub fn shape_scale(&self) -> ShapeScale {
        let factor = |key| {
            if self.enabled("custom-block-shape") {
                (self.number_setting("custom-block-shape", key) / 100.0) as f32
            } else {
                1.0
            }
        };
        ShapeScale {
            padding: factor("paddingSize"),
            corner: factor("cornerSize"),
            notch: factor("notchSize"),
        }
    }

    pub fn zebra_color(&self, color: Color32, same_color_depth: usize) -> Color32 {
        if !self.enabled("zebra-striping") || same_color_depth.is_multiple_of(2) {
            return color;
        }
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let factor = 1.0 - self.number_setting("zebra-striping", "intensity") / 100.0;
        if self.string_setting("zebra-striping", "shade") == "darker" {
            multiply([r, g, b], a, factor)
        } else {
            toward_white([r, g, b], a, factor)
        }
    }
}

fn multiply(rgb: [u8; 3], a: u8, factor: f64) -> Color32 {
    let [r, g, b] = rgb.map(|ch| (f64::from(ch) * factor).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn toward_white(rgb: [u8; 3], a: u8, factor: f64) -> Color32 {
    let [r, g, b] = rgb.map(|ch| (255.0 * (1.0 - factor) + f64::from(ch) * factor).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn contrast(color: Color32, black: bool) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied().map(f64::from);
    if r * 0.299 + g * 0.587 + b * 0.114 > 170.0 {
        if black {
            Color32::BLACK
        } else {
            Color32::from_rgb(0x57, 0x5e, 0x75)
        }
    } else {
        Color32::WHITE
    }
}
