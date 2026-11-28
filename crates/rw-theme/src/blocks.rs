//! scratch-blocks palettes and extension assets from TurboWarp's theme definitions.

use egui::Color32;
use egui::ecolor::{hsv_from_rgb, rgb_from_hsv};

use crate::theme::{hex, hexa};
use crate::{Accent, Mode, Theme};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockTheme {
    #[default]
    Three,
    Dark,
    HighContrast,
    /// The addon supplies the custom palette at runtime.
    Custom,
}

/// The four colors used to draw a block, including its field background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockColors {
    pub primary: Color32,
    pub secondary: Color32,
    pub tertiary: Color32,
    pub quaternary: Color32,
}

#[derive(Clone, Copy, Debug)]
pub struct BlockPalette {
    pub motion: BlockColors,
    pub looks: BlockColors,
    pub sounds: BlockColors,
    pub control: BlockColors,
    pub event: BlockColors,
    pub sensing: BlockColors,
    pub pen: BlockColors,
    pub operators: BlockColors,
    pub data: BlockColors,
    pub data_lists: BlockColors,
    pub more: BlockColors,
    pub addons: BlockColors,
    pub text: Color32,
    pub workspace: Color32,
    pub toolbox_hover: Color32,
    pub toolbox_selected: Color32,
    pub toolbox_text: Color32,
    pub toolbox: Color32,
    pub black_text: Color32,
    pub flyout: Color32,
    pub scrollbar: Color32,
    pub scrollbar_hover: Color32,
    pub text_field: Color32,
    pub text_field_text: Color32,
    pub insertion_marker: Color32,
    pub insertion_marker_opacity: f32,
    pub drag_shadow_opacity: f32,
    pub stack_glow: Color32,
    pub stack_glow_size: f32,
    pub stack_glow_opacity: f32,
    pub replacement_glow: Color32,
    pub replacement_glow_size: f32,
    pub replacement_glow_opacity: f32,
    pub colour_picker_stroke: Color32,
    pub field_shadow: Color32,
    pub drop_down_shadow: Color32,
    pub num_pad_background: Color32,
    pub num_pad_border: Color32,
    pub num_pad_active_background: Color32,
    pub num_pad_text: Color32,
    pub value_report_background: Color32,
    pub value_report_border: Color32,
    pub value_report_foreground: Color32,
    pub menu_hover: Color32,
    pub context_menu_background: Color32,
    pub context_menu_border: Color32,
    pub context_menu_foreground: Color32,
    pub context_menu_active_background: Color32,
    pub context_menu_disabled_foreground: Color32,
    pub flyout_label_color: Color32,
    pub checkbox_inactive_background: Color32,
    pub checkbox_inactive_border: Color32,
    pub checkbox_active_background: Color32,
    pub checkbox_active_border: Color32,
    pub checkbox_check: Color32,
    pub button_border: Color32,
    pub button_active_background: Color32,
    pub button_foreground: Color32,
    pub zoom_icon_filter: &'static str,
    pub grid_color: Color32,
}

