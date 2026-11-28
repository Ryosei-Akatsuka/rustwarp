use std::{
    io::{Cursor, Read},
    sync::{Arc, OnceLock},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use resvg::usvg;
use rw_core::CostumeFont;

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

pub(crate) fn primary_family_name(family: &str) -> &str {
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

/// Decompress WOFF2 (`wOF2`) or WOFF1 (`wOFF`) font data into raw SFNT (TTF/OTF) bytes for `usvg::fontdb`.
/// Returns raw TTF/OTF/TTC bytes unchanged.
pub(crate) fn decode_font_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 4 {
        return None;
    }
    if &bytes[..4] == b"wOF2" {
        return woff2_patched::convert_woff2_to_ttf(&mut Cursor::new(bytes)).ok();
    }
    if &bytes[..4] == b"wOFF" {
        return decode_woff1(bytes);
    }
    Some(bytes.to_vec())
}

fn decode_woff1(bytes: &[u8]) -> Option<Vec<u8>> {
    // WOFF 1.0 header is 44 bytes:
    //  0..4  signature ("wOFF")
    //  4..8  flavor (SFNT version)
    //  8..12 length
    // 12..14 numTables
    // 14..16 reserved
    // 16..20 totalSfntSize
    if bytes.len() < 44 {
        return None;
    }
    let read_u16 = |off: usize| -> Option<u16> {
        Some(u16::from_be_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
    };
    let read_u32 = |off: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
    };
    let flavor = read_u32(4)?;
    let num_tables = usize::from(read_u16(12)?);
    if num_tables == 0 || num_tables > 512 {
        return None;
    }
    let dir_end = 44usize.checked_add(num_tables.checked_mul(20)?)?;
    if dir_end > bytes.len() {
        return None;
    }

    struct Table {
        tag: [u8; 4],
        checksum: u32,
        data: Vec<u8>,
        orig_len: u32,
    }

    let mut tables = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let base = 44 + i * 20;
        let tag: [u8; 4] = bytes.get(base..base + 4)?.try_into().ok()?;
        let offset = read_u32(base + 4)? as usize;
        let comp_len = read_u32(base + 8)? as usize;
        let orig_len = read_u32(base + 12)?;
        let checksum = read_u32(base + 16)?;
        let end = offset.checked_add(comp_len)?;
        let slice = bytes.get(offset..end)?;
        // Cap decompressed table size to 64 MiB for safety against zip bombs.
        if orig_len > 64 * 1024 * 1024 {
            return None;
        }
        let data = if comp_len < orig_len as usize {
            let decoder = ZlibDecoder::new(slice);
            let mut out = Vec::with_capacity(orig_len as usize);
            decoder.take(u64::from(orig_len) + 1).read_to_end(&mut out).ok()?;
            if out.len() != orig_len as usize {
                return None;
            }
            out
        } else if comp_len == orig_len as usize {
            slice.to_vec()
        } else {
            return None;
        };
        tables.push(Table {
            tag,
            checksum,
            data,
            orig_len,
        });
    }

    // Build SFNT header (12 bytes) + table records (16 * num_tables bytes) + 4-byte padded table data.
    let n = num_tables as u16;
    let entry_selector = (15u16).saturating_sub(n.leading_zeros() as u16);
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = n * 16 - search_range;

    let mut out = Vec::with_capacity(bytes.len() * 2);
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut data_offset = (12 + num_tables * 16) as u32;
    for table in &tables {
        out.extend_from_slice(&table.tag);
        out.extend_from_slice(&table.checksum.to_be_bytes());
        out.extend_from_slice(&data_offset.to_be_bytes());
        out.extend_from_slice(&table.orig_len.to_be_bytes());
        let padded = (table.orig_len + 3) & !3;
        data_offset = data_offset.checked_add(padded)?;
    }
    for table in &tables {
        out.extend_from_slice(&table.data);
        let pad = (4 - (table.data.len() % 4)) % 4;
        out.resize(out.len() + pad, 0);
    }
    Some(out)
}

struct Fonts {
    database: Arc<usvg::fontdb::Database>,
    ids: [usvg::fontdb::ID; 7],
}

