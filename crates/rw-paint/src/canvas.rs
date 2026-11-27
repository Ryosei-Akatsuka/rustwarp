use egui::{
    Color32, ColorImage, CursorIcon, Pos2, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2 as ScreenVec, pos2, vec2,
};
use kurbo::{Point, Rect, Vec2};
use rw_theme::Theme;

use crate::{
    ARTBOARD, CENTER, WORKSPACE,
    editor::{Document, Editor, GestureKind, Handle, Mode, Selection, TextEntry, View},
    geometry, vector,
};

const MIN_ZOOM: f64 = 0.333;
const GUIDE: Color32 = Color32::from_rgb(0, 157, 236);

pub(crate) struct CanvasTexture {
    handle: TextureHandle,
    generation: u64,
    vector_view: Option<[f32; 5]>,
}

#[derive(Clone, Copy)]
struct Mapping {
    canvas: egui::Rect,
    view: View,
}

impl Mapping {
    fn to_screen(self, point: Point) -> Pos2 {
        let d = (point - self.view.center) * self.view.zoom;
        self.canvas.center() + vec2(d.x as f32, d.y as f32)
    }

    fn to_world(self, point: Pos2) -> Point {
        let d = point - self.canvas.center();
        self.view.center + Vec2::new(d.x.into(), d.y.into()) / self.view.zoom
    }

    fn rect(self, rect: Rect) -> egui::Rect {
        egui::Rect::from_min_max(
            self.to_screen(rect.origin()),
            self.to_screen(Point::new(rect.x1, rect.y1)),
        )
    }

    fn visible(self) -> Rect {
        Rect::from_points(
            self.to_world(self.canvas.min),
            self.to_world(self.canvas.max),
        )
    }
}

pub(crate) fn zoom(editor: &mut Editor, step: i8) {
    if step == 0 {
        editor.view.zoom = 0.5;
        return;
    }
    let next = if step == 1 && editor.view.zoom == MIN_ZOOM {
        0.5
    } else {
        editor.view.zoom + f64::from(step) * 0.5
    };
    let anchor = editor
        .selection_bounds()
        .map_or(editor.view.center, |rect| rect.center());
    zoom_at(&mut editor.view, next, anchor);
}

fn zoom_at(view: &mut View, next: f64, anchor: Point) {
    let next = next.clamp(MIN_ZOOM, 64.0);
    view.center = anchor - (anchor - view.center) * (view.zoom / next);
    view.zoom = next;
}

