//! Rust costume editor for Scratch SVG and bitmap assets.

mod bitmap;
mod canvas;
mod editor;
mod fonts;
mod geometry;
mod onion;
mod text_raster;
mod toolbar;
mod vector;

pub use editor::Editor;

use kurbo::Rect;

const ARTBOARD: Rect = Rect::new(0.0, 0.0, 960.0, 720.0);

fn workspace(board: Rect) -> Rect {
    board.inflate(board.width() / 4.0, board.height() / 4.0)
}