const THREE: BlockPalette = BlockPalette {
    motion: BlockColors {
        primary: hex(0x4C97FF),
        secondary: hex(0x4280D7),
        tertiary: hex(0x3373CC),
        quaternary: hex(0x3373CC),
    },
    looks: BlockColors {
        primary: hex(0x9966FF),
        secondary: hex(0x855CD6),
        tertiary: hex(0x774DCB),
        quaternary: hex(0x774DCB),
    },
    sounds: BlockColors {
        primary: hex(0xCF63CF),
        secondary: hex(0xC94FC9),
        tertiary: hex(0xBD42BD),
        quaternary: hex(0xBD42BD),
    },
    control: BlockColors {
        primary: hex(0xFFAB19),
        secondary: hex(0xEC9C13),
        tertiary: hex(0xCF8B17),
        quaternary: hex(0xCF8B17),
    },
    event: BlockColors {
        primary: hex(0xFFBF00),
        secondary: hex(0xE6AC00),
        tertiary: hex(0xCC9900),
        quaternary: hex(0xCC9900),
    },
    sensing: BlockColors {
        primary: hex(0x5CB1D6),
        secondary: hex(0x47A8D1),
        tertiary: hex(0x2E8EB8),
        quaternary: hex(0x2E8EB8),
    },
    pen: BlockColors {
        primary: hex(0x0FBD8C),
        secondary: hex(0x0DA57A),
        tertiary: hex(0x0B8E69),
        quaternary: hex(0x0B8E69),
    },
    operators: BlockColors {
        primary: hex(0x59C059),
        secondary: hex(0x46B946),
        tertiary: hex(0x389438),
        quaternary: hex(0x389438),
    },
    data: BlockColors {
        primary: hex(0xFF8C1A),
        secondary: hex(0xFF8000),
        tertiary: hex(0xDB6E00),
        quaternary: hex(0xDB6E00),
    },
    data_lists: BlockColors {
        primary: hex(0xFF661A),
        secondary: hex(0xFF5500),
        tertiary: hex(0xE64D00),
        quaternary: hex(0xE64D00),
    },
    more: BlockColors {
        primary: hex(0xFF6680),
        secondary: hex(0xFF4D6A),
        tertiary: hex(0xFF3355),
        quaternary: hex(0xFF3355),
    },
    addons: BlockColors {
        primary: hex(0x29BEB8),
        secondary: hex(0x3AA8A4),
        tertiary: hex(0x3AA8A4),
        quaternary: hex(0x3AA8A4),
    },
    text: hex(0xFFFFFF),
    workspace: hex(0xF9F9F9),
    toolbox_hover: hex(0x4C97FF),
    toolbox_selected: hex(0xE9EEF2),
    toolbox_text: hex(0x575E75),
    toolbox: hex(0xFFFFFF),
    black_text: hex(0x575E75),
    flyout: hex(0xF9F9F9),
    scrollbar: hex(0xCECDCE),
    scrollbar_hover: hex(0xCECDCE),
    text_field: hex(0xFFFFFF),
    text_field_text: hex(0x575E75),
    insertion_marker: hex(0x000000),
    insertion_marker_opacity: 0.2,
    drag_shadow_opacity: 0.6,
    stack_glow: hex(0xFFF200),
    stack_glow_size: 4.0,
    stack_glow_opacity: 1.0,
    replacement_glow: hex(0xFFFFFF),
    replacement_glow_size: 2.0,
    replacement_glow_opacity: 1.0,
    colour_picker_stroke: hex(0xFFFFFF),
    field_shadow: hexa(0xFFFFFF4D),
    drop_down_shadow: hexa(0x0000004D),
    num_pad_background: hex(0x547AB2),
    num_pad_border: hex(0x435F91),
    num_pad_active_background: hex(0x435F91),
    num_pad_text: Color32::WHITE,
    value_report_background: hex(0xFFFFFF),
    value_report_border: hex(0xAAAAAA),
    value_report_foreground: hex(0x000000),
    menu_hover: hexa(0x00000033),
    context_menu_background: hex(0xFFFFFF),
    context_menu_border: hex(0xCCCCCC),
    context_menu_foreground: hex(0x000000),
    context_menu_active_background: hex(0xD6E9F8),
    context_menu_disabled_foreground: hex(0xCCCCCC),
    flyout_label_color: hex(0x575E75),
    checkbox_inactive_background: hex(0xFFFFFF),
    checkbox_inactive_border: hex(0xC8C8C8),
    checkbox_active_background: hex(0x4C97FF),
    checkbox_active_border: hex(0x3373CC),
    checkbox_check: hex(0xFFFFFF),
    button_border: hex(0xC6C6C6),
    button_active_background: hex(0xFFFFFF),
    button_foreground: hex(0x575E75),
    zoom_icon_filter: "none",
    grid_color: hex(0xDDDDDD),
};

