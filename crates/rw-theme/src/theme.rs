// GUI palettes from TurboWarp scratch-gui, src/lib/themes/{gui,accent}/.

use egui::{Color32, Mesh, Painter, Rect, pos2};

use crate::blocks::BlockTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Red,
    Purple,
    Blue,
    Rainbow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Light,
    Dark,
}

/// A horizontal CSS gradient with normalized stop positions.
#[derive(Clone, Copy, Debug)]
pub struct LinearGradient {
    pub css: &'static str,
    pub stops: &'static [(f32, Color32)],
}

impl LinearGradient {
    pub fn paint(self, painter: &Painter, rect: Rect) {
        let mut mesh = Mesh::default();
        for &(stop, color) in self.stops {
            let x = egui::lerp(rect.x_range(), stop);
            mesh.colored_vertex(pos2(x, rect.top()), color);
            mesh.colored_vertex(pos2(x, rect.bottom()), color);
            let count = mesh.vertices.len() as u32;
            if count >= 4 {
                mesh.add_triangle(count - 4, count - 3, count - 2);
                mesh.add_triangle(count - 2, count - 3, count - 1);
            }
        }
        painter.add(mesh);
    }
}

#[rustfmt::skip]
const RAINBOW_MENU_BAR: LinearGradient = LinearGradient {
    css: "linear-gradient(90deg, rgba(255, 0, 0, 0.75) 0%, rgba(255, 154, 0, 0.75) 10%, rgba(208, 222, 33, 0.75) 20%, rgba(79, 220, 74, 0.75) 30%, rgba(63, 218, 216, 0.75) 40%, rgba(47, 201, 226, 0.75) 50%, rgba(28, 127, 238, 0.75) 60%, rgba(95, 21, 242, 0.75) 70%, rgba(186, 12, 248, 0.75) 80%, rgba(251, 7, 217, 0.75) 90%, rgba(255, 0, 0, 0.75) 100%)",
    stops: &[
        (0.0, hexa(0xFF0000BF)),
        (0.1, hexa(0xFF9A00BF)),
        (0.2, hexa(0xD0DE21BF)),
        (0.3, hexa(0x4FDC4ABF)),
        (0.4, hexa(0x3FDAD8BF)),
        (0.5, hexa(0x2FC9E2BF)),
        (0.6, hexa(0x1C7FEEBF)),
        (0.7, hexa(0x5F15F2BF)),
        (0.8, hexa(0xBA0CF8BF)),
        (0.9, hexa(0xFB07D9BF)),
        (1.0, hexa(0xFF0000BF)),
    ],
};

/// Scratch Addons' editor-dark-mode CSS aliases from `global-styles.css`.
#[derive(Clone, Copy, Debug)]
pub struct EditorDarkModeColors {
    pub primary: Color32,
    pub primary_transparent35: Color32,
    pub primary_variant: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub category_menu_text: Color32,
    pub accent_text: Color32,
    pub page: Color32,
    pub highlight_text: Color32,
}

