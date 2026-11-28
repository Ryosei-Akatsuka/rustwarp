use std::{
    ops::Range,
    sync::{Arc, Weak},
};

use bytemuck::{Pod, Zeroable};
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, pos2};
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use rustc_hash::FxHashMap;
use rw_theme::{
    blocks::BlockTheme,
    text::{self, Font, Overflow, TextStyle},
};
use wgpu::util::DeviceExt;

use crate::{
    geometry::SolidVertex,
    layout::{Layout, SolidBatch, TextScene},
};

fn active_block_theme(ctx: &egui::Context) -> BlockTheme {
    ctx.data(|data| data.get_temp::<BlockTheme>(egui::Id::unique("rw_block_theme")))
        .unwrap_or(BlockTheme::Three)
}

#[derive(Clone, Copy)]
pub(crate) struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn point(self, at: Pos2) -> Pos2 {
        self.origin + at.to_vec2() * self.zoom
    }

    pub fn world(self, at: Pos2) -> Pos2 {
        ((at - self.origin) / self.zoom).to_pos2()
    }

    pub fn rect(self, rect: Rect) -> Rect {
        Rect::from_min_max(self.point(rect.min), self.point(rect.max))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct GridSpec {
    pub color: Color32,
    pub size: f32,
    pub view: View,
}

/// Draw the workspace or flyout (optional procedural grid + unified solid block geometry +
/// GPU-batched world-space text atlas + rare fallback SVG icons).
///
/// On WebGPU (`format.is_some()`), panning and zooming perform ZERO CPU iteration over blocks or
/// text labels: only a 48-byte uniform upload + 1..3 GPU draw calls!
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    painter: &Painter,
    layout: &Layout,
    rect: Rect,
    view: View,
    format: Option<wgpu::TextureFormat>,
    slot: egui::Id,
    grid: Option<GridSpec>,
    skip_script: Option<usize>,
    glow_solid: Option<Arc<SolidBatch>>,
) {
    let clip = painter.clip_rect().intersect(rect);
    if !clip.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(clip);
    let world = Rect::from_min_max(view.world(clip.min), view.world(clip.max)).expand(2.0);
    let now = painter.ctx().input(|i| i.time);

    // Schedule a repaint after the 120 ms atlas debounce window whenever zoom changes on wasm32.
    #[cfg(target_arch = "wasm32")]
    {
        let zoom_q = (view.zoom * painter.pixels_per_point() * 1000.0).round() as u32;
        let zoom_key = slot.with("rw_zoom_q");
        let prev = painter.ctx().data(|d| d.get_temp::<u32>(zoom_key));
        if prev != Some(zoom_q) {
            painter.ctx().data_mut(|d| d.insert_temp(zoom_key, zoom_q));
            if prev.is_some() {
                painter
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(135));
            }
        }
    }

    // Coalesce visible script index ranges into minimal draw ranges (1 range when zoomed out!).
    // Also detect overlapping visible scripts so back-to-front solid+text layering preserves
    // exact Z-order without paying any extra draw calls on non-overlapping workspaces.
    let mut visible_ranges: Vec<Range<u32>> = Vec::new();
    let mut visible_scripts: Vec<(usize, Rect)> = Vec::new();
    for (idx, script) in layout.scripts.iter().enumerate() {
        if skip_script == Some(idx) || !script.bounds.intersects(world) {
            continue;
        }
        let Some(range) = layout.solid.script_index_ranges.get(idx).cloned() else {
            continue;
        };
        if range.is_empty() {
            continue;
        }
        visible_scripts.push((idx, script.bounds));
        if let Some(last) = visible_ranges.last_mut()
            && last.end == range.start
        {
            last.end = range.end;
        } else {
            visible_ranges.push(range);
        }
    }

    let visible_script_ids: Vec<usize> = visible_scripts.iter().map(|&(idx, _)| idx).collect();
    let mut overlap_layers: Vec<DrawLayer> = Vec::new();
    if visible_scripts.len() > 1 {
        let mut current_bounds: Vec<Rect> = Vec::new();
        let mut layers: Vec<Vec<usize>> = Vec::new();
        for &(idx, bounds) in &visible_scripts {
            let intersects_current = current_bounds.iter().any(|b| b.intersects(bounds));
            if intersects_current || layers.is_empty() {
                if intersects_current {
                    current_bounds.clear();
                    layers.push(Vec::new());
                } else {
                    layers.push(Vec::new());
                }
            }
            current_bounds.push(bounds);
            if let Some(layer) = layers.last_mut() {
                layer.push(idx);
            }
        }
        if layers.len() > 1 {
            for scripts in layers {
                let mut solid_ranges: Vec<Range<u32>> = Vec::new();
                for &idx in &scripts {
                    let Some(range) = layout.solid.script_index_ranges.get(idx).cloned() else {
                        continue;
                    };
                    if range.is_empty() {
                        continue;
                    }
                    if let Some(last) = solid_ranges.last_mut()
                        && last.end == range.start
                    {
                        last.end = range.end;
                    } else {
                        solid_ranges.push(range);
                    }
                }
                overlap_layers.push(DrawLayer {
                    solid_ranges,
                    scripts,
                });
            }
        }
    }

    let dark_blocks = active_block_theme(painter.ctx()) == BlockTheme::Dark;

    if let Some(format) = format {
        let has_grid = grid.is_some();
        let has_solid = !visible_ranges.is_empty();
        let has_text = !layout.text.runs.is_empty() && has_solid;
        if has_grid || has_solid {
            painter.add(Callback::new_paint_callback(
                clip,
                PaintWorkspace {
                    solid: Arc::clone(&layout.solid),
                    glow_solid,
                    visible_ranges,
                    visible_script_ids,
                    overlap_layers,
                    text: Arc::clone(&layout.text),
                    draw_text: has_text && cfg!(target_arch = "wasm32"),
                    view,
                    rect: clip,
                    format,
                    slot,
                    grid,
                    now,
                    dark_blocks,
                },
            ));
        }

        // On native (non-wasm32), fall back to culled egui text painting since Canvas2D is web-only.
        #[cfg(not(target_arch = "wasm32"))]
        if has_text {
            draw_text_fallback(&painter, layout, world, view, skip_script);
        }
    } else {
        // Software / test fallback (no wgpu device).
        if let Some(g) = grid {
            draw_grid_fallback(&painter, clip, g.view, g);
        }
        let px_per_wu = (view.zoom * painter.pixels_per_point()).max(0.001);
        let (world_half, world_aa) = if dark_blocks {
            ((0.5 - 0.25 / px_per_wu).max(0.05), 0.5 / px_per_wu)
        } else {
            (0.5_f32.max(0.5 / px_per_wu), 0.75 / px_per_wu)
        };
        let emit_solid_mesh = |batch: &SolidBatch, ranges: &[Range<u32>]| {
            let mut mesh = egui::Mesh::default();
            mesh.vertices.reserve(batch.vertices.len());
            for v in &batch.vertices {
                let offset = v.extrude[0] * world_half + v.extrude[1] * world_aa;
                let p = view.point(pos2(
                    v.pos[0] + v.normal[0] * offset,
                    v.pos[1] + v.normal[1] * offset,
                ));
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: p,
                    uv: egui::epaint::WHITE_UV,
                    color: Color32::from_rgba_premultiplied(
                        v.color[0],
                        v.color[1],
                        v.color[2],
                        v.color[3],
                    ),
                });
            }
            for range in ranges {
                let start = range.start as usize;
                let end = (range.end as usize).min(batch.indices.len());
                if start < end {
                    mesh.indices.extend_from_slice(&batch.indices[start..end]);
                }
            }
            mesh
        };
        if !visible_ranges.is_empty() {
            painter.add(Shape::mesh(emit_solid_mesh(&layout.solid, &visible_ranges)));
            if let Some(glow) = &glow_solid
                && !glow.indices.is_empty()
            {
                let range = 0..glow.indices.len() as u32;
                painter.add(Shape::mesh(emit_solid_mesh(glow, &[range])));
            }
            draw_text_fallback(&painter, layout, world, view, skip_script);
        }
    }

    // Rare non-dropdown-arrow SVG icons (green-flag.svg, repeat.svg, rotate-*, extension icons).
    // Typically 0-30 items even in a 15,936-block sprite!
    let skip_img = skip_script.and_then(|s| layout.scripts.get(s).map(|sc| sc.image_range.clone()));
    for (idx, img) in layout.fallback_images.iter().enumerate() {
        if skip_img.as_ref().is_some_and(|r| r.contains(&idx)) || !img.rect.intersects(world) {
            continue;
        }
        if img.opacity < 1.0 {
            let mut p = painter.clone();
            p.multiply_opacity(img.opacity);
            paint_media_flipped(&p, &img.source, view.rect(img.rect), img.flip_x);
        } else {
            paint_media_flipped(&painter, &img.source, view.rect(img.rect), img.flip_x);
        }
    }
}