#[derive(Default)]
pub(crate) struct ProjectFonts {
    pub options: Vec<(String, String)>,
    system_families: Vec<String>,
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
            let raw_bytes = font
                .data
                .as_ref()
                .and_then(|data| STANDARD.decode(data).ok());
            if let Some(raw_bytes) = raw_bytes {
                // Register original bytes (.woff2/.woff/.ttf/.otf) in browser document.fonts for Canvas2D.
                #[cfg(target_arch = "wasm32")]
                {
                    crate::text_raster::register_web_font(&font.name, &raw_bytes);
                    let primary = primary_family_name(&font.family);
                    if !primary.is_empty() && !primary.eq_ignore_ascii_case(&font.name) {
                        crate::text_raster::register_web_font(primary, &raw_bytes);
                    }
                }
                if let Some(sfnt) = decode_font_bytes(&raw_bytes) {
                    let database = result
                        .database
                        .get_or_insert_with(|| builtin().database.clone());
                    if let Some(id) = Arc::make_mut(database)
                        .load_font_source(usvg::fontdb::Source::Binary(Arc::new(sfnt)))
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
            } else {
                result.system_families.push(font.name.clone());
                result.system_families.push(font.family.clone());
            }
        }
        result
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn is_system_font(&self, family: &str) -> bool {
        let primary = primary_family_name(family);
        self.system_families.iter().any(|candidate| {
            candidate.eq_ignore_ascii_case(family)
                || primary_family_name(candidate).eq_ignore_ascii_case(primary)
        })
    }

    #[allow(dead_code)]
    pub fn has_custom_data(&self, family: &str) -> bool {
        let primary = primary_family_name(family);
        self.data.iter().any(|(name, _)| {
            name.eq_ignore_ascii_case(family) || name.eq_ignore_ascii_case(primary)
        })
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

#[allow(dead_code)]
pub(crate) fn svg_options(project: &ProjectFonts) -> usvg::Options<'static> {
    svg_options_with_crisp(project, false)
}

pub(crate) fn svg_options_with_crisp(
    project: &ProjectFonts,
    crisp: bool,
) -> usvg::Options<'static> {
    let fonts = builtin();
    let custom_ids = project.data.clone();
    let mut options = usvg::Options {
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
    };
    if crisp {
        options.shape_rendering = usvg::ShapeRendering::CrispEdges;
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn decode_woff1_round_trips_minimal_sfnt() {
        // Construct a valid 1-table WOFF1 container wrapping a compressible dummy table.
        let orig_table = b"hello woff1 table data!! ".repeat(8);
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&orig_table).unwrap();
        let comp_table = encoder.finish().unwrap();
        assert!(comp_table.len() < orig_table.len());

        let mut woff = Vec::new();
        woff.extend_from_slice(b"wOFF"); // signature
        woff.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // flavor
        let total_len = (44 + 20 + comp_table.len()) as u32;
        woff.extend_from_slice(&total_len.to_be_bytes());
        woff.extend_from_slice(&1u16.to_be_bytes()); // numTables
        woff.extend_from_slice(&0u16.to_be_bytes()); // reserved
        woff.extend_from_slice(&((12 + 16 + orig_table.len()) as u32).to_be_bytes()); // totalSfntSize
        woff.extend_from_slice(&[0u8; 24]); // rest of 44-byte header
        // Table directory entry (20 bytes)
        woff.extend_from_slice(b"head");
        woff.extend_from_slice(&64u32.to_be_bytes()); // offset
        woff.extend_from_slice(&(comp_table.len() as u32).to_be_bytes());
        woff.extend_from_slice(&(orig_table.len() as u32).to_be_bytes());
        woff.extend_from_slice(&0x1234_5678u32.to_be_bytes()); // checksum
        woff.extend_from_slice(&comp_table);

        let sfnt = decode_font_bytes(&woff).expect("should decode WOFF1");
        assert_eq!(&sfnt[0..4], &0x0001_0000u32.to_be_bytes());
        assert_eq!(&sfnt[12..16], b"head");
        assert_eq!(&sfnt[28..28 + orig_table.len()], orig_table.as_slice());
    }

    #[test]
    fn decode_woff2_converts_bundled_font() {
        let woff2 = rw_theme::text::CostumeFont::Pixel.woff2();
        assert_eq!(&woff2[..4], b"wOF2");
        let ttf = decode_font_bytes(woff2).expect("should decode WOFF2 to TTF");
        assert!(ttf.len() > 100);
        // Verify ttf-parser via fontdb accepts the decoded TTF
        let mut db = usvg::fontdb::Database::new();
        let ids = db.load_font_source(usvg::fontdb::Source::Binary(Arc::new(ttf)));
        assert!(!ids.is_empty());
    }
}