/// Resolved GUI palette. Use `Theme::default()` for the upstream `*-default` values.
#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: Mode,
    pub accent: Accent,
    pub blocks: BlockTheme,
    pub editor_dark_mode: EditorDarkModeColors,
    pub color_scheme: Mode,
    pub ui_primary: Color32,
    pub ui_secondary: Color32,
    pub ui_tertiary: Color32,
    pub ui_modal_overlay: Color32,
    pub ui_modal_background: Color32,
    pub ui_modal_foreground: Color32,
    pub ui_modal_header_background: Color32,
    pub ui_modal_header_foreground: Color32,
    pub ui_white: Color32,
    pub ui_white_dim: Color32,
    pub ui_white_transparent: Color32,
    pub ui_transparent: Color32,
    pub ui_black_transparent: Color32,
    pub text_primary: Color32,
    pub text_primary_transparent: Color32,
    pub motion_primary: Color32,
    pub motion_primary_transparent: Color32,
    pub motion_tertiary: Color32,
    pub looks_secondary: Color32,
    pub looks_transparent: Color32,
    pub looks_light_transparent: Color32,
    pub looks_secondary_dark: Color32,
    pub red_primary: Color32,
    pub red_tertiary: Color32,
    pub sound_primary: Color32,
    pub sound_tertiary: Color32,
    pub control_primary: Color32,
    pub data_primary: Color32,
    pub pen_primary: Color32,
    pub pen_transparent: Color32,
    pub pen_tertiary: Color32,
    pub error_primary: Color32,
    pub error_light: Color32,
    pub error_transparent: Color32,
    pub extensions_primary: Color32,
    pub extensions_tertiary: Color32,
    pub extensions_transparent: Color32,
    pub extensions_light: Color32,
    pub drop_highlight: Color32,
    pub menu_bar_background: Color32,
    pub menu_bar_background_image: Option<LinearGradient>,
    pub menu_bar_foreground: Color32,
    pub assets_background: Color32,
    pub input_background: Color32,
    pub popover_background: Color32,
    pub shadow: Color32,
    pub badge_background: Color32,
    pub badge_border: Color32,
    pub fullscreen_background: Color32,
    pub fullscreen_accent: Color32,
    pub page_background: Color32,
    pub page_foreground: Color32,
    pub project_title_inactive: Color32,
    pub project_title_hover: Color32,
    pub link_color: Color32,
    pub filter_icon_black: &'static str,
    pub filter_icon_gray: &'static str,
    pub filter_icon_white: &'static str,
    pub paint_ui_pane_border: Color32,
    pub paint_text_primary: Color32,
    pub paint_form_border: Color32,
    pub paint_looks_secondary: Color32,
    pub paint_looks_transparent: Color32,
    pub paint_input_background: Color32,
    pub paint_popover_background: Color32,
    pub paint_filter_icon_gray: &'static str,
}

