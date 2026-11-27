//! Rust costume editor for Scratch SVG and bitmap assets.

mod bitmap;
mod canvas;
mod editor;
mod fonts;
mod geometry;
mod onion;
mod toolbar;
mod vector;

pub use editor::Editor;

const ARTBOARD: kurbo::Rect = kurbo::Rect::new(0.0, 0.0, 960.0, 720.0);
const WORKSPACE: kurbo::Rect = kurbo::Rect::new(-240.0, -180.0, 1200.0, 900.0);
const CENTER: kurbo::Point = kurbo::Point::new(480.0, 360.0);