pub(crate) fn show(editor: &mut Editor, ui: &mut Ui, outer: egui::Rect, theme: &Theme) {
    let rect = outer.shrink(1.0);
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    editor.fit(rect);
    let dark = editor.dark.unwrap_or(theme.mode == rw_theme::Mode::Dark);
    let response = ui.interact(
        rect,
        ui.scope_id().with("paint-canvas"),
        Sense::CLICK | Sense::DRAG,
    );
    let painter = ui.painter().with_clip_rect(rect);
    let mapping = Mapping {
        canvas: rect,
        view: editor.view,
    };
    let workspace = work_bounds(editor, mapping.visible());
    let thumbs = if editor.eyedropper.is_none() {
        scrollbars(ui, editor, mapping, workspace)
    } else {
        [None; 2]
    };

    let (position, pressed, down, middle_pressed, middle_down, space, modifiers, scroll, pinch) =
        ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.primary_down(),
                input.pointer.button_pressed(egui::PointerButton::Middle),
                input.pointer.middle_down(),
                input.key_down(egui::Key::Space),
                input.modifiers,
                input.smooth_scroll_delta(),
                input.zoom_delta(),
            )
        });
    let hovered = position.is_some_and(|point| {
        response.contains_pointer()
            && !thumbs
                .iter()
                .flatten()
                .any(|thumb| thumb.expand(4.0).contains(point))
    });
    if let Some(position) = position {
        let world = mapping.to_world(position);
        if hovered && editor.gesture.is_none() {
            if scroll != ScreenVec::ZERO || pinch != 1.0 {
                if modifiers.command || pinch != 1.0 {
                    let next = if pinch != 1.0 {
                        editor.view.zoom * f64::from(pinch)
                    } else {
                        editor.view.zoom + f64::from(scroll.y) / 500.0
                    };
                    zoom_at(&mut editor.view, next, world);
                } else {
                    let (dx, dy) = if modifiers.shift && scroll.x == 0.0 {
                        (scroll.y, 0.0)
                    } else {
                        (scroll.x, scroll.y)
                    };
                    editor.view.center -=
                        Vec2::new(f64::from(dx), f64::from(dy)) / editor.view.zoom;
                }
            }
            if editor.ready() && (pressed || middle_pressed) {
                ui.memory_mut(|memory| {
                    if let Some(id) = memory.focused() {
                        memory.surrender_focus(id);
                    }
                });
                if middle_pressed || space {
                    editor.begin(
                        world,
                        GestureKind::Pan {
                            center: editor.view.center,
                            screen: position,
                        },
                    );
                } else {
                    let action_bounds = if editor.document.is_bitmap() {
                        ARTBOARD
                    } else {
                        WORKSPACE
                    };
                    if action_bounds.contains(world) {
                        press(editor, mapping, world, position, modifiers);
                    }
                }
            }
        }
        if editor.gesture.is_some() {
            let limit = if editor.document.is_bitmap() {
                ARTBOARD
            } else {
                WORKSPACE
            };
            let world = Point::new(
                world.x.clamp(limit.x0, limit.x1),
                world.y.clamp(limit.y0, limit.y1),
            );
            editor.update_gesture(world, position, modifiers);
        }
    }

    if (down || middle_down) && editor.gesture.is_some() {
        ui.ctx().set_cursor_icon(if space || middle_down {
            CursorIcon::Grabbing
        } else {
            cursor(editor)
        });
    } else if editor.gesture.is_some() {
        editor.end_gesture();
    } else if hovered {
        ui.ctx().set_cursor_icon(if space {
            CursorIcon::Grab
        } else {
            cursor(editor)
        });
    }

    clamp_view(editor, rect);
    let mapping = Mapping {
        canvas: rect,
        view: editor.view,
    };
    painter.rect_filled(rect, 0.0, theme.ui_white);
    checkerboard(ui, &painter, mapping, editor.document.is_bitmap(), dark);
    let drag_center = editor.gesture.as_ref().is_some_and(|gesture| {
        matches!(
            gesture.kind,
            GestureKind::Transform {
                handle: Handle::Center,
                ..
            }
        )
    });
    crosshair(&painter, mapping.to_screen(CENTER), drag_center);
    editor.onions.paint(ui, &painter, true, |bounds| mapping.rect(bounds));
    image(editor, ui, &painter, mapping);
    editor.onions.paint(ui, &painter, false, |bounds| mapping.rect(bounds));
    let artboard = mapping.rect(ARTBOARD);
    painter.rect_stroke(
        artboard.expand((editor.view.zoom * 2.5) as f32),
        0.0,
        Stroke::new(
            editor.view.zoom as f32 * 2.0,
            Color32::from_rgba_unmultiplied(66, 128, 215, 64),
        ),
        StrokeKind::Middle,
    );
    painter.rect_stroke(
        artboard.expand((editor.view.zoom * 0.5) as f32),
        0.0,
        Stroke::new(
            editor.view.zoom as f32 * 2.0,
            if dark {
                Color32::from_gray(85)
            } else {
                Color32::WHITE
            },
        ),
        StrokeKind::Middle,
    );
    guides(editor, &painter, mapping);
    for thumb in thumbs.into_iter().flatten() {
        painter.rect_filled(
            thumb,
            4.0,
            Color32::from_rgba_unmultiplied(190, 190, 190, 204),
        );
    }
    ui.painter().rect_stroke(
        outer,
        4.0,
        Stroke::new(1.0, theme.ui_black_transparent),
        StrokeKind::Inside,
    );
    text(editor, ui, mapping);

    if let Some(error) = &editor.error {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            error,
            egui::FontId::proportional(12.0),
            theme.text_primary,
        );
    }
}

