//! TurboWarp の見た目の定数（色、寸法、フォント）。
//! 値の出典は reference/scratch-gui/src/css/*.css と src/lib/themes/。
//! TODO(theme/text 担当): ダークテーマ、全アクセント、ブロック色、フォント描画を仕上げる。

use egui::Color32;

/// CSS の rem。scratch-gui は 1rem = 16px。
pub const REM: f32 = 16.0;

pub mod metrics {
    use super::REM;
    pub const SPACE: f32 = 0.5 * REM;
    pub const MENU_BAR_HEIGHT: f32 = 3.0 * REM;
    pub const SPRITE_INFO_HEIGHT: f32 = 6.0 * REM;
    pub const STAGE_MENU_HEIGHT: f32 = 2.75 * REM;
    pub const LIBRARY_HEADER_HEIGHT: f32 = 3.125 * REM;
    pub const LIBRARY_FILTER_BAR_HEIGHT: f32 = 2.5 * REM;
    pub const FORM_RADIUS: f32 = SPACE / 2.0;
    pub const MENU_BAR_BUTTON_SIZE: f32 = 2.0 * REM;
    pub const MENU_BAR_STANDARD_FONT_SIZE: f32 = 0.75 * REM;
    pub const FULL_SIZE: f32 = 1095.0;
    pub const FULL_SIZE_PAINT: f32 = 1249.0;
    /// ステージの論理サイズ（STAGE_DIMENSION_DEFAULTS）
    pub const STAGE_WIDTH: f32 = 480.0;
    pub const STAGE_HEIGHT: f32 = 360.0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Red,
    Purple,
    Blue,
    Rainbow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// scratch-gui の CSS 変数に対応する色。
#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: Mode,
    pub accent: Accent,
    pub ui_primary: Color32,
    pub ui_secondary: Color32,
    pub ui_tertiary: Color32,
    pub ui_white: Color32,
    pub ui_black_transparent: Color32,
    pub text_primary: Color32,
    pub motion_primary: Color32,
    pub motion_tertiary: Color32,
    pub looks_secondary: Color32,
    pub looks_transparent: Color32,
    pub looks_light_transparent: Color32,
    pub menu_bar_background: Color32,
    pub menu_bar_foreground: Color32,
    pub drop_highlight: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn hexa(rgba: u32) -> Color32 {
    Color32::from_rgba_unmultiplied((rgba >> 24) as u8, (rgba >> 16) as u8, (rgba >> 8) as u8, rgba as u8)
}

impl Theme {
    /// TurboWarp の既定（ライト + 赤アクセント）。
    pub fn turbowarp_default() -> Self {
        Self {
            mode: Mode::Light,
            accent: Accent::Red,
            ui_primary: hex(0xE5F0FF),
            ui_secondary: hex(0xE9F1FC),
            ui_tertiary: hex(0xD9E3F2),
            ui_white: hex(0xFFFFFF),
            ui_black_transparent: Color32::from_rgba_unmultiplied(0, 0, 0, 38),
            text_primary: hex(0x575E75),
            motion_primary: hex(0xFF4C4C),
            motion_tertiary: hex(0xCC3333),
            looks_secondary: hex(0xFF4C4C),
            looks_transparent: hexa(0xFF4D4D59),
            looks_light_transparent: hexa(0xFF4D4D26),
            menu_bar_background: hex(0xFF4C4C),
            menu_bar_foreground: hex(0xFFFFFF),
            drop_highlight: hex(0xFF8C8C),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::turbowarp_default()
    }
}

/// `assets/gui/` 以下の画像を埋め込んで egui の ImageSource にする。
/// パスは scratch-gui の `src/` からの相対パスと同じ（例: `"components/menu-bar/tw-advanced.svg"`）。
/// SVG の読み込みは rw-app が `egui_extras::install_image_loaders` で有効にしている。
#[macro_export]
macro_rules! gui_asset {
    ($path:literal) => {
        egui::ImageSource::Bytes {
            uri: ::std::borrow::Cow::Borrowed(concat!("bytes://gui/", $path)),
            bytes: egui::load::Bytes::Static(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/gui/",
                $path
            ))),
        }
    };
}
