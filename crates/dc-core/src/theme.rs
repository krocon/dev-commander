use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Light,
    Dark,
}

/// Metadata describing an IDE theme / editor color scheme available in Dev Commander.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDescriptor {
    pub id: String,
    pub name: String,
    pub mode: ThemeMode,
    pub accent: String,
    pub background: String,
    pub surface: String,
    pub description: String,
}

fn theme(
    id: &str,
    name: &str,
    mode: ThemeMode,
    accent: &str,
    background: &str,
    surface: &str,
    description: &str,
) -> ThemeDescriptor {
    ThemeDescriptor {
        id: id.to_string(),
        name: name.to_string(),
        mode,
        accent: accent.to_string(),
        background: background.to_string(),
        surface: surface.to_string(),
        description: description.to_string(),
    }
}

/// Returns the curated catalog of 21 built-in light and dark themes ordered light -> dark.
pub fn builtin_themes() -> Vec<ThemeDescriptor> {
    vec![
        theme(
            "islands-light",
            "Islands Light",
            ThemeMode::Light,
            "#3574f0",
            "#f0f2f5",
            "#ffffff",
            "Crisp JetBrains Islands light workspace",
        ),
        theme(
            "intellij-light",
            "IntelliJ Light",
            ThemeMode::Light,
            "#2470b3",
            "#f7f8fa",
            "#ffffff",
            "Classic IntelliJ bright neutral UI",
        ),
        theme(
            "github-light",
            "GitHub Light",
            ThemeMode::Light,
            "#0969da",
            "#f6f8fa",
            "#ffffff",
            "Clean GitHub light palette",
        ),
        theme(
            "solarized-light",
            "Solarized Light",
            ThemeMode::Light,
            "#268bd2",
            "#eee8d5",
            "#fdf6e3",
            "Warm low-glare Solarized daylight",
        ),
        theme(
            "gruvbox-light-hard",
            "Gruvbox Light Hard",
            ThemeMode::Light,
            "#af3a03",
            "#f2e5bc",
            "#f9f5d7",
            "Retro warm Gruvbox high-contrast paper",
        ),
        theme(
            "catppuccin-latte",
            "Catppuccin Latte",
            ThemeMode::Light,
            "#1e66f5",
            "#e6e9ef",
            "#eff1f5",
            "Soothing pastel daylight theme",
        ),
        theme(
            "liquid-glass-light",
            "Liquid Glass Light",
            ThemeMode::Light,
            "#007aff",
            "#eef2f7",
            "#fafcff",
            "Airy translucent macOS-inspired light surface",
        ),
        theme(
            "chalkdraw-paper",
            "Chalkdraw Paper",
            ThemeMode::Light,
            "#2f6f4e",
            "#edeae2",
            "#f8f6f0",
            "Warm archival paper with slate ink",
        ),
        theme(
            "quiet-light",
            "Quiet Light",
            ThemeMode::Light,
            "#4b69c6",
            "#ededed",
            "#f5f5f5",
            "Calm muted light workspace",
        ),
        theme(
            "high-contrast-light",
            "High Contrast Light",
            ThemeMode::Light,
            "#0046b8",
            "#f0f0f0",
            "#ffffff",
            "Maximum legibility light palette (WCAG AAA)",
        ),
        theme(
            "islands-dark",
            "Islands Dark",
            ThemeMode::Dark,
            "#548af7",
            "#181a1f",
            "#1e2026",
            "Modern JetBrains Islands dark workspace",
        ),
        theme(
            "darcula",
            "Darcula",
            ThemeMode::Dark,
            "#589df6",
            "#2b2b2b",
            "#313335",
            "Iconic IntelliJ Darcula dark studio",
        ),
        theme(
            "one-dark",
            "One Dark",
            ThemeMode::Dark,
            "#61afef",
            "#21252b",
            "#282c34",
            "Balanced Atom / One Dark slate",
        ),
        theme(
            "gruvbox-material-dark",
            "Gruvbox Material Dark",
            ThemeMode::Dark,
            "#e78a4e",
            "#1d2021",
            "#282828",
            "Warm earthy retro dark coding palette",
        ),
        theme(
            "dracula",
            "Dracula",
            ThemeMode::Dark,
            "#bd93f9",
            "#21222c",
            "#282a36",
            "Vibrant violet-accented dark palette",
        ),
        theme(
            "nord",
            "Nord",
            ThemeMode::Dark,
            "#88c0d0",
            "#242933",
            "#2e3440",
            "Arctic north-bluish calm dark theme",
        ),
        theme(
            "catppuccin-mocha",
            "Catppuccin Mocha",
            ThemeMode::Dark,
            "#89b4fa",
            "#181825",
            "#1e1e2e",
            "Rich cozy dark pastel mocha",
        ),
        theme(
            "tokyo-night",
            "Tokyo Night",
            ThemeMode::Dark,
            "#7aa2f7",
            "#16161e",
            "#1a1b26",
            "Clean neon-accented midnight navy",
        ),
        theme(
            "monokai-pro",
            "Monokai Pro",
            ThemeMode::Dark,
            "#ffd866",
            "#221f22",
            "#2d2a2e",
            "Classic warm charcoal with vivid syntax",
        ),
        theme(
            "github-dark",
            "GitHub Dark",
            ThemeMode::Dark,
            "#58a6ff",
            "#010409",
            "#0d1117",
            "Deep GitHub dark default",
        ),
        theme(
            "high-contrast-dark",
            "High Contrast Dark",
            ThemeMode::Dark,
            "#6cb6ff",
            "#000000",
            "#0a0a0a",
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
    fn provides_at_least_twenty_unique_themes() {
        let themes = builtin_themes();
        assert!(themes.len() >= 20);
        let ids: HashSet<&str> = themes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids.len(), themes.len());
    }

    #[test]
    fn contains_both_light_and_dark_themes() {
        let themes = builtin_themes();
        assert!(themes.iter().any(|t| t.mode == ThemeMode::Light));
        assert!(themes.iter().any(|t| t.mode == ThemeMode::Dark));
        assert!(find_theme("islands-light").is_some());
        assert!(find_theme("darcula").is_some());
    }
}
