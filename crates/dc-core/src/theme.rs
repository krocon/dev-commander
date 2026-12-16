use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Light,
    Dark,
}

/// Metadata and core contrast-checked palette for an IDE theme / editor color scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDescriptor {
    pub id: String,
    pub name: String,
    pub mode: ThemeMode,
    pub accent: String,
    pub accent_fg: String,
    pub background: String,
    pub surface: String,
    pub text: String,
    pub text_muted: String,
    pub editor_bg: String,
    pub editor_text: String,
    pub description: String,
}

#[allow(clippy::too_many_arguments)]
fn theme(
    id: &str,
    name: &str,
    mode: ThemeMode,
    accent: &str,
    accent_fg: &str,
    background: &str,
    surface: &str,
    text: &str,
    text_muted: &str,
    editor_bg: &str,
    editor_text: &str,
    description: &str,
) -> ThemeDescriptor {
    ThemeDescriptor {
        id: id.to_string(),
        name: name.to_string(),
        mode,
        accent: accent.to_string(),
        accent_fg: accent_fg.to_string(),
        background: background.to_string(),
        surface: surface.to_string(),
        text: text.to_string(),
        text_muted: text_muted.to_string(),
        editor_bg: editor_bg.to_string(),
        editor_text: editor_text.to_string(),
        description: description.to_string(),
    }
}

/// Parses a `#RRGGBB` hex string into `(r, g, b)` components.
pub fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let stripped = hex.strip_prefix('#')?;
    if stripped.len() != 6 || !stripped.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&stripped[0..2], 16).ok()?;
    let g = u8::from_str_radix(&stripped[2..4], 16).ok()?;
    let b = u8::from_str_radix(&stripped[4..6], 16).ok()?;
    Some((r, g, b))
}