fn press(
    editor: &mut Editor,
    mapping: Mapping,
    world: Point,
    screen: Pos2,
    modifiers: egui::Modifiers,
) {
    if editor.eyedropper.is_some() {
        editor.sample(world);
        return;
    }
    if editor.mode == Mode::Text {
        editor.commit_text();
        editor.text = Some(TextEntry {
            point: world,
            text: String::new(),
            focus: true,
        });
        return;
    }
    if editor.mode == Mode::Fill {
        editor.fill_at(world, modifiers.shift);
        return;
    }
    if !matches!(editor.mode, Mode::Select | Mode::Reshape) {
        editor.clear_selection();
        editor.begin(
            world,
            GestureKind::Paint {
                points: vec![world],
                current: world,
                constrain: modifiers.shift,
            },
        );
        return;
    }

    if modifiers.alt && mapping.to_screen(CENTER).distance(screen) <= 9.0 {
        let previous = if editor.document.is_bitmap() {
            Selection::None
        } else {
            editor.selection.clone()
        };
        editor.select_for_center();
        if let Some(bounds) = editor.selection_bounds() {
            editor.begin(
                world,
                GestureKind::Transform {
                    handle: Handle::Center,
                    bounds,
                    last: world,
                },
            );
            editor.set_gesture_selection_restore(previous);
        }
        return;
    }

    if editor.mode == Mode::Reshape {
        if let Document::Vector(vector) = &editor.document {
            if let Some((item, index)) = editor.anchor
                && let Some((path, transform)) = vector.anchors(item)
                && let Some(control) = geometry::control_handles(&path, index)
                    .into_iter()
                    .flatten()
                    .find(|control| {
                        mapping
                            .to_screen(transform * control.point)
                            .distance(screen)
                            <= 5.0
                    })
            {
                editor.begin(
                    world,
                    GestureKind::Anchor {
                        item,
                        index,
                        control: Some(control),
                    },
                );
                return;
            }
            for &item in editor.selection.items() {
                if let Some((path, transform)) = vector.anchors(item)
                    && let Some((index, _)) = path.iter().enumerate().find(|&(_, element)| {
                        geometry::endpoint(element).is_some_and(|point| {
                            mapping.to_screen(transform * point).distance(screen) <= 6.0
                        })
                    })
                {
                    editor.anchor = Some((item, index));
                    editor.begin(
                        world,
                        GestureKind::Anchor {
                            item,
                            index,
                            control: None,
                        },
                    );
                    return;
                }
            }
        }
        editor.anchor = None;
    } else if let Some(bounds) = editor.selection_bounds() {
        let rect = mapping.rect(bounds);
        let handle = handles(rect)
            .into_iter()
            .find_map(|(handle, pos)| (pos.distance(screen) <= 6.0).then_some(handle));
        if let Some(handle) = handle {
            editor.begin(
                world,
                GestureKind::Transform {
                    handle,
                    bounds,
                    last: world,
                },
            );
            return;
        }
        if rect.contains(screen) && !modifiers.shift {
            editor.begin(
                world,
                GestureKind::Transform {
                    handle: Handle::Move,
                    bounds,
                    last: world,
                },
            );
            return;
        }
    }

    if let Some(item) = editor.hit(world) {
        if editor.select_hit(item, modifiers.shift)
            && editor.mode == Mode::Select
            && let Some(bounds) = editor.selection_bounds()
        {
            editor.begin(
                world,
                GestureKind::Transform {
                    handle: Handle::Move,
                    bounds,
                    last: world,
                },
            );
        }
    } else {
        if !modifiers.shift {
            editor.clear_selection();
        }
        editor.begin(
            world,
            GestureKind::Marquee {
                end: world,
                extend: modifiers.shift,
            },
        );
    }
}

fn cursor(editor: &Editor) -> CursorIcon {
    if editor.eyedropper.is_some() {
        return CursorIcon::Crosshair;
    }
    match editor.mode {
        Mode::Select | Mode::Reshape => CursorIcon::Default,
        Mode::Text => CursorIcon::Text,
        _ => CursorIcon::Crosshair,
    }
}

fn work_bounds(editor: &Editor, visible: Rect) -> Rect {
    let art = match &editor.document {
        Document::Vector(vector) => editor.scene.as_deref().and_then(|tree| {
            vector::union_bounds(
                (0..vector.items.len()).filter_map(|index| vector::bounds(tree, index)),
            )
        }),
        Document::Bitmap(_) => None,
    };
    let art = art.map_or(ARTBOARD, |bounds| {
        ARTBOARD
            .union(bounds.inflate(25.0, 25.0))
            .intersect(WORKSPACE.inflate(25.0, 25.0))
    });
    art.inflate(
        (visible.width() - art.width()).max(0.0) / 2.0,
        (visible.height() - art.height()).max(0.0) / 2.0,
    )
}