impl Theme {
    pub fn new(mode: Mode, accent: Accent, blocks: BlockTheme) -> Self {
        let color_scheme = mode;
        let ui_primary = match mode {
            Mode::Dark => hex(0x111111),
            _ => hsl(215.0, 100, 95, 1.0),
        };
        let ui_secondary = match mode {
            Mode::Dark => hex(0x1E1E1E),
            _ => hsl(215.0, 75, 95, 1.0),
        };
        let ui_tertiary = match mode {
            Mode::Dark => hex(0x2E2E2E),
            _ => hsl(215.0, 50, 90, 1.0),
        };
        let ui_modal_background = match mode {
            Mode::Dark => hex(0x111111),
            _ => hsl(0.0, 100, 100, 1.0),
        };
        let ui_modal_foreground = match mode {
            Mode::Dark => hex(0xEEEEEE),
            _ => hsl(225.0, 15, 40, 1.0),
        };
        let ui_modal_header_foreground = match mode {
            Mode::Dark => hex(0xFFFFFF),
            _ => hsl(0.0, 100, 100, 1.0),
        };
        let ui_white = match mode {
            Mode::Dark => hex(0x111111),
            _ => hsl(0.0, 100, 100, 1.0),
        };
        let ui_white_dim = hsl(0.0, 100, 100, 0.75);
        let ui_white_transparent = hsl(0.0, 100, 100, 0.25);
        let ui_transparent = hsl(0.0, 100, 100, 0.0);
        let ui_black_transparent = match mode {
            Mode::Dark => hexa(0xFFFFFF26),
            _ => hsl(0.0, 0, 0, 0.15),
        };
        let text_primary = match mode {
            Mode::Dark => hex(0xEEEEEE),
            _ => hsl(225.0, 15, 40, 1.0),
        };
        let text_primary_transparent = hsl(225.0, 15, 40, 0.75);
        let motion_primary = match accent {
            Accent::Red | Accent::Rainbow => hex(0xFF4C4C),
            Accent::Purple => hsl(260.0, 60, 60, 1.0),
            _ => hsl(215.0, 100, 65, 1.0),
        };
        let motion_primary_transparent = match accent {
            Accent::Red | Accent::Rainbow => hexa(0xFF4C4CE6),
            Accent::Purple => hsl(260.0, 60, 60, 0.9),
            _ => hsl(215.0, 100, 65, 0.9),
        };
        let motion_tertiary = match accent {
            Accent::Red | Accent::Rainbow => hex(0xCC3333),
            Accent::Purple => hsl(260.0, 42, 51, 1.0),
            _ => hsl(215.0, 60, 50, 1.0),
        };
        let looks_secondary = match accent {
            Accent::Red | Accent::Rainbow => hex(0xFF4C4C),
            Accent::Blue => hsl(215.0, 100, 65, 1.0),
            _ => hsl(260.0, 60, 60, 1.0),
        };
        let looks_transparent = match accent {
            Accent::Red | Accent::Rainbow => hexa(0xFF4D4D59),
            Accent::Blue => hsl(215.0, 100, 65, 0.35),
            _ => hsl(260.0, 60, 60, 0.35),
        };
        let looks_light_transparent = match accent {
            Accent::Red | Accent::Rainbow => hexa(0xFF4D4D26),
            Accent::Blue => hsl(215.0, 100, 65, 0.15),
            _ => hsl(260.0, 60, 60, 0.15),
        };
        let looks_secondary_dark = match accent {
            Accent::Red | Accent::Rainbow => hsl(0.0, 42, 51, 1.0),
            Accent::Blue => hsl(215.0, 60, 50, 1.0),
            _ => hsl(260.0, 42, 51, 1.0),
        };
        let red_primary = hsl(20.0, 100, 55, 1.0);
        let red_tertiary = hsl(20.0, 100, 45, 1.0);
        let sound_primary = hsl(300.0, 53, 60, 1.0);
        let sound_tertiary = hsl(300.0, 48, 50, 1.0);
        let control_primary = hsl(38.0, 100, 55, 1.0);
        let data_primary = hsl(30.0, 100, 55, 1.0);
        let pen_primary = hsl(163.0, 85, 40, 1.0);
        let pen_transparent = hsl(163.0, 85, 40, 0.25);
        let pen_tertiary = hsl(163.0, 86, 30, 1.0);
        let error_primary = hsl(30.0, 100, 55, 1.0);
        let error_light = hsl(30.0, 100, 70, 1.0);
        let error_transparent = hsl(30.0, 100, 55, 0.25);
        let extensions_primary = match accent {
            Accent::Red | Accent::Rainbow => hsl(10.0, 85, 65, 1.0),
            _ => hsl(163.0, 85, 40, 1.0),
        };
        let extensions_tertiary = match accent {
            Accent::Red | Accent::Rainbow => hsl(10.0, 85, 40, 1.0),
            _ => hsl(163.0, 85, 30, 1.0),
        };
        let extensions_transparent = match accent {
            Accent::Red | Accent::Rainbow => hsl(10.0, 85, 65, 0.35),
            _ => hsl(163.0, 85, 40, 0.35),
        };
        let extensions_light = match accent {
            Accent::Red | Accent::Rainbow => hsl(10.0, 57, 85, 1.0),
            _ => hsl(163.0, 57, 85, 1.0),
        };
        let drop_highlight = match accent {
            Accent::Red | Accent::Rainbow => hex(0xFF8C8C),
            _ => hsl(215.0, 100, 77, 1.0),
        };
        let menu_bar_background_image = if accent == Accent::Rainbow {
            Some(RAINBOW_MENU_BAR)
        } else {
            None
        };
        let menu_bar_foreground = hex(0xFFFFFF);
        let assets_background = match mode {
            Mode::Dark => hex(0x111111),
            _ => hex(0xFFFFFF),
        };
        let input_background = match mode {
            Mode::Dark => hex(0x1E1E1E),
            _ => hex(0xFFFFFF),
        };
        let popover_background = match mode {
            Mode::Dark => hex(0x1E1E1E),
            _ => hex(0xFFFFFF),
        };
        let shadow = hsl(0.0, 0, 0, 0.15);
        let badge_background = match mode {
            Mode::Dark => hex(0x16202C),
            _ => hex(0xDBEBFF),
        };
        let badge_border = match mode {
            Mode::Dark => hex(0x203652),
            _ => hex(0xB9D6FF),
        };
        let fullscreen_background = match mode {
            Mode::Dark => hex(0x111111),
            _ => hex(0xFFFFFF),
        };
        let fullscreen_accent = match mode {
            Mode::Dark => hex(0x111111),
            _ => hex(0xE8EDF1),
        };
        let page_background = match mode {
            Mode::Dark => hex(0x111111),
            _ => hex(0xFFFFFF),
        };
        let page_foreground = match mode {
            Mode::Dark => hex(0xEEEEEE),
            _ => hex(0x000000),
        };
        let project_title_hover = match mode {
            Mode::Dark => hexa(0xFFFFFF3F),
            _ => hexa(0xFFFFFF7F),
        };
        let link_color = match mode {
            Mode::Dark => hex(0x44AAFF),
            _ => hex(0x2255DD),
        };
        let filter_icon_black = match mode {
            Mode::Dark => "invert(100%)",
            _ => "none",
        };
        let filter_icon_gray = match mode {
            Mode::Dark => "grayscale(100%) brightness(1.7)",
            _ => "grayscale(100%)",
        };
        let filter_icon_white = match mode {
            Mode::Dark => "brightness(0) invert(100%)",
            _ => "none",
        };
        let paint_filter_icon_gray = match mode {
            Mode::Dark => "brightness(1.7)",
            _ => "none",
        };
        let ui_modal_overlay = match mode {
            Mode::Dark => hexa(0x333333AA),
            _ => motion_primary_transparent,
        };
        let ui_modal_header_background = match mode {
            Mode::Dark => hex(0x333333),
            _ => looks_secondary,
        };
        let menu_bar_background = match mode {
            Mode::Dark => hex(0x333333),
            _ => looks_secondary,
        };
        let project_title_inactive = match mode {
            Mode::Dark => ui_secondary,
            _ => ui_white_transparent,
        };
        let paint_ui_pane_border = ui_black_transparent;
        let paint_text_primary = text_primary;
        let paint_form_border = ui_black_transparent;
        let paint_looks_secondary = looks_secondary;
        let paint_looks_transparent = looks_transparent;
        let paint_input_background = input_background;
        let paint_popover_background = popover_background;

        Self {
            mode,
            accent,
            blocks,
            editor_dark_mode: EditorDarkModeColors {
                primary: looks_secondary,
                primary_transparent35: looks_transparent,
                primary_variant: looks_secondary_dark,
                border: ui_black_transparent,
                accent: ui_modal_background,
                category_menu_text: text_primary,
                accent_text: text_primary,
                page: ui_primary,
                highlight_text: looks_secondary,
            },
            color_scheme,
            ui_primary,
            ui_secondary,
            ui_tertiary,
            ui_modal_overlay,
            ui_modal_background,
            ui_modal_foreground,
            ui_modal_header_background,
            ui_modal_header_foreground,
            ui_white,
            ui_white_dim,
            ui_white_transparent,
            ui_transparent,
            ui_black_transparent,
            text_primary,
            text_primary_transparent,
            motion_primary,
            motion_primary_transparent,
            motion_tertiary,
            looks_secondary,
            looks_transparent,
            looks_light_transparent,
            looks_secondary_dark,
            red_primary,
            red_tertiary,
            sound_primary,
            sound_tertiary,
            control_primary,
            data_primary,
            pen_primary,
            pen_transparent,
            pen_tertiary,
            error_primary,
            error_light,
            error_transparent,
            extensions_primary,
            extensions_tertiary,
            extensions_transparent,
            extensions_light,
            drop_highlight,
            menu_bar_background,
            menu_bar_background_image,
            menu_bar_foreground,
            assets_background,
            input_background,
            popover_background,
            shadow,
            badge_background,
            badge_border,
            fullscreen_background,
            fullscreen_accent,
            page_background,
            page_foreground,
            project_title_inactive,
            project_title_hover,
            link_color,
            filter_icon_black,
            filter_icon_gray,
            filter_icon_white,
            paint_ui_pane_border,
            paint_text_primary,
            paint_form_border,
            paint_looks_secondary,
            paint_looks_transparent,
            paint_input_background,
            paint_popover_background,
            paint_filter_icon_gray,
        }
    }

