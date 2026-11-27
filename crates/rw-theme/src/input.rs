use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Margin, Rect, Response, Shape, Stroke, StrokeKind,
    TextEdit, Ui, Widget, epaint::RectShape, pos2, vec2,
};

use crate::{
    REM, Theme, metrics,
    text::{self, Overflow, TextStyle},
};

const INPUT_HEIGHT: f32 = 2.0 * REM;
const INPUT_SIZE: f32 = 0.625 * REM;
const INPUT_PADDING: i8 = (0.75 * REM) as i8;
const SMALL_WIDTH: f32 = 3.0 * REM;
const SMALL_PADDING: i8 = (0.5 * REM) as i8;

/// The scratch-gui form input with egui's text editing, including the host IME and clipboard.
///
/// ```
/// # let ctx = egui::Context::default();
/// # rw_theme::Theme::default().install(&ctx);
/// # ctx.run_ui(Default::default(), |ui| {
/// let theme = rw_theme::Theme::default();
/// let mut name = String::from("Sprite1");
/// let changed = ui.add(rw_theme::TextInput::singleline(&mut name, &theme).width(100.0)).changed();
///
/// let mut notes = String::new();
/// ui.add(rw_theme::TextInput::multiline(&mut notes, &theme).rows(4));
/// # }).drop_without_applying_deltas();
/// ```
pub struct TextInput<'a> {
    value: &'a mut dyn egui::TextBuffer,
    theme: Option<&'a Theme>,
    rect: Option<Rect>,
    id: Option<Id>,
    style: TextStyle,
    color: Color32,
    hint: String,
    width: Option<f32>,
    rows: usize,
    char_limit: usize,
    multiline: bool,
    centered: bool,
    right_aligned: bool,
    interactive: bool,
}

impl<'a> TextInput<'a> {
    pub fn singleline(value: &'a mut dyn egui::TextBuffer, theme: &'a Theme) -> Self {
        Self {
            theme: Some(theme),
            rect: None,
            width: None,
            ..Self::unframed(
                value,
                Rect::ZERO,
                TextStyle::gui(INPUT_SIZE).bold(),
                theme.text_primary,
            )
        }
    }

    /// Use this inside a compound control that paints its own frame.
    pub fn unframed(
        value: &'a mut dyn egui::TextBuffer,
        rect: Rect,
        style: TextStyle,
        color: Color32,
    ) -> Self {
        Self {
            value,
            theme: None,
            rect: Some(rect),
            id: None,
            style,
            color,
            hint: String::new(),
            width: Some(rect.width()),
            rows: 1,
            char_limit: usize::MAX,
            multiline: false,
            centered: false,
            right_aligned: false,
            interactive: true,
        }
    }

    pub fn multiline(value: &'a mut dyn egui::TextBuffer, theme: &'a Theme) -> Self {
        Self::singleline(value, theme).multiline_rows(3)
    }

    pub fn multiline_rows(mut self, rows: usize) -> Self {
        self.multiline = true;
        self.rows(rows)
    }

    /// The total width including the padding and border.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// Use the narrow, centered input used for sprite coordinates and other numbers.
    pub fn small(self) -> Self {
        self.width(SMALL_WIDTH).centered(true)
    }

    pub fn centered(mut self, centered: bool) -> Self {
        self.centered = centered;
        self
    }

    /// Align the text to the right edge of a single-line input.
    pub fn right_aligned(mut self, right_aligned: bool) -> Self {
        self.right_aligned = right_aligned;
        self
    }

    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn hint_text(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn char_limit(mut self, limit: usize) -> Self {
        self.char_limit = limit;
        self
    }
}

impl Widget for TextInput<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let style = self.style;
        let face = style.egui_id();
        let theme = self.theme;
        let horizontal = if self.centered {
            SMALL_PADDING
        } else {
            INPUT_PADDING
        };
        let vertical = if self.multiline {
            metrics::FORM_RADIUS as i8
        } else {
            0
        };
        let corner = CornerRadius::same(if self.multiline {
            metrics::FORM_RADIUS as u8
        } else {
            INPUT_HEIGHT as u8
        });

        let background = theme.map(|_| ui.painter().add(Shape::Noop));
        let mut edit = if self.multiline {
            TextEdit::multiline(self.value)
        } else {
            TextEdit::singleline(self.value)
        };
        let align = if self.multiline {
            Align2::LEFT_TOP
        } else if self.centered {
            Align2::CENTER_CENTER
        } else if self.right_aligned {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };

