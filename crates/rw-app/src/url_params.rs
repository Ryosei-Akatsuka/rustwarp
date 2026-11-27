//! TurboWarp-compatible URL route and query-parameter parsing.
//!
//! Mirrors `playground/embed.jsx`, `components/gui/gui.jsx`,
//! `components/stage-header/stage-header.jsx`, and `lib/tw-state-manager-hoc.jsx`.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

/// Startup UI configuration derived from `window.location`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UrlConfig {
    pub player_only: bool,
    pub embedded: bool,
    pub fullscreen: bool,
    pub settings_button: bool,
    pub fullscreen_background: Option<[u8; 4]>,
    pub pixel_test: bool,
}

impl UrlConfig {
    #[cfg(target_arch = "wasm32")]
    pub fn from_browser() -> Self {
        let Some(window) = web_sys::window() else {
            return Self::default();
        };
        let location = window.location();
        let pathname = location.pathname().unwrap_or_default();
        let search = location.search().unwrap_or_default();
        let hash = location.hash().unwrap_or_default();
        Self::parse(&pathname, &search, &hash)
    }

    pub fn parse(pathname: &str, search: &str, hash: &str) -> Self {
        let mut config = Self::default();
        let params = parse_query(search);

        if params.iter().any(|(k, v)| k == "pixeltest" && v == "1") {
            config.pixel_test = true;
            return config;
        }

        let path_lower = pathname.trim_end_matches('/').to_ascii_lowercase();
        let hash_part = hash.trim_start_matches('#').split('?').next().unwrap_or("");
        let hash_lower = hash_part.to_ascii_lowercase();

        let param_truthy = |name: &str| -> bool {
            params.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case(name)
                    && !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off")
            })
        };

        let embedded_path = path_lower.ends_with("/embed") || path_lower.ends_with("/embed.html");
        let embedded_hash = hash_lower == "embed"
            || hash_lower.starts_with("embed/")
            || hash_lower.ends_with("/embed");
        config.embedded = embedded_path || embedded_hash || param_truthy("embed");

        let player_path = path_lower.ends_with("/player") || path_lower.ends_with("/player.html");
        let player_hash = hash_lower == "player"
            || hash_lower.starts_with("player/")
            || hash_lower.ends_with("/player");
        config.player_only = config.embedded || player_path || player_hash || param_truthy("player");

        let fullscreen_path =
            path_lower.ends_with("/fullscreen") || path_lower.ends_with("/fullscreen.html");
        let fullscreen_hash = hash_lower == "fullscreen" || hash_lower.ends_with("/fullscreen");
        if !config.embedded && (fullscreen_path || fullscreen_hash || param_truthy("fullscreen")) {
            config.fullscreen = true;
            if fullscreen_path || fullscreen_hash {
                config.player_only = true;
            }
        }

        config.settings_button = param_truthy("settings-button");

        if let Some((_, raw)) = params
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case("fullscreen-background"))
        {
            config.fullscreen_background = parse_css_color(raw);
        }

        config
    }
}

