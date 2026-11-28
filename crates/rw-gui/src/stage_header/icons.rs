//! scratch-gui の SVG アイコンを読み込み、TurboWarp の `tw-recolor` と CSS の
//! `filter: grayscale(100%)` に相当する色変換をして描く。
//!
//! アセットは `assets/gui/` のマスター（scratch-gui の `#855cd6` = looks-secondary）を
//! そのまま埋め込み、アクセント色やグレーは描画時に SVG の色コードを書き換えて作る。

use egui::{Color32, Rect, Ui, vec2};

/// 使用するアイコン。パスは `assets/gui/` からの相対パス。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Code,
    Costumes,
    Sounds,
    SmallStage,
    LargeStage,
    FullStage,
    HideStage,
    Fullscreen,
    Unfullscreen,
    Settings,
    GreenFlag,
    StopAll,
    Turbo,
    Extensions,
}

impl Icon {
    fn name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Costumes => "costumes",
            Self::Sounds => "sounds",
            Self::SmallStage => "small-stage",
            Self::LargeStage => "large-stage",
            Self::FullStage => "full-stage",
            Self::HideStage => "hide-stage",
            Self::Fullscreen => "fullscreen",
            Self::Unfullscreen => "unfullscreen",
            Self::Settings => "settings",
            Self::GreenFlag => "green-flag",
            Self::StopAll => "stop-all",
            Self::Turbo => "turbo",
            Self::Extensions => "extensions",
        }
    }

    fn bytes(self) -> &'static [u8] {
        macro_rules! asset {
            ($path:literal) => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/gui/",
                    $path
                ))
            };
        }
        match self {
            Self::Code => asset!("components/gui/icon--code.svg"),
            Self::Costumes => asset!("components/gui/icon--costumes.svg"),
            Self::Sounds => asset!("components/gui/icon--sounds.svg"),
            Self::SmallStage => asset!("components/stage-header/icon--small-stage.svg"),
            Self::LargeStage => asset!("components/stage-header/icon--large-stage.svg"),
            Self::FullStage => asset!("components/stage-header/icon--full-stage.svg"),
            Self::HideStage => include_bytes!("../../../rw-addons/assets/stage/hide-stage.svg"),
            Self::Fullscreen => asset!("components/stage-header/icon--fullscreen.svg"),
            Self::Unfullscreen => asset!("components/stage-header/icon--unfullscreen.svg"),
            Self::Settings => asset!("components/stage-header/icon--settings.svg"),
            Self::GreenFlag => asset!("components/green-flag/icon--green-flag.svg"),
            Self::StopAll => asset!("components/stop-all/icon--stop-all.svg"),
            Self::Turbo => asset!("components/turbo-mode/icon--turbo.svg"),
            Self::Extensions => asset!("components/gui/icon--extensions.svg"),
        }
    }
}

/// アイコンに適用する CSS フィルタ相当の処理。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// 元の色のまま（`filter: none`）
    None,
    /// scratch-gui の looks-secondary（`#855cd6`）だけをアクセント色に置き換える（tw-recolor）
    Accent,
    /// `tw-recolor` 後に Rec.709 `grayscale(100%)` を適用する（非選択タブ用 `gui.css:139`）。
    Gray,
    /// `tw-recolor` 後に `$filter-icon-gray`（Light: `grayscale(100%)` / Dark: `grayscale(100%) brightness(1.7)`）を適用する。
    IconGray { dark: bool },
}

