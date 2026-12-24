//! Cross-platform window and reading colors for Rune.
//!
//! Supports:
//! - Optional `BARUCH_THEME` (or legacy `BIBLE_APP_THEME`) path to an Omarchy-style `colors.toml`
//! - Omarchy current theme (`$XDG_STATE_HOME/omarchy/current/theme/colors.toml`) on Linux
//! - Automatic OS light/dark fallback (`cx.system_dark()`) with refined warm book-reading palettes

use rune::Color;
use rune_kit::{BySize, ButtonMetrics, IconButtonMetrics, Kit, PaletteSeed};
use std::path::{Path, PathBuf};

const MIN_INK: f32 = 3.0;
const MIN_FILL: f32 = 4.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub custom: bool,
    pub background: String,
    pub foreground: String,
    pub accent: String,
    pub accent_fg: String,
    pub muted: String,
    pub dim: String,
    pub header: String,
    pub elevated: String,
    pub yellow: String,
    pub green: String,
    pub blue: String,
    pub red: String,
    pub orange: String,
    pub magenta: String,
    pub destructive_fg: String,
    pub success_fg: String,
    pub warning_fg: String,
}

impl Palette {
    pub fn resolve(system_dark: bool, override_dark: Option<bool>) -> Self {
        if let Some(path) = theme_override_path() {
            if path.is_file() {
                if let Some(palette) = read_palette(&path) {
                    return palette;
                }
            }
        }
        let colors = omarchy_colors_file();
        let omarchy = if colors.is_file() {
            read_palette(&colors)
        } else {
            None
        };
        match override_dark {
            Some(dark) => match omarchy {
                Some(p) if p.dark == dark => p,
                _ if dark => default_dark(),
                _ => default_light(),
            },
            None => omarchy.unwrap_or_else(|| {
                if system_dark {
                    default_dark()
                } else {
                    default_light()
                }
            }),
        }
    }

    pub fn to_kit(&self) -> Kit {
        Kit::from_palette(PaletteSeed {
            bg: self.bg(),
            fg: self.fg(),
            accent: self.accent_color(),
        })
    }

    pub fn to_kit_scaled(&self, scale: f32) -> Kit {
        let mut kit = self.to_kit();
        if (scale - 1.0).abs() > 0.001 {
            let s = |mut t: rune::tok::TextStyle| {
                t.size = (t.size * scale).round();
                if t.line_height > 0.0 {
                    t.line_height = (t.line_height * scale).round();
                }
                t
            };
            kit.ty.ui = s(kit.ty.ui);
            kit.ty.ui_medium = s(kit.ty.ui_medium);
            kit.ty.ui_compact = s(kit.ty.ui_compact);
            kit.ty.small = s(kit.ty.small);
            kit.ty.small_medium = s(kit.ty.small_medium);
            kit.ty.body = s(kit.ty.body);
            kit.ty.body_medium = s(kit.ty.body_medium);
            kit.ty.text_small = s(kit.ty.text_small);
            kit.ty.text_small_medium = s(kit.ty.text_small_medium);
            kit.ty.text_xsmall = s(kit.ty.text_xsmall);
            kit.ty.text_xsmall_medium = s(kit.ty.text_xsmall_medium);
            kit.ty.mono = s(kit.ty.mono);

            let bm = ButtonMetrics::kit(&kit);
            let scale_bm = |m: ButtonMetrics| ButtonMetrics {
                height: (m.height * scale).round(),
                padding_x: (m.padding_x * scale).round(),
                radius: (m.radius * scale).round(),
                icon: (m.icon * scale).round(),
            };
            kit.metrics.button = Some(BySize {
                mini: scale_bm(bm.mini),
                small: scale_bm(bm.small),
                regular: scale_bm(bm.regular),
                large: scale_bm(bm.large),
                extra_large: scale_bm(bm.extra_large),
            });

            let ibm = IconButtonMetrics::kit(&kit);
            let scale_ibm = |m: IconButtonMetrics| IconButtonMetrics {
                size: (m.size * scale).round(),
                radius: (m.radius * scale).round(),
                icon: (m.icon * scale).round(),
            };
            kit.metrics.icon_button = Some(BySize {
                mini: scale_ibm(ibm.mini),
                small: scale_ibm(ibm.small),
                regular: scale_ibm(ibm.regular),
                large: scale_ibm(ibm.large),
                extra_large: scale_ibm(ibm.extra_large),
            });
        }
        kit
    }