const DARK: BlockPalette = BlockPalette {
    motion: BlockColors {
        primary: hex(0x0F1E33),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x4C97FF),
        quaternary: hex(0x4C97FF),
    },
    looks: BlockColors {
        primary: hex(0x1E1433),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x9966FF),
        quaternary: hex(0x9966FF),
    },
    sounds: BlockColors {
        primary: hex(0x291329),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xCF63CF),
        quaternary: hex(0xCF63CF),
    },
    control: BlockColors {
        primary: hex(0x332205),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xFFAB19),
        quaternary: hex(0xFFAB19),
    },
    event: BlockColors {
        primary: hex(0x332600),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xFFBF00),
        quaternary: hex(0xFFBF00),
    },
    sensing: BlockColors {
        primary: hex(0x12232A),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x5CB1D6),
        quaternary: hex(0x5CB1D6),
    },
    pen: BlockColors {
        primary: hex(0x03251C),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x0FBD8C),
        quaternary: hex(0x0FBD8C),
    },
    operators: BlockColors {
        primary: hex(0x112611),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x59C059),
        quaternary: hex(0x59C059),
    },
    data: BlockColors {
        primary: hex(0x331C05),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xFF8C1A),
        quaternary: hex(0xFF8C1A),
    },
    data_lists: BlockColors {
        primary: hex(0x331405),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xFF661A),
        quaternary: hex(0xFF661A),
    },
    more: BlockColors {
        primary: hex(0x331419),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0xFF6680),
        quaternary: hex(0xFF6680),
    },
    addons: BlockColors {
        primary: hex(0x0B3331),
        secondary: hex(0x4C4C4C),
        tertiary: hex(0x34E4D0),
        quaternary: hex(0x34E4D0),
    },
    text: hexa(0xFFFFFFB3),
    text_field_text: hex(0xE5E5E5),
    text_field: hex(0x4C4C4C),
    menu_hover: hexa(0xFFFFFF4D),
    ..THREE
};

const HIGH_CONTRAST: BlockPalette = BlockPalette {
    motion: BlockColors {
        primary: hex(0x80B5FF),
        secondary: hex(0xB3D2FF),
        tertiary: hex(0x3373CC),
        quaternary: hex(0xCCE1FF),
    },
    looks: BlockColors {
        primary: hex(0xCCB3FF),
        secondary: hex(0xDDCCFF),
        tertiary: hex(0x774DCB),
        quaternary: hex(0xEEE5FF),
    },
    sounds: BlockColors {
        primary: hex(0xE19DE1),
        secondary: hex(0xFFB3FF),
        tertiary: hex(0xBD42BD),
        quaternary: hex(0xFFCCFF),
    },
    control: BlockColors {
        primary: hex(0xFFBE4C),
        secondary: hex(0xFFDA99),
        tertiary: hex(0xCF8B17),
        quaternary: hex(0xFFE3B3),
    },
    event: BlockColors {
        primary: hex(0xFFD966),
        secondary: hex(0xFFECB3),
        tertiary: hex(0xCC9900),
        quaternary: hex(0xFFF2CC),
    },
    sensing: BlockColors {
        primary: hex(0x85C4E0),
        secondary: hex(0xAED8EA),
        tertiary: hex(0x2E8EB8),
        quaternary: hex(0xC2E2F0),
    },
    pen: BlockColors {
        primary: hex(0x13ECAF),
        secondary: hex(0x75F0CD),
        tertiary: hex(0x0B8E69),
        quaternary: hex(0xA3F5DE),
    },
    operators: BlockColors {
        primary: hex(0x7ECE7E),
        secondary: hex(0xB5E3B5),
        tertiary: hex(0x389438),
        quaternary: hex(0xDAF1DA),
    },
    data: BlockColors {
        primary: hex(0xFFA54C),
        secondary: hex(0xFFCC99),
        tertiary: hex(0xDB6E00),
        quaternary: hex(0xFFE5CC),
    },
    data_lists: BlockColors {
        primary: hex(0xFF9966),
        secondary: hex(0xFFCAB0),
        tertiary: hex(0xE64D00),
        quaternary: hex(0xFFDDCC),
    },
    more: BlockColors {
        primary: hex(0xFF99AA),
        secondary: hex(0xFFCCD5),
        tertiary: hex(0xFF3355),
        quaternary: hex(0xFFE5EA),
    },
    addons: BlockColors {
        primary: hex(0x34E4D0),
        secondary: hex(0x71E2D5),
        tertiary: hex(0x29B2A2),
        quaternary: hex(0x9EE2DB),
    },
    text: hex(0x000000),
    text_field_text: hex(0x000000),
    toolbox_text: hex(0x000000),
    black_text: hex(0x000000),
    toolbox_hover: hex(0x3373CC),
    insertion_marker: hex(0x000000),
    insertion_marker_opacity: 0.2,
    field_shadow: hexa(0xFFFFFF4D),
    drag_shadow_opacity: 0.6,
    menu_hover: hexa(0xFFFFFF4D),
    ..THREE
};

