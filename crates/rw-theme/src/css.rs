//! Shared dimensions and styles from scratch-gui's CSS.

pub const REM: f32 = 16.0;

/// CSS lengths in logical pixels.
pub mod metrics {
    use super::REM;

    pub const SPACE: f32 = 0.5 * REM;
    pub const SPRITES_PER_ROW: usize = 5;
    pub const MENU_BAR_HEIGHT: f32 = 3.0 * REM;
    pub const SPRITE_INFO_HEIGHT: f32 = 6.0 * REM;
    pub const STAGE_MENU_HEIGHT: f32 = 2.75 * REM;
    pub const LIBRARY_HEADER_HEIGHT: f32 = 3.125 * REM;
    pub const LIBRARY_FILTER_BAR_HEIGHT: f32 = 2.5 * REM;
    pub const STAGE_STANDARD_BORDER_WIDTH: f32 = 0.0625 * REM;
    pub const STAGE_FULL_SCREEN_BORDER_WIDTH: f32 = 0.0625 * REM;
    pub const STAGE_FULL_SCREEN_STAGE_PADDING: f32 = 0.1875 * REM;
    pub const FORM_RADIUS: f32 = SPACE / 2.0;
    pub const FULL_SIZE: f32 = 1095.0;
    pub const FULL_SIZE_PAINT: f32 = 1249.0;
    pub const MENU_BAR_STANDARD_FONT_SIZE: f32 = 0.75 * REM;
    pub const MENU_BAR_LARGE_FONT_SIZE: f32 = 0.875 * REM;
    pub const MENU_BAR_BUTTON_SIZE: f32 = 2.0 * REM;
    pub const MENU_BAR_ITEM_MAX_WIDTH: f32 = 12.0 * REM;
    pub const STAGE_WIDTH: f32 = 480.0;
    pub const STAGE_HEIGHT: f32 = 360.0;
}

pub mod z_index {
    pub const TOOLBOX: u16 = 40;
    pub const EXTENSION_BUTTON: u16 = 42;
    pub const STAGE_INDICATOR: u16 = 45;
    pub const ADD_BUTTON: u16 = 46;
    pub const TOOLTIP: u16 = 47;
    pub const MONITOR: u16 = 48;
    pub const STAGE_QUESTION: u16 = 49;
    pub const CARD: u16 = 480;
    pub const ALERTS: u16 = 490;
    pub const MENU_BAR: u16 = 491;
    pub const LOADER: u16 = 490;
    pub const MODAL: u16 = 510;
    pub const DRAG_LAYER: u16 = 1000;
    pub const BLOCK_DRAG: u16 = 1000;
    pub const MONITOR_DRAGGING: u16 = 1010;
    pub const DRAGGING_SPRITE: u16 = 1020;
    pub const STAGE_COLOR_PICKER_BACKGROUND: u16 = 2000;
    pub const STAGE_WITH_COLOR_PICKER: u16 = 2010;
    pub const STAGE_HEADER: u16 = 500;
    pub const STAGE_WRAPPER_OVERLAY: u16 = 500;
    pub const CONTEXT_MENU: u16 = 10000;
}

pub mod typography {
    use super::REM;

    pub const GUI_FONT_STACK: &str = "\"Helvetica Neue\", Helvetica, Arial, sans-serif";
    /// scratch-blocks core/css.js uses the GUI stack for its block labels.
    pub const BLOCK_FONT_STACK: &str = "\"Helvetica Neue\", Helvetica, sans-serif";
    pub const H2_FONT_SIZE: f32 = 1.5 * REM;
    pub const H2_FONT_WEIGHT: u16 = 700;
    pub const PARAGRAPH_FONT_SIZE: f32 = REM;
    pub const PARAGRAPH_LINE_HEIGHT: f32 = 1.5 * PARAGRAPH_FONT_SIZE;
}

pub mod filters {
    use egui::Color32;

    use crate::{Theme, theme::hexa};

    /// Theme-dependent filters from css/filters.css and the scratch-paint overrides.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Icon {
        Black,
        Gray,
        White,
        PaintGray,
    }

    impl Icon {
        pub fn css(self, theme: &Theme) -> &'static str {
            match self {
                Self::Black => theme.filter_icon_black,
                Self::Gray => theme.filter_icon_gray,
                Self::White => theme.filter_icon_white,
                Self::PaintGray => theme.paint_filter_icon_gray,
            }
        }
    }

    /// Disabled selector icons in sprite-selector.css and asset-panel/selector.css.
    pub const DISABLED_SELECTOR_CSS: &str = "opacity(15%) brightness(0%)";
    pub const DISABLED_SELECTOR_COLOR: Color32 = hexa(0x00000026);
    pub const INPUT_HOVER_BORDER: fn(&Theme) -> Color32 = |theme| theme.looks_secondary;
    pub const INPUT_FOCUS_BORDER: fn(&Theme) -> Color32 = INPUT_HOVER_BORDER;
    pub const INPUT_FOCUS_RING: fn(&Theme) -> Color32 = |theme| theme.looks_transparent;
}

pub mod shadows {
    use egui::{Color32, Shadow};

    use crate::Theme;

    /// Integer CSS shadow dimensions, in the order used by `box-shadow`.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct BoxShadow {
        pub offset: [i8; 2],
        pub blur: u8,
        pub spread: u8,
    }

    impl BoxShadow {
        pub const fn egui(self, color: Color32) -> Shadow {
            Shadow {
                offset: self.offset,
                blur: self.blur,
                spread: self.spread,
                color,
            }
        }
    }

    pub const POPOVER: BoxShadow = BoxShadow {
        offset: [0, 0],
        blur: 8,
        spread: 1,
    };
    pub const CONTEXT_MENU: BoxShadow = BoxShadow {
        offset: [0, 0],
        blur: 5,
        spread: 1,
    };
    pub const CARD: BoxShadow = BoxShadow {
        offset: [0, 5],
        blur: 25,
        spread: 5,
    };
    pub const FOCUS_RING: BoxShadow = BoxShadow {
        offset: [0, 0],
        blur: 0,
        spread: 4,
    };
    pub const MENU_BUTTON: BoxShadow = BoxShadow {
        offset: [0, 0],
        blur: 0,
        spread: 1,
    };
    pub const DROPDOWN: BoxShadow = BoxShadow {
        offset: [0, 8],
        blur: 8,
        spread: 0,
    };
    pub const FEATURED_PROJECT: BoxShadow = BoxShadow {
        offset: [0, 0],
        blur: 8,
        spread: 0,
    };

    impl Theme {
        pub fn popover_shadow(&self) -> Shadow {
            POPOVER.egui(self.shadow)
        }

        pub fn focus_shadow(&self) -> Shadow {
            FOCUS_RING.egui(self.looks_transparent)
        }
    }
}