    pub fn bg(&self) -> Color {
        parse_hex(&self.background, 1.0)
    }

    pub fn fg(&self) -> Color {
        parse_hex(&self.foreground, 1.0)
    }

    pub fn accent_color(&self) -> Color {
        parse_hex(&self.accent, 1.0)
    }

    pub fn accent_fg_color(&self) -> Color {
        parse_hex(&self.accent_fg, 1.0)
    }

    pub fn muted_color(&self) -> Color {
        parse_hex(&self.muted, 1.0)
    }

    pub fn dim_color(&self) -> Color {
        parse_hex(&self.dim, 1.0)
    }

    pub fn header_color(&self) -> Color {
        parse_hex(&self.header, 1.0)
    }

    pub fn elevated_color(&self) -> Color {
        parse_hex(&self.elevated, 1.0)
    }

    pub fn border_color(&self) -> Color {
        parse_hex(&self.foreground, if self.dark { 0.14 } else { 0.12 })
    }

    /// Fill for clickable rows and cards under the pointer.
    pub fn hover_color(&self) -> Color {
        parse_hex(&self.foreground, if self.dark { 0.08 } else { 0.06 })
    }

    /// Whisper-quiet alternating row tint for dense data tables.
    pub fn subtle_row_bg(&self) -> Color {
        parse_hex(&self.foreground, if self.dark { 0.03 } else { 0.025 })
    }

    /// Soft green badge fill for statistically distinctive metrics.
    pub fn green_tint_bg(&self) -> Color {
        parse_hex(&self.green, if self.dark { 0.14 } else { 0.12 })
    }

    /// Muted accent bar fill for inline frequency visualizations.
    pub fn accent_bar_bg(&self) -> Color {
        parse_hex(&self.accent, if self.dark { 0.32 } else { 0.24 })
    }

    /// Accent outline for an active/selected row.
    pub fn word_open_border(&self) -> Color {
        parse_hex(&self.accent, if self.dark { 0.45 } else { 0.40 })
    }

    /// Barely-there text, such as continuous reading's chapter numbers.
    pub fn faint_color(&self) -> Color {
        parse_hex(&self.foreground, if self.dark { 0.48 } else { 0.42 })
    }

    pub fn column_edge_color(&self) -> Color {
        parse_hex(&self.foreground, 0.08)
    }

    pub fn highlight_color(&self, name: &str) -> Color {
        match name {
            "gold" => parse_hex(&self.yellow, 0.34),
            "green" => parse_hex(&self.green, 0.30),
            "blue" => parse_hex(&self.blue, 0.30),
            "rose" => parse_hex(&self.red, 0.26),
            _ => parse_hex(&self.yellow, 0.34),
        }
    }

    pub fn search_hit_bg(&self) -> Color {
        parse_hex(&self.yellow, 0.45)
    }

    pub fn verse_highlight_bg(&self, strength: f32) -> Color {
        parse_hex(&self.accent, 0.18 * strength)
    }

    pub fn note_wash_bg(&self) -> Color {
        parse_hex(&self.magenta, 0.34)
    }

    pub fn bookmark_underline(&self) -> Color {
        parse_hex(&self.orange, 1.0)
    }

    /// Quiet underline for Scripture citations so links read as links without
    /// shouting over the prose.
    pub fn link_underline(&self) -> Color {
        parse_hex(&self.accent, 0.45)
    }

    /// Highlight behind text selected with the mouse. Rune's default (white at 20%) vanishes
    /// on a light page, so tint with the accent as kit text fields do.
    pub fn selection_color(&self) -> Color {
        parse_hex(&self.accent, if self.dark { 0.36 } else { 0.30 })
    }

