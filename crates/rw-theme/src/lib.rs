//! TurboWarp's editor palette, shared CSS metrics, and text rendering.
//!
//! `Theme::default()` is the upstream light editor with the red accent.
//!
//! Call [`Theme::install`] with the detected preferences when creating the egui context.
//! Use [`Theme::apply`] to replace the palette later. On the web, [`preferences`] reads and
//! writes TurboWarp's `tw:theme` key and exposes the media-query change listener.
//!
//! [`text`] provides logical-pixel measurement, wrapping, ellipsis and painting.
//! [`text::Label`] wraps that API as an egui widget. [`TextInput`] uses egui's editing state
//! for navigation, selection, clipboard and IME events.
//!
//! The browser paints shaped text runs with Canvas2D and caches the resulting egui textures.
//! It measures advances with `measureText` and gets the line-box height and baseline from a DOM
//! probe cached by style, line-height, and text when fallback fonts can affect the line box.
//! Native builds use egui's HarfRust and
//! Skrifa font engine with the system Helvetica Neue collection on macOS.
//!
//! [`fonts::CostumeFont`] exposes each Scratch costume font by its SVG family name,
//! plus the upstream WOFF2 data and the decoded font tables.
//! [`blocks::BlockTheme`] supplies the block palettes and high-contrast SVG overrides.

pub mod blocks;
mod css;
pub mod fonts;
mod input;
pub mod preferences;
mod style;
pub mod text;
mod theme;

pub use css::{REM, filters, metrics, shadows, typography, z_index};
pub use input::TextInput;
pub use theme::{Accent, EditorDarkModeColors, LinearGradient, Mode, Theme};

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