const GUI_DARK: BlockPalette = BlockPalette {
    insertion_marker: hex(0xCCCCCC),
    workspace: hex(0x1E1E1E),
    toolbox_selected: hex(0x1E1E1E),
    toolbox_text: hex(0xCCCCCC),
    toolbox: hex(0x111111),
    flyout: hex(0x111111),
    scrollbar: hex(0x666666),
    value_report_background: hex(0x1E1E1E),
    value_report_border: hex(0x333333),
    value_report_foreground: hex(0xEEEEEE),
    context_menu_background: hex(0x111111),
    context_menu_border: hexa(0xFFFFFF26),
    context_menu_foreground: hex(0xEEEEEE),
    context_menu_active_background: hex(0x2E2E2E),
    context_menu_disabled_foreground: hex(0x666666),
    flyout_label_color: hex(0xCCCCCC),
    checkbox_inactive_background: hex(0x222222),
    checkbox_inactive_border: hex(0xC8C8C8),
    button_border: hex(0xC6C6C6),
    button_active_background: hex(0x222222),
    button_foreground: hex(0xCCCCCC),
    zoom_icon_filter: "invert(100%)",
    grid_color: hex(0x484848),
    ..THREE
};

const RED: BlockPalette = BlockPalette {
    checkbox_active_background: hex(0xFF4C4C),
    checkbox_active_border: hex(0xCC3333),
    ..THREE
};

impl Default for BlockPalette {
    fn default() -> Self {
        THREE
    }
}

