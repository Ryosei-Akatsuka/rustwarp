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
pub use fonts::{install_paint_font, paint_font_bytes};

use kurbo::Rect;

// scratch-paint helper/view.js:29-32,39 (ART_BOARD_WIDTH = 480 * 2, ART_BOARD_HEIGHT = 360 * 2)
const ARTBOARD: Rect = Rect::new(0.0, 0.0, 960.0, 720.0);

fn workspace(board: Rect) -> Rect {
    // scratch-paint helper/view.js:33-37 (MAX_WORKSPACE_BOUNDS expands artboard by 1/4 on each side)
    board.inflate(board.width() / 4.0, board.height() / 4.0)
}