        // Single-line text is painted separately so an unfocused field can show CSS ellipsis.
        let overlay = !self.multiline || cfg!(target_arch = "wasm32");
        let mut layouter = |ui: &Ui, value: &dyn egui::TextBuffer, width| {
            let mut job = if self.multiline {
                egui::text::LayoutJob::simple(
                    value.as_str().to_owned(),
                    face.clone(),
                    self.color,
                    if cfg!(target_arch = "wasm32") {
                        f32::INFINITY
                    } else {
                        width
                    },
                )
            } else {
                egui::text::LayoutJob::simple_singleline(
                    value.as_str().to_owned(),
                    face.clone(),
                    self.color,
                )
            };
            job.keep_trailing_whitespace = true;
            let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            if overlay {
                let galley = std::sync::Arc::make_mut(&mut galley);
                // The widget still inserts its own selection mesh into these rows.
                galley.mesh_bounds = egui::Rect::NOTHING;
                galley.num_indices = 0;
                galley.num_vertices = 0;
                for placed in &mut galley.rows {
                    let row = std::sync::Arc::make_mut(&mut placed.row);
                    row.visuals = Default::default();
                    for glyph in &mut row.glyphs {
                        glyph.first_vertex = 0;
                    }
                }
                #[cfg(target_arch = "wasm32")]
                set_web_geometry(ui.ctx(), galley, style, self.multiline.then_some(width));
            }
            galley
        };
        edit = edit
            .font(face.clone())
            .text_color(self.color)
            .desired_rows(self.rows)
            .min_size(
                self.rect
                    .map_or(vec2(self.width.unwrap_or(0.0), INPUT_HEIGHT), |rect| {
                        rect.size()
                    }),
            )
            .frame(if theme.is_some() {
                Frame::new().inner_margin(Margin::symmetric(horizontal + 1, vertical + 1))
            } else {
                Frame::NONE
            })
            .interactive(self.interactive)
            .char_limit(self.char_limit)
            .align(align)
            .layouter(&mut layouter);
        if let Some(width) = self.width {
            edit = edit.desired_width(width);
        }
        if let Some(id) = self.id {
            edit = edit.id(id);
        }
        let output = if let Some(rect) = self.rect {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| edit.show(ui),
            )
            .inner
        } else {
            edit.show(ui)
        };
        let response = output.response.response;
        let focused = response.has_focus();

        if let (Some(theme), Some(background)) = (theme, background) {
            let border = if focused || response.hovered() {
                theme.looks_secondary
            } else {
                theme.ui_black_transparent
            };
            let fill = Shape::Rect(RectShape::new(
                response.rect,
                corner,
                theme.input_background,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            ));
            let frame = if focused {
                let shadow = theme.focus_shadow().as_shape(response.rect, corner);
                Shape::Vec(vec![Shape::Rect(shadow), fill])
            } else {
                fill
            };
            ui.painter().set(background, frame);
        }

        let clip_rect = if theme.is_some() {
            let margin = Margin::symmetric(horizontal + 1, vertical + 1);
            Rect::from_min_max(
                pos2(
                    response.rect.left() + f32::from(margin.left),
                    response.rect.top() + f32::from(margin.top),
                ),
                pos2(
                    response.rect.right() - f32::from(margin.right),
                    response.rect.bottom() - f32::from(margin.bottom),
                ),
            )
        } else {
            self.rect.unwrap_or(output.text_clip_rect)
        };
        let ink = ui.painter_at(clip_rect);
        if output.galley.text().is_empty() && !self.hint.is_empty() && !focused {
            text::paint_aligned(
                &ink,
                pos2(
                    if self.right_aligned {
                        clip_rect.right()
                    } else {
                        clip_rect.left()
                    },
                    response.rect.center().y,
                ),
                if self.right_aligned {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                },
                &self.hint,
                style.weight(text::Weight::Regular),
                self.color.gamma_multiply(0.65),
            );
        } else if overlay && !self.multiline && !self.centered && !focused {
            let layout = text::layout(
                ui.ctx(),
                output.galley.text(),
                style,
                Overflow::Ellipsis(clip_rect.width()),
            );
            let position = pos2(
                if self.right_aligned {
                    clip_rect.right() - layout.size.x
                } else {
                    clip_rect.left()
                },
                response.rect.center().y - layout.size.y / 2.0,
            );
            layout.paint(&ink, position, self.color);
        } else if overlay {
            let origin = output.galley_pos - vec2(output.galley.rect.left(), 0.0);
            for row in &output.galley.rows {
                if let Some(glyph) = row.glyphs.first() {
                    let baseline = origin + row.pos.to_vec2() + vec2(0.0, glyph.pos.y);
                    text::paint_baseline(&ink, baseline, &row.text(), style, self.color);
                }
            }
        }

        response
    }
}

/// Match the web run widths used for painting, including characters outside egui's font coverage.
#[cfg(target_arch = "wasm32")]
fn set_web_geometry(
    ctx: &egui::Context,
    galley: &mut egui::Galley,
    style: TextStyle,
    wrap_width: Option<f32>,
) {
    use std::sync::Arc;

    let (line_height, baseline) = text::line_metrics(ctx, "Mg", style);
    let width_of = |value: &str| text::run_metrics(ctx, value, style).width;
    let mut widest: f32 = 0.0;
    let mut top = 0.0;
    for mut paragraph in std::mem::take(&mut galley.rows) {
        let value = paragraph.text();
        let glyphs = std::mem::take(&mut Arc::make_mut(&mut paragraph.row).glyphs);
        let mut remaining = value.as_str();
        let mut glyph_start = 0;
        loop {
            let end = match wrap_width {
                Some(width) if !remaining.is_empty() => {
                    text::wrapped_prefix(remaining, width.max(0.0), width_of)
                }
                _ => remaining.len(),
            };
            let (line, rest) = remaining.split_at(end);
            let glyph_start_clamped = glyph_start.min(glyphs.len());
            let glyph_end = (glyph_start_clamped + line.chars().count()).min(glyphs.len());
            let mut placed = paragraph.clone();
            placed.ends_with_newline &= rest.is_empty();
            placed.pos = pos2(0.0, top);
            top += line_height;

            let row = Arc::make_mut(&mut placed.row);
            row.glyphs
                .extend_from_slice(&glyphs[glyph_start_clamped..glyph_end]);
            let mut previous = 0.0;
            for ((byte, ch), glyph) in line.char_indices().zip(&mut row.glyphs) {
                let advance = width_of(&line[..byte + ch.len_utf8()]);
                glyph.pos = pos2(previous, baseline);
                glyph.advance_width = advance - previous;
                glyph.line_height = line_height;
                previous = advance;
            }
            row.size = vec2(previous, line_height);
            widest = widest.max(previous);
            galley.rows.push(placed);
            if rest.is_empty() {
                break;
            }
            remaining = rest;
            glyph_start = glyph_end;
        }
    }
    galley.rect.max = pos2(widest, top);
}