impl BlockTheme {
    pub const fn media_folder(self) -> &'static str {
        match self {
            Self::HighContrast => "blocks-media/high-contrast",
            _ => "blocks-media/default",
        }
    }

    /// Resolve custom extension colors. The default extension uses the palette's `pen` instead.
    /// `None` means the extension or editor-theme addon controls its own colors.
    pub fn custom_extension_colors(self, primary: Color32) -> Option<BlockColors> {
        let [r, g, b, _] = primary.to_srgba_unmultiplied();
        let (hue, sat, val) = hsv_from_rgb([r, g, b].map(|channel| f32::from(channel) / 255.0));
        let color = |saturation, value| {
            let [r, g, b] =
                rgb_from_hsv((hue, saturation, value)).map(|channel| (channel * 255.0) as u8);
            Color32::from_rgb(r, g, b)
        };
        match self {
            Self::Dark => Some(BlockColors {
                primary: color(sat, (val - 0.70).max(0.20)),
                secondary: hex(0x4C4C4C),
                tertiary: primary,
                quaternary: primary,
            }),
            Self::HighContrast => Some(BlockColors {
                primary: color((sat - 0.20).clamp(0.0, 0.50), (val + 0.20).clamp(0.80, 1.0)),
                secondary: color((sat - 0.40).clamp(0.0, 0.50), (val + 0.20).clamp(0.80, 1.0)),
                tertiary: color(sat, (val - 0.20).max(0.0)),
                quaternary: color((sat - 0.60).max(0.0), (val + 0.20).clamp(0.90, 1.0)),
            }),
            _ => None,
        }
    }

    /// Palette-aware block icon. Upstream uses the same image in the category menu.
    pub fn extension_icon(self, extension_id: &str) -> Option<&'static [u8]> {
        if self != Self::HighContrast {
            return None;
        }
        Some(match extension_id {
            "music" => include_bytes!("../assets/blocks/extensions/musicIcon.svg").as_slice(),
            "pen" => include_bytes!("../assets/blocks/extensions/penIcon.svg").as_slice(),
            "text2speech" => {
                include_bytes!("../assets/blocks/extensions/text2speechIcon.svg").as_slice()
            }
            "translate" => {
                include_bytes!("../assets/blocks/extensions/translateIcon.svg").as_slice()
            }
            "videoSensing" => {
                include_bytes!("../assets/blocks/extensions/videoSensingIcon.svg").as_slice()
            }
            _ => return None,
        })
    }

    /// High-contrast overrides, keyed by the path relative to `media_folder()`.
    pub fn media_override(self, path: &str) -> Option<&'static [u8]> {
        if self != Self::HighContrast {
            return None;
        }
        Some(match path {
            "comment-arrow-down.svg" => {
                include_bytes!("../assets/blocks/comment-arrow-down.svg").as_slice()
            }
            "comment-arrow-up.svg" => {
                include_bytes!("../assets/blocks/comment-arrow-up.svg").as_slice()
            }
            "delete-x.svg" => include_bytes!("../assets/blocks/delete-x.svg").as_slice(),
            "dropdown-arrow.svg" => {
                include_bytes!("../assets/blocks/dropdown-arrow.svg").as_slice()
            }
            "eyedropper.svg" => include_bytes!("../assets/blocks/eyedropper.svg").as_slice(),
            "icons/arrow_button.svg" => {
                include_bytes!("../assets/blocks/icons/arrow_button.svg").as_slice()
            }
            "repeat.svg" => include_bytes!("../assets/blocks/repeat.svg").as_slice(),
            "rotate-left.svg" => include_bytes!("../assets/blocks/rotate-left.svg").as_slice(),
            "rotate-right.svg" => include_bytes!("../assets/blocks/rotate-right.svg").as_slice(),
            "zoom-in.svg" => include_bytes!("../assets/blocks/zoom-in.svg").as_slice(),
            "zoom-out.svg" => include_bytes!("../assets/blocks/zoom-out.svg").as_slice(),
            "zoom-reset.svg" => include_bytes!("../assets/blocks/zoom-reset.svg").as_slice(),
            _ => return None,
        })
    }
}

impl Theme {
    /// The palette exported as Scratch Addons' editorTheme3 CSS variables.
    pub fn block_palette(&self) -> BlockPalette {
        let mut palette = match self.blocks {
            BlockTheme::Three | BlockTheme::Custom => THREE,
            BlockTheme::Dark => DARK,
            BlockTheme::HighContrast => HIGH_CONTRAST,
        };
        if self.mode == Mode::Dark {
            palette.insertion_marker = GUI_DARK.insertion_marker;
            palette.workspace = GUI_DARK.workspace;
            palette.toolbox_selected = GUI_DARK.toolbox_selected;
            palette.toolbox_text = GUI_DARK.toolbox_text;
            palette.toolbox = GUI_DARK.toolbox;
            palette.flyout = GUI_DARK.flyout;
            palette.scrollbar = GUI_DARK.scrollbar;
            palette.value_report_background = GUI_DARK.value_report_background;
            palette.value_report_border = GUI_DARK.value_report_border;
            palette.value_report_foreground = GUI_DARK.value_report_foreground;
            palette.context_menu_background = GUI_DARK.context_menu_background;
            palette.context_menu_border = GUI_DARK.context_menu_border;
            palette.context_menu_foreground = GUI_DARK.context_menu_foreground;
            palette.context_menu_active_background = GUI_DARK.context_menu_active_background;
            palette.context_menu_disabled_foreground = GUI_DARK.context_menu_disabled_foreground;
            palette.flyout_label_color = GUI_DARK.flyout_label_color;
            palette.checkbox_inactive_background = GUI_DARK.checkbox_inactive_background;
            palette.checkbox_inactive_border = GUI_DARK.checkbox_inactive_border;
            palette.button_border = GUI_DARK.button_border;
            palette.button_active_background = GUI_DARK.button_active_background;
            palette.button_foreground = GUI_DARK.button_foreground;
            palette.zoom_icon_filter = GUI_DARK.zoom_icon_filter;
            palette.grid_color = GUI_DARK.grid_color;
        }
        if matches!(self.accent, Accent::Red | Accent::Rainbow) {
            palette.checkbox_active_background = RED.checkbox_active_background;
            palette.checkbox_active_border = RED.checkbox_active_border;
        }
        palette
    }

