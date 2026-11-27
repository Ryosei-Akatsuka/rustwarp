// LED matrix and piano layouts derived from Scratch Blocks.
// Copyright 2016 Massachusetts Institute of Technology. Apache License, Version 2.0.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, vec2};

pub(crate) const MATRIX_WIDTH: f32 = 50.0;
const GRID_X: usize = 5;
const CELL_COUNT: usize = GRID_X * GRID_X;

pub(crate) fn matrix(value: &str) -> [bool; CELL_COUNT] {
    let mut cells = [false; CELL_COUNT];
    for (cell, bit) in cells.iter_mut().zip(value.bytes()) {
        *cell = bit == b'1';
    }
    cells
}

pub(crate) fn matrix_thumbnail(
    painter: &Painter,
    origin: Pos2,
    zoom: f32,
    cells: &[bool; CELL_COUNT],
    off: Color32,
) {
    for (index, lit) in cells.iter().enumerate() {
        let rect = Rect::from_min_size(
            origin + cell_origin(index, 4.0, 1.0) * zoom,
            Vec2::splat(4.0 * zoom),
        );
        painter.rect_filled(rect, zoom, if *lit { Color32::WHITE } else { off });
    }
}

fn cell_origin(index: usize, size: f32, gap: f32) -> Vec2 {
    Vec2::splat(gap) + vec2((index % GRID_X) as f32, (index / GRID_X) as f32) * (size + gap)
}

pub(crate) fn edit_matrix(
    ui: &mut egui::Ui,
    value: &mut String,
    painting: &mut Option<bool>,
    off: Color32,
) {
    let mut cells = matrix(value);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(120.0), Sense::click_and_drag());
    let pressed = ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary));
    let down = ui.input(|input| input.pointer.primary_down());
    if !down {
        *painting = None;
    }
    if let Some(pointer) = response
        .interact_pointer_pos()
        .filter(|point| rect.shrink(2.5).contains(*point))
    {
        let at = pointer - rect.min - Vec2::splat(2.5);
        let col = ((at.x / 23.0) as usize).min(GRID_X - 1);
        let row = ((at.y / 23.0) as usize).min(GRID_X - 1);
        let index = row * GRID_X + col;
        if pressed || response.drag_started() && painting.is_none() {
            *painting = Some(!cells[index]);
        }
        if let Some(lit) = painting {
            cells[index] = *lit;
        }
    }
    for (index, lit) in cells.iter().enumerate() {
        let cell = Rect::from_min_size(rect.min + cell_origin(index, 18.0, 5.0), Vec2::splat(18.0));
        ui.painter()
            .rect_filled(cell, 4.0, if *lit { Color32::WHITE } else { off });
    }
    ui.horizontal(|ui| {
        if ui.button("Clear").clicked() {
            cells.fill(false);
        }
        if ui.button("Fill").clicked() {
            cells.fill(true);
        }
    });
    *value = cells
        .iter()
        .map(|lit| if *lit { '1' } else { '0' })
        .collect();
}

pub(crate) fn edit_note(ui: &mut egui::Ui, value: &mut String) -> Option<i32> {
    const MAX: i32 = 130;
    const PITCH: [&str; 12] = [
        "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "G♯", "A", "B♭", "B",
    ];
    let old_note = value.parse::<i32>().unwrap_or(60).clamp(0, MAX);
    let mut note = old_note;
    let width = ui.ctx().content_rect().width().clamp(160.0, 320.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(note >= 12, egui::Button::new("‹")).clicked() {
            note -= 12;
        }
        ui.add_sized(
            [width - 68.0, 27.0],
            egui::Label::new(format!("{}{}", PITCH[note as usize % 12], note / 12 - 1)),
        );
        if ui
            .add_enabled(note <= MAX - 12, egui::Button::new("›"))
            .clicked()
        {
            note += 12;
        }
    });
    let base = note / 12 * 12;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 72.0), Sense::click());
    let key_width = width / 8.0;
    let whites = [0, 2, 4, 5, 7, 9, 11, 12];
    let white_keys: Vec<_> = whites
        .into_iter()
        .enumerate()
        .map(|(index, pitch)| {
            (
                Rect::from_min_size(
                    rect.min + vec2(index as f32 * key_width, 0.0),
                    vec2(key_width, 72.0),
                ),
                base + pitch,
            )
        })
        .collect();
    let black_keys: Vec<_> = [(1, 1), (2, 3), (4, 6), (5, 8), (6, 10)]
        .into_iter()
        .map(|(index, pitch)| {
            (
                Rect::from_min_size(
                    rect.min + vec2((index as f32 - 0.4) * key_width, 0.0),
                    vec2(0.8 * key_width, 40.0),
                ),
                base + pitch,
            )
        })
        .collect();
    let mut played = None;
    if let Some(pointer) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
        && let Some((_, pitch)) = black_keys
            .iter()
            .chain(&white_keys)
            .find(|(key, _)| key.contains(pointer))
    {
        note = (*pitch).min(MAX);
        played = Some(note);
    }
    for (index, (key, pitch)) in white_keys.iter().chain(&black_keys).enumerate() {
        let color = if note == *pitch {
            Color32::from_rgb(218, 181, 255)
        } else if *pitch > MAX {
            Color32::GRAY
        } else if index < whites.len() {
            Color32::WHITE
        } else {
            Color32::from_gray(40)
        };
        ui.painter().rect(
            *key,
            6.0,
            color,
            Stroke::new(1.0, Color32::BLACK),
            StrokeKind::Inside,
        );
        if index == 0 || index == 7 {
            ui.painter().text(
                key.center_bottom() - vec2(0.0, 8.0),
                Align2::CENTER_BOTTOM,
                format!("C{}", *pitch / 12 - 1),
                FontId::proportional(12.0),
                Color32::BLACK,
            );
        }
    }
    if note != old_note {
        *value = note.to_string();
    }
    played
}