#[allow(dead_code)]
fn draw_text_fallback(
    painter: &Painter,
    layout: &Layout,
    world: Rect,
    view: View,
    skip_script: Option<usize>,
) {
    // Skip illegible sub-2.5px text when zoomed all the way out.
    if 16.0 * view.zoom * painter.pixels_per_point() < 2.5 {
        return;
    }
    let text_scene = &layout.text;
    for (idx, script) in layout.scripts.iter().enumerate() {
        if skip_script == Some(idx) || !script.bounds.intersects(world) {
            continue;
        }
        let range = text_scene.script_run_ranges[idx].clone();
        for run in &text_scene.runs[range] {
            if !world.expand(200.0).contains(run.world_pos) {
                continue;
            }
            let text = &text_scene.unique_strings[run.string_id as usize];
            let style = TextStyle::new(Font::Blocks, run.world_size * view.zoom)
                .weight(text_scene.weight);
            if text_scene.shadow {
                paint_text(
                    painter,
                    view.point(run.world_pos) + egui::Vec2::splat(view.zoom),
                    Align2::LEFT_CENTER,
                    text,
                    style,
                    Color32::from_black_alpha(102),
                );
            }
            paint_text(
                painter,
                view.point(run.world_pos),
                Align2::LEFT_CENTER,
                text,
                style,
                run.color,
            );
        }
    }
}

fn draw_grid_fallback(painter: &Painter, rect: Rect, view: View, grid: GridSpec) {
    let spacing = grid.size * view.zoom;
    if spacing < 2.0 {
        return;
    }
    let half_len = view.zoom;
    let half_w = 0.5 * view.zoom;
    let offset = (grid.size * 0.5 + 0.5) * view.zoom;
    let mut x = rect.left() + (view.origin.x - rect.left() + offset).rem_euclid(spacing);
    let start_y = rect.top() + (view.origin.y - rect.top() + offset).rem_euclid(spacing);
    while x < rect.right() {
        let mut y = start_y;
        while y < rect.bottom() {
            painter.rect_filled(
                Rect::from_min_max(pos2(x - half_len, y - half_w), pos2(x + half_len, y + half_w)),
                0.0,
                grid.color,
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(x - half_w, y - half_len), pos2(x + half_w, y - half_w)),
                0.0,
                grid.color,
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(x - half_w, y + half_w), pos2(x + half_w, y + half_len)),
                0.0,
                grid.color,
            );
            y += spacing;
        }
        x += spacing;
    }
}

pub(crate) fn paint_text(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    value: &str,
    style: TextStyle,
    color: Color32,
) {
    if value.is_empty() {
        return;
    }
    let layout = text::layout(painter.ctx(), value, style, Overflow::Visible);
    layout.paint(painter, align.anchor_size(at, layout.size).min, color);
}

macro_rules! media_files {
    ($file:expr; $($name:literal),+ $(,)?) => {
        match $file {
            $($name => Some(egui::ImageSource::Bytes {
                uri: std::borrow::Cow::Borrowed(concat!("bytes://blockly/", $name)),
                bytes: egui::load::Bytes::Static(include_bytes!(concat!("../data/media/", $name))),
            }),)+
            _ => None,
        }
    };
}

pub(crate) fn media_for_theme(
    file: &str,
    theme: BlockTheme,
) -> Option<egui::ImageSource<'static>> {
    let file = file.strip_prefix("media://").unwrap_or(file);
    if let Some(bytes) = theme.media_override(file) {
        return Some(egui::ImageSource::Bytes {
            uri: std::borrow::Cow::Owned(format!("bytes://blockly-hc/{file}")),
            bytes: egui::load::Bytes::Static(bytes),
        });
    }
    let ext_id = match file {
        "extensions/pen-block-icon.svg" => Some("pen"),
        "extensions/music-block-icon.svg" => Some("music"),
        "extensions/text2speech-block-icon.svg" => Some("text2speech"),
        "extensions/translate-block-icon.svg" => Some("translate"),
        "extensions/videoSensing-block-icon.svg" => Some("videoSensing"),
        _ => None,
    };
    if let Some(id) = ext_id
        && let Some(bytes) = theme.extension_icon(id)
    {
        return Some(egui::ImageSource::Bytes {
            uri: std::borrow::Cow::Owned(format!("bytes://blockly-hc/ext/{id}.svg")),
            bytes: egui::load::Bytes::Static(bytes),
        });
    }
    media_files!(file;
        "comment-arrow-down.svg", "comment-arrow-up.svg", "delete-x.svg", "dropdown-arrow-dark.svg",
        "dropdown-arrow.svg", "eyedropper.svg", "green-flag.svg", "repeat.svg", "rotate-left.svg",
        "rotate-right.svg", "status-not-ready.svg", "status-ready.svg", "zoom-in.svg",
        "zoom-out.svg", "zoom-reset.svg", "icons/remove.svg",
        "zoom-in-dark.svg", "zoom-out-dark.svg", "zoom-reset-dark.svg",
        "extensions/pen-block-icon.svg", "extensions/music-block-icon.svg", "extensions/microbit-block-icon.svg", "extensions/wedo2-block-icon.svg"
    )
}

#[allow(dead_code)]
pub(crate) fn media(file: &str) -> Option<egui::ImageSource<'static>> {
    media_for_theme(file, BlockTheme::Three)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    srgb: u32,
    grid_size: f32,
    ppp: f32,
    grid_color: [f32; 4],
    grid_pan: [f32; 2],
    grid_zoom: f32,
    snap_text: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TextVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
}