    pub fn word_open_bg(&self) -> Color {
        parse_hex(&self.accent, 0.24)
    }

    pub fn word_study_bg(&self) -> Color {
        parse_hex(&self.accent, 0.16)
    }

    pub fn yellow_color(&self) -> Color {
        parse_hex(&self.yellow, 1.0)
    }

    pub fn green_color(&self) -> Color {
        parse_hex(&self.green, 1.0)
    }

    pub fn blue_color(&self) -> Color {
        parse_hex(&self.blue, 1.0)
    }

    pub fn red_color(&self) -> Color {
        parse_hex(&self.red, 1.0)
    }

    pub fn orange_color(&self) -> Color {
        parse_hex(&self.orange, 1.0)
    }

    pub fn magenta_color(&self) -> Color {
        parse_hex(&self.magenta, 1.0)
    }
}

pub fn parse_hex(hex: &str, alpha: f32) -> Color {
    let (r, g, b) = hex_rgb(hex).unwrap_or((128, 128, 128));
    let lin = |u: u8| -> f32 {
        let c = f32::from(u) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Color {
        r: lin(r),
        g: lin(g),
        b: lin(b),
        a: alpha,
    }
}

pub fn default_dark() -> Palette {
    Palette {
        dark: true,
        custom: false,
        background: "#1c1b22".into(),
        foreground: "#ebe9e4".into(),
        accent: "#6ea8fe".into(),
        accent_fg: "#141416".into(),
        muted: "#9d9b95".into(),
        dim: "#77756f".into(),
        header: "#16151b".into(),
        elevated: "#26252e".into(),
        yellow: "#e5b84c".into(),
        green: "#57d98c".into(),
        blue: "#6ea8fe".into(),
        red: "#f0656d".into(),
        orange: "#e88d4f".into(),
        magenta: "#d28ae0".into(),
        destructive_fg: "#141416".into(),
        success_fg: "#141416".into(),
        warning_fg: "#141416".into(),
    }
}

pub fn default_light() -> Palette {
    Palette {
        dark: false,
        custom: false,
        background: "#fbfaf7".into(),
        foreground: "#1e1d1a".into(),
        accent: "#1f5fbf".into(),
        accent_fg: "#ffffff".into(),
        muted: "#5f5d57".into(),
        dim: "#76746d".into(),
        header: "#f3f1ec".into(),
        elevated: "#ffffff".into(),
        yellow: "#d99b06".into(),
        green: "#259f63".into(),
        blue: "#1f5fbf".into(),
        red: "#cc2936".into(),
        orange: "#c65000".into(),
        magenta: "#9b42b8".into(),
        destructive_fg: "#ffffff".into(),
        success_fg: "#ffffff".into(),
        warning_fg: "#141416".into(),
    }
}

pub fn omarchy_colors_file() -> PathBuf {
    state_dir().join("omarchy/current/theme/colors.toml")
}

fn state_dir() -> PathBuf {
    dirs::state_dir().unwrap_or_else(|| PathBuf::from(".local/state"))
}

fn theme_override_path() -> Option<PathBuf> {
    let raw = std::env::var_os("BARUCH_THEME").or_else(|| std::env::var_os("BIBLE_APP_THEME"))?;
    if raw.is_empty() {
        return None;
    }
    Some(PathBuf::from(raw))
}

fn read_palette(path: &Path) -> Option<Palette> {
    let text = std::fs::read_to_string(path).ok()?;
    palette_from_toml(&text)
}

pub fn palette_from_toml(text: &str) -> Option<Palette> {
    let raw: toml::Value = toml::from_str(text).ok()?;
    let table = raw.as_table()?;
    let background = color_key(table, "background")?;
    let foreground = color_key(table, "foreground")?;
    let accent = color_key(table, "accent")?;
    let dark = match table.get("mode").and_then(toml::Value::as_str) {
        Some("light") => false,
        Some("dark") => true,
        _ => luminance(&background) < 0.4,
    };
    let header = color_key(table, "dark_background").unwrap_or_else(|| background.clone());
    let mut elevated = color_key(table, "lighter_background").unwrap_or_else(|| background.clone());
    if !dark && luminance(&elevated) < luminance(&background) {
        elevated = "#ffffff".into();
    }
    let muted_raw = color_key(table, "muted");
    let dim_raw = color_key(table, "dark_foreground");
    let muted = first_readable(
        &[
            muted_raw.as_deref(),
            dim_raw.as_deref(),
            Some(foreground.as_str()),
        ],
        &background,
        MIN_INK,
    );
    let dim = first_readable(
        &[
            dim_raw.as_deref(),
            muted_raw.as_deref(),
            Some(foreground.as_str()),
        ],
        &background,
        MIN_INK,
    );
    let accent = ensure(&accent, &background, MIN_INK);
    let yellow = color_key(table, "yellow").unwrap_or_else(|| "#e5a50a".into());
    let green = color_key(table, "green").unwrap_or_else(|| "#57e389".into());
    let blue = color_key(table, "blue").unwrap_or_else(|| accent.clone());
    let red = color_key(table, "red").unwrap_or_else(|| "#ed333b".into());
    let orange = color_key(table, "orange").unwrap_or_else(|| red.clone());
    let magenta = color_key(table, "magenta").unwrap_or_else(|| red.clone());
    Some(Palette {
        dark,
        custom: true,
        background: background.clone(),
        foreground: foreground.clone(),
        accent: accent.clone(),
        accent_fg: on_fill(&accent, &background, &foreground),
        muted,
        dim,
        header,
        elevated,
        yellow: yellow.clone(),
        green: green.clone(),
        blue,
        red: red.clone(),
        orange,
        magenta,
        destructive_fg: on_fill(&red, &background, &foreground),
        success_fg: on_fill(&green, &background, &foreground),
        warning_fg: on_fill(&yellow, &background, &foreground),
    })
}

fn color_key(table: &toml::map::Map<String, toml::Value>, key: &str) -> Option<String> {
    let raw = table.get(key)?.as_str()?;
    normalize_hex(raw)
}

fn normalize_hex(hex: &str) -> Option<String> {
    let (r, g, b) = hex_rgb(hex)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

fn hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    let expanded;
    let digits = if s.len() == 3 {
        expanded = s.chars().flat_map(|c| [c, c]).collect::<String>();
        expanded.as_str()
    } else {
        s
    };
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some((
        ((n >> 16) & 0xff) as u8,
        ((n >> 8) & 0xff) as u8,
        (n & 0xff) as u8,
    ))
}

fn channel_linear(c: u8) -> f32 {
    let s = f32::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(hex: &str) -> f32 {
    let (r, g, b) = hex_rgb(hex).unwrap_or((0, 0, 0));
    0.2126 * channel_linear(r) + 0.7152 * channel_linear(g) + 0.0722 * channel_linear(b)
}

fn contrast(a: &str, b: &str) -> f32 {
    let l1 = luminance(a);
    let l2 = luminance(b);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn ink_on(bg: &str) -> String {
    if contrast("#f4f4f5", bg) >= contrast("#141416", bg) {
        "#f4f4f5".to_string()
    } else {
        "#141416".to_string()
    }
}

fn on_fill(fill: &str, prefer_a: &str, prefer_b: &str) -> String {
    let a = contrast(prefer_a, fill);
    let b = contrast(prefer_b, fill);
    if a >= MIN_FILL || b >= MIN_FILL {
        if a >= b { prefer_a } else { prefer_b }.to_string()
    } else {
        ink_on(fill)
    }
}

fn ensure(fg: &str, bg: &str, min: f32) -> String {
    if contrast(fg, bg) >= min {
        return fg.to_string();
    }
    let alt = ink_on(bg);
    if contrast(&alt, bg) >= min {
        alt
    } else {
        fg.to_string()
    }
}

fn first_readable(candidates: &[Option<&str>], bg: &str, min: f32) -> String {
    for candidate in candidates.iter().flatten() {
        if contrast(candidate, bg) >= min {
            return (*candidate).to_string();
        }
    }
    ink_on(bg)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATPPUCCIN: &str = r##"
mode = "dark"
accent = "#89b4fa"
background = "#1e1e2e"
dark_background = "#161622"
lighter_background = "#313244"
foreground = "#cdd6f4"
dark_foreground = "#6c7086"
muted = "#585b70"
yellow = "#f9e2af"
green = "#a6e3a1"
blue = "#89b4fa"
red = "#f38ba8"
orange = "#f6b6ab"
magenta = "#f5c2e7"
"##;

    const WHITE: &str = r##"
mode = "light"
accent = "#6e6e6e"
background = "#ffffff"
foreground = "#000000"
dark_foreground = "#c0c0c0"
muted = "#808080"
dark_background = "#f5f5f5"
lighter_background = "#c0c0c0"
red = "#2a2a2a"
yellow = "#4a4a4a"
green = "#3a3a3a"
blue = "#1a1a1a"
"##;

    #[test]
    fn catppuccin_palette_keeps_accent_readable() {
        let palette = palette_from_toml(CATPPUCCIN).unwrap();
        assert!(palette.dark);
        assert!(palette.custom);
        assert_eq!(palette.background, "#1e1e2e");
        assert_eq!(palette.accent, "#89b4fa");
        assert_eq!(palette.header, "#161622");
        assert_eq!(palette.elevated, "#313244");
        assert!(contrast(&palette.accent_fg, &palette.accent) >= MIN_FILL);
        assert!(contrast(&palette.muted, &palette.background) >= MIN_INK);
    }

    #[test]
    fn light_theme_is_not_dark_and_dim_text_stays_readable() {
        let palette = palette_from_toml(WHITE).unwrap();
        assert!(!palette.dark);
        assert_eq!(palette.muted, "#808080");
        assert_eq!(palette.dim, "#808080");
        assert!(contrast(&palette.dim, &palette.background) >= MIN_INK);
        assert!(contrast(&palette.accent, &palette.background) >= MIN_INK);
    }

    /// Contrast between the page and the selection highlight laid over it (linear light).
    fn selection_contrast(palette: &Palette) -> f32 {
        let (bg, sel) = (palette.bg(), palette.selection_color());
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let over = |s: f32, b: f32| s * sel.a + b * (1.0 - sel.a);
        let page = lum([bg.r, bg.g, bg.b]);
        let painted = lum([over(sel.r, bg.r), over(sel.g, bg.g), over(sel.b, bg.b)]);
        let (hi, lo) = if page > painted { (page, painted) } else { (painted, page) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn mouse_selection_shows_on_light_and_dark_pages() {
        let palettes = [
            default_light(),
            default_dark(),
            palette_from_toml(WHITE).unwrap(),
            palette_from_toml(CATPPUCCIN).unwrap(),
        ];
        for palette in palettes {
            let c = selection_contrast(&palette);
            assert!(c >= 1.15, "selection barely visible on {} (contrast {c:.3})", palette.background);
        }
    }

    #[test]
    fn missing_accent_is_not_a_palette() {
        let text = "background = \"#111111\"\nforeground = \"#eeeeee\"\n";
        assert!(palette_from_toml(text).is_none());
    }

    #[test]
    fn short_hex_and_missing_optional_colors_expand() {
        let text = r##"
mode = "dark"
accent = "#8af"
background = "#111"
foreground = "#eee"
"##;
        let palette = palette_from_toml(text).unwrap();
        assert_eq!(palette.accent, "#88aaff");
        assert_eq!(palette.background, "#111111");
        assert_eq!(palette.foreground, "#eeeeee");
        assert_eq!(palette.yellow, "#e5a50a");
        assert_eq!(palette.header, "#111111");
    }
}
