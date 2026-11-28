use egui::{Color32, ColorImage, Painter, TextureHandle, TextureOptions, Ui};
use rw_addons::paint::{OnionLayer, tint_onion_rgba};
use rw_bridge::Runtime;
use rw_core::{Command, Costume, Event, Target};

use crate::{bitmap, vector, workspace};

#[derive(Default)]
pub(crate) struct OnionSkins {
    layers: Vec<Layer>,
}

struct Layer {
    target: String,
    asset: Costume,
    options: OnionLayer,
    source: Option<String>,
    texture: Option<(TextureHandle, kurbo::Rect)>,
}

impl OnionSkins {
    pub fn update(
        &mut self,
        target: Option<&Target>,
        options: Vec<OnionLayer>,
        rt: &mut dyn Runtime,
    ) {
        let mut previous = std::mem::take(&mut self.layers);
        let Some(target) = target else {
            return;
        };
        for options in options {
            let Some(asset) = target.costumes.get(options.costume) else {
                continue;
            };
            let old = previous.iter().position(|layer| {
                layer.target == target.id
                    && layer.options.costume == options.costume
                    && layer.asset.asset_id == asset.asset_id
                    && layer.asset.rotation_center_x == asset.rotation_center_x
                    && layer.asset.rotation_center_y == asset.rotation_center_y
                    && layer.asset.bitmap_resolution == asset.bitmap_resolution
            });
            let mut layer = if let Some(index) = old {
                previous.swap_remove(index)
            } else {
                rt.send(Command::GetCostumeAsset {
                    target: target.id.clone(),
                    index: options.costume,
                });
                Layer {
                    target: target.id.clone(),
                    asset: asset.clone(),
                    options,
                    source: None,
                    texture: None,
                }
            };
            if layer.options.tint != options.tint {
                layer.texture = None;
            }
            layer.options = options;
            self.layers.push(layer);
        }
    }

    pub fn on_event(&mut self, event: &Event) {
        match event {
            Event::ProjectLoaded => self.layers.clear(),
            Event::CostumeAsset {
                target,
                index,
                asset_id,
                data_url,
            } => {
                for layer in &mut self.layers {
                    if layer.target == *target
                        && layer.options.costume == *index
                        && layer.asset.asset_id == *asset_id
                    {
                        layer.source = Some(data_url.clone());
                        layer.texture = None;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn paint(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        behind: bool,
        board: kurbo::Rect,
        project_fonts: &crate::fonts::ProjectFonts,
        to_screen: impl Fn(kurbo::Rect) -> egui::Rect,
    ) {
        for layer in self
            .layers
            .iter_mut()
            .filter(|layer| layer.options.behind == behind)
        {
            if layer.texture.is_none()
                && let Some((image, bounds)) = layer.render(board, project_fonts)
            {
                let texture = ui
                    .ctx()
                    .load_texture("Onion skin", image, TextureOptions::LINEAR);
                layer.texture = Some((texture, bounds));
            }
            if let Some((texture, bounds)) = &layer.texture {
                painter.image(
                    texture.id(),
                    to_screen(*bounds),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::from_white_alpha(
                        (layer.options.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ),
                );
            }
        }
    }
}

impl Layer {
    fn render(
        &self,
        board: kurbo::Rect,
        project_fonts: &crate::fonts::ProjectFonts,
    ) -> Option<(ColorImage, kurbo::Rect)> {
        let bytes = bitmap::decode_data_url(self.source.as_deref()?).ok()?;
        let center = kurbo::Point::new(self.asset.rotation_center_x, self.asset.rotation_center_y);
        let ws = workspace(board);
        let (mut rgba, size, bounds) = if self.asset.data_format.eq_ignore_ascii_case("svg") {
            let vector =
                vector::Vector::import(std::str::from_utf8(&bytes).ok()?, center, board).ok()?;
            let tree = vector.tree_with_fonts(project_fonts).ok()?;
            let raster = vector::render(
                &tree,
                ws.width() as u32,
                ws.height() as u32,
                1.0,
                -ws.x0 as f32,
                -ws.y0 as f32,
            )?;
            let size = [raster.width() as usize, raster.height() as usize];
            if self.options.tint.is_none() {
                return Some((
                    ColorImage::from_rgba_premultiplied(size, raster.data()),
                    ws,
                ));
            }
            let rgba = raster
                .pixels()
                .iter()
                .flat_map(|pixel| {
                    let pixel = pixel.demultiply();
                    [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
                })
                .collect();
            (rgba, size, ws)
        } else {
            let bitmap =
                bitmap::Bitmap::import(&bytes, center, self.asset.bitmap_resolution, board)
                    .ok()?;
            let pixels = bitmap.pixels();
            (
                pixels.as_raw().clone(),
                [pixels.width() as usize, pixels.height() as usize],
                board,
            )
        };
        if let Some(tint) = self.options.tint {
            tint_onion_rgba(&mut rgba, tint);
        }
        Some((ColorImage::from_rgba_unmultiplied(size, &rgba), bounds))
    }
}
