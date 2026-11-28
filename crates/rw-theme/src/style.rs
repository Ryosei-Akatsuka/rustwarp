use egui::{
    Color32, Context, CornerRadius, Shadow, Stroke, Style, TextStyle, Visuals,
    style::{Selection, WidgetVisuals, Widgets},
};

use crate::{
    Mode, Theme,
    fonts::{self, Font, Weight},
    metrics, typography,
};

impl Theme {
    /// Resolve the preferences the app uses on startup.
    pub fn detect(ctx: &Context) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            crate::preferences::Preferences::detect().theme()
        }
        #[cfg(not(target_arch = "wasm32"))]
        crate::preferences::Preferences::from_system(
            ctx.system_theme() == Some(egui::Theme::Dark),
            false,
        )
        .theme()
    }

    /// Install fonts and editor defaults before the first egui frame.
    pub fn install(&self, ctx: &Context) {
        fonts::install(ctx);
        self.apply(ctx);
    }

    /// Apply a palette after changing theme preferences.
    pub fn apply(&self, ctx: &Context) {
        let mut style = Style::default();
        style.text_styles.insert(
            TextStyle::Small,
            // scratch-gui components/forms/input.css:9 (0.625rem = 10px)
            Font::Gui.egui_id(10.0, Weight::Regular),
        );
        style.text_styles.insert(
            TextStyle::Body,
            // scratch-gui css/units.css:25 ($menu-bar-standard-font-size: 0.75rem = 12px)
            Font::Gui.egui_id(metrics::MENU_BAR_STANDARD_FONT_SIZE, Weight::Regular),
        );
        style.text_styles.insert(
            TextStyle::Button,
            // scratch-gui css/units.css:25 ($menu-bar-standard-font-size: 0.75rem = 12px)
            Font::Gui.egui_id(metrics::MENU_BAR_STANDARD_FONT_SIZE, Weight::Bold),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            // scratch-gui css/typography.css:6-7 (h2: 1.5rem = 24px, bold)
            Font::Gui.egui_id(typography::H2_FONT_SIZE, Weight::Bold),
        );

        let dark = self.color_scheme == Mode::Dark;
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        let widget = |fill| WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: Stroke::NONE,
            fg_stroke: Stroke::new(1.0, self.text_primary),
            corner_radius: CornerRadius::ZERO,
            expansion: 0.0,
        };
        visuals.widgets = Widgets {
            noninteractive: widget(Color32::TRANSPARENT),
            inactive: widget(Color32::TRANSPARENT),
            hovered: widget(self.looks_light_transparent),
            active: widget(self.looks_transparent),
            open: widget(self.looks_light_transparent),
        };
        visuals.selection = Selection {
            bg_fill: self.looks_transparent,
            stroke: Stroke::new(1.0, self.text_primary),
        };
        visuals.hyperlink_color = self.link_color;
        visuals.faint_bg_color = self.ui_secondary;
        visuals.extreme_bg_color = self.input_background;
        visuals.text_edit_bg_color = Some(self.input_background);
        visuals.code_bg_color = self.assets_background;
        visuals.warn_fg_color = self.error_primary;
        visuals.error_fg_color = self.red_primary;
        visuals.window_corner_radius = CornerRadius::ZERO;
        visuals.window_shadow = Shadow::NONE;
        visuals.window_fill = self.popover_background; // scratch-gui lib/themes/global-styles.css:17
        visuals.window_stroke = Stroke::new(1.0, self.ui_black_transparent); // scratch-gui lib/themes/global-styles.css:18 (1px solid $ui-black-transparent)
        visuals.window_highlight_topmost = false;
        visuals.menu_corner_radius = CornerRadius::same(metrics::FORM_RADIUS as u8); // scratch-gui css/units.css:19 ($form-radius: 4px)
        visuals.panel_fill = self.ui_primary; // scratch-gui components/gui/gui.css:13 ($ui-primary)
        // Native browser-tooltip-style popup shadow for egui tooltips (tested in style::tests).
        visuals.popup_shadow = Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: self.shadow, // scratch-gui lib/themes/gui/light.js:68
        };
        visuals.resize_corner_size = 0.0;
        visuals.text_cursor.stroke = Stroke::new(1.0, self.text_primary);
        visuals.ime_composition.active_underline_stroke = Stroke::new(2.0, self.text_primary);
        visuals.ime_composition.inactive_underline_stroke = Stroke::new(1.0, self.text_primary);
        visuals.button_frame = false;
        visuals.collapsing_header_frame = false;
        visuals.indent_has_left_vline = false;

        // scratch-gui css/units.css:4,19 ($space: 8px, $form-radius: 4px)
        style.spacing.menu_margin = egui::Margin::symmetric(metrics::SPACE as i8, metrics::FORM_RADIUS as i8);
        style.interaction.tooltip_delay = 0.4; // Standard browser title tooltip hover delay (400ms)
        style.visuals = visuals;
        let egui_mode = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        ctx.set_style_of(egui_mode, style);
        ctx.set_theme(egui_mode);
        #[cfg(target_arch = "wasm32")]
        crate::preferences::apply_document(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Accent, blocks::BlockTheme};

    #[test]
    fn apply_configures_tooltip_and_popup_frame_styling() {
        let ctx = Context::default();
        for mode in [Mode::Light, Mode::Dark] {
            let theme = Theme::new(mode, Accent::Red, BlockTheme::Three);
            theme.apply(&ctx);
            let style = ctx.global_style();
            assert_eq!(style.visuals.window_fill, theme.popover_background);
            assert_eq!(
                style.visuals.window_stroke,
                Stroke::new(1.0, theme.ui_black_transparent)
            );
            assert_eq!(style.visuals.menu_corner_radius, CornerRadius::same(4));
            assert_eq!(
                style.visuals.popup_shadow,
                Shadow {
                    offset: [0, 2],
                    blur: 6,
                    spread: 0,
                    color: theme.shadow,
                }
            );
            assert_eq!(style.spacing.menu_margin, egui::Margin::symmetric(8, 4));
            assert_eq!(style.interaction.tooltip_delay, 0.4);
        }
    }
}