    pub fn turbowarp_default() -> Self {
        Self::new(Mode::Light, Accent::Red, BlockTheme::Three)
    }

    /// Paint the CSS background color followed by the optional rainbow image.
    pub fn paint_menu_bar(&self, painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 0, self.menu_bar_background);
        if let Some(gradient) = self.menu_bar_background_image {
            gradient.paint(painter, rect);
        }
    }

    /// Apply CSS `grayscale(100%)` using Rec.709 luminance coefficients.
    pub fn css_grayscale(color: Color32) -> Color32 {
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let l = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
        let v = l.round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(v, v, v, a)
    }

    /// Apply `$filter-icon-gray` (`grayscale(100%)` in Light, `grayscale(100%) brightness(1.7)` in Dark).
    pub fn apply_filter_icon_gray(&self, color: Color32) -> Color32 {
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let mut l = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
        if self.mode == Mode::Dark {
            l = (l * 1.7).min(255.0);
        }
        let v = l.round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(v, v, v, a)
    }

    /// Apply `$paint-filter-icon-gray` (`none` in Light, `brightness(1.7)` in Dark).
    pub fn apply_paint_filter_icon_gray(&self, color: Color32) -> Color32 {
        if self.mode != Mode::Dark {
            return color;
        }
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        let brighten = |c: u8| (f32::from(c) * 1.7).min(255.0).round() as u8;
        Color32::from_rgba_unmultiplied(brighten(r), brighten(g), brighten(b), a)
    }

    /// Apply `$filter-icon-black` (`none` in Light, `invert(100%)` in Dark).
    pub fn apply_filter_icon_black(&self, color: Color32) -> Color32 {
        if self.mode != Mode::Dark {
            return color;
        }
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(255 - r, 255 - g, 255 - b, a)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::turbowarp_default()
    }
}

