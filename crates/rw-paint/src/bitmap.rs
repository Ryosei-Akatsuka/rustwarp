use std::{io::Cursor, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use egui::Color32;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use kurbo::{Affine, Point, Rect};
use resvg::tiny_skia;

use crate::{
    ARTBOARD,
    vector::{Gradient, Paint},
};

pub(crate) fn decode_data_url(url: &str) -> Result<Vec<u8>, String> {
    let (prefix, data) = url.split_once(',').ok_or("Invalid costume data URL")?;
    if !prefix.starts_with("data:") || !prefix.ends_with(";base64") {
        return Err("Costume data must be base64".into());
    }
    STANDARD.decode(data).map_err(|error| error.to_string())
}

fn encode_png(image: &RgbaImage) -> Result<String, String> {
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(png_bytes(image)?)))
}

pub(crate) fn png_bytes(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut encoded = Cursor::new(Vec::new());
    DynamicImage::from(image.clone())
        .write_to(&mut encoded, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(encoded.into_inner())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bitmap {
    pixels: Arc<RgbaImage>,
}

impl Default for Bitmap {
    fn default() -> Self {
        Self::new(ARTBOARD)
    }
}

impl Bitmap {
    pub fn new(board: Rect) -> Self {
        Self {
            pixels: Arc::new(RgbaImage::new(board.width() as u32, board.height() as u32)),
        }
    }

    pub fn board(&self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            self.pixels.width().into(),
            self.pixels.height().into(),
        )
    }

    pub fn import(
        bytes: &[u8],
        center: Point,
        resolution: f64,
        board: Rect,
    ) -> Result<Self, String> {
        let image = image::load_from_memory(bytes)
            .map_err(|error| error.to_string())?
            .into_rgba8();
        let scale = if resolution.is_finite() && resolution > 0.0 {
            2.0 / resolution
        } else {
            1.0
        };
        let mut bitmap = Self::new(board);
        let transform = Affine::translate(board.center().to_vec2() - center.to_vec2() * scale)
            * Affine::scale(scale);
        bitmap.place(&image, transform);
        Ok(bitmap)
    }

    pub fn from_pixmap(pixmap: tiny_skia::Pixmap) -> Self {
        let mut image = RgbaImage::new(pixmap.width(), pixmap.height());
        for (out, pixel) in image.pixels_mut().zip(pixmap.pixels()) {
            let color = pixel.demultiply();
            *out = Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
        }
        Self {
            pixels: Arc::new(image),
        }
    }

    pub fn pixels(&self) -> &RgbaImage {
        &self.pixels
    }

    pub fn pixel(&self, point: Point) -> Option<Color32> {
        let x = point.x.floor() as i32;
        let y = point.y.floor() as i32;
        in_board(&self.pixels, x, y).then(|| {
            let [r, g, b, a] = self.pixels.get_pixel(x as u32, y as u32).0;
            Color32::from_rgba_unmultiplied(r, g, b, a)
        })
    }

    pub fn bounds(&self) -> Option<Rect> {
        self.bounds_in(self.board())
    }

    pub fn bounds_in(&self, area: Rect) -> Option<Rect> {
        let area = pixel_rect(area, self.board());
        let mut bounds: Option<Rect> = None;
        for y in area.y0 as u32..area.y1 as u32 {
            for x in area.x0 as u32..area.x1 as u32 {
                if self.pixels.get_pixel(x, y)[3] > 0 {
                    let point = Point::new(x.into(), y.into());
                    let pixel = Rect::from_origin_size(point, (1.0, 1.0));
                    bounds = Some(bounds.map_or(pixel, |bounds| bounds.union(pixel)));
                }
            }
        }
        bounds
    }

    pub fn export(&self) -> Result<(String, Point, Rect), String> {
        let bounds = self
            .bounds()
            .unwrap_or_else(|| Rect::from_origin_size(Point::ORIGIN, (1.0, 1.0)));
        let image = self.copy(bounds);
        Ok((
            encode_png(&image)?,
            (self.board().center() - bounds.origin()).to_point(),
            bounds,
        ))
    }

    pub fn copy(&self, rect: Rect) -> RgbaImage {
        let rect = pixel_rect(rect, self.board());
        image::imageops::crop_imm(
            &*self.pixels,
            rect.x0 as u32,
            rect.y0 as u32,
            rect.width() as u32,
            rect.height() as u32,
        )
        .to_image()
    }

    pub fn clear(&mut self, rect: Rect) {
        let rect = pixel_rect(rect, self.board());
        let image = Arc::make_mut(&mut self.pixels);
        for y in rect.y0 as u32..rect.y1 as u32 {
            for x in rect.x0 as u32..rect.x1 as u32 {
                image.put_pixel(x, y, Rgba([0; 4]));
            }
        }
    }

    pub fn place(&mut self, source: &RgbaImage, transform: Affine) {
        if transform.determinant().abs() < 1e-9 {
            return;
        }
        let source_rect = Rect::new(0.0, 0.0, source.width().into(), source.height().into());
        let dest = pixel_rect(transform.transform_rect_bbox(source_rect), self.board());
        let inverse = transform.inverse();
        let image = Arc::make_mut(&mut self.pixels);
        for y in dest.y0 as u32..dest.y1 as u32 {
            for x in dest.x0 as u32..dest.x1 as u32 {
                let sample = inverse * Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                if source_rect.contains(sample) {
                    let color = source.get_pixel(sample.x as u32, sample.y as u32);
                    blend(image.get_pixel_mut(x, y), *color);
                }
            }
        }
    }

    pub fn brush(&mut self, points: &[Point], width: f64, color: Option<Color32>, erase: bool) {
        let color = rgba(color);
        let pixels = Arc::make_mut(&mut self.pixels);
        let first = points[0];
        stamp(
            pixels,
            first.x.floor() as i32,
            first.y.floor() as i32,
            width,
            color,
            erase,
        );
        for pair in points.windows(2) {
            let (mut x, mut y) = (pair[0].x.floor() as i32, pair[0].y.floor() as i32);
            let (end_x, end_y) = (pair[1].x.floor() as i32, pair[1].y.floor() as i32);
            let dx = (end_x - x).abs();
            let dy = -(end_y - y).abs();
            let sx = (end_x - x).signum();
            let sy = (end_y - y).signum();
            let mut error = dx + dy;
            while x != end_x || y != end_y {
                let double = 2 * error;
                if double >= dy {
                    error += dy;
                    x += sx;
                }
                if double <= dx {
                    error += dx;
                    y += sy;
                }
                stamp(pixels, x, y, width, color, erase);
            }
        }
    }

    pub fn shape(&mut self, rect: Rect, oval: bool, filled: bool, width: f64, paint: Paint) {
        if rect.width() == 0.0 || rect.height() == 0.0 {
            return;
        }
        let radius = if filled { 0.0 } else { width / 2.0 };
        let outer = rect.inflate(radius, radius);
        let inner = rect.inflate(-radius, -radius);
        let bounds = pixel_rect(outer, self.board());
        let image = Arc::make_mut(&mut self.pixels);
        for y in bounds.y0 as u32..bounds.y1 as u32 {
            for x in bounds.x0 as u32..bounds.x1 as u32 {
                let point = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                if contains(outer, point, oval) && (filled || !contains(inner, point, oval)) {
                    blend(image.get_pixel_mut(x, y), paint_at(paint, outer, point));
                }
            }
        }
    }

    pub fn fill(&mut self, point: Point, paint: Paint, global: bool) {
        let x = point.x.floor() as i32;
        let y = point.y.floor() as i32;
        if !in_board(&self.pixels, x, y) {
            return;
        }
        let image = Arc::make_mut(&mut self.pixels);
        let (width, height) = (image.width(), image.height());
        let old = *image.get_pixel(x as u32, y as u32);
        if paint.gradient == Gradient::Solid && rgba(paint.colors[0]) == old {
            return;
        }
        let mut matching = Vec::new();
        if global {
            matching.extend(
                image
                    .enumerate_pixels()
                    .filter_map(|(x, y, pixel)| (*pixel == old).then_some((x, y))),
            );
        } else {
            let mut visited = vec![false; (width * height) as usize];
            let mut pending = vec![(x as u32, y as u32)];
            while let Some((x, y)) = pending.pop() {
                let index = (y * width + x) as usize;
                if visited[index] {
                    continue;
                }
                visited[index] = true;
                if *image.get_pixel(x, y) != old {
                    continue;
                }
                matching.push((x, y));
                if x > 0 {
                    pending.push((x - 1, y));
                }
                if x + 1 < width {
                    pending.push((x + 1, y));
                }
                if y > 0 {
                    pending.push((x, y - 1));
                }
                if y + 1 < height {
                    pending.push((x, y + 1));
                }
            }
        }
        let bounds = crate::vector::union_bounds(
            matching
                .iter()
                .map(|&(x, y)| Rect::from_origin_size(Point::new(x.into(), y.into()), (1.0, 1.0))),
        );
        if let Some(bounds) = bounds {
            for (x, y) in matching {
                image.put_pixel(
                    x,
                    y,
                    paint_at(
                        paint,
                        bounds,
                        (f64::from(x) + 0.5, f64::from(y) + 0.5).into(),
                    ),
                );
            }
        }
    }
}

pub(crate) fn pixel_rect(rect: Rect, board: Rect) -> Rect {
    Rect::new(
        rect.x0.floor(),
        rect.y0.floor(),
        rect.x1.ceil(),
        rect.y1.ceil(),
    )
    .intersect(board)
}

fn contains(rect: Rect, point: Point, oval: bool) -> bool {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || !rect.contains(point) {
        return false;
    }
    if !oval {
        return true;
    }
    let p = point - rect.center();
    (p.x / rect.width()).powi(2) + (p.y / rect.height()).powi(2) <= 0.25
}

fn rgba(color: Option<Color32>) -> Rgba<u8> {
    Rgba(color.map_or([0; 4], |color| color.to_srgba_unmultiplied()))
}

fn paint_at(paint: Paint, bounds: Rect, point: Point) -> Rgba<u8> {
    let first = rgba(paint.colors[0]);
    if paint.gradient == Gradient::Solid {
        return first;
    }
    let last = rgba(paint.colors[1]);
    let t = match paint.gradient {
        Gradient::Horizontal => (point.x - bounds.x0) / bounds.width(),
        Gradient::Vertical => (point.y - bounds.y0) / bounds.height(),
        Gradient::Radial => {
            let d = point - bounds.center();
            2.0 * ((d.x / bounds.width()).powi(2) + (d.y / bounds.height()).powi(2)).sqrt()
        }
        Gradient::Solid => 0.0,
    }
    .clamp(0.0, 1.0);
    let mut color = [0; 4];
    for i in 0..4 {
        let a = if first[3] == 0 && i < 3 {
            last[i]
        } else {
            first[i]
        };
        let b = if last[3] == 0 && i < 3 {
            first[i]
        } else {
            last[i]
        };
        color[i] = (f64::from(a) * (1.0 - t) + f64::from(b) * t).round() as u8;
    }
    Rgba(color)
}

fn in_board(image: &RgbaImage, x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && x < image.width() as i32 && y < image.height() as i32
}

fn stamp(image: &mut RgbaImage, x: i32, y: i32, width: f64, color: Rgba<u8>, erase: bool) {
    let radius = width / 2.0;
    let half = radius.ceil() as i32;
    let center = if width as i32 % 2 == 0 { 0.5 } else { 0.0 };
    for dy in -half..=half {
        for dx in -half..=half {
            if (f64::from(dx) + center).powi(2) + (f64::from(dy) + center).powi(2)
                <= radius * radius
                && in_board(image, x + dx, y + dy)
            {
                let pixel = image.get_pixel_mut((x + dx) as u32, (y + dy) as u32);
                if erase {
                    *pixel = Rgba([0; 4]);
                } else {
                    blend(pixel, color);
                }
            }
        }
    }
}

fn blend(out: &mut Rgba<u8>, incoming: Rgba<u8>) {
    use image::Pixel;
    out.blend(&incoming);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_export_crops_to_painted_bounds_and_keeps_pivot() {
        let mut bitmap = Bitmap::default();
        bitmap.brush(&[Point::new(340.0, 270.0)], 3.0, Some(Color32::BLUE), false);
        let (url, center, bounds) = bitmap.export().unwrap();
        assert_eq!(bounds, Rect::new(339.0, 269.0, 342.0, 272.0));
        assert_eq!(center, Point::new(141.0, 91.0));
        let imported =
            Bitmap::import(&decode_data_url(&url).unwrap(), center, 2.0, ARTBOARD).unwrap();
        assert!(imported == bitmap, "reopened bitmap changed the pixels");
    }

    #[test]
    fn flood_fill_keeps_disconnected_regions_unchanged() {
        let mut bitmap = Bitmap::default();
        bitmap.brush(
            &[(4.0, 4.0).into(), (8.0, 4.0).into()],
            3.0,
            Some(Color32::BLUE),
            false,
        );
        bitmap.brush(&[(14.0, 4.0).into()], 3.0, Some(Color32::BLUE), false);
        bitmap.fill((6.0, 4.0).into(), Paint::solid(Some(Color32::RED)), false);
        assert_eq!(bitmap.pixel((4.0, 4.0).into()), Some(Color32::RED));
        assert_eq!(bitmap.pixel((14.0, 4.0).into()), Some(Color32::BLUE));
    }
}