fn hex_color(color: Color32) -> String {
    format!("{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// SVG 中の `#rrggbb` を `map` で置き換える。
fn map_hex_colors(svg: &str, mut map: impl FnMut(u8, u8, u8) -> Option<(u8, u8, u8)>) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(pos) = rest.find('#') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let hex = tail.get(1..7);
        let replaced = hex.and_then(|h| {
            if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let v = u32::from_str_radix(h, 16).ok()?;
            let (r, g, b) = ((v >> 16) as u8, (v >> 8) as u8, v as u8);
            let (nr, ng, nb) = map(r, g, b)?;
            Some(format!("#{nr:02x}{ng:02x}{nb:02x}"))
        });
        match replaced {
            Some(color) => {
                out.push_str(&color);
                rest = &tail[7..];
            }
            None => {
                out.push('#');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Default looks-secondary hex color replaced by `tw-recolor` (`#855cd6`).
// scratch-gui lib/themes/gui/light.js:28 (looks-secondary: hsla(260, 60%, 60%, 1) = #855CD6)
const RECOLOR_SOURCE_RGB: (u8, u8, u8) = (0x85, 0x5c, 0xd6);
/// Dark-mode brightness boost for `$filter-icon-gray` (`grayscale(100%) brightness(1.7)`).
// scratch-gui lib/themes/gui/dark.js:43
const DARK_ICON_GRAY_BRIGHTNESS: f32 = 1.7;

fn recolor_accent(r: u8, g: u8, b: u8, accent: Color32) -> Color32 {
    // scratch-gui lib/tw-recolor replaces looks-secondary (#855cd6) with the active accent.
    if (r, g, b) == RECOLOR_SOURCE_RGB {
        accent
    } else {
        Color32::from_rgb(r, g, b)
    }
}

fn transform(icon: Icon, filter: Filter, accent: Color32) -> String {
    let svg = core::str::from_utf8(icon.bytes()).unwrap_or_default();
    match filter {
        Filter::None => svg.to_owned(),
        Filter::Accent => map_hex_colors(svg, |r, g, b| {
            if (r, g, b) == RECOLOR_SOURCE_RGB {
                Some((accent.r(), accent.g(), accent.b()))
            } else {
                None
            }
        }),
        Filter::Gray => map_hex_colors(svg, |r, g, b| {
            let base = recolor_accent(r, g, b, accent);
            // scratch-gui components/gui/gui.css:139 (filter: grayscale(100%))
            let gray = rw_theme::Theme::css_grayscale(base);
            Some((gray.r(), gray.g(), gray.b()))
        }),
        Filter::IconGray { dark } => map_hex_colors(svg, |r, g, b| {
            let base = recolor_accent(r, g, b, accent);
            let gray = if dark {
                // scratch-gui lib/themes/gui/dark.js:43 (grayscale(100%) brightness(1.7))
                let [br, bg, bb, _] = base.to_srgba_unmultiplied();
                let l = (0.2126 * f32::from(br) + 0.7152 * f32::from(bg) + 0.0722 * f32::from(bb))
                    * DARK_ICON_GRAY_BRIGHTNESS;
                let v = l.round().clamp(0.0, 255.0) as u8;
                Color32::from_rgb(v, v, v)
            } else {
                // scratch-gui lib/themes/gui/light.js:85 (grayscale(100%))
                rw_theme::Theme::css_grayscale(base)
            };
            Some((gray.r(), gray.g(), gray.b()))
        }),
    }
}

fn source(icon: Icon, filter: Filter, accent: Color32) -> egui::ImageSource<'static> {
    let svg = transform(icon, filter, accent);
    let mode = match filter {
        Filter::None => "none".to_owned(),
        Filter::Accent => hex_color(accent),
        Filter::Gray => format!("gray-{}", hex_color(accent)),
        Filter::IconGray { dark } => {
            format!(
                "icon-gray-{}-{}",
                hex_color(accent),
                if dark { "dark" } else { "light" }
            )
        }
    };
    egui::ImageSource::Bytes {
        uri: format!("bytes://icon/{}-{mode}.svg", icon.name()).into(),
        bytes: egui::load::Bytes::Shared(svg.into_bytes().into()),
    }
}

/// SVG の `viewBox` の縦横比（幅 / 高さ）。
fn aspect(icon: Icon) -> f32 {
    match icon {
        // assets/gui/components/green-flag/icon--green-flag.svg:1 (viewBox="0 0 16.63 17.5")
        Icon::GreenFlag => 16.63 / 17.5,
        // ほかは正方形の viewBox (20×20, 14×14, 16×16, 48×48, 28×28)。
        _ => 1.0,
    }
}

/// SVG の既定 `preserveAspectRatio="xMidYMid meet"` と同じく、縦横比を保ったまま
/// `rect` の中央に収まる矩形を返す。
///
/// ブラウザは `<img>` の箱と viewBox の縦横比が違うとき、内容を引き伸ばさず
/// レターボックスして中央に置く。`.green-flag` の内容ボックスは 20×20 だが
/// `icon--green-flag.svg` の viewBox は 16.63×17.5 なので 19.0057×20 になり、
/// egui の `Image::paint_at`（`maintain_aspect_ratio: false`）の引き伸ばしと差が出る。
// scratch-gui components/green-flag/green-flag.css:3-9
pub fn contain(icon: Icon, rect: Rect) -> Rect {
    let a = aspect(icon);
    let size = if rect.width() / rect.height() > a {
        vec2(rect.height() * a, rect.height())
    } else {
        vec2(rect.width(), rect.width() / a)
    };
    Rect::from_center_size(rect.center(), size)
}

/// `rect` にアイコンを描く。
pub fn paint(ui: &Ui, icon: Icon, filter: Filter, accent: Color32, rect: Rect) {
    egui::Image::new(source(icon, filter, accent)).paint_at(ui, contain(icon, rect));
}

/// `rect` にアイコンを左右反転して描く（`[dir="rtl"] ... { transform: scaleX(-1) }`）。
pub fn paint_flipped(ui: &Ui, icon: Icon, filter: Filter, accent: Color32, rect: Rect) {
    paint_image_flipped(ui, egui::Image::new(source(icon, filter, accent)), rect, Color32::WHITE);
}

/// 任意の `egui::Image` を左右反転して `rect` に描く。
pub fn paint_image_flipped(ui: &Ui, image: egui::Image<'_>, rect: Rect, tint: Color32) {
    if let Ok(egui::load::TexturePoll::Ready { texture }) = image.load_for_size(ui.ctx(), rect.size()) {
        let mut mesh = egui::epaint::Mesh::with_texture(texture.id);
        let tl = egui::epaint::Vertex {
            pos: rect.left_top(),
            uv: egui::pos2(1.0, 0.0),
            color: tint,
        };
        let tr = egui::epaint::Vertex {
            pos: rect.right_top(),
            uv: egui::pos2(0.0, 0.0),
            color: tint,
        };
        let br = egui::epaint::Vertex {
            pos: rect.right_bottom(),
            uv: egui::pos2(0.0, 1.0),
            color: tint,
        };
        let bl = egui::epaint::Vertex {
            pos: rect.left_bottom(),
            uv: egui::pos2(1.0, 1.0),
            color: tint,
        };
        mesh.vertices = vec![tl, tr, br, bl];
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        ui.painter().add(egui::Shape::mesh(mesh));
    }
}

/// `rect` にアイコンを不透明度 `tint` で描く（CSS の `opacity` 相当）。
pub fn paint_tinted(
    ui: &Ui,
    icon: Icon,
    filter: Filter,
    accent: Color32,
    rect: Rect,
    tint: Color32,
) {
    egui::Image::new(source(icon, filter, accent))
        .tint(tint)
        .paint_at(ui, rect);
}