struct GpuSolidBatch {
    source: Weak<SolidBatch>,
    uploaded_revision: u64,
    vertex_len: usize,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

struct GpuGlowOverlay {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

#[cfg(target_arch = "wasm32")]
const MAX_ATLAS_WIDTH: u32 = 2048;
#[cfg(target_arch = "wasm32")]
const MAX_ATLAS_HEIGHT: u32 = 4096;
#[cfg(target_arch = "wasm32")]
const STRIP_MAX_HEIGHT: u32 = 2048;
#[cfg(target_arch = "wasm32")]
const ATLAS_MIPS: u32 = 5;

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct AtlasGlyph {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    /// Offset from text left-center world anchor in world units at the atlas build scale.
    offset_min: [f32; 2],
    size: [f32; 2],
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, PartialEq, Eq, Hash)]
struct AtlasKey {
    text: String,
    weight: rw_theme::text::Weight,
    /// Quantized rasterization scale (zoom * ppp * 1000).
    scale_q: u32,
    /// Base world font size bits (usually 16.0).
    font_size_bits: u32,
}

#[cfg(target_arch = "wasm32")]
struct GpuTextAtlas {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    mip_views: Vec<wgpu::TextureView>,
    bind_group: wgpu::BindGroup,
    mip_sampler: wgpu::Sampler,
    entries: FxHashMap<AtlasKey, AtlasGlyph>,
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
    generation: u64,
}

#[cfg(target_arch = "wasm32")]
struct GpuTextBatch {
    source: Weak<TextScene>,
    atlas_generation: u64,
    built_scale: f32,
    uploaded_revision: u64,
    last_requested_scale: f32,
    scale_changed_at: f64,
    cpu_verts: Vec<TextVertex>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    script_vertex_ranges: Vec<Range<usize>>,
    script_index_ranges: Vec<Range<u32>>,
}

struct Pipelines {
    solid: wgpu::RenderPipeline,
    grid: wgpu::RenderPipeline,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    text: wgpu::RenderPipeline,
    view_bgl: wgpu::BindGroupLayout,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    atlas_bgl: wgpu::BindGroupLayout,
    #[cfg(target_arch = "wasm32")]
    mip: wgpu::RenderPipeline,
    #[cfg(target_arch = "wasm32")]
    mip_bgl: wgpu::BindGroupLayout,
}

struct Uniforms {
    buffer: wgpu::Buffer,
    binding: wgpu::BindGroup,
}

#[derive(Default)]
struct Gpu {
    pipelines: FxHashMap<wgpu::TextureFormat, Pipelines>,
    solid_batches: FxHashMap<usize, GpuSolidBatch>,
    glow_overlays: FxHashMap<egui::Id, GpuGlowOverlay>,
    uniforms: FxHashMap<(egui::Id, wgpu::TextureFormat), Uniforms>,
    #[cfg(target_arch = "wasm32")]
    atlas: Option<GpuTextAtlas>,
    #[cfg(target_arch = "wasm32")]
    text_batches: FxHashMap<(usize, egui::Id), GpuTextBatch>,
}

struct DrawLayer {
    solid_ranges: Vec<Range<u32>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    scripts: Vec<usize>,
}

struct PaintWorkspace {
    solid: Arc<SolidBatch>,
    glow_solid: Option<Arc<SolidBatch>>,
    visible_ranges: Vec<Range<u32>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    visible_script_ids: Vec<usize>,
    overlap_layers: Vec<DrawLayer>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    text: Arc<TextScene>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    draw_text: bool,
    view: View,
    rect: Rect,
    format: wgpu::TextureFormat,
    slot: egui::Id,
    grid: Option<GridSpec>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    now: f64,
    dark_blocks: bool,
}

impl CallbackTrait for PaintWorkspace {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = encoder;

        if !resources.contains::<Gpu>() {
            resources.insert(Gpu::default());
        }
        let gpu = resources
            .get_mut::<Gpu>()
            .expect("block renderer initialized");

        // Auto-GC GPU buffers whose CPU `Layout` was dropped.
        gpu.solid_batches.retain(|_, b| b.source.strong_count() != 0);
        #[cfg(target_arch = "wasm32")]
        gpu.text_batches.retain(|_, b| b.source.strong_count() != 0);

        let pipelines = gpu
            .pipelines
            .entry(self.format)
            .or_insert_with(|| create_pipelines(device, self.format));

