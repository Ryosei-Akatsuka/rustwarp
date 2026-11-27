use base64::{Engine as _, engine::general_purpose::STANDARD};
use resvg::usvg;
use rw_core::CostumeFont;
use std::sync::{Arc, OnceLock};

pub(crate) const FAMILIES: [&str; 7] = [
    "Sans Serif",
    "Serif",
    "Handwriting",
    "Marker",
    "Curly",
    "Pixel",
    "Scratch",
];

pub(crate) const CHINESE: &str = r#""Microsoft YaHei", "微软雅黑", STXihei, "华文细黑""#;
pub(crate) const JAPANESE: &str = r#""ヒラギノ角ゴ Pro W3", "Hiragino Kaku Gothic Pro", Osaka, "メイリオ", Meiryo, "ＭＳ Ｐゴシック", "MS PGothic""#;
pub(crate) const KOREAN: &str = "Malgun Gothic";

pub(crate) const CJK_FAMILIES: [(&str, &str); 3] = [
    ("中文", CHINESE),
    ("日本語", JAPANESE),
    ("한국어", KOREAN),
];

pub(crate) fn is_builtin(family: &str) -> bool {
    FAMILIES.contains(&family) || CJK_FAMILIES.iter().any(|&(_, f)| f == family)
}

pub(crate) fn display_name<'a>(family: &'a str, project: &'a ProjectFonts) -> &'a str {
    if family == "Scratch" {
        return "Mopeds";
    }
    if let Some(&(label, _)) = CJK_FAMILIES.iter().find(|&&(_, f)| f == family) {
        return label;
    }
    if let Some((name, _)) = project.options.iter().find(|(_, f)| f == family) {
        return name;
    }
    family
}

fn primary_family_name(family: &str) -> &str {
    family
        .split(',')
        .next()
        .unwrap_or(family)
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
}

const FONT_FILES: [&[u8]; 7] = [
    include_bytes!("../assets/fonts/NotoSans-Medium.ttf"),
    include_bytes!("../assets/fonts/SourceSerifPro-Regular.ttf"),
    include_bytes!("../assets/fonts/handlee-regular.ttf"),
    include_bytes!("../assets/fonts/Knewave.ttf"),
    include_bytes!("../assets/fonts/Griffy-Regular.ttf"),
    include_bytes!("../assets/fonts/Grand9K-Pixel.ttf"),
    include_bytes!("../assets/fonts/ScratchSavers_b2.ttf"),
];

struct Fonts {
    database: Arc<usvg::fontdb::Database>,
    ids: [usvg::fontdb::ID; 7],
}

#[derive(Default)]
pub(crate) struct ProjectFonts {
    pub options: Vec<(String, String)>,
    data: Vec<(String, usvg::fontdb::ID)>,
    database: Option<Arc<usvg::fontdb::Database>>,
}

impl ProjectFonts {
    pub fn new(fonts: &[CostumeFont]) -> Self {
        let mut result = Self::default();
        for font in fonts {
            result
                .options
                .push((font.name.clone(), font.family.clone()));
            if let Some(bytes) = font
                .data
                .as_ref()
                .and_then(|data| STANDARD.decode(data).ok())
            {
                let database = result
                    .database
                    .get_or_insert_with(|| builtin().database.clone());
                if let Some(id) = Arc::make_mut(database)
                    .load_font_source(usvg::fontdb::Source::Binary(Arc::new(bytes)))
                    .first()
                    .copied()
                {
                    result.data.push((font.name.clone(), id));
                    let primary = primary_family_name(&font.family);
                    if !primary.is_empty() && !primary.eq_ignore_ascii_case(&font.name) {
                        result.data.push((primary.to_owned(), id));
                    }
                }
            }
        }
        result
    }
}

fn builtin() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        use usvg::fontdb::{Database, ID, Source};
        let mut database = Database::new();
        let ids = FONT_FILES.map(|bytes| {
            database
                .load_font_source(Source::Binary(Arc::new(bytes)))
                .first()
                .copied()
                .unwrap_or_else(ID::dummy)
        });
        database.set_sans_serif_family("Noto Sans");
        database.set_serif_family("Source Serif Pro");
        Fonts {
            database: Arc::new(database),
            ids,
        }
    })
}

pub(crate) fn svg_options(project: &ProjectFonts) -> usvg::Options<'static> {
    let fonts = builtin();
    let custom_ids = project.data.clone();
    usvg::Options {
        font_family: FAMILIES[0].into(),
        fontdb: project
            .database
            .clone()
            .unwrap_or_else(|| fonts.database.clone()),
        font_resolver: usvg::FontResolver {
            select_font: Box::new(move |font, database| {
                for family in font.families() {
                    if let usvg::FontFamily::Named(name) = family
                        && let Some((_, id)) = custom_ids
                            .iter()
                            .find(|(family, _)| family.eq_ignore_ascii_case(name))
                    {
                        return Some(*id);
                    }
                }
                for family in font.families() {
                    let index = match family {
                        usvg::FontFamily::Named(name) => FAMILIES
                            .iter()
                            .position(|candidate| name.eq_ignore_ascii_case(candidate)),
                        usvg::FontFamily::SansSerif => Some(0),
                        usvg::FontFamily::Serif => Some(1),
                        _ => None,
                    };
                    if let Some(index) = index {
                        return Some(fonts.ids[index]);
                    }
                }
                usvg::FontResolver::default_font_selector()(font, database).or(Some(fonts.ids[0]))
            }),
            ..Default::default()
        },
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            ..Default::default()
        },
        ..Default::default()
    }
}