fn clamp_view(editor: &mut Editor, rect: egui::Rect) {
    let visible = Mapping {
        canvas: rect,
        view: editor.view,
    }
    .visible();
    let bounds = work_bounds(editor, visible);
    let half_x = visible.width() / 2.0;
    let half_y = visible.height() / 2.0;
    editor.view.center.x = editor.view.center.x.clamp(
        bounds.x0 + half_x,
        (bounds.x1 - half_x).max(bounds.x0 + half_x),
    );
    editor.view.center.y = editor.view.center.y.clamp(
        bounds.y0 + half_y,
        (bounds.y1 - half_y).max(bounds.y0 + half_y),
    );
}

fn scrollbars(
    ui: &mut Ui,
    editor: &mut Editor,
    map: Mapping,
    bounds: Rect,
) -> [Option<egui::Rect>; 2] {
    let visible = map.visible();
    let rect = map.canvas;
    let mut result = [None; 2];
    for (axis, size, length, offset, workspace_length) in [
        (
            0,
            rect.width() - 16.0,
            visible.width(),
            visible.x0 - bounds.x0,
            bounds.width(),
        ),
        (
            1,
            rect.height() - 16.0,
            visible.height(),
            visible.y0 - bounds.y0,
            bounds.height(),
        ),
    ] {
        if length >= workspace_length - 0.001 || size <= 0.0 {
            continue;
        }
        let start = (offset / workspace_length) as f32 * size + 4.0;
        let extent = (length / workspace_length) as f32 * size;
        let thumb = if axis == 0 {
            egui::Rect::from_min_size(
                pos2(rect.left() + start, rect.bottom() - 12.0),
                vec2(extent, 8.0),
            )
        } else {
            egui::Rect::from_min_size(
                pos2(rect.right() - 12.0, rect.top() + start),
                vec2(8.0, extent),
            )
        };
        let mut hitbox = thumb;
        hitbox.extend_with(if axis == 0 {
            thumb.right_bottom() + vec2(0.0, 4.0)
        } else {
            thumb.right_bottom() + vec2(4.0, 0.0)
        });
        let response = ui
            .interact(
                hitbox,
                ui.scope_id().with(("paint-scroll", axis)),
                Sense::drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.dragged() {
            let delta = response.drag_delta();
            if axis == 0 {
                editor.view.center.x += f64::from(delta.x) * workspace_length / f64::from(size);
            } else {
                editor.view.center.y += f64::from(delta.y) * workspace_length / f64::from(size);
            }
        }
        result[axis] = Some(thumb);
    }
    result
}

fn checkerboard(ui: &Ui, painter: &egui::Painter, map: Mapping, bitmap: bool, dark: bool) {
    let id = egui::Id::unique("paint-checkerboard");
    let cached = ui.ctx().data(|data| data.get_temp::<TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        let texture = ui.ctx().load_texture(
            "Scratch paint checkerboard",
            ColorImage::new(
                [2, 2],
                vec![
                    Color32::TRANSPARENT,
                    Color32::WHITE,
                    Color32::WHITE,
                    Color32::TRANSPARENT,
                ],
            ),
            TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..TextureOptions::NEAREST
            },
        );
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    let workspace = if bitmap { ARTBOARD } else { WORKSPACE };
    let area = map.rect(workspace);
    painter.rect_filled(
        area,
        0.0,
        if dark {
            Color32::from_gray(51)
        } else {
            Color32::from_rgb(236, 241, 249)
        },
    );
    painter.rect_filled(
        map.rect(ARTBOARD),
        0.0,
        if dark {
            Color32::from_gray(17)
        } else {
            Color32::WHITE
        },
    );
    let uv = egui::Rect::from_min_max(
        pos2((workspace.x0 / 16.0) as f32, (workspace.y0 / 16.0) as f32),
        pos2((workspace.x1 / 16.0) as f32, (workspace.y1 / 16.0) as f32),
    );
    let color = if dark {
        Color32::from_rgba_unmultiplied(34, 34, 34, 140)
    } else {
        Color32::from_rgba_unmultiplied(217, 227, 242, 140)
    };
    painter.image(texture.id(), area, uv, color);
}

fn image(editor: &mut Editor, ui: &Ui, painter: &egui::Painter, map: Mapping) {
    let local = map.to_screen(Point::ORIGIN) - map.canvas.min;
    let dpr = ui.ctx().pixels_per_point();
    let size = map.canvas.size() * dpr;
    let view = matches!(editor.document, Document::Vector(_)).then_some([
        size.x,
        size.y,
        map.view.zoom as f32 * dpr,
        local.x * dpr,
        local.y * dpr,
    ]);
    if editor.texture.as_ref().is_none_or(|texture| {
        texture.vector_view != view || texture.generation != editor.generation
    }) {
        let image = match &editor.document {
            Document::Vector(_) => {
                let Some([width, height, scale, x, y]) = view else {
                    return;
                };
                let Some(tree) = editor.scene.as_deref() else {
                    return;
                };
                vector::render(tree, width.ceil() as u32, height.ceil() as u32, scale, x, y).map(
                    |pixmap| {
                        ColorImage::from_rgba_premultiplied(
                            [pixmap.width() as usize, pixmap.height() as usize],
                            pixmap.data(),
                        )
                    },
                )
            }
            Document::Bitmap(bitmap) => {
                let pixels = bitmap.pixels();
                Some(ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                ))
            }
        };
        if let Some(image) = image {
            if let Some(texture) = &mut editor.texture {
                texture.handle.set(image, TextureOptions::NEAREST);
                texture.generation = editor.generation;
                texture.vector_view = view;
            } else {
                let handle =
                    ui.ctx()
                        .load_texture("Scratch paint artwork", image, TextureOptions::NEAREST);
                editor.texture = Some(CanvasTexture {
                    handle,
                    generation: editor.generation,
                    vector_view: view,
                });
            }
        }
    }
    if let Some(texture) = &editor.texture {
        let rect = if editor.document.is_bitmap() {
            map.rect(ARTBOARD)
        } else {
            egui::Rect::from_min_size(
                map.canvas.min,
                vec2(size.x.ceil() / dpr, size.y.ceil() / dpr),
            )
        };
        let clip = if editor.document.is_bitmap() {
            ARTBOARD
        } else {
            WORKSPACE
        };
        painter.with_clip_rect(map.rect(clip)).image(
            texture.handle.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn crosshair(painter: &egui::Painter, point: Pos2, dragging: bool) {
    let alpha = if dragging { 191 } else { 41 };
    for (color, width) in [(255, 4.8), (0, 1.6)] {
        let stroke = Stroke::new(
            width,
            Color32::from_rgba_unmultiplied(color, color, color, alpha),
        );
        painter.line_segment([point - vec2(5.6, 0.0), point + vec2(5.6, 0.0)], stroke);
        painter.line_segment([point - vec2(0.0, 5.6), point + vec2(0.0, 5.6)], stroke);
        painter.circle_stroke(point, 4.4, stroke);
    }
}

fn handles(rect: egui::Rect) -> [(Handle, Pos2); 9] {
    let center = rect.center();
    [
        (Handle::Scale { x: -1, y: -1 }, rect.left_top()),
        (Handle::Scale { x: 0, y: -1 }, pos2(center.x, rect.top())),
        (Handle::Scale { x: 1, y: -1 }, rect.right_top()),
        (Handle::Scale { x: -1, y: 0 }, pos2(rect.left(), center.y)),
        (Handle::Scale { x: 1, y: 0 }, pos2(rect.right(), center.y)),
        (Handle::Scale { x: -1, y: 1 }, rect.left_bottom()),
        (Handle::Scale { x: 0, y: 1 }, pos2(center.x, rect.bottom())),
        (Handle::Scale { x: 1, y: 1 }, rect.right_bottom()),
        (Handle::Rotate, pos2(center.x, rect.bottom() + 20.0)),
    ]
}

fn guides(editor: &Editor, painter: &egui::Painter, map: Mapping) {
    let stroke = Stroke::new(1.0, GUIDE);
    if let Some(gesture) = &editor.gesture {
        if let GestureKind::Marquee { end, .. } = gesture.kind {
            painter.rect_stroke(
                map.rect(Rect::from_points(gesture.start, end)),
                0.0,
                Stroke::new(1.0, Color32::from_gray(170)),
                StrokeKind::Middle,
            );
        }
        if editor.mode == Mode::Eraser
            && !editor.document.is_bitmap()
            && let GestureKind::Paint { ref points, .. } = gesture.kind
        {
            for point in points {
                painter.circle_filled(
                    map.to_screen(*point),
                    (editor.vector_eraser * editor.view.zoom / 2.0) as f32,
                    Color32::from_white_alpha(100),
                );
            }
        }
    }
    if editor.mode == Mode::Reshape {
        if let Document::Vector(vector) = &editor.document {
            for &index in editor.selection.items() {
                let Some((path, transform)) = vector.anchors(index) else {
                    continue;
                };
                let mut start = Pos2::ZERO;
                let mut previous = Pos2::ZERO;
                kurbo::flatten(path.iter(), 0.25, |element| match element {
                    kurbo::PathEl::MoveTo(point) => {
                        start = map.to_screen(transform * point);
                        previous = start;
                    }
                    kurbo::PathEl::LineTo(point) => {
                        let next = map.to_screen(transform * point);
                        painter.line_segment([previous, next], stroke);
                        previous = next;
                    }
                    kurbo::PathEl::ClosePath => {
                        painter.line_segment([previous, start], stroke);
                    }
                    _ => {}
                });
                if let Some((item, anchor)) = editor.anchor
                    && item == index
                    && let Some(point) = path
                        .elements()
                        .get(anchor)
                        .copied()
                        .and_then(geometry::endpoint)
                {
                    for control in geometry::control_handles(&path, anchor)
                        .into_iter()
                        .flatten()
                    {
                        let control = map.to_screen(transform * control.point);
                        painter.line_segment([map.to_screen(transform * point), control], stroke);
                        painter.circle(control, 3.0, Color32::WHITE, stroke);
                    }
                }
                for (anchor, point) in path
                    .iter()
                    .enumerate()
                    .filter_map(|(i, el)| geometry::endpoint(el).map(|p| (i, p)))
                {
                    let color = if editor.anchor == Some((index, anchor)) {
                        GUIDE
                    } else {
                        Color32::WHITE
                    };
                    let rect = egui::Rect::from_center_size(
                        map.to_screen(transform * point),
                        vec2(6.0, 6.0),
                    );
                    painter.rect(rect, 0.0, color, stroke, StrokeKind::Middle);
                }
            }
        }
    } else if let Some(bounds) = editor.selection_bounds() {
        let rect = map.rect(bounds);
        painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
        let anchor = rect.center();
        for size in [vec2(12.0, 2.0), vec2(2.0, 12.0)] {
            painter.rect_filled(egui::Rect::from_center_size(anchor, size), 1.0, GUIDE);
        }
        for (handle, point) in handles(rect) {
            if matches!(handle, Handle::Rotate) {
                painter.line_segment([pos2(rect.center().x, rect.bottom()), point], stroke);
                painter.circle(point, 4.0, GUIDE, Stroke::NONE);
            } else {
                painter.circle_filled(point, 5.5, Color32::from_black_alpha(31));
                painter.circle_filled(point, 4.0, GUIDE);
            }
        }
    }
}

fn text(editor: &mut Editor, ui: &mut Ui, map: Mapping) {
    let Some(entry) = &mut editor.text else {
        return;
    };
    let pos = map.to_screen(entry.point) - vec2(0.0, 35.0 * editor.view.zoom as f32);
    let rect = egui::Rect::from_min_max(pos, map.canvas.right_bottom());
    if !rect.is_positive() {
        editor.commit_text();
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(map.canvas);
    child.spacing_mut().item_spacing = ScreenVec::ZERO;
    let response = child.add(
        egui::TextEdit::multiline(&mut entry.text)
            .id(ui.scope_id().with("paint-text"))
            .desired_width(rect.width().min(320.0))
            .desired_rows(1)
            .margin(egui::Margin::ZERO)
            .font(egui::FontId::proportional(40.0 * editor.view.zoom as f32))
            .text_color(editor.fill.colors[0].unwrap_or(Color32::BLACK))
            .frame(egui::Frame::NONE),
    );
    if std::mem::take(&mut entry.focus) {
        response.request_focus();
    } else if response.lost_focus()
        || child.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter))
    {
        response.surrender_focus();
        editor.commit_text();
    }
}