fn channel_luminance(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes the WCAG 2.1 relative luminance for a `#RRGGBB` color.
pub fn relative_luminance(hex: &str) -> Option<f64> {
    let (r, g, b) = parse_hex_color(hex)?;
    Some(
        0.2126 * channel_luminance(r)
            + 0.7152 * channel_luminance(g)
            + 0.0722 * channel_luminance(b),
    )
}

/// Computes the WCAG 2.1 contrast ratio (`1.0` to `21.0`) between two `#RRGGBB` colors.
pub fn contrast_ratio(hex_a: &str, hex_b: &str) -> Option<f64> {
    let lum_a = relative_luminance(hex_a)?;
    let lum_b = relative_luminance(hex_b)?;
    let (lighter, darker) = if lum_a >= lum_b {
        (lum_a, lum_b)
    } else {
        (lum_b, lum_a)
    };
    Some((lighter + 0.05) / (darker + 0.05))
}

/// Returns the curated catalog of 24 built-in light and dark themes ordered light -> dark.
pub fn builtin_themes() -> Vec<ThemeDescriptor> {
    vec![
        // --- LIGHT THEMES (10) ---
        theme(
            "islands-light",
            "Islands Light",
            ThemeMode::Light,
            "#2563eb",
            "#ffffff",
            "#eef0f4",
            "#ffffff",
            "#1c1f24",
            "#525a66",
            "#ffffff",
            "#1f2328",
            "Crisp JetBrains Islands light workspace",
        ),
        theme(
            "intellij-light",
            "IntelliJ Light",
            ThemeMode::Light,
            "#1a5ca0",
            "#ffffff",
            "#e6e7eb",
            "#ffffff",
            "#1a1a1a",
            "#525252",
            "#ffffff",
            "#080808",
            "Classic IntelliJ neutral-gray panels with crisp 1px borders",
        ),
        theme(
            "github-light",
            "GitHub Light",
            ThemeMode::Light,
            "#0969da",
            "#ffffff",
            "#f6f8fa",
            "#ffffff",
            "#1f2328",
            "#57606a",
            "#ffffff",
            "#1f2328",
            "Clean GitHub light palette",
        ),
        theme(
            "solarized-light",
            "Solarized Light",
            ThemeMode::Light,
            "#1d6fa5",
            "#ffffff",
            "#eee8d5",
            "#fdf6e3",
            "#073642",
            "#4e6268",
            "#fdf6e3",
            "#073642",
            "Warm low-glare Solarized daylight",
        ),
        theme(
            "gruvbox-light-hard",
            "Gruvbox Light Hard",
            ThemeMode::Light,
            "#af3a03",
            "#ffffff",
            "#ebdbb2",
            "#f9f5d7",
            "#282828",
            "#5a5049",
            "#f9f5d7",
            "#282828",
            "Retro warm Gruvbox high-contrast paper",
        ),
        theme(
            "catppuccin-latte",
            "Catppuccin Latte",
            ThemeMode::Light,
            "#1e66f5",
            "#ffffff",
            "#e6e9ef",
            "#eff1f5",
            "#3c3f56",
            "#575b70",
            "#eff1f5",
            "#3c3f56",
            "Soothing pastel daylight theme",
        ),
        theme(
            "liquid-glass-light",
            "Liquid Glass Light",
            ThemeMode::Light,
            "#0062cc",
            "#ffffff",
            "#e9eff7",
            "#fafcff",
            "#162033",
            "#4b5b73",
            "#fafcff",
            "#162033",
            "Airy translucent macOS-inspired light surface",
        ),
        theme(
            "chalkdraw-paper",
            "Chalkdraw Paper",
            ThemeMode::Light,
            "#2f6f4e",
            "#ffffff",
            "#e9e5dc",
            "#f8f6f0",
            "#252926",
            "#545955",
            "#f8f6f0",
            "#252926",
            "Warm archival paper with slate ink",
        ),
        theme(
            "quiet-light",
            "Quiet Light",
            ThemeMode::Light,
            "#3f5cb8",
            "#ffffff",
            "#e8e8e8",
            "#f5f5f5",
            "#2c2c2c",
            "#595959",
            "#f5f5f5",
            "#2c2c2c",
            "Calm muted light workspace",
        ),
        theme(
            "high-contrast-light",
            "High Contrast Light",
            ThemeMode::Light,
            "#0046b8",
            "#ffffff",
            "#e8e8e8",
            "#ffffff",
            "#000000",
            "#262626",
            "#ffffff",
            "#000000",
            "Maximum legibility light palette (WCAG AAA)",
        ),
        // --- DARK THEMES (14) ---
        theme(
            "islands-dark",
            "Islands Dark",
            ThemeMode::Dark,
            "#6395ff",
            "#0b1020",
            "#14161b",
            "#1e2026",
            "#dfe3ec",
            "#9aa2b5",
            "#1e2026",
            "#dfe3ec",
            "Modern JetBrains Islands dark workspace",
        ),
        theme(
            "darcula",
            "Darcula",
            ThemeMode::Dark,
            "#6ba8ff",
            "#0b1524",
            "#242628",
            "#2b2b2b",
            "#d7dbe2",
            "#a4aab2",
            "#2b2b2b",
            "#d7dbe2",
            "Iconic IntelliJ Darcula dark studio",
        ),
        theme(
            "one-dark",
            "One Dark",
            ThemeMode::Dark,
            "#61afef",
            "#0f1722",
            "#1b1e24",
            "#282c34",
            "#dce1e8",
            "#9da6b7",
            "#282c34",
            "#dce1e8",
            "Balanced Atom / One Dark slate",
        ),
        theme(
            "gruvbox-material-dark",
            "Gruvbox Material Dark",
            ThemeMode::Dark,
            "#e78a4e",
            "#1d2021",
            "#1d2021",
            "#282828",
            "#e2cca9",
            "#b2a48f",
            "#282828",
            "#e2cca9",
            "Warm earthy retro dark coding palette",
        ),
        theme(
            "dracula",
            "Dracula",
            ThemeMode::Dark,
            "#bd93f9",
            "#1c1d26",
            "#1c1d26",
            "#282a36",
            "#f8f8f2",
            "#a9b3df",
            "#282a36",
            "#f8f8f2",
            "Vibrant violet-accented dark palette",
        ),
        theme(
            "nord",
            "Nord",
            ThemeMode::Dark,
            "#88c0d0",
            "#1a2029",
            "#242933",
            "#2e3440",
            "#eceff4",
            "#aeb9cc",
            "#2e3440",
            "#eceff4",
            "Arctic north-bluish calm dark theme",
        ),
        theme(
            "catppuccin-mocha",
            "Catppuccin Mocha",
            ThemeMode::Dark,
            "#89b4fa",
            "#11111b",
            "#11111b",
            "#1e1e2e",
            "#cdd6f4",
            "#a6adc8",
            "#1e1e2e",
            "#cdd6f4",
            "Rich cozy dark pastel mocha",
        ),
        theme(
            "tokyo-night",
            "Tokyo Night",
            ThemeMode::Dark,
            "#7aa2f7",
            "#13141c",
            "#13141c",
            "#1a1b26",
            "#c0caf5",
            "#97a2d0",
            "#1a1b26",
            "#c0caf5",
            "Clean neon-accented midnight navy",
        ),
        theme(
            "monokai-pro",
            "Monokai Pro",
            ThemeMode::Dark,
            "#ffd866",
            "#1e1b1e",
            "#1e1b1e",
            "#2d2a2e",
            "#fcfcfa",
            "#b5b2b5",
            "#2d2a2e",
            "#fcfcfa",
            "Classic warm charcoal with vivid syntax",
        ),
        theme(
            "github-dark",
            "GitHub Dark",
            ThemeMode::Dark,
            "#58a6ff",
            "#010409",
            "#010409",
            "#0d1117",
            "#e6edf3",
            "#8b949e",
            "#0d1117",
            "#e6edf3",
            "Deep GitHub dark default",
        ),
        theme(
            "moonlight",
            "Moonlight",
            ThemeMode::Dark,
            "#82aaff",
            "#131624",
            "#191c2b",
            "#212538",
            "#e2e8ff",
            "#9fa8cc",
            "#212538",
            "#e2e8ff",
            "Deep indigo moonlight with crisp blue accents",
        ),
        theme(
            "cozy-latte-dark",
            "Cozy Latte Dark",
            ThemeMode::Dark,
            "#e0a96d",
            "#1c1613",
            "#1c1714",
            "#26201c",
            "#efe5da",
            "#b8aa9b",
            "#26201c",
            "#efe5da",
            "Warm espresso dark theme with amber highlights",
        ),
        theme(
            "graphite-pop",
            "Graphite Pop",
            ThemeMode::Dark,
            "#38bdf8",
            "#111317",
            "#16181d",
            "#20232a",
            "#edf0f5",
            "#a2aab8",
            "#20232a",
            "#edf0f5",
            "Neutral graphite studio with electric cyan accents",
        ),
        theme(
            "2026-dark-mid",
            "2026 Dark Mid",
            ThemeMode::Dark,
            "#499bf3",
            "#0a0b0c",
            "#0b0c0d",
            "#0f1011",
            "#bfbfbf",
            "#8c8c8c",
            "#0a0b0c",
            "#c9d1d9",
            "Deep charcoal 2026 Dark Mid palette with crisp coral, lavender, and ice-blue syntax",
        ),
        theme(
            "high-contrast-dark",
            "High Contrast Dark",
            ThemeMode::Dark,
            "#6cb6ff",
            "#000000",
            "#000000",
            "#0a0a0a",
            "#ffffff",
            "#d0d7de",
            "#0a0a0a",
            "#ffffff",
            "Maximum legibility dark palette (WCAG AAA)",
        ),
    ]
}

pub fn find_theme(id: &str) -> Option<ThemeDescriptor> {
    builtin_themes().into_iter().find(|t| t.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn provides_twenty_five_unique_themes() {
        let themes = builtin_themes();
        assert_eq!(themes.len(), 25);
        let ids: HashSet<&str> = themes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids.len(), themes.len());
    }

    #[test]
    fn contains_both_light_and_dark_themes() {
        let themes = builtin_themes();
        assert_eq!(
            themes.iter().filter(|t| t.mode == ThemeMode::Light).count(),
            10
        );
        assert_eq!(
            themes.iter().filter(|t| t.mode == ThemeMode::Dark).count(),
            15
        );
        assert!(find_theme("islands-light").is_some());
        assert!(find_theme("darcula").is_some());
        assert!(find_theme("moonlight").is_some());
        assert!(find_theme("cozy-latte-dark").is_some());
        assert!(find_theme("graphite-pop").is_some());
        assert!(find_theme("2026-dark-mid").is_some());
    }

    #[test]
    fn all_themes_pass_wcag_aa_contrast() {
        for t in builtin_themes() {
            let text_on_surface = contrast_ratio(&t.text, &t.surface).expect("valid hex");
            assert!(
                text_on_surface >= 4.5,
                "theme {} text/surface contrast {:.2} < 4.5",
                t.id,
                text_on_surface
            );

            let text_on_bg = contrast_ratio(&t.text, &t.background).expect("valid hex");
            assert!(
                text_on_bg >= 4.5,
                "theme {} text/background contrast {:.2} < 4.5",
                t.id,
                text_on_bg
            );

            let muted_on_surface = contrast_ratio(&t.text_muted, &t.surface).expect("valid hex");
            assert!(
                muted_on_surface >= 4.5,
                "theme {} muted/surface contrast {:.2} < 4.5",
                t.id,
                muted_on_surface
            );

            let editor_text_on_bg =
                contrast_ratio(&t.editor_text, &t.editor_bg).expect("valid hex");
            assert!(
                editor_text_on_bg >= 4.5,
                "theme {} editor text/bg contrast {:.2} < 4.5",
                t.id,
                editor_text_on_bg
            );

            let accent_on_surface = contrast_ratio(&t.accent, &t.surface).expect("valid hex");
            assert!(
                accent_on_surface >= 3.0,
                "theme {} accent/surface contrast {:.2} < 3.0",
                t.id,
                accent_on_surface
            );

            let accent_fg_on_accent = contrast_ratio(&t.accent_fg, &t.accent).expect("valid hex");
            assert!(
                accent_fg_on_accent >= 4.5,
                "theme {} accent_fg/accent contrast {:.2} < 4.5",
                t.id,
                accent_fg_on_accent
            );
        }
    }

    #[test]
    fn intellij_light_differs_visibly_from_islands_light() {
        let islands = find_theme("islands-light").expect("islands-light theme exists");
        let intellij = find_theme("intellij-light").expect("intellij-light theme exists");
        assert_ne!(islands.background, intellij.background);
        assert_ne!(islands.accent, intellij.accent);
        assert_eq!(intellij.background, "#e6e7eb");
        assert_eq!(intellij.accent, "#1a5ca0");
    }

    #[test]
    fn parse_hex_color_rejects_multibyte_utf8_without_panicking() {
        assert_eq!(parse_hex_color("#\u{20AC}\u{20AC}"), None);
        assert_eq!(parse_hex_color("#aabbcc"), Some((0xaa, 0xbb, 0xcc)));
        assert_eq!(parse_hex_color("#zzzzzz"), None);
    }
}
