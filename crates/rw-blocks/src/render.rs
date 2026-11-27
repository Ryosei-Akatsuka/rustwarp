use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

use bytemuck::{Pod, Zeroable};
use egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, pos2};
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use rw_theme::text::{self, Font, Overflow, TextStyle};
use wgpu::util::DeviceExt;

use crate::layout::{Layout, Visual, block_text_style};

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

pub(crate) fn draw(
    painter: &Painter,
    layout: &Layout,
    rect: Rect,
    view: View,
    format: Option<wgpu::TextureFormat>,
    slot: egui::Id,
) {
    let clip = painter.clip_rect().intersect(rect);
    if !clip.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(clip);
    let settings = rw_addons::Addons::settings_for(painter.ctx());
    let weight = block_text_style(settings.as_deref(), 16.0).weight;
    let shadow = settings.as_deref().is_some_and(|settings| {
        settings.enabled("custom-block-text")
            && settings.bool_setting("custom-block-text", "shadow")
    });
    let world = Rect::from_min_max(view.world(clip.min), view.world(clip.max)).expand(2.0);
    let scripts: Vec<_> = layout
        .scripts
        .iter()
        .filter(|s| s.bounds.intersects(world))
        .collect();
    if let Some(format) = format {
        let mesh = scripts.iter().map(|s| s.mesh.clone()).collect();
        painter.add(Callback::new_paint_callback(
            clip,
            PaintBlocks {
                mesh,
                view,
                rect: clip,
                format,
                slot,
            },
        ));
    } else {
        for script in &scripts {
            let mut mesh = script.mesh.as_ref().clone();
            for vertex in &mut mesh.vertices {
                vertex.pos = view.point(vertex.pos);
            }
            painter.add(Shape::mesh(mesh));
        }
    }
    for script in scripts {
        let mut painter = painter.clone();
        painter.multiply_opacity(script.opacity);
        for b in script.blocks.iter().filter(|b| b.bounds.intersects(world)) {
            let view = View {
                origin: view.point(b.at),
                ..view
            };
            for visual in &b.measure.decorations {
                match visual {
                    Visual::Text {
                        text,
                        at,
                        size,
                        color,
                    } => {
                        let style = TextStyle::new(Font::Blocks, size * view.zoom).weight(weight);
                        if shadow {
                            paint_text(
                                &painter,
                                view.point(*at) + egui::Vec2::splat(view.zoom),
                                Align2::LEFT_CENTER,
                                text,
                                style,
                                Color32::from_black_alpha(102),
                            );
                        }
                        paint_text(
                            &painter,
                            view.point(*at),
                            Align2::LEFT_CENTER,
                            text,
                            style,
                            *color,
                        );
                    }
                    Visual::Image { source, rect } => {
                        paint_media(&painter, source, view.rect(*rect));
                    }
                    Visual::Separator { rect, color } => {
                        painter.rect_filled(view.rect(*rect), 0.0, *color);
                    }
                    Visual::Matrix { at, cells, off } => {
                        crate::special_fields::matrix_thumbnail(
                            &painter,
                            view.point(*at),
                            view.zoom,
                            cells,
                            *off,
                        );
                    }
                    Visual::DropdownBox { rect, fill, border } => {
                        painter.rect(
                            view.rect(*rect),
                            4.0 * view.zoom,
                            *fill,
                            egui::Stroke::new(view.zoom, *border),
                            egui::StrokeKind::Middle,
                        );
                    }
                }
            }
        }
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

pub(crate) fn media(file: &str) -> Option<egui::ImageSource<'static>> {
    media_files!(file;
        "comment-arrow-down.svg", "comment-arrow-up.svg", "delete-x.svg", "dropdown-arrow-dark.svg",
        "dropdown-arrow.svg", "eyedropper.svg", "green-flag.svg", "repeat.svg", "rotate-left.svg",
        "rotate-right.svg", "status-not-ready.svg", "status-ready.svg", "zoom-in.svg",
        "zoom-out.svg", "zoom-reset.svg", "icons/remove.svg",
        "zoom-in-dark.svg", "zoom-out-dark.svg", "zoom-reset-dark.svg",
        "extensions/pen-block-icon.svg", "extensions/music-block-icon.svg", "extensions/microbit-block-icon.svg", "extensions/wedo2-block-icon.svg"
    )
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    srgb: u32,
    padding: [f32; 2],
}

struct GpuMesh {
    source: Weak<Mesh>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

#[derive(Default)]
struct Gpu {
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    meshes: HashMap<usize, GpuMesh>,
    uniforms: HashMap<(egui::Id, wgpu::TextureFormat), Uniforms>,
}

struct PaintBlocks {
    mesh: Vec<Arc<Mesh>>,
    view: View,
    rect: Rect,
    format: wgpu::TextureFormat,
    slot: egui::Id,
}

struct Uniforms {
    buffer: wgpu::Buffer,
    binding: wgpu::BindGroup,
}

impl CallbackTrait for PaintBlocks {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if self.mesh.is_empty() {
            return Vec::new();
        }
        if !resources.contains::<Gpu>() {
            resources.insert(Gpu::default());
        }
        let gpu = resources
            .get_mut::<Gpu>()
            .expect("block renderer initialized");
        gpu.meshes.retain(|_, mesh| mesh.source.strong_count() != 0);
        let pipeline = gpu
            .pipelines
            .entry(self.format)
            .or_insert_with(|| pipeline(device, self.format));
        let layout = pipeline.get_bind_group_layout(0);
        for mesh in self.mesh.iter().filter(|mesh| !mesh.indices.is_empty()) {
            let key = Arc::as_ptr(mesh) as usize;
            gpu.meshes.entry(key).or_insert_with(|| {
                let vertices: Vec<_> = mesh
                    .vertices
                    .iter()
                    .map(|v| Vertex {
                        pos: [v.pos.x, v.pos.y],
                        color: v.color.to_array(),
                    })
                    .collect();
                GpuMesh {
                    source: Arc::downgrade(mesh),
                    vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Scratch script vertices"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Scratch script indices"),
                        contents: bytemuck::cast_slice(&mesh.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    count: mesh.indices.len() as u32,
                }
            });
        }
        let ppp = screen.pixels_per_point.max(0.001);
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
        let uniform = Uniform {
            size: vp_size,
            pan: [pan.x, pan.y],
            zoom: self.view.zoom,
            srgb: self.format.is_srgb() as u32,
            padding: [0.0; 2],
        };
        let draw = gpu
            .uniforms
            .entry((self.slot, self.format))
            .or_insert_with(|| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Scratch script view"),
                    size: size_of::<Uniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Scratch script view"),
                    layout: &layout,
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
        if self.mesh.is_empty() {
            return;
        }
        let Some(gpu) = resources.get::<Gpu>() else {
            return;
        };
        let Some(pipeline) = gpu.pipelines.get(&self.format) else {
            return;
        };
        let Some(draw) = gpu.uniforms.get(&(self.slot, self.format)) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &draw.binding, &[]);
        for mesh in &self.mesh {
            let Some(gpu_mesh) = gpu.meshes.get(&(Arc::as_ptr(mesh) as usize)) else {
                continue;
            };
            pass.set_vertex_buffer(0, gpu_mesh.vertices.slice(..));
            pass.set_index_buffer(gpu_mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..gpu_mesh.count, 0, 0..1);
        }
    }
}

fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::include_wgsl!("blocks.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Scratch block geometry"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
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
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn paint_media(painter: &Painter, source: &str, rect: Rect) {
    let Some(source) = media(source).or_else(|| extension_image(painter.ctx(), source)) else {
        return;
    };
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        egui::Image::new(source).load_for_size(painter.ctx(), rect.size())
    {
        painter.image(
            texture.id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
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
}
