use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use egui::{Color32, Ui};
use image::RgbaImage;
use kurbo::{Affine, Point, Rect, Shape, Vec2};
use rw_bridge::Runtime;
use rw_core::{AppState, Command, Costume, Event};
use rw_theme::Theme;
use serde_json::json;

use crate::{
    ARTBOARD,
    bitmap::{self, Bitmap},
    canvas, fonts, geometry, toolbar,
    vector::{self, Element, Item, Paint, Scene, Vector},
    workspace,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Select,
    Reshape,
    Brush,
    Eraser,
    Fill,
    Text,
    Line,
    Oval,
    Rectangle,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Document {
    Vector(Vector),
    Bitmap(Bitmap),
}

impl Default for Document {
    fn default() -> Self {
        Self::Vector(Vector::default())
    }
}

impl Document {
    pub fn is_bitmap(&self) -> bool {
        matches!(self, Self::Bitmap(_))
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) enum Selection {
    #[default]
    None,
    Vector(Vec<usize>),
    Bitmap(Rect),
}

impl Selection {
    pub fn items(&self) -> &[usize] {
        match self {
            Self::Vector(indices) => indices,
            _ => &[],
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::None => true,
            Self::Vector(indices) => indices.is_empty(),
            Self::Bitmap(rect) => rect.area() <= 0.0,
        }
    }
}

#[derive(Clone)]
struct FloatingBitmap {
    base: Bitmap,
    pixels: Arc<RgbaImage>,
    transform: Affine,
}

impl FloatingBitmap {
    fn new(base: Bitmap, pixels: RgbaImage, origin: Point) -> Self {
        Self {
            base,
            pixels: Arc::new(pixels),
            transform: Affine::translate(origin.to_vec2()),
        }
    }

    fn compose(&self, bitmap: &mut Bitmap) -> Rect {
        *bitmap = self.base.clone();
        bitmap.place(&self.pixels, self.transform);
        let size = (
            f64::from(self.pixels.width()),
            f64::from(self.pixels.height()),
        );
        bitmap::pixel_rect(
            self.transform
                .transform_rect_bbox(Rect::from_origin_size(Point::ORIGIN, size)),
            bitmap.board(),
        )
    }
}

#[derive(Clone)]
enum Clipboard {
    Vector(Vector),
    Bitmap(RgbaImage, Point),
}

#[derive(Clone, Copy)]
pub(crate) struct View {
    pub center: Point,
    pub zoom: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: ARTBOARD.center(),
            zoom: 0.5,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorField {
    Fill,
    Stroke,
}

#[derive(Clone, Copy)]
pub(crate) enum Handle {
    Move,
    Scale { x: i8, y: i8 },
    Rotate,
    Center,
}

pub(crate) enum GestureKind {
    Paint {
        points: Vec<Point>,
        current: Point,
        constrain: bool,
        centered: bool,
    },
    Marquee {
        end: Point,
        extend: bool,
    },
    Transform {
        handle: Handle,
        bounds: Rect,
        last: Point,
    },
    Anchor {
        item: usize,
        index: usize,
        control: Option<geometry::Control>,
    },
    Pan {
        center: Point,
        screen: egui::Pos2,
    },
}

pub(crate) struct Gesture {
    pub start: Point,
    pub kind: GestureKind,
    original: Document,
    floating: Option<FloatingBitmap>,
    selection: Selection,
    restore_selection: Option<Selection>,
    last_modifiers: egui::Modifiers,
    clone_selection: bool,
}

pub(crate) struct TextEntry {
    pub point: Point,
    pub text: String,
    pub focus: bool,
    pub size: f32,
    pub item: Option<usize>,
    original: Option<(Document, String)>,
}

#[derive(Clone, PartialEq, Eq)]
struct CostumeKey {
    target: String,
    index: usize,
    asset_id: String,
}

struct ActiveCostume {
    key: CostumeKey,
    loaded: bool,
    full_name: String,
    last_name: String,
    pending_updates: VecDeque<ExpectedUpdate>,
}

struct ExpectedUpdate {
    center: Point,
    bitmap: bool,
}

impl ExpectedUpdate {
    fn matches(&self, costume: &Costume) -> bool {
        let format = if self.bitmap { "png" } else { "svg" };
        costume.data_format.eq_ignore_ascii_case(format)
            && (self.center.x - costume.rotation_center_x).abs() < 0.000001
            && (self.center.y - costume.rotation_center_y).abs() < 0.000001
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Undo,
    Redo,
    Group,
    Ungroup,
    Order { forward: bool, end: bool },
    Copy,
    Paste,
    Delete,
    Flip(bool),
    Curve(bool),
    Convert,
}

pub struct Editor {
    pub(crate) addon_settings: Option<std::sync::Arc<rw_addons::SettingsStore>>,
    pub(crate) onions: crate::onion::OnionSkins,
    addon_defaults: Option<rw_addons::paint::PaintDefaults>,
    input_blocked: bool,
    pub(crate) document: Document,
    pub(crate) board: Rect,
    pub(crate) scene: Option<Scene>,
    pub(crate) selection: Selection,
    pub(crate) mode: Mode,
    pub(crate) name: String,
    pub(crate) view: View,
    pub(crate) generation: u64,
    pub(crate) texture: Option<canvas::CanvasTexture>,
    pub(crate) gesture: Option<Gesture>,
    pub(crate) anchor: Option<(usize, usize)>,
    pub(crate) text: Option<TextEntry>,
    pub(crate) fill: Paint,
    pub(crate) fill_mixed: bool,
    pub(crate) stroke: Paint,
    pub(crate) stroke_mixed: bool,
    pub(crate) stroke_width: f64,
    pub(crate) vector_brush: f64,
    pub(crate) vector_eraser: f64,
    pub(crate) bitmap_brush: f64,
    pub(crate) bitmap_eraser: f64,
    pub(crate) filled: bool,
    pub(crate) font: String,
    pub(crate) project_fonts: fonts::ProjectFonts,
    pub(crate) dark: Option<bool>,
    pub(crate) eyedropper: Option<(ColorField, usize)>,
    pub(crate) error: Option<String>,
    active: Option<ActiveCostume>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    clipboard: Option<Clipboard>,
    views: HashMap<String, View>,
    awaiting_asset: Option<(CostumeKey, String)>,
    floating: Option<FloatingBitmap>,
    dirty: bool,
    fit_next: bool,
    fit_conversion_bounds: Option<Rect>,
    capture_state: Option<(bool, Mode)>,
    pub(crate) capture_picker: Option<ColorField>,
    pub(crate) font_preview: Option<(String, Document)>,
    pub(crate) last_click: Option<(f64, egui::Pos2)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            addon_settings: None,
            onions: Default::default(),
            addon_defaults: None,
            input_blocked: false,
            document: Document::default(),
            board: ARTBOARD,
            scene: None,
            selection: Selection::None,
            mode: Mode::Select,
            name: String::new(),
            view: View::default(),
            generation: 0,
            texture: None,
            gesture: None,
            anchor: None,
            text: None,
            fill: Paint::solid(Some(Color32::from_rgb(153, 102, 255))),
            fill_mixed: false,
            stroke: Paint::solid(Some(Color32::BLACK)),
            stroke_mixed: false,
            stroke_width: 4.0,
            vector_brush: 10.0,
            vector_eraser: 40.0,
            bitmap_brush: 10.0,
            bitmap_eraser: 40.0,
            filled: true,
            font: fonts::FAMILIES[0].into(),
            project_fonts: fonts::ProjectFonts::default(),
            dark: None,
            eyedropper: None,
            error: None,
            active: None,
            undo: Vec::new(),
            redo: Vec::new(),
            clipboard: None,
            views: HashMap::new(),
            awaiting_asset: None,
            floating: None,
            dirty: false,
            fit_next: false,
            fit_conversion_bounds: None,
            capture_state: None,
            capture_picker: None,
            font_preview: None,
            last_click: None,
        }
    }
}

impl Editor {
    /// Select the costume format, tool, and optional color picker for a capture.
    pub fn test_state(&mut self, name: &str) {
        self.capture_state = None;
        self.capture_picker = None;
        let Some(value) = name.strip_prefix("costumes-") else {
            return;
        };
        let (format, tool) = value.split_once('-').unwrap_or((value, ""));
        let bitmap = format == "bitmap";
        let mode = match tool {
            "reshape" => Mode::Reshape,
            "brush" => Mode::Brush,
            "eraser" => Mode::Eraser,
            "fill" => Mode::Fill,
            "text" => Mode::Text,
            "line" => Mode::Line,
            "circle" => Mode::Oval,
            "rectangle" => Mode::Rectangle,
            _ => Mode::Select,
        };
        self.capture_picker = match tool {
            "fill-picker" => Some(ColorField::Fill),
            "outline-picker" => Some(ColorField::Stroke),
            _ => None,
        };
        self.capture_state = Some((bitmap, mode));
    }

    /// The selected costume is decoded and the requested tool is active.
    pub fn test_ready(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.loaded) && self.capture_state.is_none()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        runtime: &mut dyn Runtime,
        theme: &Theme,
    ) {
        self.show_for_costume(ui, state, runtime, theme, None);
    }

    /// Draw the costume selected in the asset pane, defaulting to the target's current costume.
    pub fn show_for_costume(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        runtime: &mut dyn Runtime,
        theme: &Theme,
        selected_index: Option<usize>,
    ) {
        self.show_with_addons(ui, state, runtime, theme, selected_index, None);
    }

    pub fn show_with_addons(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        runtime: &mut dyn Runtime,
        theme: &Theme,
        selected_index: Option<usize>,
        mut addons: Option<&mut rw_addons::Addons>,
    ) {
        self.addon_settings = rw_addons::Addons::settings_for(ui.ctx());
        self.input_blocked = state.modals.blocks_input() || state.fullscreen;
        let costume = state.editing().and_then(|target| {
            let index = selected_index
                .unwrap_or(target.current_costume)
                .min(target.costumes.len().saturating_sub(1));
            target
                .costumes
                .get(index)
                .map(|costume| (target.id.as_str(), index, costume))
        });
        let previous = self.active.as_ref().map(|active| active.key.clone());
        let stage = state.custom_stage_size;
        let board = Rect::new(
            0.0,
            0.0,
            f64::from(stage.width.clamp(1.0, 2048.0).round()) * 2.0,
            f64::from(stage.height.clamp(1.0, 2048.0).round()) * 2.0,
        );
        if board != self.board {
            self.resize_board(board);
        }
        self.sync(costume, runtime);
        if self.active.as_ref().is_some_and(|active| active.loaded)
            && let Some((bitmap, mode)) = self.capture_state.take()
        {
            if self.document.is_bitmap() != bitmap {
                self.fit_conversion_bounds = self.artwork_bounds();
                self.action(Action::Convert);
                // Keep the reference project unchanged. Only this editor view uses the conversion.
                self.dirty = false;
            }
            self.mode = mode;
        }
        let defaults = self.addon_settings.as_deref().and_then(rw_addons::SettingsStore::paint_defaults);
        if let Some(defaults) = defaults
            && (self.addon_defaults != Some(defaults) || !defaults.persist_last_colors
                && previous.as_ref().map(|key| (&key.target, key.index))
                    != self.active.as_ref().map(|active| (&active.key.target, active.key.index)))
        {
            self.fill = Paint::solid(Some(defaults.fill));
            self.stroke = Paint::solid(Some(defaults.stroke));
            self.stroke_width = f64::from(defaults.stroke_width);
        }
        self.addon_defaults = defaults;
        if let Some((field, stop)) = self.eyedropper
            && let Some([left, top, width, height]) = state.stage_rect
            && let Some(pointer) = ui.input(|input| {
                input.pointer.primary_released().then(|| input.pointer.interact_pos()).flatten()
            })
            && let Some(color) = addons.as_ref().and_then(|addons| {
                addons.pick_stage_color(egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, height)), pointer)
            })
        {
            self.eyedropper = None;
            self.apply_sample(field, stop, color);
        }
        let mut onion = addons.as_mut().map(|addons| addons.paint());
        let layers = match (&mut onion, costume, state.editing()) {
            (Some((settings, tools)), Some((_, index, _)), Some(target)) => tools.onion_layers(settings, index, target.costumes.len()),
            _ => Vec::new(),
        };
        self.onions.update(state.editing(), layers, runtime);
        toolbar::show(self, ui, theme, onion);
        let folders_enabled = self
            .addon_settings
            .as_deref()
            .is_some_and(|settings| settings.enabled("folders"));
        if let Some(active) = &mut self.active
            && active.loaded
            && self.name != active.last_name
            && (ui.memory(|memory| memory.focused()) != Some(toolbar::name_id())
                || ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            if self.name.trim().is_empty() {
                self.name.clone_from(&active.last_name);
            } else {
                let existing_folder = folders_enabled
                    .then(|| rw_addons::folders::split_name(&active.full_name).0)
                    .flatten();
                let next_full = if folders_enabled
                    && rw_addons::folders::split_name(&self.name).0.is_none()
                    && existing_folder.is_some()
                {
                    rw_addons::folders::set_folder_of_name(&self.name, existing_folder)
                } else {
                    self.name.clone()
                };
                raw(
                    runtime,
                    "renameCostume",
                    json!([active.key.index, next_full, active.key.target]),
                );
                active.full_name = next_full;
                let displayed = if folders_enabled {
                    rw_addons::folders::split_name(&active.full_name)
                        .1
                        .to_owned()
                } else {
                    active.full_name.clone()
                };
                self.name.clone_from(&displayed);
                active.last_name = displayed;
            }
        }
        self.flush(runtime);
    }

    /// Handle the costume asset reply outside the egui frame.
    pub fn on_event(&mut self, event: &Event) {
        self.onions.on_event(event);
        match event {
            Event::CostumeFontsChanged { fonts } => {
                self.project_fonts = crate::fonts::ProjectFonts::new(fonts);
                if !crate::fonts::is_builtin(&self.font)
                    && !self
                        .project_fonts
                        .options
                        .iter()
                        .any(|(_, family)| family == &self.font)
                {
                    self.font = crate::fonts::FAMILIES[0].into();
                }
                self.invalidate();
            }
            Event::ProjectLoaded => {
                self.active = None;
                self.awaiting_asset = None;
                self.views.clear();
                self.reset_active_document(None);
            }
            Event::TargetsUpdate { targets, .. } => {
                if let Some(active) = &mut self.active {
                    let updated = targets
                        .iter()
                        .find(|target| target.id == active.key.target)
                        .and_then(|target| target.costumes.get(active.key.index));
                    if let Some(costume) = updated
                        && costume.asset_id != active.key.asset_id
                        && let Some(index) = active
                            .pending_updates
                            .iter()
                            .position(|expected| expected.matches(costume))
                    {
                        active.key.asset_id.clone_from(&costume.asset_id);
                        active.pending_updates.drain(..=index);
                    }
                }
            }
            Event::CostumeAsset {
                target,
                index,
                asset_id,
                data_url,
            } => {
                let key = CostumeKey {
                    target: target.clone(),
                    index: *index,
                    asset_id: asset_id.clone(),
                };
                if self
                    .active
                    .as_ref()
                    .is_some_and(|active| key == active.key && !active.loaded)
                {
                    self.awaiting_asset = Some((key, data_url.clone()));
                }
            }
            _ => {}
        }
    }

    fn resize_board(&mut self, board: Rect) {
        self.commit_text();
        if let Some(gesture) = self.gesture.take() {
            self.document = gesture.original;
        }
        self.clear_selection();
        self.anchor = None;
        let offset = board.center() - self.board.center();
        let shift = Affine::translate(offset);
        for document in std::iter::once(&mut self.document)
            .chain(&mut self.undo)
            .chain(&mut self.redo)
        {
            match document {
                Document::Vector(vector) => {
                    vector.board = board;
                    for item in &mut vector.items {
                        item.transform = shift * item.transform;
                    }
                }
                Document::Bitmap(bitmap) => {
                    let mut resized = Bitmap::new(board);
                    resized.place(bitmap.pixels(), shift);
                    *bitmap = resized;
                }
            }
        }
        self.view.center += offset;
        for view in self.views.values_mut() {
            view.center += offset;
        }
        self.board = board;
        self.invalidate();
    }

    fn reset_active_document(&mut self, view: Option<View>) {
        self.reset_document(
            Document::Vector(Vector::new(self.board)),
            view.unwrap_or(View {
                center: self.board.center(),
                ..View::default()
            }),
        );
    }

    fn sync(&mut self, meta: Option<(&str, usize, &Costume)>, runtime: &mut dyn Runtime) {
        let Some((target, index, costume)) = meta else {
            if self.active.take().is_some() {
                self.reset_active_document(None);
                self.name.clear();
            }
            return;
        };
        let key = CostumeKey {
            target: target.into(),
            index,
            asset_id: costume.asset_id.clone(),
        };
        let folders_enabled = self
            .addon_settings
            .as_deref()
            .is_some_and(|settings| settings.enabled("folders"));
        let display_name = if folders_enabled {
            rw_addons::folders::split_name(&costume.name).1
        } else {
            costume.name.as_str()
        };
        let changed = self.active.as_ref().is_none_or(|active| active.key != key);
        if changed {
            self.commit_text();
            self.flush(runtime);
            if let Some(active) = &self.active {
                self.views.insert(active.key.target.clone(), self.view);
            }
            let remembered = self.views.get(target).copied();
            self.reset_active_document(remembered);
            self.fit_next = remembered.is_none();
            self.name = display_name.to_owned();
            self.active = Some(ActiveCostume {
                key: key.clone(),
                loaded: false,
                full_name: costume.name.clone(),
                last_name: display_name.to_owned(),
                pending_updates: VecDeque::new(),
            });
            runtime.send(Command::GetCostumeAsset {
                target: target.into(),
                index,
            });
        }
        if let Some(active) = &mut self.active
            && self.name == active.last_name
            && (active.full_name != costume.name || active.last_name != display_name)
        {
            self.name = display_name.to_owned();
            active.full_name.clone_from(&costume.name);
            active.last_name = display_name.to_owned();
        }
        if let Some((received, data_url)) = self.awaiting_asset.take()
            && received == key
        {
            let center = Point::new(costume.rotation_center_x, costume.rotation_center_y);
            let result = bitmap::decode_data_url(&data_url).and_then(|bytes| {
                if costume.data_format.eq_ignore_ascii_case("svg") {
                    let svg = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
                    Vector::import(svg, center, self.board).map(Document::Vector)
                } else {
                    Bitmap::import(&bytes, center, costume.bitmap_resolution, self.board)
                        .map(Document::Bitmap)
                }
            });
            match result {
                Ok(document) => {
                    self.document = document;
                    if self.mode == Mode::Reshape && self.document.is_bitmap() {
                        self.mode = Mode::Select;
                    }
                    self.invalidate();
                    if let Some(active) = &mut self.active {
                        active.loaded = true;
                    }
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn reset_document(&mut self, document: Document, view: View) {
        self.document = document;
        self.view = view;
        self.clear_selection();
        self.anchor = None;
        self.gesture = None;
        self.text = None;
        self.error = None;
        self.eyedropper = None;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.fit_next = false;
        self.fit_conversion_bounds = None;
        self.invalidate();
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selection = Selection::None;
        self.floating = None;
        self.fill_mixed = false;
        self.stroke_mixed = false;
    }

    fn refresh_styles(&mut self) {
        let style = self
            .scene
            .as_deref()
            .and_then(|scene| vector::selection_style(scene, self.selection.items()));
        self.fill_mixed = style.is_some_and(|style| style.fill.is_none());
        self.stroke_mixed = style.is_some_and(|style| style.stroke.is_none());
        if let Some(style) = style {
            if let Some(fill) = style.fill {
                self.fill = fill;
            }
            if let Some(stroke) = style.stroke {
                self.stroke = stroke;
            }
            if let Some(width) = style.width {
                self.stroke_width = width;
            }
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.active.as_ref().is_none_or(|active| active.loaded)
    }

    fn flush(&mut self, runtime: &mut dyn Runtime) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let target = &active.key.target;
        let index = active.key.index;
        let (center, bitmap) = match &self.document {
            Document::Vector(vector) => {
                let (svg, center) = vector.export(self.scene.as_deref());
                raw(
                    runtime,
                    "updateSvg",
                    json!([index, svg, center.x, center.y, target]),
                );
                (center, false)
            }
            Document::Bitmap(bitmap) => match bitmap.export() {
                Ok((data_url, center, _)) => {
                    raw(
                        runtime,
                        "updateBitmap",
                        json!([index, data_url, center.x, center.y, 2, target]),
                    );
                    (center, true)
                }
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            },
        };
        active
            .pending_updates
            .push_back(ExpectedUpdate { center, bitmap });
    }

    pub(crate) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scene = match &self.document {
            Document::Vector(vector) => match vector.tree_with_fonts(&self.project_fonts) {
                Ok(tree) => Some(Arc::new(tree)),
                Err(error) => {
                    self.error = Some(error);
                    None
                }
            },
            Document::Bitmap(_) => None,
        };
    }

    fn record(&mut self, before: Document) {
        if before == self.document {
            return;
        }
        if self.undo.len() == 40 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        self.dirty = true;
    }

    pub(crate) fn style(&mut self, field: ColorField, paint: Paint) {
        let (slot, mixed) = match field {
            ColorField::Fill => (&mut self.fill, &mut self.fill_mixed),
            ColorField::Stroke => (&mut self.stroke, &mut self.stroke_mixed),
        };
        if *slot == paint && !*mixed {
            return;
        }
        *slot = paint;
        *mixed = false;
        let before = self.document.clone();
        if let Document::Vector(vector) = &mut self.document
            && !self.selection.is_empty()
        {
            let property = if field == ColorField::Fill {
                "fill"
            } else {
                "stroke"
            };
            vector.apply_paint(self.selection.items(), property, paint);
            self.invalidate();
            self.record(before);
        }
    }

    pub(crate) fn outline_width(&mut self, width: f64) {
        let before = self.document.clone();
        self.stroke_width = width;
        if let Document::Vector(vector) = &mut self.document {
            vector.set_outline_width(self.selection.items(), width);
            if width > 0.0 && self.stroke == Paint::solid(None) && !self.stroke_mixed {
                self.stroke = Paint::solid(Some(Color32::BLACK));
                vector.apply_paint(self.selection.items(), "stroke", self.stroke);
            }
            if self.document != before {
                self.invalidate();
                self.record(before);
            }
        }
    }

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.cancel_font_preview();
            self.commit_text();
            let single_text = (mode == Mode::Text)
                .then(|| match self.selection.items() {
                    &[idx] => Some(idx).filter(|&idx| self.is_editable_text(idx)),
                    _ => None,
                })
                .flatten();
            let keep_selection = mode == Mode::Eraser && !self.document.is_bitmap();
            self.mode = mode;
            if let Some(index) = single_text {
                self.open_text_item(index);
            } else if !keep_selection {
                self.clear_selection();
            }
            self.anchor = None;
        }
    }

    pub(crate) fn begin_font_preview(&mut self) {
        if self.font_preview.is_none() {
            self.font_preview = Some((self.font.clone(), self.document.clone()));
        }
    }

    pub(crate) fn preview_font(&mut self, font: &str) {
        self.begin_font_preview();
        if self.font == font {
            return;
        }
        self.font = font.to_owned();
        if self.text.is_some() {
            self.preview_text();
            return;
        }
        if let Document::Vector(vector) = &mut self.document
            && !self.selection.items().is_empty()
        {
            vector.apply_property(self.selection.items(), "font-family", font);
            self.invalidate();
        }
    }

    pub(crate) fn commit_font(&mut self, font: &str) {
        let saved = self.font_preview.take();
        self.font = font.to_owned();
        if self.text.is_some() {
            self.preview_text();
            return;
        }
        let before = saved.map_or_else(|| self.document.clone(), |(_, doc)| doc);
        if let Document::Vector(vector) = &mut self.document
            && !self.selection.items().is_empty()
        {
            vector.apply_property(self.selection.items(), "font-family", font);
            if self.document != before {
                self.invalidate();
                self.record(before);
            }
        }
    }

    pub(crate) fn cancel_font_preview(&mut self) {
        if let Some((font, doc)) = self.font_preview.take() {
            self.font = font;
            if self.document != doc {
                self.document = doc;
                self.invalidate();
            }
        }
    }

    pub(crate) fn can(&self, action: Action) -> bool {
        match action {
            Action::Undo => !self.undo.is_empty(),
            Action::Redo => !self.redo.is_empty(),
            Action::Group => self.selection.items().len() > 1,
            Action::Ungroup => match &self.document {
                Document::Vector(vector) => {
                    self.selection.items().iter().any(|&i| vector.is_group(i))
                }
                _ => false,
            },
            Action::Order { forward, .. } => {
                if let Document::Vector(vector) = &self.document {
                    let items = self.selection.items();
                    items.iter().enumerate().any(|(i, &index)| {
                        if forward {
                            index != vector.items.len() - items.len() + i
                        } else {
                            index != i
                        }
                    })
                } else {
                    false
                }
            }
            Action::Copy => !self.selection.is_empty(),
            Action::Paste => matches!(
                (&self.clipboard, &self.document),
                (Some(Clipboard::Vector(_)), Document::Vector(_))
                    | (Some(Clipboard::Bitmap(..)), Document::Bitmap(_))
            ),
            Action::Delete => !self.selection.is_empty(),
            Action::Flip(_) => self.ready(),
            Action::Curve(_) => self.anchor.is_some(),
            Action::Convert => self.ready(),
        }
    }

    pub(crate) fn action(&mut self, action: Action) {
        if !self.can(action) {
            return;
        }
        self.commit_text();
        let before = self.document.clone();
        match action {
            Action::Undo | Action::Redo => {
                let (source, dest) = if matches!(action, Action::Undo) {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                if let Some(document) = source.pop() {
                    dest.push(std::mem::replace(&mut self.document, document));
                    self.dirty = true;
                    self.clear_selection();
                    self.anchor = None;
                    if self.document.is_bitmap() && self.mode == Mode::Reshape {
                        self.mode = Mode::Select;
                    }
                    self.invalidate();
                }
                return;
            }
            Action::Copy => match (&self.document, &self.selection) {
                (Document::Vector(vector), Selection::Vector(indices)) => {
                    self.clipboard = Some(Clipboard::Vector(vector.copy(indices)))
                }
                (Document::Bitmap(bitmap), Selection::Bitmap(rect)) => {
                    let pixels = if let Some(floating) = &self.floating {
                        let mut selected = Bitmap::new(self.board);
                        selected.place(&floating.pixels, floating.transform);
                        selected.copy(*rect)
                    } else {
                        bitmap.copy(*rect)
                    };
                    if let Some(settings) = self.addon_settings.as_deref().filter(|settings| settings.enabled("bitmap-copy"))
                        && let Ok(png) = bitmap::png_bytes(&pixels)
                    {
                        settings.copy_selected_bitmap(&png);
                    }
                    self.clipboard = Some(Clipboard::Bitmap(pixels, rect.origin()));
                }
                _ => {}
            },
            Action::Paste => match (&self.clipboard, &mut self.document) {
                (Some(Clipboard::Vector(copy)), Document::Vector(vector)) => {
                    self.selection = Selection::Vector(vector.paste(copy, Vec2::new(10.0, 10.0)));
                }
                (Some(Clipboard::Bitmap(copy, origin)), Document::Bitmap(bitmap)) => {
                    let default = egui::vec2(10.0, 10.0);
                    let offset = self.addon_settings.as_deref().map_or(default, |settings| settings.paste_offset(default));
                    let origin = *origin + Vec2::new(f64::from(offset.x), f64::from(offset.y));
                    let selection = FloatingBitmap::new(bitmap.clone(), copy.clone(), origin);
                    self.selection = Selection::Bitmap(selection.compose(bitmap));
                    self.floating = Some(selection);
                }
                _ => {}
            },
            Action::Delete => {
                match (&mut self.document, &self.selection) {
                    (Document::Vector(vector), Selection::Vector(indices)) => {
                        if let Some((item, index)) = self.anchor {
                            if let Some((path, _)) = vector.anchors(item) {
                                if let Some(next) = geometry::remove_anchor(&path, index) {
                                    vector.replace_path(item, &next);
                                } else {
                                    vector.delete(&[item]);
                                    self.clear_selection();
                                }
                                self.anchor = None;
                            }
                        } else {
                            vector.delete(indices);
                            self.clear_selection();
                        }
                    }
                    (Document::Bitmap(bitmap), Selection::Bitmap(rect)) => {
                        if let Some(selection) = self.floating.take() {
                            *bitmap = selection.base;
                        } else {
                            bitmap.clear(*rect);
                        }
                        self.clear_selection();
                    }
                    _ => {}
                }
                if self.selection.is_empty() {
                    self.anchor = None;
                }
            }
            Action::Flip(horizontal) => {
                if self.selection.is_empty() {
                    self.select_all();
                }
                if let Some(bounds) = self.selection_bounds() {
                    let (x, y) = if horizontal { (-1.0, 1.0) } else { (1.0, -1.0) };
                    self.transform(around(Affine::scale_non_uniform(x, y), bounds.center()));
                }
            }
            Action::Convert => {
                match &self.document {
                    Document::Vector(_) => {
                        let bitmap = self
                            .scene
                            .as_deref()
                            .and_then(|tree| {
                                vector::render(
                                    tree,
                                    self.board.width() as u32,
                                    self.board.height() as u32,
                                    1.0,
                                    0.0,
                                    0.0,
                                )
                            })
                            .map_or_else(|| Bitmap::new(self.board), Bitmap::from_pixmap);
                        self.document = Document::Bitmap(bitmap);
                        if self.mode == Mode::Reshape {
                            self.mode = Mode::Select;
                        }
                    }
                    Document::Bitmap(bitmap) => match bitmap.export() {
                        Ok((url, _, bounds)) => {
                            let mut vector = Vector::new(self.board);
                            if bitmap.bounds().is_some() {
                                vector.items.push(Vector::raster_item(&url, bounds));
                            }
                            self.document = Document::Vector(vector);
                        }
                        Err(error) => self.error = Some(error),
                    },
                }
                self.clear_selection();
                self.anchor = None;
            }
            Action::Group | Action::Ungroup | Action::Order { .. } | Action::Curve(_) => {
                if let Document::Vector(vector) = &mut self.document {
                    let indices = self.selection.items();
                    let selected = match action {
                        Action::Group => vector.group(indices),
                        Action::Ungroup => vector.ungroup(indices),
                        Action::Order { forward, end } => vector.order(indices, forward, end),
                        Action::Curve(curved) => {
                            if let Some((item, index)) = self.anchor
                                && let Some((path, _)) = vector.anchors(item)
                            {
                                vector.replace_path(
                                    item,
                                    &geometry::set_curved(&path, index, curved),
                                );
                            }
                            indices.to_vec()
                        }
                        _ => unreachable!(),
                    };
                    self.selection = Selection::Vector(selected);
                }
            }
        }
        if before != self.document {
            self.invalidate();
            self.record(before);
        }
        self.refresh_styles();
    }

    pub(crate) fn selection_bounds(&self) -> Option<Rect> {
        match &self.selection {
            Selection::None => None,
            Selection::Bitmap(rect) => Some(*rect),
            Selection::Vector(indices) => {
                let tree = self.scene.as_deref()?;
                vector::union_bounds(indices.iter().filter_map(|&i| vector::bounds(tree, i)))
            }
        }
    }

    fn select_all(&mut self) {
        self.floating = None;
        self.selection = match &self.document {
            Document::Vector(vector) => Selection::Vector((0..vector.items.len()).collect()),
            Document::Bitmap(bitmap) => bitmap.bounds().map_or(Selection::None, Selection::Bitmap),
        };
        self.refresh_styles();
    }

    fn transform(&mut self, transform: Affine) {
        match (&mut self.document, &mut self.selection) {
            (Document::Vector(vector), Selection::Vector(indices)) => {
                for &index in indices.iter() {
                    vector.items[index].transform = transform * vector.items[index].transform;
                }
            }
            (Document::Bitmap(bitmap), Selection::Bitmap(rect)) => {
                let selection = self.floating.get_or_insert_with(|| {
                    let pixels = bitmap.copy(*rect);
                    let mut base = bitmap.clone();
                    base.clear(*rect);
                    FloatingBitmap::new(base, pixels, rect.origin())
                });
                selection.transform = transform * selection.transform;
                *rect = selection.compose(bitmap);
            }
            _ => {}
        }
    }

    pub(crate) fn artwork_bounds(&self) -> Option<Rect> {
        match &self.document {
            Document::Vector(vector) => self.scene.as_deref().and_then(|tree| {
                vector::union_bounds(
                    (0..vector.items.len()).filter_map(|index| vector::bounds(tree, index)),
                )
            }),
            Document::Bitmap(bitmap) => bitmap.bounds(),
        }
    }

    pub(crate) fn fit(&mut self, canvas: egui::Rect) {
        if !self.ready() || !std::mem::take(&mut self.fit_next) {
            return;
        }
        self.view.zoom = 0.5;
        let conversion_bounds = self.fit_conversion_bounds.take();
        let height_change = if conversion_bounds.is_some() && self.document.is_bitmap() {
            f64::from(toolbar::FORMAT_ROW_DELTA)
        } else {
            0.0
        };
        let bounds = conversion_bounds.or_else(|| {
            self.artwork_bounds().map(|bounds| {
                if self.document.is_bitmap() {
                    bounds.inflate(25.0, 25.0)
                } else {
                    bounds
                }
            })
        });
        if let Some(bounds) = bounds {
            let ratio = (0.75
                * (bounds.width() / f64::from(canvas.width()))
                    .max(bounds.height() / (f64::from(canvas.height()) - height_change).max(1.0)))
            .clamp(0.125, 1.0);
            if ratio < 1.0 {
                self.view.zoom = 0.5 / ratio;
                self.view.center =
                    bounds.center() + Vec2::new(0.0, height_change / (2.0 * self.view.zoom));
            }
        }
    }

    pub(crate) fn action_bounds(&self, visible: Rect) -> Rect {
        if self.document.is_bitmap() {
            self.board
        } else {
            visible.union(self.board).intersect(workspace(self.board))
        }
    }

    pub(crate) fn hit(&self, point: Point) -> Option<usize> {
        let Document::Vector(vector) = &self.document else {
            return None;
        };
        let tree = self.scene.as_deref()?;
        let tolerance = if self.mode == Mode::Reshape {
            6.25
        } else {
            2.0
        };
        vector::hit(tree, vector.items.len(), point, tolerance / self.view.zoom)
    }

    pub(crate) fn select_hit(&mut self, index: usize, extend: bool) -> bool {
        let mut items = self.selection.items().to_vec();
        if let Ok(at) = items.binary_search(&index) {
            if extend {
                items.remove(at);
                self.selection = Selection::Vector(items);
                self.refresh_styles();
                return false;
            }
        } else if extend {
            items.push(index);
            items.sort_unstable();
            self.selection = Selection::Vector(items);
        } else {
            self.selection = Selection::Vector(vec![index]);
        }
        self.refresh_styles();
        true
    }

    pub(crate) fn begin(&mut self, point: Point, kind: GestureKind) {
        self.gesture = Some(Gesture {
            start: point,
            original: self.document.clone(),
            floating: self.floating.clone(),
            selection: self.selection.clone(),
            restore_selection: None,
            last_modifiers: egui::Modifiers::NONE,
            clone_selection: false,
            kind,
        });
    }

    pub(crate) fn insert_anchor(
        &mut self,
        item: usize,
        path: &kurbo::BezPath,
        index: usize,
        world: Point,
    ) {
        let before = self.document.clone();
        if let Document::Vector(vector) = &mut self.document {
            vector.replace_path(item, path);
        }
        self.anchor = Some((item, index));
        self.invalidate();
        self.record(before);
        self.begin(
            world,
            GestureKind::Anchor {
                item,
                index,
                control: None,
            },
        );
    }

    pub(crate) fn is_editable_text(&self, index: usize) -> bool {
        matches!(
            &self.document,
            Document::Vector(vector)
                if vector
                    .items
                    .get(index)
                    .and_then(|item| item.editable_text())
                    .is_some()
        )
    }

    pub(crate) fn clone_on_drag(&mut self, enabled: bool) {
        if let Some(gesture) = &mut self.gesture {
            gesture.clone_selection = enabled;
        }
    }

    pub(crate) fn update_gesture(
        &mut self,
        point: Point,
        screen: egui::Pos2,
        modifiers: egui::Modifiers,
    ) {
        let Some(mut gesture) = self.gesture.take() else {
            return;
        };
        let delta = point - gesture.start;
        let modifiers_changed = gesture.last_modifiers != modifiers;
        gesture.last_modifiers = modifiers;
        match &mut gesture.kind {
            GestureKind::Pan {
                center,
                screen: start,
            } => {
                let delta = screen - *start;
                self.view.center =
                    *center - Vec2::new(f64::from(delta.x), f64::from(delta.y)) / self.view.zoom;
            }
            GestureKind::Marquee { end, .. } => *end = point,
            GestureKind::Transform {
                handle,
                bounds,
                last,
            } => {
                if point.distance(*last) >= 0.01 || (modifiers_changed && delta.hypot2() > 0.0) {
                    self.document = gesture.original.clone();
                    self.floating = gesture.floating.clone();
                    self.selection = gesture.selection.clone();
                    let transform = match *handle {
                        Handle::Move => {
                            let offset = self.board.center() - bounds.center();
                            let mut movement = if modifiers.shift {
                                snap_angle(delta)
                            } else if (offset - delta).hypot() <= 4.0 / self.view.zoom {
                                offset
                            } else {
                                delta
                            };
                            if self.document.is_bitmap() {
                                movement = Vec2::new(movement.x.round(), movement.y.round());
                            }
                            if gesture.clone_selection {
                                match (&mut self.document, &self.selection) {
                                    (Document::Vector(vector), Selection::Vector(items)) => {
                                        let copied = vector.copy(items);
                                        self.selection =
                                            Selection::Vector(vector.paste(&copied, Vec2::ZERO));
                                    }
                                    (Document::Bitmap(bitmap), Selection::Bitmap(rect)) => {
                                        let pixels = if let Some(floating) = &self.floating {
                                            let mut selected = Bitmap::new(self.board);
                                            selected.place(&floating.pixels, floating.transform);
                                            selected.copy(*rect)
                                        } else {
                                            bitmap.copy(*rect)
                                        };
                                        self.floating = Some(FloatingBitmap::new(
                                            bitmap.clone(),
                                            pixels,
                                            rect.origin(),
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                            Affine::translate(movement)
                        }
                        Handle::Scale { x, y } => self.skew(*bounds, x, y, delta, modifiers).unwrap_or_else(|| {
                            scale(
                                *bounds,
                                x,
                                y,
                                delta,
                                x != 0 && y != 0 && !modifiers.shift,
                                modifiers.alt,
                            )
                        }),
                        Handle::Rotate => {
                            let center = bounds.center();
                            let start = gesture.start - center;
                            let end = point - center;
                            let mut angle = end.atan2() - start.atan2();
                            if modifiers.shift {
                                let step = std::f64::consts::FRAC_PI_4;
                                angle = (angle / step).round() * step;
                            }
                            Affine::rotate_about(angle, center)
                        }
                        Handle::Center => Affine::translate(-delta),
                    };
                    self.transform(transform);
                    self.invalidate();
                    *last = point;
                }
            }
            GestureKind::Anchor {
                item,
                index,
                control,
            } => {
                if let Document::Vector(vector) = &gesture.original
                    && let Some((path, transform)) = vector.anchors(*item)
                    && transform.determinant().abs() > 1e-9
                {
                    let moved = if let Some(control) = control {
                        let point = transform.inverse() * (transform * control.point + delta);
                        geometry::move_control(&path, *index, *control, point, modifiers.alt)
                    } else {
                        let Some(anchor) = path
                            .elements()
                            .get(*index)
                            .copied()
                            .and_then(geometry::endpoint)
                        else {
                            self.gesture = Some(gesture);
                            return;
                        };
                        let movement = if modifiers.shift {
                            snap_angle(delta)
                        } else {
                            delta
                        };
                        let point = transform.inverse() * (transform * anchor + movement);
                        geometry::move_point(&path, *index, point)
                    };
                    self.document = gesture.original.clone();
                    if let Document::Vector(vector) = &mut self.document {
                        vector.replace_path(*item, &moved);
                    }
                    self.invalidate();
                }
            }
            GestureKind::Paint {
                points,
                current,
                constrain,
                centered,
            } => {
                *current = point;
                *constrain = modifiers.shift;
                *centered = modifiers.alt;
                if matches!(self.mode, Mode::Brush | Mode::Eraser)
                    && points.last().is_none_or(|last| last.distance(point) > 0.25)
                {
                    points.push(point);
                }
                self.document = gesture.original.clone();
                self.apply_draw(gesture.start, point, points, *constrain, *centered, false);
            }
        }
        self.gesture = Some(gesture);
    }

    pub(crate) fn set_gesture_selection_restore(&mut self, selection: Selection) {
        if let Some(gesture) = &mut self.gesture {
            gesture.restore_selection = Some(selection);
        }
    }

    pub(crate) fn end_gesture(&mut self) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        match gesture.kind {
            GestureKind::Paint {
                points,
                current,
                constrain,
                centered,
            } => {
                self.document = gesture.original.clone();
                self.apply_draw(gesture.start, current, &points, constrain, centered, true);
            }
            GestureKind::Marquee { end, extend } => {
                let rect = Rect::from_points(gesture.start, end);
                match &self.document {
                    Document::Vector(vector) => {
                        let mut indices = if extend {
                            gesture.selection.items().to_vec()
                        } else {
                            Vec::new()
                        };
                        if let Some(tree) = self.scene.as_deref() {
                            indices.extend((0..vector.items.len()).filter(|&i| {
                                vector::bounds(tree, i).is_some_and(|bounds| {
                                    rect.contains(bounds.origin())
                                        && rect.contains(Point::new(bounds.x1, bounds.y1))
                                })
                            }));
                        }
                        indices.sort_unstable();
                        indices.dedup();
                        self.selection = Selection::Vector(indices);
                    }
                    Document::Bitmap(bitmap) => {
                        self.floating = None;
                        self.selection = bitmap
                            .bounds_in(rect)
                            .map_or(Selection::None, Selection::Bitmap);
                    }
                }
            }
            GestureKind::Transform {
                handle: Handle::Center,
                ..
            } => {
                self.selection = gesture.restore_selection.unwrap_or(gesture.selection);
                self.floating = None;
            }
            _ => {}
        }
        self.record(gesture.original);
        self.refresh_styles();
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(gesture) = self.gesture.take() {
            self.document = gesture.original;
            self.floating = gesture.floating;
            self.selection = gesture.restore_selection.unwrap_or(gesture.selection);
            self.invalidate();
        } else {
            self.clear_selection();
            self.anchor = None;
        }
        if let Some(entry) = self.text.take()
            && let Some((before, font)) = entry.original
        {
            self.document = before;
            self.font = font;
            self.invalidate();
        }
        self.eyedropper = None;
    }

    fn apply_draw(
        &mut self,
        start: Point,
        current: Point,
        points: &[Point],
        constrain: bool,
        centered: bool,
        finished: bool,
    ) {
        let end = if constrain {
            constrained(self.mode, start, current)
        } else {
            current
        };
        let threshold = 6.0 / self.view.zoom;
        let (start, end) = if self.mode == Mode::Line
            && let Document::Vector(vector) = &self.document
        {
            let start = vector.snap_endpoint(start, threshold).unwrap_or(start);
            let end = vector.snap_endpoint(end, threshold).unwrap_or(end);
            (start, end)
        } else if centered && matches!(self.mode, Mode::Oval | Mode::Rectangle) {
            let half = (end - start) / 2.0;
            (start - half, start + half)
        } else {
            (start, end)
        };
        let item = match &mut self.document {
            Document::Vector(vector) => {
                let path = match self.mode {
                    Mode::Brush => geometry::brush(points, self.vector_brush),
                    Mode::Eraser => {
                        if finished
                            && let Some(next_sel) = vector.erase(
                                &geometry::brush(points, self.vector_eraser),
                                self.selection.items(),
                            )
                        {
                            self.selection = if next_sel.is_empty() {
                                Selection::None
                            } else {
                                Selection::Vector(next_sel)
                            };
                        }
                        self.invalidate();
                        return;
                    }
                    Mode::Line => geometry::line(start, end),
                    Mode::Oval => geometry::ellipse(start, end),
                    Mode::Rectangle => geometry::rectangle(start, end),
                    _ => return,
                };
                if (matches!(self.mode, Mode::Oval | Mode::Rectangle)
                    && path.bounding_box().area() < 0.01)
                    || (self.mode == Mode::Line && start.distance(end) < 0.01)
                {
                    self.invalidate();
                    return;
                }
                let mut node = Element::path(&path);
                let fill = if self.mode == Mode::Line {
                    "none".to_owned()
                } else {
                    vector.paint(self.fill)
                };
                node.set("fill", fill);
                if self.mode != Mode::Brush && self.stroke_width > 0.0 {
                    node.set("stroke", vector.paint(self.stroke));
                    node.set("stroke-width", self.stroke_width.to_string());
                    node.set("stroke-linejoin", "round");
                    node.set("stroke-linecap", "round");
                }
                let index = vector.items.len();
                vector.items.push(Item::new(node));
                Some(index)
            }
            Document::Bitmap(bitmap) => {
                match self.mode {
                    Mode::Brush => {
                        bitmap.brush(points, self.bitmap_brush, self.fill.colors[0], false)
                    }
                    Mode::Eraser => bitmap.brush(points, self.bitmap_eraser, None, true),
                    Mode::Line => {
                        bitmap.brush(&[start, end], self.bitmap_brush, self.fill.colors[0], false)
                    }
                    Mode::Oval | Mode::Rectangle => bitmap.shape(
                        Rect::from_points(start, end),
                        self.mode == Mode::Oval,
                        self.filled,
                        self.bitmap_brush,
                        self.fill,
                    ),
                    _ => {}
                }
                None
            }
        };
        if finished
            && matches!(self.mode, Mode::Oval | Mode::Rectangle | Mode::Line)
            && let Some(index) = item
        {
            self.selection = Selection::Vector(vec![index]);
        }
        self.invalidate();
    }

    pub(crate) fn fill_at(&mut self, point: Point, global: bool) {
        let before = self.document.clone();
        let hit = self.hit(point);
        match &mut self.document {
            Document::Vector(vector) => {
                vector.fill_at(point, self.fill, 2.0 / self.view.zoom, hit);
            }
            Document::Bitmap(bitmap) => bitmap.fill(point, self.fill, global),
        }
        if before != self.document {
            self.invalidate();
            self.record(before);
        }
    }

    pub(crate) fn open_text_item(&mut self, index: usize) -> bool {
        let existing = match &self.document {
            Document::Vector(vector) => vector
                .items
                .get(index)
                .and_then(|item| item.editable_text()),
            Document::Bitmap(_) => None,
        };
        let Some((point, text, family, size)) = existing else {
            return false;
        };
        self.selection = Selection::Vector(vec![index]);
        self.refresh_styles();
        self.font.clone_from(&family);
        self.text = Some(TextEntry {
            point,
            text,
            focus: true,
            size,
            item: Some(index),
            original: Some((self.document.clone(), family)),
        });
        true
    }

    pub(crate) fn begin_text(&mut self, point: Point) {
        let was_editing = self.text.is_some();
        self.commit_text();
        let existing = match (&self.document, self.scene.as_deref()) {
            (Document::Vector(vector), Some(tree)) => vector
                .items
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, item)| {
                    vector::bounds(tree, index)
                        .filter(|bounds| {
                            bounds
                                .inflate(2.0 / self.view.zoom, 2.0 / self.view.zoom)
                                .contains(point)
                        })
                        .and_then(|_| item.editable_text())
                        .map(|_| index)
                }),
            _ => None,
        };
        if let Some(index) = existing {
            self.open_text_item(index);
        } else if !was_editing {
            self.clear_selection();
            self.text = Some(TextEntry {
                point,
                text: String::new(),
                focus: true,
                size: 40.0,
                item: None,
                original: None,
            });
        }
    }

    pub(crate) fn preview_text(&mut self) {
        if let Some(entry) = &self.text
            && let Some(index) = entry.item
            && let Document::Vector(vector) = &mut self.document
            && let Some(item) = vector.items.get_mut(index)
        {
            let font_changed = item
                .editable_text()
                .is_some_and(|(_, _, family, _)| family != self.font);
            item.replace_text(&entry.text, font_changed.then_some(self.font.as_str()));
            self.invalidate();
        }
    }

    pub(crate) fn commit_text(&mut self) {
        let Some(entry) = self.text.take() else {
            return;
        };
        if let Some((before, _)) = entry.original {
            if entry.text.trim().is_empty()
                && let Document::Vector(vector) = &mut self.document
                && let Some(index) = entry.item
            {
                vector.items.remove(index);
                self.clear_selection();
                self.invalidate();
            }
            self.record(before);
            return;
        }
        if entry.text.trim().is_empty() {
            return;
        }
        let before = self.document.clone();
        let node = Element::text(entry.point, &entry.text, &self.font);
        match &mut self.document {
            Document::Vector(vector) => {
                let mut node = node;
                node.set("fill", vector.paint(self.fill));
                vector.items.push(Item::new(node));
                self.selection = Selection::Vector(vec![vector.items.len() - 1]);
            }
            Document::Bitmap(bitmap) => {
                let mut layer = Vector::new(self.board);
                let mut node = node;
                node.set("fill", layer.paint(self.fill));
                layer.items.push(Item::new(node));
                if let Some(pixmap) =
                    layer
                        .tree_with_fonts(&self.project_fonts)
                        .ok()
                        .and_then(|tree| {
                            vector::render(
                                &tree,
                                self.board.width() as u32,
                                self.board.height() as u32,
                                1.0,
                                0.0,
                                0.0,
                            )
                        })
                {
                    bitmap.place(Bitmap::from_pixmap(pixmap).pixels(), Affine::IDENTITY);
                }
            }
        }
        self.invalidate();
        self.record(before);
    }

    pub(crate) fn color_at(&self, point: Point) -> Option<Color32> {
        match &self.document {
            Document::Bitmap(bitmap) => bitmap.pixel(point),
            Document::Vector(_) => self.scene.as_deref().and_then(|tree| {
                let scale = (self.view.zoom * 3.0) as f32;
                let pixmap = vector::render(
                    tree,
                    1,
                    1,
                    scale,
                    0.5 - point.x as f32 * scale,
                    0.5 - point.y as f32 * scale,
                )?;
                let color = pixmap.pixel(0, 0)?.demultiply();
                Some(Color32::from_rgba_unmultiplied(
                    color.red(),
                    color.green(),
                    color.blue(),
                    color.alpha(),
                ))
            }),
        }
    }

    pub(crate) fn sample(&mut self, point: Point) {
        let Some((field, stop)) = self.eyedropper.take() else {
            return;
        };
        if let Some(color) = self.color_at(point) {
            self.apply_sample(field, stop, color);
        }
    }

    fn apply_sample(&mut self, field: ColorField, stop: usize, color: Color32) {
        let mut paint = match field {
            ColorField::Fill => self.fill,
            ColorField::Stroke => self.stroke,
        };
        paint.colors[stop] = (color.a() > 0).then_some(color);
        self.style(field, paint);
    }

    fn skew(&self, bounds: Rect, x: i8, y: i8, delta: Vec2, modifiers: egui::Modifiers) -> Option<Affine> {
        if self.document.is_bitmap() || x != 0 && y != 0 || !(modifiers.ctrl || modifiers.mac_cmd) {
            return None;
        }
        let area = egui::Rect::from_min_max(egui::pos2(bounds.x0 as f32, bounds.y0 as f32), egui::pos2(bounds.x1 as f32, bounds.y1 as f32));
        let handle = area.center() + egui::vec2(area.width() * f32::from(x), area.height() * f32::from(y)) / 2.0;
        let (pivot, shear) = self.addon_settings.as_deref()?.paint_shear(area, handle, egui::vec2(delta.x as f32, delta.y as f32), modifiers.alt)?;
        Some(Affine::new([1.0, f64::from(shear.y), f64::from(shear.x), 1.0,
            -f64::from(shear.x * pivot.y), -f64::from(shear.y * pivot.x)]))
    }

    pub(crate) fn keys(&mut self, ui: &mut Ui, visible: Rect) {
        use egui::{Key, Modifiers};
        if self.input_blocked || ui.ctx().text_edit_focused() || self.text.is_some() {
            return;
        }
        let mut action = None;
        let mut delta = Vec2::ZERO;
        ui.input_mut(|input| {
            let cmd = Modifiers::COMMAND;
            let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
            if input.consume_key(cmd_shift, Key::Z) || input.consume_key(cmd, Key::Y) {
                action = Some(Action::Redo);
            } else if input.consume_key(cmd, Key::Z) {
                action = Some(Action::Undo);
            }
            if input.consume_key(cmd, Key::C) {
                action = Some(Action::Copy);
            }
            if input.consume_key(cmd, Key::V) {
                action = Some(Action::Paste);
            }
            if input.consume_key(cmd_shift, Key::G) {
                action = Some(Action::Ungroup);
            } else if input.consume_key(cmd, Key::G) {
                action = Some(Action::Group);
            }
            if input.consume_key(cmd, Key::A) {
                if self.mode != Mode::Reshape {
                    self.set_mode(Mode::Select);
                }
                self.select_all();
            }
            if input.consume_key(cmd, Key::X) {
                self.action(Action::Copy);
                action = Some(Action::Delete);
            }
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                self.cancel();
            }
            if input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace)
            {
                action = Some(Action::Delete);
            }
            for (key, mode) in [
                (Key::S, Mode::Select),
                (Key::A, Mode::Reshape),
                (Key::B, Mode::Brush),
                (Key::E, Mode::Eraser),
                (Key::F, Mode::Fill),
                (Key::T, Mode::Text),
                (Key::L, Mode::Line),
                (Key::C, Mode::Oval),
                (Key::R, Mode::Rectangle),
            ] {
                if (mode != Mode::Reshape || !self.document.is_bitmap())
                    && (input.consume_key(Modifiers::NONE, key)
                        || input.consume_key(Modifiers::SHIFT, key))
                {
                    self.set_mode(mode);
                }
            }
            for (key, direction) in [
                (Key::ArrowUp, Vec2::new(0.0, -1.0)),
                (Key::ArrowDown, Vec2::new(0.0, 1.0)),
                (Key::ArrowLeft, Vec2::new(-1.0, 0.0)),
                (Key::ArrowRight, Vec2::new(1.0, 0.0)),
            ] {
                if input.consume_key(Modifiers::SHIFT, key) {
                    delta += direction * 15.0 / self.view.zoom;
                } else if input.consume_key(Modifiers::NONE, key) {
                    delta += direction / self.view.zoom;
                }
            }
        });
        if let Some(action) = action {
            self.action(action);
        }
        if delta != Vec2::ZERO
            && let Some(selection) = self.selection_bounds()
        {
            let bounds = self.action_bounds(visible);
            let limit = |movement: f64, low: f64, high: f64| {
                if movement == 0.0 {
                    0.0
                } else {
                    movement.clamp(low.min(high), high.max(low))
                }
            };
            let delta = Vec2::new(
                limit(
                    delta.x,
                    bounds.x0 - selection.x1 + 1.0,
                    bounds.x1 - selection.x0 - 1.0,
                ),
                limit(
                    delta.y,
                    bounds.y0 - selection.y1 + 1.0,
                    bounds.y1 - selection.y0 - 1.0,
                ),
            );
            let before = self.document.clone();
            if self.mode == Mode::Reshape
                && let Some((item, index)) = self.anchor
                && let Document::Vector(vector) = &mut self.document
                && let Some((path, transform)) = vector.anchors(item)
                && transform.determinant().abs() > 1e-9
                && let Some(point) = path
                    .elements()
                    .get(index)
                    .copied()
                    .and_then(geometry::endpoint)
            {
                let point = transform.inverse() * (transform * point + delta);
                vector.replace_path(item, &geometry::move_point(&path, index, point));
            } else {
                self.transform(Affine::translate(delta));
            }
            self.invalidate();
            self.record(before);
        }
    }

    pub(crate) fn select_for_center(&mut self) {
        self.floating = None;
        self.selection = match &self.document {
            Document::Vector(vector) => Selection::Vector((0..vector.items.len()).collect()),
            Document::Bitmap(_) => Selection::Bitmap(self.board),
        };
    }
}

fn raw(runtime: &mut dyn Runtime, method: &str, args: serde_json::Value) {
    runtime.send(Command::Raw {
        method: method.into(),
        args_json: args.to_string(),
    });
}

fn scale(bounds: Rect, x: i8, y: i8, delta: Vec2, constrain: bool, centered: bool) -> Affine {
    let anchor = if centered {
        bounds.center()
    } else {
        Point::new(
            if x > 0 {
                bounds.x0
            } else if x < 0 {
                bounds.x1
            } else {
                bounds.center().x
            },
            if y > 0 {
                bounds.y0
            } else if y < 0 {
                bounds.y1
            } else {
                bounds.center().y
            },
        )
    };
    let delta = delta * if centered { 2.0 } else { 1.0 };
    let mut sx = 1.0 + f64::from(x) * delta.x / bounds.width().max(1.0);
    let mut sy = 1.0 + f64::from(y) * delta.y / bounds.height().max(1.0);
    if constrain {
        let factor = sx.abs().max(sy.abs());
        sx = factor.copysign(sx);
        sy = factor.copysign(sy);
    }
    let clamp = |value: f64| {
        if value.abs() < 0.0001 {
            0.0001_f64.copysign(value)
        } else {
            value
        }
    };
    around(Affine::scale_non_uniform(clamp(sx), clamp(sy)), anchor)
}

fn constrained(mode: Mode, start: Point, end: Point) -> Point {
    let delta = end - start;
    if mode == Mode::Line {
        start + snap_angle(delta)
    } else if matches!(mode, Mode::Oval | Mode::Rectangle) {
        let size = delta.x.abs().max(delta.y.abs());
        start + Vec2::new(size.copysign(delta.x), size.copysign(delta.y))
    } else {
        end
    }
}

fn snap_angle(delta: Vec2) -> Vec2 {
    let step = std::f64::consts::FRAC_PI_4;
    let angle = (delta.atan2() / step).round() * step;
    let direction = Vec2::from_angle(angle);
    direction * delta.dot(direction)
}

fn around(transform: Affine, origin: Point) -> Affine {
    Affine::translate(origin.to_vec2()) * transform * Affine::translate(-origin.to_vec2())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};

    #[derive(Default)]
    struct TestRuntime(Vec<Command>);

    impl Runtime for TestRuntime {
        fn send(&mut self, command: Command) {
            self.0.push(command);
        }
        fn poll(&mut self) -> Vec<Event> {
            Vec::new()
        }
        fn set_stage_rect(&mut self, _: Option<[f32; 4]>) {}
    }

    #[test]
    fn live_fill_change_survives_subsequent_typing_during_text_edit() {
        let original = Element::text(Point::new(100.0, 100.0), "Hi", "Sans Serif");
        let mut vector = Vector::default();
        vector.items.push(Item::new(original));
        let mut editor = Editor {
            document: Document::Vector(vector),
            ..Default::default()
        };
        editor.invalidate();
        assert!(editor.open_text_item(0));
        editor.style(ColorField::Fill, Paint::solid(Some(Color32::RED)));
        editor.text.as_mut().unwrap().text = "Hello".into();
        editor.preview_text();
        editor.commit_text();
        let style = vector::selection_style(editor.scene.as_deref().unwrap(), &[0]).unwrap();
        assert_eq!(style.fill, Some(Paint::solid(Some(Color32::RED))));
    }

    #[test]
    fn font_preview_cancel_restores_original_font_and_document() {
        let original = Element::text(Point::new(100.0, 100.0), "Test", "Sans Serif");
        let mut vector = Vector::default();
        vector.items.push(Item::new(original));
        let mut editor = Editor {
            document: Document::Vector(vector),
            selection: Selection::Vector(vec![0]),
            ..Default::default()
        };
        editor.invalidate();
        editor.preview_font("Marker");
        assert_eq!(editor.font, "Marker");
        editor.cancel_font_preview();
        assert_eq!(editor.font, "Sans Serif");
        let Document::Vector(vector) = &editor.document else {
            panic!("Vector costume expected");
        };
        assert_eq!(vector.items[0].editable_text().unwrap().2, "Sans Serif");
    }

    #[test]
    fn switching_to_text_mode_with_selected_text_starts_editing() {
        let original = Element::text(Point::new(100.0, 100.0), "Editable", "Serif");
        let mut vector = Vector::default();
        vector.items.push(Item::new(original));
        let mut editor = Editor {
            document: Document::Vector(vector),
            selection: Selection::Vector(vec![0]),
            mode: Mode::Select,
            ..Default::default()
        };
        editor.invalidate();
        editor.set_mode(Mode::Text);
        assert!(editor.text.is_some());
        assert_eq!(editor.text.as_ref().unwrap().text, "Editable");
        assert_eq!(editor.font, "Serif");
    }

    #[test]
    fn edits_existing_vector_text_and_undo_restores_the_original_item() {
        let original = Element::text(Point::new(100.0, 100.0), "Original", "Serif");
        let mut vector = Vector::default();
        let mut item = Item::new(original);
        item.transform = Affine::translate((25.0, 10.0));
        let transform = item.transform;
        vector.items.push(item);
        let mut editor = Editor {
            document: Document::Vector(vector),
            ..Default::default()
        };
        editor.invalidate();

        let bounds = vector::bounds(editor.scene.as_deref().unwrap(), 0).unwrap();
        editor.begin_text(bounds.center());
        assert_eq!(editor.text.as_ref().unwrap().text, "Original");
        editor.text.as_mut().unwrap().text = "Edited\ntext".into();
        editor.preview_text();
        editor.commit_text();

        let Document::Vector(vector) = &editor.document else {
            panic!("Vector costume expected");
        };
        assert_eq!(vector.items.len(), 1);
        assert_eq!(vector.items[0].transform, transform);
        assert_eq!(vector.items[0].editable_text().unwrap().1, "Edited\ntext");
        editor.action(Action::Undo);
        let Document::Vector(vector) = &editor.document else {
            panic!("Vector costume expected");
        };
        assert_eq!(vector.items[0].editable_text().unwrap().1, "Original");
    }

    #[test]
    fn resizing_the_artboard_preserves_costume_coordinates_and_rotation_center() {
        let board = Rect::new(0.0, 0.0, 1280.0, 960.0);
        let mut bitmap = Bitmap::default();
        bitmap.brush(
            &[ARTBOARD.center() + Vec2::new(20.0, -5.0)],
            3.0,
            Some(Color32::RED),
            false,
        );
        let (png, center, _) = bitmap.export().unwrap();
        let mut editor = Editor {
            document: Document::Bitmap(bitmap),
            ..Default::default()
        };

        editor.resize_board(board);
        let Document::Bitmap(bitmap) = editor.document else {
            panic!("Bitmap costume expected");
        };
        let (resized_png, resized_center, _) = bitmap.export().unwrap();
        assert_eq!(png, resized_png);
        assert_eq!(center, resized_center);
        assert_eq!(bitmap.board(), board);
    }

    #[test]
    fn moving_a_bitmap_selection_twice_restores_pixels_it_passed_over() {
        let mut bitmap = Bitmap::default();
        bitmap.brush(&[(20.0, 20.0).into()], 1.0, Some(Color32::RED), false);
        bitmap.brush(&[(30.0, 20.0).into()], 1.0, Some(Color32::BLUE), false);
        let mut editor = Editor {
            document: Document::Bitmap(bitmap),
            ..Editor::default()
        };
        editor.selection = Selection::Bitmap(Rect::new(20.0, 20.0, 21.0, 21.0));
        editor.transform(Affine::translate((10.0, 0.0)));
        editor.transform(Affine::translate((10.0, 0.0)));
        let Document::Bitmap(bitmap) = &editor.document else {
            unreachable!()
        };
        assert_eq!(bitmap.pixel((30.0, 20.0).into()), Some(Color32::BLUE));
        assert_eq!(bitmap.pixel((40.0, 20.0).into()), Some(Color32::RED));
    }

    #[test]
    fn draws_the_empty_editor_at_the_reference_viewport() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let mut state = AppState::default();
        let mut runtime = TestRuntime::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            editor.show(ui, &mut state, &mut runtime, &Theme::default());
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn requests_selected_asset_and_saves_edits_to_its_target() {
        let mut editor = Editor::default();
        let mut runtime = TestRuntime::default();
        let mut meta = Costume {
            asset_id: "current".into(),
            name: "costume1".into(),
            data_format: "svg".into(),
            rotation_center_x: 8.0,
            rotation_center_y: 8.0,
            ..Default::default()
        };
        editor.sync(Some(("sprite", 2, &meta)), &mut runtime);
        assert!(
            matches!(&runtime.0[0], Command::GetCostumeAsset { target, index: 2 } if target == "sprite")
        );
        let source =
            r#"<svg width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#;
        let data_url = format!("data:image/svg+xml;base64,{}", STANDARD.encode(source));
        editor.on_event(&Event::CostumeAsset {
            target: "sprite".into(),
            index: 2,
            asset_id: "stale".into(),
            data_url: data_url.clone(),
        });
        editor.sync(Some(("sprite", 2, &meta)), &mut runtime);
        assert!(!editor.ready());
        editor.on_event(&Event::CostumeAsset {
            target: "sprite".into(),
            index: 2,
            asset_id: "current".into(),
            data_url,
        });
        editor.sync(Some(("sprite", 2, &meta)), &mut runtime);
        assert!(editor.ready());

        editor.set_mode(Mode::Rectangle);
        editor.begin(
            (500.0, 380.0).into(),
            GestureKind::Paint {
                points: vec![(500.0, 380.0).into()],
                current: (520.0, 400.0).into(),
                constrain: false,
                centered: false,
            },
        );
        editor.end_gesture();
        editor.flush(&mut runtime);
        let Command::Raw { method, args_json } = &runtime.0[1] else {
            panic!("missing SVG update")
        };
        assert_eq!(method, "updateSvg");
        let args: serde_json::Value = serde_json::from_str(args_json).unwrap();
        assert_eq!(args[0], 2);
        assert_eq!(args[4], "sprite");
        assert!(args[1].as_str().unwrap().contains("<path"));

        meta.asset_id = "edited".into();
        meta.rotation_center_x = args[2].as_f64().unwrap();
        meta.rotation_center_y = args[3].as_f64().unwrap();
        editor.on_event(&Event::TargetsUpdate {
            targets: vec![rw_core::Target {
                id: "sprite".into(),
                costumes: vec![Costume::default(), Costume::default(), meta.clone()],
                ..Default::default()
            }],
            editing_target: Some("sprite".into()),
        });
        editor.sync(Some(("sprite", 2, &meta)), &mut runtime);
        assert_eq!(runtime.0.len(), 2);
        assert!(editor.can(Action::Undo));
    }

    #[test]
    fn switching_to_text_mode_with_empty_selection_does_not_panic() {
        let mut editor = Editor::default();
        editor.set_mode(Mode::Text);
        assert!(editor.mode == Mode::Text);
        assert!(editor.text.is_none());
    }
}