fn parse_query(search: &str) -> Vec<(String, String)> {
    search
        .trim_start_matches('?')
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(part), String::new()),
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parses common CSS color strings used with `?fullscreen-background=`.
pub fn parse_css_color(raw: &str) -> Option<[u8; 4]> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        let bytes = hex.as_bytes();
        return match bytes.len() {
            3 => Some([
                hex_val(bytes[0])? * 17,
                hex_val(bytes[1])? * 17,
                hex_val(bytes[2])? * 17,
                255,
            ]),
            4 => Some([
                hex_val(bytes[0])? * 17,
                hex_val(bytes[1])? * 17,
                hex_val(bytes[2])? * 17,
                hex_val(bytes[3])? * 17,
            ]),
            6 => Some([
                (hex_val(bytes[0])? << 4) | hex_val(bytes[1])?,
                (hex_val(bytes[2])? << 4) | hex_val(bytes[3])?,
                (hex_val(bytes[4])? << 4) | hex_val(bytes[5])?,
                255,
            ]),
            8 => Some([
                (hex_val(bytes[0])? << 4) | hex_val(bytes[1])?,
                (hex_val(bytes[2])? << 4) | hex_val(bytes[3])?,
                (hex_val(bytes[4])? << 4) | hex_val(bytes[5])?,
                (hex_val(bytes[6])? << 4) | hex_val(bytes[7])?,
            ]),
            _ => None,
        };
    }

    if let Some(inner) = s
        .strip_prefix("rgb(")
        .or_else(|| s.strip_prefix("rgba("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split([',', '/'])
            .flat_map(|p| p.split_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() == 3 || parts.len() == 4 {
            let r = parse_channel(parts[0])?;
            let g = parse_channel(parts[1])?;
            let b = parse_channel(parts[2])?;
            let a = if parts.len() == 4 {
                parse_alpha(parts[3])?
            } else {
                255
            };
            return Some([r, g, b, a]);
        }
        return None;
    }

    match s.as_str() {
        "transparent" => Some([0, 0, 0, 0]),
        "black" => Some([0, 0, 0, 255]),
        "white" => Some([255, 255, 255, 255]),
        "red" => Some([255, 0, 0, 255]),
        "green" => Some([0, 128, 0, 255]),
        "lime" => Some([0, 255, 0, 255]),
        "blue" => Some([0, 0, 255, 255]),
        "yellow" => Some([255, 255, 0, 255]),
        "cyan" | "aqua" => Some([0, 255, 255, 255]),
        "magenta" | "fuchsia" => Some([255, 0, 255, 255]),
        "orange" => Some([255, 165, 0, 255]),
        "purple" => Some([128, 0, 128, 255]),
        "gray" | "grey" => Some([128, 128, 128, 255]),
        "silver" => Some([192, 192, 192, 255]),
        "navy" => Some([0, 0, 128, 255]),
        "teal" => Some([0, 128, 128, 255]),
        "maroon" => Some([128, 0, 0, 255]),
        "olive" => Some([128, 128, 0, 255]),
        "pink" => Some([255, 192, 203, 255]),
        _ => None,
    }
}

fn parse_channel(s: &str) -> Option<u8> {
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct.parse().ok()?;
        Some((v.clamp(0.0, 100.0) * 2.55).round() as u8)
    } else {
        let v: f32 = s.parse().ok()?;
        Some(v.clamp(0.0, 255.0).round() as u8)
    }
}

fn parse_alpha(s: &str) -> Option<u8> {
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct.parse().ok()?;
        Some((v.clamp(0.0, 100.0) * 2.55).round() as u8)
    } else {
        let v: f32 = s.parse().ok()?;
        Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_embed_and_player_routes() {
        let cfg = UrlConfig::parse("/", "?embed&settings-button&fullscreen-background=%2300ff00", "");
        assert!(cfg.embedded);
        assert!(cfg.player_only);
        assert!(cfg.settings_button);
        assert_eq!(cfg.fullscreen_background, Some([0, 255, 0, 255]));

        let cfg = UrlConfig::parse("/12345/embed", "", "");
        assert!(cfg.embedded);
        assert!(cfg.player_only);

        let cfg = UrlConfig::parse("/", "", "#embed");
        assert!(cfg.embedded);

        let cfg = UrlConfig::parse("/", "?player", "");
        assert!(cfg.player_only);
        assert!(!cfg.embedded);

        let cfg = UrlConfig::parse("/fullscreen.html", "?fullscreen-background=black", "");
        assert!(cfg.fullscreen);
        assert!(cfg.player_only);
        assert_eq!(cfg.fullscreen_background, Some([0, 0, 0, 255]));
    }

    #[test]
    fn parses_css_colors() {
        assert_eq!(parse_css_color("#123"), Some([0x11, 0x22, 0x33, 255]));
        assert_eq!(parse_css_color("#112233"), Some([0x11, 0x22, 0x33, 255]));
        assert_eq!(parse_css_color("rgb(10, 20, 30)"), Some([10, 20, 30, 255]));
        assert_eq!(parse_css_color("rgba(10, 20, 30, 0.5)"), Some([10, 20, 30, 128]));
        assert_eq!(parse_css_color("transparent"), Some([0, 0, 0, 0]));
        assert_eq!(parse_css_color("white"), Some([255, 255, 255, 255]));
    }
}