        // 1. Upload unified solid geometry ONCE per Layout, and apply surgical script
        // translations via partial `queue.write_buffer` when `Layout::translate_script` ran.
        if !self.solid.indices.is_empty() {
            let key = Arc::as_ptr(&self.solid) as usize;
            let need_recreate = gpu
                .solid_batches
                .get(&key)
                .is_none_or(|b| b.vertex_len != self.solid.vertices.len());
            if need_recreate {
                gpu.solid_batches.insert(
                    key,
                    GpuSolidBatch {
                        source: Arc::downgrade(&self.solid),
                        uploaded_revision: self.solid.revision,
                        vertex_len: self.solid.vertices.len(),
                        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("RustWarp workspace solid vertices"),
                            contents: bytemuck::cast_slice(&self.solid.vertices),
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        }),
                        indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("RustWarp workspace solid indices"),
                            contents: bytemuck::cast_slice(&self.solid.indices),
                            usage: wgpu::BufferUsages::INDEX,
                        }),
                    },
                );
            } else if let Some(batch) = gpu.solid_batches.get_mut(&key)
                && batch.uploaded_revision != self.solid.revision
            {
                let first_logged = self
                    .solid
                    .translated_scripts
                    .first()
                    .map_or(u64::MAX, |&(rev, _)| rev);
                if batch.uploaded_revision.wrapping_add(1) >= first_logged {
                    for &(rev, script_idx) in &self.solid.translated_scripts {
                        if rev <= batch.uploaded_revision {
                            continue;
                        }
                        if let Some(v_range) = self.solid.script_vertex_ranges.get(script_idx)
                            && v_range.start < v_range.end
                            && v_range.end <= self.solid.vertices.len()
                        {
                            let byte_offset = (v_range.start * size_of::<SolidVertex>()) as u64;
                            queue.write_buffer(
                                &batch.vertices,
                                byte_offset,
                                bytemuck::cast_slice(&self.solid.vertices[v_range.clone()]),
                            );
                        }
                    }
                } else {
                    queue.write_buffer(
                        &batch.vertices,
                        0,
                        bytemuck::cast_slice(&self.solid.vertices),
                    );
                }
                batch.uploaded_revision = self.solid.revision;
            }
        }

        // 1b. Optional transient BlockGlow overlay (`colourSecondary` fill drawn under Pass 3 text).
        if let Some(glow) = &self.glow_solid
            && !glow.indices.is_empty()
        {
            gpu.glow_overlays.insert(
                self.slot,
                GpuGlowOverlay {
                    vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("RustWarp block glow vertices"),
                        contents: bytemuck::cast_slice(&glow.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("RustWarp block glow indices"),
                        contents: bytemuck::cast_slice(&glow.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    index_count: glow.indices.len() as u32,
                },
            );
        } else {
            gpu.glow_overlays.remove(&self.slot);
        }

        // 2. On wasm32, prepare/cache the world-space GPU Text Atlas & single quad buffer!
        let ppp = screen.pixels_per_point.max(0.001);
        #[cfg(target_arch = "wasm32")]
        let mut snap_text = false;
        #[cfg(not(target_arch = "wasm32"))]
        let snap_text = false;
        #[cfg(target_arch = "wasm32")]
        if self.draw_text && !self.text.runs.is_empty() {
            let atlas_bgl = &pipelines.atlas_bgl;
            let mip_pipeline = &pipelines.mip;
            let mip_bgl = &pipelines.mip_bgl;
            let atlas = gpu
                .atlas
                .get_or_insert_with(|| GpuTextAtlas::new(device, atlas_bgl));

            let effective_scale = (self.view.zoom * ppp).max(0.1);
            let batch_key = (Arc::as_ptr(&self.text) as usize, self.slot);

            // Apply surgical script translations directly to cached GPU text vertices.
            let mut text_rev_desync = false;
            if let Some(existing) = gpu.text_batches.get_mut(&batch_key)
                && existing.atlas_generation == atlas.generation
                && existing.uploaded_revision != self.text.revision
            {
                let first_logged = self
                    .text
                    .translated_scripts
                    .first()
                    .map_or(u64::MAX, |&(rev, _, _)| rev);
                if existing.uploaded_revision.wrapping_add(1) >= first_logged {
                    for &(rev, script_idx, delta) in &self.text.translated_scripts {
                        if rev <= existing.uploaded_revision {
                            continue;
                        }
                        if let Some(v_range) = existing.script_vertex_ranges.get(script_idx).cloned()
                            && v_range.start < v_range.end
                            && v_range.end <= existing.cpu_verts.len()
                        {
                            for v in &mut existing.cpu_verts[v_range.clone()] {
                                v.pos[0] += delta.x;
                                v.pos[1] += delta.y;
                            }
                            let byte_offset = (v_range.start * size_of::<TextVertex>()) as u64;
                            queue.write_buffer(
                                &existing.vertices,
                                byte_offset,
                                bytemuck::cast_slice(&existing.cpu_verts[v_range]),
                            );
                        }
                    }
                    existing.uploaded_revision = self.text.revision;
                } else {
                    text_rev_desync = true;
                }
            }

            // Debounce atlas re-rasterization during continuous wheel/pinch zoom:
            // keep mipmapped cached text for 120 ms unless zoom jumped > 2.0x / < 0.5x.
            let needs_build = if text_rev_desync {
                true
            } else {
                match gpu.text_batches.get_mut(&batch_key) {
                    Some(existing) if existing.atlas_generation == atlas.generation => {
                        let ratio = effective_scale / existing.built_scale.max(0.001);
                        if ratio <= 1.45 && ratio >= 0.25 {
                            existing.last_requested_scale = effective_scale;
                            existing.scale_changed_at = self.now;
                            false
                        } else if ratio > 2.0 || ratio < 0.5 {
                            true
                        } else if (effective_scale - existing.last_requested_scale).abs() > 0.005 {
                            existing.last_requested_scale = effective_scale;
                            existing.scale_changed_at = self.now;
                            false
                        } else {
                            self.now - existing.scale_changed_at >= 0.12
                        }
                    }
                    _ => true,
                }
            };

            if needs_build {
                let build_scale = if effective_scale < 0.5 {
                    crate::toolbox::START_SCALE * ppp
                } else {
                    effective_scale.min(3.0)
                };
                if let Some(batch) = build_text_batch(
                    device,
                    queue,
                    encoder,
                    atlas,
                    mip_pipeline,
                    mip_bgl,
                    &self.text,
                    build_scale,
                    self.now,
                ) {
                    gpu.text_batches.insert(batch_key, batch);
                }
            }
            if let Some(batch) = gpu.text_batches.get(&batch_key) {
                snap_text = (effective_scale - batch.built_scale).abs() < 0.02;
            }
        }

        // 3. Write the 64-byte View + Grid uniform (the ONLY per-frame upload during pan/zoom!).
        let left = (self.rect.min.x * ppp).round().max(0.0);
        let top = (self.rect.min.y * ppp).round().max(0.0);
        let right = (self.rect.max.x * ppp)
            .round()
            .min(screen.size_in_pixels[0] as f32);
        let bottom = (self.rect.max.y * ppp)
            .round()
            .min(screen.size_in_pixels[1] as f32);
        let vp_min = pos2(left / ppp, top / ppp);
        let vp_size = [(right - left).max(1.0) / ppp, (bottom - top).max(1.0) / ppp];
        let pan = self.view.origin - vp_min;
        let (grid_size, grid_color, grid_pan, grid_zoom) = match self.grid {
            Some(g) => {
                let c = g.color.to_array();
                let gp = g.view.origin - vp_min;
                (
                    g.size,
                    [
                        f32::from(c[0]) / 255.0,
                        f32::from(c[1]) / 255.0,
                        f32::from(c[2]) / 255.0,
                        f32::from(c[3]) / 255.0,
                    ],
                    [gp.x, gp.y],
                    g.view.zoom,
                )
            }
            None => (0.0, [0.0; 4], [0.0, 0.0], 1.0),
        };
        let flags = u32::from(self.format.is_srgb()) | if self.dark_blocks { 2 } else { 0 };
        let uniform = Uniform {
            size: vp_size,
            pan: [pan.x, pan.y],
            zoom: self.view.zoom,
            srgb: flags,
            grid_size,
            ppp,
            grid_color,
            grid_pan,
            grid_zoom,
            snap_text: if snap_text { 1.0 } else { 0.0 },
        };
        let view_bgl = &pipelines.view_bgl;
        let draw = gpu
            .uniforms
            .entry((self.slot, self.format))
            .or_insert_with(|| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("RustWarp workspace view"),
                    size: size_of::<Uniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("RustWarp workspace view"),
                    layout: view_bgl,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                Uniforms { buffer, binding }
            });
        queue.write_buffer(&draw.buffer, 0, bytemuck::bytes_of(&uniform));

        Vec::new()
    }

    fn paint(
        &self,
        _: egui::epaint::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<Gpu>() else {
            return;
        };
        let Some(pipelines) = gpu.pipelines.get(&self.format) else {
            return;
        };
        let Some(draw) = gpu.uniforms.get(&(self.slot, self.format)) else {
            return;
        };

        // Pass 1: Procedural background grid (1 draw call, 3 vertices!)
        if self.grid.is_some() {
            pass.set_pipeline(&pipelines.grid);
            pass.set_bind_group(0, &draw.binding, &[]);
            pass.draw(0..3, 0..1);
        }

        if !self.overlap_layers.is_empty() {
            // Overlapping visible scripts: interleave solid + text per back-to-front layer so
            // lower scripts' text never bleeds through higher scripts' bodies.
            let solid_batch = gpu.solid_batches.get(&(Arc::as_ptr(&self.solid) as usize));
            #[cfg(target_arch = "wasm32")]
            let text_ready = if self.draw_text && 16.0 * self.view.zoom >= 1.8 {
                gpu.atlas.as_ref().zip(
                    gpu.text_batches
                        .get(&(Arc::as_ptr(&self.text) as usize, self.slot))
                        .filter(|b| b.index_count > 0),
                )
            } else {
                None
            };
            for (layer_idx, layer) in self.overlap_layers.iter().enumerate() {
                if !layer.solid_ranges.is_empty()
                    && let Some(batch) = solid_batch
                {
                    pass.set_pipeline(&pipelines.solid);
                    pass.set_bind_group(0, &draw.binding, &[]);
                    pass.set_vertex_buffer(0, batch.vertices.slice(..));
                    pass.set_index_buffer(batch.indices.slice(..), wgpu::IndexFormat::Uint32);
                    for range in &layer.solid_ranges {
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    }
                }
                if layer_idx + 1 == self.overlap_layers.len()
                    && let Some(glow) = gpu.glow_overlays.get(&self.slot)
                {
                    pass.set_pipeline(&pipelines.solid);
                    pass.set_bind_group(0, &draw.binding, &[]);
                    pass.set_vertex_buffer(0, glow.vertices.slice(..));
                    pass.set_index_buffer(glow.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..glow.index_count, 0, 0..1);
                }
                #[cfg(target_arch = "wasm32")]
                if let Some((atlas, tbatch)) = text_ready {
                    let mut text_ranges: Vec<Range<u32>> = Vec::new();
                    for &script_idx in &layer.scripts {
                        let Some(range) = tbatch.script_index_ranges.get(script_idx) else {
                            continue;
                        };
                        if range.is_empty() {
                            continue;
                        }
                        if let Some(last) = text_ranges.last_mut()
                            && last.end == range.start
                        {
                            last.end = range.end;
                        } else {
                            text_ranges.push(range.clone());
                        }
                    }
                    if !text_ranges.is_empty() {
                        pass.set_pipeline(&pipelines.text);
                        pass.set_bind_group(0, &draw.binding, &[]);
                        pass.set_bind_group(1, &atlas.bind_group, &[]);
                        pass.set_vertex_buffer(0, tbatch.vertices.slice(..));
                        pass.set_index_buffer(tbatch.indices.slice(..), wgpu::IndexFormat::Uint32);
                        for range in &text_ranges {
                            pass.draw_indexed(range.clone(), 0, 0..1);
                        }
                    }
                }
            }
            return;
        }

        // Pass 2: Unified solid block geometry (1 buffer bind, 1 draw call when zoomed out!)
        if !self.visible_ranges.is_empty()
            && let Some(batch) = gpu.solid_batches.get(&(Arc::as_ptr(&self.solid) as usize))
        {
            pass.set_pipeline(&pipelines.solid);
            pass.set_bind_group(0, &draw.binding, &[]);
            pass.set_vertex_buffer(0, batch.vertices.slice(..));
            pass.set_index_buffer(batch.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in &self.visible_ranges {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // Pass 2.5: Optional BlockGlow `colourSecondary` fill overlay (drawn under Pass 3 text).
        if let Some(glow) = gpu.glow_overlays.get(&self.slot) {
            pass.set_pipeline(&pipelines.solid);
            pass.set_bind_group(0, &draw.binding, &[]);
            pass.set_vertex_buffer(0, glow.vertices.slice(..));
            pass.set_index_buffer(glow.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..glow.index_count, 0, 0..1);
        }

        // Pass 3: World-space GPU Text Atlas (frustum-culled to visible scripts!)
        #[cfg(target_arch = "wasm32")]
        if self.draw_text
            && 16.0 * self.view.zoom >= 1.8
            && let Some(atlas) = &gpu.atlas
            && let Some(batch) = gpu
                .text_batches
                .get(&(Arc::as_ptr(&self.text) as usize, self.slot))
            && batch.index_count > 0
        {
            let mut text_ranges: Vec<Range<u32>> = Vec::new();
            for &script_idx in &self.visible_script_ids {
                let Some(range) = batch.script_index_ranges.get(script_idx) else {
                    continue;
                };
                if range.is_empty() {
                    continue;
                }
                if let Some(last) = text_ranges.last_mut()
                    && last.end == range.start
                {
                    last.end = range.end;
                } else {
                    text_ranges.push(range.clone());
                }
            }
            if !text_ranges.is_empty() {
                pass.set_pipeline(&pipelines.text);
                pass.set_bind_group(0, &draw.binding, &[]);
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                pass.set_vertex_buffer(0, batch.vertices.slice(..));
                pass.set_index_buffer(batch.indices.slice(..), wgpu::IndexFormat::Uint32);
                for range in &text_ranges {
                    pass.draw_indexed(range.clone(), 0, 0..1);
                }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl GpuTextAtlas {
    fn new(device: &wgpu::Device, atlas_bgl: &wgpu::BindGroupLayout) -> Self {
        let max_dim = device.limits().max_texture_dimension_2d;
        let width = max_dim.min(MAX_ATLAS_WIDTH);
        let height = max_dim.min(MAX_ATLAS_HEIGHT);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("RustWarp block text atlas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: ATLAS_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let full_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mip_views = (0..ATLAS_MIPS)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RustWarp block text sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let mip_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RustWarp atlas mip sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RustWarp block text atlas bind group"),
            layout: atlas_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&full_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            width,
            height,
            texture,
            mip_views,
            bind_group,
            mip_sampler,
            entries: FxHashMap::default(),
            cursor_x: 1,
            cursor_y: 1,
            shelf_h: 0,
            generation: 1,
        }
    }

    fn reset(&mut self) {
        self.entries.clear();
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.shelf_h = 0;
        self.generation = self.generation.wrapping_add(1);
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let pad = 2u32;
        if w + pad * 2 > self.width || h + pad * 2 > self.height {
            return None;
        }
        if self.cursor_x + w + pad > self.width {
            self.cursor_x = 1;
            self.cursor_y += self.shelf_h + pad;
            self.shelf_h = 0;
        }
        if self.cursor_y + h + pad > self.height {
            return None;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w + pad;
        self.shelf_h = self.shelf_h.max(h);
        Some((x, y))
    }

    fn generate_mipmaps(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        mip_pipeline: &wgpu::RenderPipeline,
        mip_bgl: &wgpu::BindGroupLayout,
    ) {
        for level in 1..ATLAS_MIPS as usize {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("RustWarp atlas mip bg"),
                layout: mip_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&self.mip_views[level - 1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.mip_sampler),
                    },
                ],
            });
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("RustWarp atlas mip pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.mip_views[level],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(mip_pipeline);
            rpass.set_bind_group(0, &bg, &[]);
            rpass.draw(0..3, 0..1);
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(clippy::too_many_arguments)]
fn build_text_batch(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    atlas: &mut GpuTextAtlas,
    mip_pipeline: &wgpu::RenderPipeline,
    mip_bgl: &wgpu::BindGroupLayout,
    scene: &Arc<TextScene>,
    build_scale: f32,
    now: f64,
) -> Option<GpuTextBatch> {
    let scale_q = (build_scale * 1000.0).round().max(1.0) as u32;
    let atlas_w = atlas.width;
    let atlas_h = atlas.height;
    let max_chunk_w = f64::from(atlas_w.saturating_sub(16).max(64));
    let max_chunk_h = f64::from(STRIP_MAX_HEIGHT.min(atlas_h).saturating_sub(8).max(32));

    // 1. Collect unique (string_id, world_size) pairs and tile oversized strings into chunks
    // so arbitrarily long labels render continuously instead of being dropped.
    struct ChunkInfo {
        key: AtlasKey,
        x_offset_wu: f32,
        raster_scale: f32,
    }
    struct PackItem {
        key: AtlasKey,
        style: TextStyle,
        raster_scale: f32,
        ink: text::TextInk,
        left: i32,
        top: i32,
        w: u32,
        h: u32,
    }

    let mut chunk_map: FxHashMap<(u32, u32), Vec<ChunkInfo>> = FxHashMap::default();
    let mut to_pack: Vec<PackItem> = Vec::new();
    let mut seen_pack: FxHashMap<AtlasKey, ()> = FxHashMap::default();

    let push_chunk = |chunk_text: &str,
                      x_offset_wu: f32,
                      world_size: f32,
                      size_bits: u32,
                      chunks: &mut Vec<ChunkInfo>,
                      to_pack: &mut Vec<PackItem>,
                      seen_pack: &mut FxHashMap<AtlasKey, ()>| {
        if chunk_text.is_empty() {
            return;
        }
        let base_style =
            TextStyle::new(Font::Blocks, world_size * build_scale).weight(scene.weight);
        let Some(mut ink) = text::measure_ink(chunk_text, base_style) else {
            return;
        };
        if !ink.ink_left.is_finite()
            || !ink.ink_right.is_finite()
            || !ink.ink_ascent.is_finite()
            || !ink.ink_descent.is_finite()
            || !ink.line_height.is_finite()
            || !ink.baseline.is_finite()
        {
            return;
        }
        let mut raster_scale = 1.0_f32;
        let raw_h = ink.ink_ascent + ink.ink_descent + 4.0;
        let mut style = base_style;
        if raw_h > max_chunk_h && raw_h > 0.0 {
            raster_scale = (max_chunk_h / raw_h).clamp(0.1, 1.0) as f32;
            style = TextStyle::new(Font::Blocks, world_size * build_scale * raster_scale)
                .weight(scene.weight);
            let Some(scaled_ink) = text::measure_ink(chunk_text, style) else {
                return;
            };
            ink = scaled_ink;
        }
        if ink.ink_left + ink.ink_right <= 0.0 || ink.ink_ascent + ink.ink_descent <= 0.0 {
            return;
        }
        let left = (-ink.ink_left).floor() as i32 - 1;
        let right = ink.ink_right.ceil() as i32 + 1;
        let top = (-ink.ink_ascent).floor() as i32 - 1;
        let bottom = ink.ink_descent.ceil() as i32 + 1;
        let Some(w) = right
            .checked_sub(left)
            .and_then(|d| u32::try_from(d).ok())
            .filter(|&v| v > 0 && v <= atlas_w.saturating_sub(4))
        else {
            return;
        };
        let Some(h) = bottom
            .checked_sub(top)
            .and_then(|d| u32::try_from(d).ok())
            .filter(|&v| v > 0 && v <= STRIP_MAX_HEIGHT.min(atlas_h).saturating_sub(4))
        else {
            return;
        };
        let key_scale_q = (build_scale * raster_scale * 1000.0).round().max(1.0) as u32;
        let key = AtlasKey {
            text: chunk_text.to_owned(),
            weight: scene.weight,
            scale_q: key_scale_q,
            font_size_bits: size_bits,
        };
        if seen_pack.insert(key.clone(), ()).is_none() {
            to_pack.push(PackItem {
                key: key.clone(),
                style,
                raster_scale,
                ink,
                left,
                top,
                w,
                h,
            });
        }
        chunks.push(ChunkInfo {
            key,
            x_offset_wu,
            raster_scale,
        });
    };

    for run in &scene.runs {
        let pair = (run.string_id, run.world_size.to_bits());
        if chunk_map.contains_key(&pair) {
            continue;
        }
        let Some(full_text) = scene.unique_strings.get(run.string_id as usize) else {
            continue;
        };
        if full_text.is_empty() {
            chunk_map.insert(pair, Vec::new());
            continue;
        }
        let world_size = run.world_size;
        let style = TextStyle::new(Font::Blocks, world_size * build_scale).weight(scene.weight);
        let mut chunks = Vec::new();
        let fits_single = text::measure_ink(full_text, style).is_some_and(|ink| {
            ink.ink_left.is_finite()
                && ink.ink_right.is_finite()
                && (ink.ink_left + ink.ink_right + 4.0) <= max_chunk_w
        });
        if fits_single {
            push_chunk(
                full_text,
                0.0,
                world_size,
                pair.1,
                &mut chunks,
                &mut to_pack,
                &mut seen_pack,
            );
        } else {
            // Greedy binary split along char boundaries so each chunk fits in `max_chunk_w`.
            let char_starts: Vec<usize> = full_text
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(full_text.len()))
                .collect();
            let mut idx = 0usize;
            let mut x_offset_wu = 0.0_f32;
            while idx + 1 < char_starts.len() {
                let start_byte = char_starts[idx];
                let mut lo = idx + 1;
                let mut hi = char_starts.len() - 1;
                let mut best = idx + 1;
                while lo <= hi {
                    let mid = (lo + hi) / 2;
                    let slice = &full_text[start_byte..char_starts[mid]];
                    let fits = text::measure_ink(slice, style).is_some_and(|ink| {
                        ink.ink_left.is_finite()
                            && ink.ink_right.is_finite()
                            && (ink.ink_left + ink.ink_right + 4.0) <= max_chunk_w
                    });
                    if fits {
                        best = mid;
                        lo = mid + 1;
                    } else if mid == idx + 1 {
                        best = mid;
                        break;
                    } else {
                        hi = mid - 1;
                    }
                }
                let slice = &full_text[start_byte..char_starts[best]];
                push_chunk(
                    slice,
                    x_offset_wu,
                    world_size,
                    pair.1,
                    &mut chunks,
                    &mut to_pack,
                    &mut seen_pack,
                );
                let advance_px = text::measure_ink(slice, style)
                    .map(|ink| ink.width)
                    .filter(|a| a.is_finite() && *a > 0.0)
                    .unwrap_or(0.0);
                x_offset_wu += advance_px / build_scale.max(0.001);
                idx = best;
            }
        }
        chunk_map.insert(pair, chunks);
    }

    // 2. Pack missing entries directly into horizontal atlas bands; restart cleanly on reset.
    struct PendingUpload {
        key: AtlasKey,
        style: TextStyle,
        atlas_x: u32,
        atlas_y: u32,
        w: u32,
        h: u32,
        ink_left: i32,
        ink_top: i32,
        glyph: AtlasGlyph,
    }

    let mut pending: Vec<PendingUpload> = Vec::new();
    let mut band_y0 = 0u32;
    let mut band_first_x0 = 0u32;
    let mut band_max_x = 0u32;
    let mut band_max_y = 0u32;
    let mut uploaded_any = false;
    let inv_w = 1.0 / atlas_w as f32;
    let inv_h = 1.0 / atlas_h as f32;
    let use_external_copy = device.limits().max_compute_workgroups_per_dimension > 0;

    let flush_band = |pending: &mut Vec<PendingUpload>,
                      band_y0: &mut u32,
                      band_first_x0: &mut u32,
                      band_max_x: &mut u32,
                      band_max_y: &mut u32,
                      atlas: &mut GpuTextAtlas,
                      uploaded_any: &mut bool| {
        if pending.is_empty() {
            return;
        }
        let y0 = *band_y0;
        let first_x0 = *band_first_x0;
        let bw = (*band_max_x).clamp(1, atlas_w);
        let bh = band_max_y
            .saturating_sub(y0)
            .clamp(1, STRIP_MAX_HEIGHT.min(atlas_h.saturating_sub(y0).max(1)));
        let draws: Vec<text::AtlasDraw<'_>> = pending
            .iter()
            .map(|p| text::AtlasDraw {
                text: &p.key.text,
                style: p.style,
                origin_x: f64::from(p.atlas_x) - f64::from(p.ink_left),
                origin_y: f64::from(p.atlas_y.saturating_sub(y0)) - f64::from(p.ink_top),
                scale: 1.0,
            })
            .collect();

        let mut copy_regions: Vec<(u32, u32, u32, u32, u32, u32)> = Vec::new();
        if first_x0 == 0 {
            if y0 + bh <= atlas_h {
                copy_regions.push((0, 0, 0, y0, bw, bh));
            }
        } else {
            let mut first_max_x = first_x0;
            let mut first_h = 0u32;
            let mut rest_y0 = u32::MAX;
            let mut rest_max_x = 0u32;
            for p in pending.iter() {
                if p.atlas_y == y0 {
                    first_max_x = first_max_x.max(p.atlas_x.saturating_add(p.w));
                    first_h = first_h.max(p.h);
                } else {
                    rest_y0 = rest_y0.min(p.atlas_y);
                    rest_max_x = rest_max_x.max(p.atlas_x.saturating_add(p.w));
                }
            }
            let first_w = first_max_x.saturating_sub(first_x0).min(bw.saturating_sub(first_x0));
            let first_h = first_h.min(bh).min(atlas_h.saturating_sub(y0));
            if first_w > 0 && first_h > 0 && first_x0 + first_w <= atlas_w {
                copy_regions.push((first_x0, 0, first_x0, y0, first_w, first_h));
            }
            if rest_y0 < u32::MAX
                && let Some(rel_y) = rest_y0.checked_sub(y0)
            {
                let rest_w = rest_max_x.min(bw).min(atlas_w);
                let rest_h = (*band_max_y)
                    .saturating_sub(rest_y0)
                    .min(bh.saturating_sub(rel_y))
                    .min(atlas_h.saturating_sub(rest_y0));
                if rest_w > 0 && rest_h > 0 {
                    copy_regions.push((0, rel_y, 0, rest_y0, rest_w, rest_h));
                }
            }
        }

        let mut ok = false;
        if use_external_copy
            && let Some(canvas) = text::rasterize_atlas_canvas(bw, bh, &draws)
        {
            for &(src_x, src_y, dst_x, dst_y, copy_w, copy_h) in &copy_regions {
                queue.copy_external_image_to_texture(
                    &wgpu::CopyExternalImageSourceInfo {
                        source: wgpu::ExternalImageSource::HTMLCanvasElement(canvas.clone()),
                        origin: wgpu::Origin2d { x: src_x, y: src_y },
                        flip_y: false,
                    },
                    wgpu::CopyExternalImageDestInfo {
                        texture: &atlas.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dst_x,
                            y: dst_y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                        color_space: wgpu::PredefinedColorSpace::Srgb,
                        premultiplied_alpha: true,
                    },
                    wgpu::Extent3d {
                        width: copy_w,
                        height: copy_h,
                        depth_or_array_layers: 1,
                    },
                );
            }
            ok = true;
        } else if let Some(rgba) = text::rasterize_atlas_batch(bw, bh, &draws) {
            let row_bytes = bw.saturating_mul(4);
            for &(src_x, src_y, dst_x, dst_y, copy_w, copy_h) in &copy_regions {
                let Some(start) = src_y
                    .checked_mul(bw)
                    .and_then(|p| p.checked_add(src_x))
                    .and_then(|p| p.checked_mul(4))
                    .map(|b| b as usize)
                else {
                    continue;
                };
                let needed_bytes = (copy_h.saturating_sub(1) as usize)
                    .saturating_mul(row_bytes as usize)
                    .saturating_add(copy_w.saturating_mul(4) as usize);
                if let Some(slice) = rgba.get(start..)
                    && slice.len() >= needed_bytes
                {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &atlas.texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: dst_x,
                                y: dst_y,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        slice,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(row_bytes),
                            rows_per_image: None,
                        },
                        wgpu::Extent3d {
                            width: copy_w,
                            height: copy_h,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
            ok = true;
        }
        if ok {
            for p in pending.drain(..) {
                atlas.entries.insert(p.key, p.glyph);
            }
            *uploaded_any = true;
        } else {
            pending.clear();
        }
        *band_y0 = 0;
        *band_first_x0 = 0;
        *band_max_x = 0;
        *band_max_y = 0;
    };

    let mut did_reset = false;
    'pack: loop {
        for item in &to_pack {
            if atlas.entries.contains_key(&item.key) {
                continue;
            }
            let w = item.w;
            let h = item.h;

            // Flush before allocating if the next glyph would push the current band past STRIP_MAX_HEIGHT.
            if !pending.is_empty() {
                let next_y = if atlas.cursor_x + w + 2 > atlas_w {
                    atlas.cursor_y + atlas.shelf_h + 2
                } else {
                    atlas.cursor_y
                };
                if next_y + h > band_y0 + STRIP_MAX_HEIGHT {
                    flush_band(
                        &mut pending,
                        &mut band_y0,
                        &mut band_first_x0,
                        &mut band_max_x,
                        &mut band_max_y,
                        atlas,
                        &mut uploaded_any,
                    );
                }
            }

            let prev_x = atlas.cursor_x;
            let prev_y = atlas.cursor_y;
            let (ax, ay) = match atlas.alloc(w, h) {
                Some(pos) => pos,
                None => {
                    if did_reset {
                        // Atlas genuinely cannot fit more unique strings in a single build; stop safely.
                        break 'pack;
                    }
                    // Restart full `to_pack` from scratch after resetting so earlier entries are preserved!
                    atlas.reset();
                    pending.clear();
                    band_y0 = 0;
                    band_first_x0 = 0;
                    band_max_x = 0;
                    band_max_y = 0;
                    did_reset = true;
                    continue 'pack;
                }
            };

            if pending.is_empty() {
                band_y0 = ay;
                band_first_x0 = if ay == prev_y && prev_x > 1 { ax } else { 0 };
                band_max_x = ax + w;
                band_max_y = ay + h;
            } else {
                band_max_x = band_max_x.max(ax + w);
                band_max_y = band_max_y.max(ay + h);
            }

            let baseline_from_center = item.ink.baseline - item.ink.line_height * 0.5;
            let inv_scale = 1.0 / (build_scale * item.raster_scale).max(0.001);
            let glyph = AtlasGlyph {
                uv_min: [ax as f32 * inv_w, ay as f32 * inv_h],
                uv_max: [(ax + w) as f32 * inv_w, (ay + h) as f32 * inv_h],
                offset_min: [
                    item.left as f32 * inv_scale,
                    (baseline_from_center + item.top as f32) * inv_scale,
                ],
                size: [w as f32 * inv_scale, h as f32 * inv_scale],
            };
            pending.push(PendingUpload {
                key: item.key.clone(),
                style: item.style,
                atlas_x: ax,
                atlas_y: ay,
                w,
                h,
                ink_left: item.left,
                ink_top: item.top,
                glyph,
            });
        }
        break 'pack;
    }

    flush_band(
        &mut pending,
        &mut band_y0,
        &mut band_first_x0,
        &mut band_max_x,
        &mut band_max_y,
        atlas,
        &mut uploaded_any,
    );
    if uploaded_any {
        atlas.generate_mipmaps(device, encoder, mip_pipeline, mip_bgl);
    }
    let _ = scale_q;

    // 3. Emit ALL world-space text quads into ONE static GPU vertex + index buffer!
    let quad_mult = if scene.shadow { 2 } else { 1 };
    let mut verts: Vec<TextVertex> = Vec::with_capacity(scene.runs.len() * 4 * quad_mult);
    let mut idxs: Vec<u32> = Vec::with_capacity(scene.runs.len() * 6 * quad_mult);

    let shadow_col = Color32::from_black_alpha(102).to_array();
    let mut script_vertex_ranges = Vec::with_capacity(scene.script_run_ranges.len());
    let mut script_index_ranges = Vec::with_capacity(scene.script_run_ranges.len());
    for run_range in &scene.script_run_ranges {
        let v_start = verts.len();
        let i_start = idxs.len() as u32;
        let Some(runs_slice) = scene.runs.get(run_range.clone()) else {
            script_vertex_ranges.push(v_start..v_start);
            script_index_ranges.push(i_start..i_start);
            continue;
        };
        for run in runs_slice {
            let pair = (run.string_id, run.world_size.to_bits());
            let Some(chunks) = chunk_map.get(&pair) else {
                continue;
            };
            for chunk in chunks {
                let _ = chunk.raster_scale;
                let Some(&g) = atlas.entries.get(&chunk.key) else {
                    continue;
                };
                let x0 = run.world_pos.x + chunk.x_offset_wu + g.offset_min[0];
                let y0 = run.world_pos.y + g.offset_min[1];
                let x1 = x0 + g.size[0];
                let y1 = y0 + g.size[1];

                if scene.shadow {
                    let base = verts.len() as u32;
                    verts.extend_from_slice(&[
                        TextVertex {
                            pos: [x0 + 1.0, y0 + 1.0],
                            uv: [g.uv_min[0], g.uv_min[1]],
                            color: shadow_col,
                        },
                        TextVertex {
                            pos: [x1 + 1.0, y0 + 1.0],
                            uv: [g.uv_max[0], g.uv_min[1]],
                            color: shadow_col,
                        },
                        TextVertex {
                            pos: [x1 + 1.0, y1 + 1.0],
                            uv: [g.uv_max[0], g.uv_max[1]],
                            color: shadow_col,
                        },
                        TextVertex {
                            pos: [x0 + 1.0, y1 + 1.0],
                            uv: [g.uv_min[0], g.uv_max[1]],
                            color: shadow_col,
                        },
                    ]);
                    idxs.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                }

                let col = run.color.to_array();
                let base = verts.len() as u32;
                verts.extend_from_slice(&[
                    TextVertex {
                        pos: [x0, y0],
                        uv: [g.uv_min[0], g.uv_min[1]],
                        color: col,
                    },
                    TextVertex {
                        pos: [x1, y0],
                        uv: [g.uv_max[0], g.uv_min[1]],
                        color: col,
                    },
                    TextVertex {
                        pos: [x1, y1],
                        uv: [g.uv_max[0], g.uv_max[1]],
                        color: col,
                    },
                    TextVertex {
                        pos: [x0, y1],
                        uv: [g.uv_min[0], g.uv_max[1]],
                        color: col,
                    },
                ]);
                idxs.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        script_vertex_ranges.push(v_start..verts.len());
        script_index_ranges.push(i_start..idxs.len() as u32);
    }

    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("RustWarp workspace text vertices"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
    });
    let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("RustWarp workspace text indices"),
        contents: bytemuck::cast_slice(&idxs),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some(GpuTextBatch {
        source: Arc::downgrade(scene),
        atlas_generation: atlas.generation,
        built_scale: build_scale,
        uploaded_revision: scene.revision,
        last_requested_scale: build_scale,
        scale_changed_at: now,
        cpu_verts: verts,
        vertices,
        indices,
        index_count: idxs.len() as u32,
        script_vertex_ranges,
        script_index_ranges,
    })
}

fn create_pipelines(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipelines {
    let module = device.create_shader_module(wgpu::include_wgsl!("blocks.wgsl"));

    let view_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("RustWarp workspace view bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });

    let atlas_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("RustWarp block text atlas bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });

    let solid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("RustWarp solid pipeline layout"),
        bind_group_layouts: &[Some(&view_bgl)],
        immediate_size: 0,
    });

    let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("RustWarp text pipeline layout"),
        bind_group_layouts: &[Some(&view_bgl), Some(&atlas_bgl)],
        immediate_size: 0,
    });

    let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);

    let solid = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("RustWarp block geometry"),
        layout: Some(&solid_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<SolidVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2,
                    1 => Float32x2,
                    2 => Float32x2,
                    3 => Unorm8x4
                ],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });

    let grid = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("RustWarp procedural grid"),
        layout: Some(&solid_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_grid"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_grid"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });

    let text = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("RustWarp block text atlas"),
        layout: Some(&text_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_text"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<TextVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_text"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });

    #[cfg(target_arch = "wasm32")]
    let mip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("RustWarp mip bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    #[cfg(target_arch = "wasm32")]
    let mip_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("RustWarp mip pipeline layout"),
        bind_group_layouts: &[Some(&mip_bgl)],
        immediate_size: 0,
    });
    #[cfg(target_arch = "wasm32")]
    let mip = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("RustWarp atlas mipmap generator"),
        layout: Some(&mip_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_mip"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_mip"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });

    Pipelines {
        solid,
        grid,
        text,
        view_bgl,
        atlas_bgl,
        #[cfg(target_arch = "wasm32")]
        mip,
        #[cfg(target_arch = "wasm32")]
        mip_bgl,
    }
}