    pub fn stage_block_palette(&self) -> BlockPalette {
        match self.blocks {
            BlockTheme::Three | BlockTheme::HighContrast => self.block_palette(),
            _ => Theme::default().block_palette(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_category_colors_match_turbowarp_themes() {
        // Three (default): reference/scratch-gui/src/lib/themes/blocks/three.js
        for mode in [Mode::Light, Mode::Dark] {
            let three = Theme::new(mode, Accent::Red, BlockTheme::Three).block_palette();
            assert_eq!(
                three.more,
                BlockColors {
                    primary: Color32::from_rgb(0xFF, 0x66, 0x80),
                    secondary: Color32::from_rgb(0xFF, 0x4D, 0x6A),
                    tertiary: Color32::from_rgb(0xFF, 0x33, 0x55),
                    quaternary: Color32::from_rgb(0xFF, 0x33, 0x55),
                }
            );
            assert_eq!(three.text, Color32::from_rgb(0xFF, 0xFF, 0xFF));
            assert_eq!(three.text_field, Color32::from_rgb(0xFF, 0xFF, 0xFF));
            assert_eq!(three.text_field_text, Color32::from_rgb(0x57, 0x5E, 0x75));
        }

        // Dark: reference/scratch-gui/src/lib/themes/blocks/dark.js
        for mode in [Mode::Light, Mode::Dark] {
            let dark = Theme::new(mode, Accent::Red, BlockTheme::Dark).block_palette();
            assert_eq!(
                dark.more,
                BlockColors {
                    primary: Color32::from_rgb(0x33, 0x14, 0x19),
                    secondary: Color32::from_rgb(0x4C, 0x4C, 0x4C),
                    tertiary: Color32::from_rgb(0xFF, 0x66, 0x80),
                    quaternary: Color32::from_rgb(0xFF, 0x66, 0x80),
                }
            );
            assert_eq!(dark.text, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3));
            assert_eq!(dark.text_field, Color32::from_rgb(0x4C, 0x4C, 0x4C));
            assert_eq!(dark.text_field_text, Color32::from_rgb(0xE5, 0xE5, 0xE5));
        }

        // HighContrast: reference/scratch-gui/src/lib/themes/blocks/high-contrast.js
        for mode in [Mode::Light, Mode::Dark] {
            let hc = Theme::new(mode, Accent::Red, BlockTheme::HighContrast).block_palette();
            assert_eq!(
                hc.more,
                BlockColors {
                    primary: Color32::from_rgb(0xFF, 0x99, 0xAA),
                    secondary: Color32::from_rgb(0xFF, 0xCC, 0xD5),
                    tertiary: Color32::from_rgb(0xFF, 0x33, 0x55),
                    quaternary: Color32::from_rgb(0xFF, 0xE5, 0xEA),
                }
            );
            assert_eq!(hc.text, Color32::from_rgb(0x00, 0x00, 0x00));
            assert_eq!(hc.text_field, Color32::from_rgb(0xFF, 0xFF, 0xFF));
            assert_eq!(hc.text_field_text, Color32::from_rgb(0x00, 0x00, 0x00));
        }
    }
}