pub(crate) const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub(crate) const fn hexa(rgba: u32) -> Color32 {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

fn hsl(hue: f32, saturation: u8, lightness: u8, alpha: f64) -> Color32 {
    // CSS Color 4 HSL to sRGB conversion matching Blink's float Color::FromHSLA
    // (channels computed in f32, then scaled to 0..255 in f64 before rounding).
    let light = f32::from(lightness) / 100.0;
    let a = f32::from(saturation) / 100.0 * light.min(1.0 - light);
    let channel = |offset: f32| {
        let k = (offset + hue / 30.0) % 12.0;
        let value = (light - a * (-1.0_f32).max((k - 3.0).min(9.0 - k).min(1.0))).clamp(0.0, 1.0);
        (f64::from(value) * 255.0).round() as u8
    };
    Color32::from_rgba_unmultiplied(
        channel(0.0),
        channel(8.0),
        channel(4.0),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_matches_chromium_css_color4_rounding() {
        let blue = Theme::new(Mode::Light, Accent::Blue, BlockTheme::Three);
        assert_eq!(blue.looks_secondary, Color32::from_rgb(76, 151, 255));
        assert_eq!(blue.motion_primary, Color32::from_rgb(76, 151, 255));
        assert_eq!(blue.ui_primary, Color32::from_rgb(0xE5, 0xF0, 0xFF));

        let red = Theme::new(Mode::Light, Accent::Red, BlockTheme::Three);
        assert_eq!(red.ui_primary, Color32::from_rgb(0xE5, 0xF0, 0xFF));

        let purple = Theme::new(Mode::Light, Accent::Purple, BlockTheme::Three);
        assert_eq!(purple.looks_secondary, Color32::from_rgb(0x85, 0x5C, 0xD6));

        // Derived transparent blue tokens must keep #4C97FF RGB channels.
        assert_eq!(
            blue.looks_transparent,
            Color32::from_rgba_unmultiplied(76, 151, 255, (0.35_f64 * 255.0).round() as u8)
        );
        assert_eq!(
            blue.looks_light_transparent,
            Color32::from_rgba_unmultiplied(76, 151, 255, (0.15_f64 * 255.0).round() as u8)
        );
        assert_eq!(
            blue.motion_primary_transparent,
            Color32::from_rgba_unmultiplied(76, 151, 255, (0.90_f64 * 255.0).round() as u8)
        );
    }

    #[test]
    fn css_filter_helpers_match_rec709_and_dark_mode() {
        let light = Theme::new(Mode::Light, Accent::Blue, BlockTheme::Three);
        let dark = Theme::new(Mode::Dark, Accent::Blue, BlockTheme::Three);

        let blue = Color32::from_rgb(0x4C, 0x97, 0xFF);
        let purple = Color32::from_rgb(0x85, 0x5C, 0xD6);
        let red = Color32::from_rgb(0xFF, 0x4C, 0x4C);

        // Pure Rec.709 grayscale
        assert_eq!(Theme::css_grayscale(blue), Color32::from_rgb(143, 143, 143));
        assert_eq!(
            Theme::css_grayscale(purple),
            Color32::from_rgb(110, 110, 110)
        );
        assert_eq!(
            Theme::css_grayscale(Color32::from_rgba_unmultiplied(0x4C, 0x97, 0xFF, 128)),
            Color32::from_rgba_unmultiplied(143, 143, 143, 128)
        );

        // apply_filter_icon_gray
        assert_eq!(
            light.apply_filter_icon_gray(blue),
            Color32::from_rgb(143, 143, 143)
        );
        assert_eq!(
            dark.apply_filter_icon_gray(blue),
            Color32::from_rgb(242, 242, 242)
        );
        assert_eq!(
            dark.apply_filter_icon_gray(red),
            Color32::from_rgb(194, 194, 194)
        );
        assert_eq!(
            dark.apply_filter_icon_gray(Color32::WHITE),
            Color32::WHITE
        );

        // apply_paint_filter_icon_gray
        assert_eq!(light.apply_paint_filter_icon_gray(purple), purple);
        assert_eq!(
            dark.apply_paint_filter_icon_gray(Color32::from_rgb(100, 200, 50)),
            Color32::from_rgb(170, 255, 85)
        );
        assert_eq!(
            dark.apply_paint_filter_icon_gray(Color32::from_rgba_unmultiplied(100, 200, 50, 200))
                .a(),
            200
        );

        // apply_filter_icon_black
        assert_eq!(light.apply_filter_icon_black(Color32::BLACK), Color32::BLACK);
        assert_eq!(dark.apply_filter_icon_black(Color32::BLACK), Color32::WHITE);
        assert_eq!(
            dark.apply_filter_icon_black(Color32::from_rgba_unmultiplied(0x57, 0x5E, 0x75, 180)),
            Color32::from_rgba_unmultiplied(255 - 0x57, 255 - 0x5E, 255 - 0x75, 180)
        );
    }
}
