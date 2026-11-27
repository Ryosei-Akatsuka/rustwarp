use egui::{
    Color32, ColorImage, CursorIcon, Pos2, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2 as ScreenVec, pos2, vec2,
};
use kurbo::{Point, Rect, Vec2};
use rw_theme::Theme;

use crate::{
    editor::{Action, Document, Editor, GestureKind, Handle, Mode, Selection, View},
    geometry, vector, workspace,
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
    let rect = outer.shrink(2.0);
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let is_bitmap = editor.document.is_bitmap();
    let size_id = ui.scope_id().with("paint-canvas-size");
    let prior_size = ui.ctx().data_mut(|data| {
        let prior = data.get_temp::<(ScreenVec, bool)>(size_id);
        data.insert_temp(size_id, (rect.size(), is_bitmap));
        prior
    });
    if let Some((size, prior_bitmap)) = prior_size
        && prior_bitmap != is_bitmap
    {
        editor.view.center.y += f64::from(rect.height() - size.y) / (2.0 * editor.view.zoom);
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
    let bounds = work_bounds(editor, mapping.visible());
    let thumbs = if editor.eyedropper.is_none() {
        scrollbars(ui, editor, mapping, outer.shrink(1.0), bounds)
    } else {
        [None; 2]
    };

    let (
        position,
        pressed,
        released,
        down,
        middle_pressed,
        middle_down,
        space,
        modifiers,
        scroll,
        pinch,
        now,
    ) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.button_pressed(egui::PointerButton::Primary),
            input.pointer.button_released(egui::PointerButton::Primary),
            input.pointer.primary_down(),
            input.pointer.button_pressed(egui::PointerButton::Middle),
            input.pointer.middle_down(),
            input.key_down(egui::Key::Space),
            input.modifiers,
            input.smooth_scroll_delta(),
            input.zoom_delta(),
            input.time,
        )
    });
    let hovered = position.is_some_and(|point| {
        response.contains_pointer()
            && !thumbs
                .iter()
                .flatten()
                .any(|thumb| thumb.expand(4.0).contains(point))
    });
    if editor.eyedropper.is_some() && pressed && !hovered {
        editor.eyedropper = None;
    }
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
            if editor.eyedropper.is_some() && released {
                editor.sample(world);
            } else if editor.eyedropper.is_none() && editor.ready() && (pressed || middle_pressed) {
                let double_clicked = pressed
                    && editor
                        .last_click
                        .is_some_and(|(t, p)| now - t < 0.25 && p.distance(position) <= 4.0);
                if pressed {
                    editor.last_click = Some((now, position));
                }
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
                    let action_bounds = editor.action_bounds(mapping.visible());
                    if action_bounds.contains(world) {
                        press(editor, mapping, world, position, modifiers, double_clicked);
                    }
                }
            }
        }
        if editor.gesture.is_some() {
            let limit = editor.action_bounds(mapping.visible());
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
            match editor.gesture.as_ref().map(|gesture| &gesture.kind) {
                Some(GestureKind::Transform { handle, .. }) => handle_cursor(*handle, true),
                _ => cursor(editor),
            }
        });
    } else if editor.gesture.is_some() {
        editor.end_gesture();
    } else if hovered {
        ui.ctx().set_cursor_icon(if space {
            CursorIcon::Grab
        } else {
            position.map_or_else(
                || cursor(editor),
                |pointer| hover_cursor(editor, mapping, pointer, modifiers.alt),
            )
        });
    }

    clamp_view(editor, rect);
    let mapping = Mapping {
        canvas: rect,
        view: editor.view,
    };
    painter.rect_filled(rect, 0.0, theme.ui_white);
    let checker = Checkerboard::new(editor.board, editor.document.is_bitmap(), dark);
    checker.show(ui, &painter, mapping);
    crosshair(&painter, mapping.to_screen(editor.board.center()), 41);
    editor
        .onions
        .paint(ui, &painter, true, editor.board, |bounds| mapping.rect(bounds));
    image(editor, ui, &painter, mapping);
    editor
        .onions
        .paint(ui, &painter, false, editor.board, |bounds| mapping.rect(bounds));
    if let Some(alpha) = drag_crosshair_alpha(editor) {
        crosshair(&painter, mapping.to_screen(editor.board.center()), alpha);
    }
    let artboard = mapping.rect(editor.board);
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
    guides(editor, &painter, mapping, hovered.then_some(position).flatten());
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
    editor.keys(ui, mapping.visible());
    if hovered
        && editor.eyedropper.is_some()
        && let Some(position) = position
    {
        loupe(editor, ui, mapping, checker, position);
    }

    if let Some(error) = &editor.error {
        rw_theme::text::paint_aligned(
            &painter,
            rect.center(),
            egui::Align2::CENTER_CENTER,
            error,
            rw_theme::text::TextStyle::gui(12.0),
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
    double_clicked: bool,
) {
    if editor.mode == Mode::Text {
        if editor.text.is_none()
            && let Some(bounds) = editor.selection_bounds()
        {
            let rect = mapping.rect(bounds);
            if let Some(handle) = handle_hit(rect, screen) {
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
                if double_clicked {
                    let items = editor.selection.items();
                    if items.len() == 1 && editor.open_text_item(items[0]) {
                        return;
                    }
                }
                editor.begin(
                    world,
                    GestureKind::Transform {
                        handle: Handle::Move,
                        bounds,
                        last: world,
                    },
                );
                editor.clone_on_drag(modifiers.alt);
                return;
            }
        }
        editor.begin_text(world);
        return;
    }
    if editor.mode == Mode::Fill {
        editor.fill_at(world, modifiers.shift);
        return;
    }
    if !matches!(editor.mode, Mode::Select | Mode::Reshape) {
        if editor.mode != Mode::Eraser || editor.document.is_bitmap() {
            editor.clear_selection();
        }
        editor.begin(
            world,
            GestureKind::Paint {
                points: vec![world],
                current: world,
                constrain: modifiers.shift,
                centered: modifiers.alt,
            },
        );
        return;
    }

    if modifiers.alt && mapping.to_screen(editor.board.center()).distance(screen) <= 9.0 {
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
        let mut insert_hit = None;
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
                            <= 6.25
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
                            mapping.to_screen(transform * point).distance(screen) <= 6.25
                        })
                    })
                {
                    editor.anchor = Some((item, index));
                    if double_clicked {
                        editor.action(Action::Delete);
                        return;
                    }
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
            for &item in editor.selection.items() {
                if let Some((path, transform)) = vector.anchors(item)
                    && transform.determinant().abs() > 1e-9
                {
                    let c = transform.as_coeffs();
                    let scale = c[0].hypot(c[1]).max(c[2].hypot(c[3])).max(1e-6);
                    let tol = 6.25 / (editor.view.zoom * scale);
                    let local = transform.inverse() * world;
                    if let Some((next_path, inserted)) =
                        geometry::insert_point_on_curve(&path, local, tol)
                    {
                        insert_hit = Some((item, next_path, inserted));
                        break;
                    }
                }
            }
        }
        if let Some((item, next_path, inserted)) = insert_hit {
            editor.insert_anchor(item, &next_path, inserted, world);
            return;
        }
        editor.anchor = None;
    } else if let Some(bounds) = editor.selection_bounds() {
        let rect = mapping.rect(bounds);
        if let Some(handle) = handle_hit(rect, screen) {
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
            if double_clicked
                && let Some(item) = editor.hit(world)
                && editor.is_editable_text(item)
            {
                editor.set_mode(Mode::Text);
                editor.open_text_item(item);
                return;
            }
            editor.begin(
                world,
                GestureKind::Transform {
                    handle: Handle::Move,
                    bounds,
                    last: world,
                },
            );
            editor.clone_on_drag(modifiers.alt);
            return;
        }
    }

    if let Some(item) = editor.hit(world) {
        if double_clicked
            && matches!(editor.mode, Mode::Select | Mode::Reshape)
            && editor.is_editable_text(item)
        {
            editor.set_mode(Mode::Text);
            editor.open_text_item(item);
            return;
        }
        if editor.select_hit(item, modifiers.shift)
            && matches!(editor.mode, Mode::Select | Mode::Reshape)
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
            editor.clone_on_drag(modifiers.alt);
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

fn handle_hit(rect: egui::Rect, pos: Pos2) -> Option<Handle> {
    handles(rect).into_iter().find_map(|(handle, p)| {
        let radius = if matches!(handle, Handle::Rotate) {
            10.0
        } else {
            6.0
        };
        (p.distance(pos) <= radius).then_some(handle)
    })
}

fn handle_cursor(handle: Handle, dragging: bool) -> CursorIcon {
    match handle {
        Handle::Scale { x: 0, .. } => CursorIcon::ResizeVertical,
        Handle::Scale { y: 0, .. } => CursorIcon::ResizeHorizontal,
        Handle::Scale { x, y } if x == y => CursorIcon::ResizeNwSe,
        Handle::Scale { .. } => CursorIcon::ResizeNeSw,
        _ if dragging => CursorIcon::Grabbing,
        _ => CursorIcon::Grab,
    }
}

fn hover_cursor(editor: &Editor, map: Mapping, pointer: Pos2, alt: bool) -> CursorIcon {
    if editor.eyedropper.is_some() {
        return CursorIcon::None;
    }
    if matches!(editor.mode, Mode::Select | Mode::Reshape)
        && alt
        && map.to_screen(editor.board.center()).distance(pointer) <= 9.0
    {
        return CursorIcon::Grab;
    }
    if (editor.mode == Mode::Select || (editor.mode == Mode::Text && editor.text.is_none()))
        && let Some(bounds) = editor.selection_bounds()
    {
        let rect = map.rect(bounds);
        if let Some(handle) = handle_hit(rect, pointer) {
            return handle_cursor(handle, false);
        }
    }
    cursor(editor)
}

fn cursor(editor: &Editor) -> CursorIcon {
    if editor.eyedropper.is_some() {
        return CursorIcon::None;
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
    let art = art.map_or(editor.board, |bounds| {
        editor
            .board
            .union(bounds.inflate(25.0, 25.0))
            .intersect(workspace(editor.board).inflate(25.0, 25.0))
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
    rect: egui::Rect,
    bounds: Rect,
) -> [Option<egui::Rect>; 2] {
    let visible = map.visible();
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

#[derive(Clone, Copy, PartialEq)]
struct Checkerboard {
    board: Rect,
    workspace: Rect,
    dark: bool,
    bitmap: bool,
}

impl Checkerboard {
    fn new(board: Rect, bitmap: bool, dark: bool) -> Self {
        Self {
            board,
            workspace: if bitmap { board } else { workspace(board) },
            dark,
            bitmap,
        }
    }

    fn color(self, point: Point, extent: f64, outside: Color32) -> Color32 {
        if !self.workspace.contains(point) {
            return outside;
        }
        let on_board = self.board.contains(point);
        let light = if self.dark {
            if on_board { [17; 3] } else { [51; 3] }
        } else if on_board {
            [255; 3]
        } else {
            [236, 241, 249]
        };
        let tile = if self.dark { [34; 3] } else { [217, 227, 242] };
        let center = self.board.center();
        let x = stripe_coverage(point.x - center.x, extent);
        let y = stripe_coverage(point.y - center.y, extent);
        let coverage = if self.bitmap {
            x + y - 2.0 * x * y
        } else {
            1.0 - x - y + 2.0 * x * y
        };
        let [r, g, b] = std::array::from_fn(|i| {
            let b = f64::from(light[i]);
            (b + (f64::from(tile[i]) - b) * coverage * 0.55).round() as u8
        });
        Color32::from_rgb(r, g, b)
    }

    fn show(self, ui: &Ui, painter: &egui::Painter, map: Mapping) {
        let dpr = ui.ctx().pixels_per_point();
        let size = map.canvas.size() * dpr;
        let width = size.x.ceil() as usize;
        let height = size.y.ceil() as usize;
        let id = egui::Id::unique("paint-checkerboard");
        let outside = ui.visuals().window_fill();
        let key = (self, map.visible(), dpr, [width, height], outside);
        let stored = ui
            .ctx()
            .data(|data| data.get_temp::<(CheckerTextureKey, TextureHandle)>(id));
        let handle = if let Some((previous, handle)) = stored
            && previous == key
        {
            handle
        } else {
            let screen_pixel = 1.0 / dpr;
            let extent = f64::from(screen_pixel) / map.view.zoom;
            let pixels = (0..height)
                .flat_map(|y| {
                    (0..width).map(move |x| {
                        let screen = map.canvas.min
                            + vec2(
                                (x as f32 + 0.5) * screen_pixel,
                                (y as f32 + 0.5) * screen_pixel,
                            );
                        self.color(map.to_world(screen), extent, outside)
                    })
                })
                .collect();
            let handle = ui.ctx().load_texture(
                "Costume checkerboard",
                ColorImage::new([width, height], pixels),
                TextureOptions::NEAREST,
            );
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, (key, handle.clone())));
            handle
        };
        let rect = egui::Rect::from_min_size(
            map.canvas.min,
            vec2(width as f32 / dpr, height as f32 / dpr),
        );
        painter.image(
            handle.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

type CheckerTextureKey = (Checkerboard, Rect, f32, [usize; 2], Color32);

fn stripe_coverage(center: f64, width: f64) -> f64 {
    let integral = |point: f64| (point / 16.0).floor() * 8.0 + point.rem_euclid(16.0).min(8.0);
    (integral(center + width / 2.0) - integral(center - width / 2.0)) / width
}

fn loupe(editor: &Editor, ui: &Ui, map: Mapping, checker: Checkerboard, position: Pos2) {
    const DIAMETER: usize = 120;
    const RADIUS: f32 = DIAMETER as f32 / 2.0;
    let center = map.to_world(position);
    let scale = map.view.zoom * 3.0;
    let origin = center - Vec2::new(f64::from(RADIUS) / scale, f64::from(RADIUS) / scale);
    let artwork = editor.scene.as_deref().and_then(|tree| {
        vector::render(
            tree,
            DIAMETER as u32,
            DIAMETER as u32,
            scale as f32,
            (-origin.x * scale) as f32,
            (-origin.y * scale) as f32,
        )
    });
    let mut pixels = Vec::with_capacity(DIAMETER * DIAMETER);
    for y in 0..DIAMETER {
        for x in 0..DIAMETER {
            let dx = x as f32 + 0.5 - RADIUS;
            let dy = y as f32 + 0.5 - RADIUS;
            if dx.hypot(dy) > RADIUS {
                pixels.push(Color32::TRANSPARENT);
                continue;
            }
            let point = center + Vec2::new(f64::from(dx), f64::from(dy)) / scale;
            let background = checker.color(point, 1.0 / scale, Color32::WHITE);
            let color = match &editor.document {
                Document::Vector(_) => artwork
                    .as_ref()
                    .and_then(|pixmap| pixmap.pixel(x as u32, y as u32))
                    .map(|color| {
                        Color32::from_rgba_premultiplied(
                            color.red(),
                            color.green(),
                            color.blue(),
                            color.alpha(),
                        )
                    }),
                Document::Bitmap(bitmap) => bitmap.pixel(point),
            };
            pixels.push(color.map_or(background, |color| color_over(color, background)));
        }
    }
    let id = egui::Id::unique("paint-eyedropper-loupe-texture");
    let image = ColorImage::new([DIAMETER, DIAMETER], pixels);
    let old = ui.ctx().data(|data| data.get_temp::<TextureHandle>(id));
    let texture = if let Some(mut texture) = old {
        texture.set(image, TextureOptions::NEAREST);
        texture
    } else {
        let texture = ui
            .ctx()
            .load_texture("Costume eyedropper", image, TextureOptions::NEAREST);
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    };
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
    let rect = egui::Rect::from_center_size(position, ScreenVec::splat(DIAMETER as f32));
    painter.image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let color = editor.color_at(center).unwrap_or_default();
    painter.circle_stroke(position, RADIUS - 3.75, Stroke::new(7.5, color));
    let border = Color32::from_gray(if checker.dark { 136 } else { 34 });
    painter.circle_stroke(position, RADIUS, Stroke::new(1.0, border));
    let center_border = if checker.dark {
        Color32::from_gray(136)
    } else {
        Color32::BLACK
    };
    painter.rect(
        egui::Rect::from_center_size(position, vec2(5.0, 5.0)),
        0.0,
        color,
        Stroke::new(1.0, center_border),
        StrokeKind::Middle,
    );
}

fn color_over(foreground: Color32, background: Color32) -> Color32 {
    let alpha = u16::from(255 - foreground.a());
    let blend =
        |front: u8, back: u8| front.saturating_add(((u16::from(back) * alpha + 127) / 255) as u8);
    Color32::from_rgb(
        blend(foreground.r(), background.r()),
        blend(foreground.g(), background.g()),
        blend(foreground.b(), background.b()),
    )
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
            let options = if editor.document.is_bitmap() {
                TextureOptions::LINEAR
            } else {
                TextureOptions::NEAREST
            };
            if let Some(texture) = &mut editor.texture {
                texture.handle.set(image, options);
                texture.generation = editor.generation;
                texture.vector_view = view;
            } else {
                let handle = ui
                    .ctx()
                    .load_texture("Scratch paint artwork", image, options);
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
            map.rect(editor.board)
        } else {
            egui::Rect::from_min_size(
                map.canvas.min,
                vec2(size.x.ceil() / dpr, size.y.ceil() / dpr),
            )
        };
        let clip = if editor.document.is_bitmap() {
            editor.board
        } else {
            workspace(editor.board)
        };
        painter.with_clip_rect(map.rect(clip)).image(
            texture.handle.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn drag_crosshair_alpha(editor: &Editor) -> Option<u8> {
    let gesture = editor.gesture.as_ref()?;
    match gesture.kind {
        GestureKind::Transform {
            handle: Handle::Center,
            ..
        } => Some(191),
        GestureKind::Transform {
            handle: Handle::Move,
            ..
        } => {
            let bounds = editor.selection_bounds()?;
            let center = editor.board.center();
            let clamped = Point::new(
                center.x.clamp(bounds.x0, bounds.x1),
                center.y.clamp(bounds.y0, bounds.y1),
            );
            let dist = center.distance(clamped) * editor.view.zoom;
            if dist <= 0.0 {
                Some(191)
            } else if dist < 10.0 {
                Some(((1.0 - dist / 10.0) * 191.0).round() as u8)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn crosshair(painter: &egui::Painter, point: Pos2, alpha: u8) {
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

fn paint_path_outline(
    painter: &egui::Painter,
    map: Mapping,
    path: &kurbo::BezPath,
    transform: kurbo::Affine,
    stroke: Stroke,
) {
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
}

fn paint_dashed_rect(painter: &egui::Painter, rect: egui::Rect, stroke: Stroke) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for edge in 0..4 {
        let a = corners[edge];
        let b = corners[(edge + 1) % 4];
        let delta = b - a;
        let len = delta.length();
        if len <= 0.0 {
            continue;
        }
        let dir = delta / len;
        let mut t = 0.0_f32;
        while t < len {
            let end = (t + 4.0).min(len);
            painter.line_segment([a + dir * t, a + dir * end], stroke);
            t += 7.0;
        }
    }
}

fn paint_rotate_handle(painter: &egui::Painter, center: Pos2) {
    let stroke = Stroke::new(1.5, GUIDE);
    let r = 6.5_f32;
    let mut arc = Vec::with_capacity(13);
    for i in 0..=12 {
        let angle =
            std::f32::consts::FRAC_PI_4 + (i as f32 / 12.0) * std::f32::consts::FRAC_PI_2;
        arc.push(pos2(
            center.x + r * angle.cos(),
            center.y + r * angle.sin() - 2.0,
        ));
    }
    painter.add(egui::Shape::line(arc.clone(), stroke));
    if let (Some(&first), Some(&last)) = (arc.first(), arc.last()) {
        painter.add(egui::Shape::convex_polygon(
            vec![
                first + vec2(3.0, -3.5),
                first + vec2(-2.5, -1.5),
                first + vec2(1.5, 2.5),
            ],
            GUIDE,
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![
                last + vec2(-3.0, -3.5),
                last + vec2(2.5, -1.5),
                last + vec2(-1.5, 2.5),
            ],
            GUIDE,
            Stroke::NONE,
        ));
    }
}

fn guides(editor: &Editor, painter: &egui::Painter, map: Mapping, pointer: Option<Pos2>) {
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

    if editor.gesture.is_none()
        && editor.eyedropper.is_none()
        && editor.text.is_none()
        && let Some(pointer) = pointer
    {
        let world = map.to_world(pointer);
        if matches!(editor.mode, Mode::Select | Mode::Reshape | Mode::Fill)
            && let Some(item) = editor.hit(world)
            && !editor.selection.items().contains(&item)
            && let Document::Vector(vector) = &editor.document
        {
            if let Some((path, transform)) = vector.anchors(item) {
                paint_path_outline(painter, map, &path, transform, Stroke::new(1.5, GUIDE));
            } else if let Some(bounds) = editor
                .scene
                .as_deref()
                .and_then(|tree| vector::bounds(tree, item))
            {
                painter.rect_stroke(
                    map.rect(bounds),
                    0.0,
                    Stroke::new(1.5, GUIDE),
                    StrokeKind::Middle,
                );
            }
        }
        if matches!(editor.mode, Mode::Brush | Mode::Eraser) {
            let diameter = match (editor.mode, editor.document.is_bitmap()) {
                (Mode::Brush, false) => editor.vector_brush,
                (Mode::Brush, true) => editor.bitmap_brush,
                (Mode::Eraser, false) => editor.vector_eraser,
                (Mode::Eraser, true) => editor.bitmap_eraser,
                _ => 0.0,
            };
            let radius = (diameter * editor.view.zoom / 2.0) as f32;
            if radius >= 1.5 {
                painter.circle_stroke(
                    pointer,
                    radius,
                    Stroke::new(1.0, Color32::from_black_alpha(128)),
                );
                if radius >= 2.5 {
                    painter.circle_stroke(
                        pointer,
                        radius - 1.0,
                        Stroke::new(1.0, Color32::from_white_alpha(128)),
                    );
                }
            }
        }
        if editor.mode == Mode::Line
            && let Document::Vector(vector) = &editor.document
            && let Some(snap) = vector.snap_endpoint(world, 6.0 / editor.view.zoom)
        {
            painter.circle(
                map.to_screen(snap),
                4.0,
                Color32::WHITE,
                Stroke::new(1.5, GUIDE),
            );
        }
    }

    if editor.text.is_some() {
        if let Some(bounds) = editor.selection_bounds() {
            let rect = map.rect(bounds).expand(8.0);
            paint_dashed_rect(painter, rect, Stroke::new(1.5, GUIDE));
        }
        return;
    }

    if editor.mode == Mode::Reshape {
        if let Document::Vector(vector) = &editor.document {
            for &index in editor.selection.items() {
                let Some((path, transform)) = vector.anchors(index) else {
                    continue;
                };
                paint_path_outline(painter, map, &path, transform, stroke);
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
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                control + vec2(0.0, -3.5),
                                control + vec2(3.5, 0.0),
                                control + vec2(0.0, 3.5),
                                control + vec2(-3.5, 0.0),
                            ],
                            Color32::WHITE,
                            stroke,
                        ));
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
                    painter.circle(map.to_screen(transform * point), 4.0, color, stroke);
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
                painter.line_segment(
                    [pos2(rect.center().x, rect.bottom()), point - vec2(0.0, 4.0)],
                    stroke,
                );
                paint_rotate_handle(painter, point);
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
    let pos = map.to_screen(entry.point) - vec2(0.0, entry.size * 0.9 * editor.view.zoom as f32);
    let rect = egui::Rect::from_min_max(pos, map.canvas.right_bottom());
    if !rect.is_positive() {
        editor.commit_text();
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(map.canvas);
    child.spacing_mut().item_spacing = ScreenVec::ZERO;
    use rw_theme::text::{CostumeFont, Font, TextStyle};
    let font = CostumeFont::ALL
        .into_iter()
        .find(|font| font.name() == editor.font)
        .unwrap_or(CostumeFont::SansSerif);
    let style = TextStyle::new(Font::Costume(font), entry.size * editor.view.zoom as f32);
    let color = if entry.item.is_some() {
        Color32::TRANSPARENT
    } else {
        editor.fill.colors[0].unwrap_or(Color32::BLACK)
    };
    let response = child.add(
        egui::TextEdit::multiline(&mut entry.text)
            .id(ui.scope_id().with("paint-text"))
            .desired_width(rect.width().min(320.0))
            .desired_rows(1)
            .margin(egui::Margin::ZERO)
            .font(style.egui_id())
            .text_color(color)
            .frame(egui::Frame::NONE),
    );
    let mut opening = false;
    if entry.focus {
        opening = true;
        response.request_focus();
        let still_clicking =
            ui.input(|input| input.pointer.primary_down() || input.pointer.primary_released());
        if response.has_focus() && !still_clicking {
            entry.focus = false;
        }
    }
    if response.changed() {
        editor.preview_text();
    }
    if child.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        response.surrender_focus();
        editor.cancel();
    } else if !opening
        && (response.lost_focus()
            || child.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter)))
    {
        response.surrender_focus();
        editor.commit_text();
    }
}