pub(crate) fn paint_media(painter: &Painter, source: &str, rect: Rect) {
    paint_media_flipped(painter, source, rect, false);
}

pub(crate) fn paint_media_flipped(painter: &Painter, source: &str, rect: Rect, flip_x: bool) {
    let theme = active_block_theme(painter.ctx());
    let Some(source) =
        media_for_theme(source, theme).or_else(|| extension_image(painter.ctx(), source))
    else {
        return;
    };
    let phys = (rect.size() * painter.pixels_per_point())
        .ceil()
        .max(egui::Vec2::splat(1.0));
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        egui::Image::new(source).load_for_size(painter.ctx(), phys)
    {
        let uv = if flip_x {
            Rect::from_min_max(pos2(1.0, 0.0), pos2(0.0, 1.0))
        } else {
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))
        };
        painter.image(texture.id, rect, uv, Color32::WHITE);
    }
}

fn extension_image(ctx: &egui::Context, url: &str) -> Option<egui::ImageSource<'static>> {
    if !url.starts_with("data:image/") {
        return None;
    }
    let key = egui::Id::unique(("scratch extension icon", url));
    if let Some(cached) = ctx.data(|data| data.get_temp::<egui::ImageSource<'static>>(key)) {
        return Some(cached);
    }
    let data = data_url::DataUrl::process(url).ok()?;
    let extension = match data.mime_type().subtype.as_str() {
        "svg+xml" => "svg",
        "png" => "png",
        "jpeg" => "jpg",
        "webp" => "webp",
        _ => return None,
    };
    let (bytes, _) = data.decode_to_vec().ok()?;
    let image = egui::ImageSource::Bytes {
        uri: format!("bytes://scratch-extension/{:x}.{extension}", key.value()).into(),
        bytes: bytes.into(),
    };
    ctx.data_mut(|data| data.insert_temp(key, image.clone()));
    Some(image)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn workspace_shader_parses_and_validates() {
        use wgpu::naga::{front::wgsl, valid};
        let module = wgsl::parse_str(include_str!("blocks.wgsl")).unwrap();
        valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
            .validate(&module)
            .unwrap();
    }

    #[test]
    fn high_contrast_media_overrides_and_extension_icons_resolve() {
        use super::{BlockTheme, media_for_theme};
        let media_files = [
            "comment-arrow-down.svg",
            "comment-arrow-up.svg",
            "delete-x.svg",
            "dropdown-arrow.svg",
            "eyedropper.svg",
            "icons/arrow_button.svg",
            "repeat.svg",
            "rotate-left.svg",
            "rotate-right.svg",
            "zoom-in.svg",
            "zoom-out.svg",
            "zoom-reset.svg",
        ];
        for file in media_files {
            let src = media_for_theme(file, BlockTheme::HighContrast)
                .unwrap_or_else(|| panic!("missing HC media override for {file}"));
            let egui::ImageSource::Bytes { uri, .. } = src else {
                panic!("expected bytes source for {file}");
            };
            assert!(uri.starts_with("bytes://blockly-hc/"), "unexpected uri {uri}");
        }
        let ext_files = [
            "extensions/pen-block-icon.svg",
            "extensions/music-block-icon.svg",
            "extensions/text2speech-block-icon.svg",
            "extensions/translate-block-icon.svg",
            "extensions/videoSensing-block-icon.svg",
        ];
        for file in ext_files {
            let src = media_for_theme(file, BlockTheme::HighContrast)
                .unwrap_or_else(|| panic!("missing HC extension icon for {file}"));
            let egui::ImageSource::Bytes { uri, .. } = src else {
                panic!("expected bytes source for {file}");
            };
            assert!(
                uri.starts_with("bytes://blockly-hc/ext/"),
                "unexpected uri {uri}"
            );
        }
    }
}
