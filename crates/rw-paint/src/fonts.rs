use resvg::usvg;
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

pub(crate) fn svg_options() -> usvg::Options<'static> {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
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
    });
    usvg::Options {
        font_family: FAMILIES[0].into(),
        fontdb: fonts.database.clone(),
        font_resolver: usvg::FontResolver {
            select_font: Box::new(|font, database| {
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
