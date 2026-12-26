//! Look and feel: themes, colour palettes, fonts, spacing and visuals.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle, Theme, ThemePreference,
};
use serde::{Deserialize, Serialize};

use crate::i18n::{tr, Language};

/// Visual theme of the application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
    Obsidian,
    Editorial,
    Nordic,
    Emerald,
    Daylight,
}

/// Colour palette variation within a theme (modern, sober, pleasant).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaletteChoice {
    #[default]
    Modern,
    Sober,
    Pleasant,
}

impl PaletteChoice {
    pub const ALL: [PaletteChoice; 3] = [
        PaletteChoice::Modern,
        PaletteChoice::Sober,
        PaletteChoice::Pleasant,
    ];

    /// Display name tailored to the selected theme.
    pub fn label_for(self, theme: ThemeChoice, lang: Language) -> &'static str {
        match (theme, self) {
            (ThemeChoice::Obsidian, PaletteChoice::Modern) => {
                tr(lang, "Indigo (Modern)", "Indigo (Moderne)")
            }
            (ThemeChoice::Obsidian, PaletteChoice::Sober) => {
                tr(lang, "Slate (Sober)", "Ardoise (Sobre)")
            }
            (ThemeChoice::Obsidian, PaletteChoice::Pleasant) => {
                tr(lang, "Amethyst (Soft)", "Améthyste (Doux)")
            }
            (ThemeChoice::Editorial, PaletteChoice::Modern) => {
                tr(lang, "Terracotta (Warm)", "Terracotta (Moderne)")
            }
            (ThemeChoice::Editorial, PaletteChoice::Sober) => {
                tr(lang, "Sage (Sober)", "Sauge (Sobre)")
            }
            (ThemeChoice::Editorial, PaletteChoice::Pleasant) => {
                tr(lang, "Sepia (Soft)", "Sépia (Agréable)")
            }
            (ThemeChoice::Nordic, PaletteChoice::Modern) => {
                tr(lang, "Frost (Modern)", "Givre (Moderne)")
            }
            (ThemeChoice::Nordic, PaletteChoice::Sober) => {
                tr(lang, "Fjord (Sober)", "Fjord (Sobre)")
            }
            (ThemeChoice::Nordic, PaletteChoice::Pleasant) => {
                tr(lang, "Aurora (Soft)", "Aurore (Doux)")
            }
            (ThemeChoice::Emerald, PaletteChoice::Modern) => {
                tr(lang, "Emerald (Modern)", "Émeraude (Moderne)")
            }
            (ThemeChoice::Emerald, PaletteChoice::Sober) => {
                tr(lang, "Graphite (Sober)", "Graphite (Sobre)")
            }
            (ThemeChoice::Emerald, PaletteChoice::Pleasant) => {
                tr(lang, "Mint (Soft)", "Menthe douce (Agréable)")
            }
            (ThemeChoice::Daylight, PaletteChoice::Modern) => {
                tr(lang, "Cobalt (Modern)", "Cobalt (Moderne)")
            }
            (ThemeChoice::Daylight, PaletteChoice::Sober) => {
                tr(lang, "Mineral (Sober)", "Minéral (Sobre)")
            }
            (ThemeChoice::Daylight, PaletteChoice::Pleasant) => {
                tr(lang, "Lavender (Soft)", "Lavande (Agréable)")
            }
            (_, PaletteChoice::Modern) => tr(lang, "Modern", "Moderne"),
            (_, PaletteChoice::Sober) => tr(lang, "Sober", "Sobre"),
            (_, PaletteChoice::Pleasant) => tr(lang, "Soft", "Agréable"),
        }
    }
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 8] = [
        ThemeChoice::System,
        ThemeChoice::Obsidian,
        ThemeChoice::Editorial,
        ThemeChoice::Nordic,
        ThemeChoice::Emerald,
        ThemeChoice::Daylight,
        ThemeChoice::Light,
        ThemeChoice::Dark,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            ThemeChoice::System => tr(lang, "Follow system", "Suivre le système"),
            ThemeChoice::Light => tr(lang, "Classic Light", "Clair classique"),
            ThemeChoice::Dark => tr(lang, "Classic Dark", "Sombre classique"),
            ThemeChoice::Obsidian => "Obsidian Pro",
            ThemeChoice::Editorial => tr(lang, "Editorial Paper", "Papier Éditorial"),
            ThemeChoice::Nordic => tr(lang, "Arctic Nordic", "Nordique Arctique"),
            ThemeChoice::Emerald => tr(lang, "Emerald Terminal", "Terminal Émeraude"),
            ThemeChoice::Daylight => tr(lang, "Solar Mist", "Solaire Brume"),
        }
    }

    pub fn description(self, lang: Language) -> &'static str {
        match self {
            ThemeChoice::System => tr(
                lang,
                "Adapts automatically to your system light or dark mode.",
                "S’adapte automatiquement au mode clair ou sombre du système.",
            ),
            ThemeChoice::Light => tr(
                lang,
                "Original light interface with crisp neutral tones.",
                "Interface claire d’origine aux tons neutres.",
            ),
            ThemeChoice::Dark => tr(
                lang,
                "Original dark interface with balanced contrast.",
                "Interface sombre d’origine au contraste équilibré.",
            ),
            ThemeChoice::Obsidian => tr(
                lang,
                "Deep slate dark theme inspired by Raycast and Linear.",
                "Thème sombre ardoise profond inspiré de Raycast et Linear.",
            ),
            ThemeChoice::Editorial => tr(
                lang,
                "Warm ivory paper tones, gentle on the eyes for reading.",
                "Tons ivoire chaleureux et reposants pour la lecture.",
            ),
            ThemeChoice::Nordic => tr(
                lang,
                "Cool Scandinavian slate-blue theme with soft rounded accents.",
                "Palette scandinave bleu-ardoise apaisante et douce.",
            ),
            ThemeChoice::Emerald => tr(
                lang,
                "High-precision dark charcoal theme with sharp edges.",
                "Thème sombre haute précision aux lignes nettes.",
            ),
            ThemeChoice::Daylight => tr(
                lang,
                "Clean modern white and mist surfaces with soft highlights.",
                "Surfaces blanches et brumeuses épurées et lumineuses.",
            ),
        }
    }

    /// Key preview colours `[background, surface, accent]` for swatches.
    pub fn preview_colors(self, palette: PaletteChoice) -> [Color32; 3] {
        let spec = ThemeSpec::resolve(self, palette, false);
        [spec.panel_fill, spec.surface_fill, spec.accent]
    }

    pub fn apply(self, palette: PaletteChoice, ctx: &egui::Context) {
        ctx.set_theme(match self {
            ThemeChoice::System => ThemePreference::System,
            ThemeChoice::Light | ThemeChoice::Editorial | ThemeChoice::Daylight => {
                ThemePreference::Light
            }
            ThemeChoice::Dark
            | ThemeChoice::Obsidian
            | ThemeChoice::Nordic
            | ThemeChoice::Emerald => ThemePreference::Dark,
        });
        ctx.style_mut_of(Theme::Light, |style| {
            apply_style(style, self, palette, false);
        });
        ctx.style_mut_of(Theme::Dark, |style| {
            apply_style(style, self, palette, true);
        });
    }
}

/// Complete specification of colours and geometry for one `(ThemeChoice, PaletteChoice)`.
#[derive(Clone, Copy)]
struct ThemeSpec {
    dark: bool,
    panel_fill: Color32,
    window_fill: Color32,
    extreme_bg: Color32,
    surface_fill: Color32,
    border: Color32,
    accent: Color32,
    selection_bg: Color32,
    selection_fg: Color32,
    text_primary: Color32,
    hyperlink: Color32,
    corner_radius: u8,
    palette: Palette,
}

impl ThemeSpec {
    fn resolve(theme: ThemeChoice, choice: PaletteChoice, system_dark: bool) -> ThemeSpec {
        let effective = match theme {
            ThemeChoice::System => {
                if system_dark {
                    ThemeChoice::Dark
                } else {
                    ThemeChoice::Light
                }
            }
            other => other,
        };
        match (effective, choice) {
            // ── Classic Light ───────────────────────────────────────────────
            (ThemeChoice::Light, PaletteChoice::Modern) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(250, 250, 251),
                window_fill: Color32::from_rgb(252, 252, 253),
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(243, 244, 246),
                border: Color32::from_gray(206),
                accent: Color32::from_rgb(30, 100, 210),
                selection_bg: Color32::from_rgb(204, 226, 255),
                selection_fg: Color32::from_rgb(20, 60, 130),
                text_primary: Color32::from_gray(40),
                hyperlink: Color32::from_rgb(30, 100, 210),
                corner_radius: 6,
                palette: Palette {
                    match_bg: Color32::from_rgb(255, 232, 140),
                    current_match_bg: Color32::from_rgb(255, 170, 60),
                    match_fg: Color32::from_rgb(30, 25, 10),
                    dim: Color32::from_gray(100),
                    faint: Color32::from_gray(150),
                    warning: Color32::from_rgb(170, 105, 0),
                    error: Color32::from_rgb(190, 40, 40),
                    good: Color32::from_rgb(30, 130, 60),
                    online: Color32::from_rgb(40, 120, 205),
                },
            },
            (ThemeChoice::Light, PaletteChoice::Sober) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(248, 248, 248),
                window_fill: Color32::from_rgb(251, 251, 251),
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(239, 240, 242),
                border: Color32::from_gray(204),
                accent: Color32::from_rgb(71, 85, 105),
                selection_bg: Color32::from_rgb(220, 226, 234),
                selection_fg: Color32::from_rgb(30, 41, 59),
                text_primary: Color32::from_gray(42),
                hyperlink: Color32::from_rgb(51, 65, 85),
                corner_radius: 5,
                palette: Palette {
                    match_bg: Color32::from_rgb(244, 228, 166),
                    current_match_bg: Color32::from_rgb(226, 178, 92),
                    match_fg: Color32::from_rgb(35, 30, 18),
                    dim: Color32::from_gray(105),
                    faint: Color32::from_gray(152),
                    warning: Color32::from_rgb(161, 98, 7),
                    error: Color32::from_rgb(185, 45, 45),
                    good: Color32::from_rgb(34, 120, 74),
                    online: Color32::from_rgb(56, 114, 166),
                },
            },
            (ThemeChoice::Light, PaletteChoice::Pleasant) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(250, 251, 253),
                window_fill: Color32::from_rgb(253, 253, 255),
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(241, 245, 249),
                border: Color32::from_rgb(208, 214, 224),
                accent: Color32::from_rgb(13, 148, 136),
                selection_bg: Color32::from_rgb(204, 238, 234),
                selection_fg: Color32::from_rgb(17, 94, 89),
                text_primary: Color32::from_rgb(38, 45, 56),
                hyperlink: Color32::from_rgb(15, 118, 110),
                corner_radius: 7,
                palette: Palette {
                    match_bg: Color32::from_rgb(254, 235, 158),
                    current_match_bg: Color32::from_rgb(245, 182, 86),
                    match_fg: Color32::from_rgb(35, 28, 12),
                    dim: Color32::from_rgb(100, 110, 126),
                    faint: Color32::from_rgb(148, 156, 170),
                    warning: Color32::from_rgb(180, 100, 15),
                    error: Color32::from_rgb(190, 50, 60),
                    good: Color32::from_rgb(22, 135, 85),
                    online: Color32::from_rgb(35, 130, 195),
                },
            },

            // ── Classic Dark ────────────────────────────────────────────────
            (ThemeChoice::Dark, PaletteChoice::Modern) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(30, 31, 34),
                window_fill: Color32::from_rgb(36, 37, 41),
                extreme_bg: Color32::from_rgb(20, 21, 23),
                surface_fill: Color32::from_rgb(38, 39, 43),
                border: Color32::from_rgb(60, 62, 68),
                accent: Color32::from_rgb(96, 165, 250),
                selection_bg: Color32::from_rgb(38, 79, 140),
                selection_fg: Color32::from_rgb(200, 225, 255),
                text_primary: Color32::from_gray(215),
                hyperlink: Color32::from_rgb(96, 165, 250),
                corner_radius: 6,
                palette: Palette {
                    match_bg: Color32::from_rgb(110, 84, 16),
                    current_match_bg: Color32::from_rgb(196, 122, 20),
                    match_fg: Color32::from_rgb(255, 244, 214),
                    dim: Color32::from_gray(160),
                    faint: Color32::from_gray(110),
                    warning: Color32::from_rgb(240, 180, 70),
                    error: Color32::from_rgb(240, 110, 100),
                    good: Color32::from_rgb(110, 200, 130),
                    online: Color32::from_rgb(130, 190, 245),
                },
            },
            (ThemeChoice::Dark, PaletteChoice::Sober) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(28, 29, 32),
                window_fill: Color32::from_rgb(34, 35, 38),
                extreme_bg: Color32::from_rgb(20, 21, 23),
                surface_fill: Color32::from_rgb(41, 43, 47),
                border: Color32::from_rgb(58, 60, 66),
                accent: Color32::from_rgb(148, 163, 184),
                selection_bg: Color32::from_rgb(56, 65, 80),
                selection_fg: Color32::from_rgb(232, 236, 242),
                text_primary: Color32::from_gray(212),
                hyperlink: Color32::from_rgb(148, 178, 212),
                corner_radius: 5,
                palette: Palette {
                    match_bg: Color32::from_rgb(98, 78, 26),
                    current_match_bg: Color32::from_rgb(168, 114, 36),
                    match_fg: Color32::from_rgb(252, 242, 215),
                    dim: Color32::from_gray(155),
                    faint: Color32::from_gray(106),
                    warning: Color32::from_rgb(225, 170, 75),
                    error: Color32::from_rgb(225, 105, 100),
                    good: Color32::from_rgb(105, 185, 130),
                    online: Color32::from_rgb(130, 175, 220),
                },
            },
            (ThemeChoice::Dark, PaletteChoice::Pleasant) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(30, 32, 36),
                window_fill: Color32::from_rgb(36, 39, 44),
                extreme_bg: Color32::from_rgb(21, 23, 27),
                surface_fill: Color32::from_rgb(42, 46, 52),
                border: Color32::from_rgb(62, 68, 76),
                accent: Color32::from_rgb(94, 234, 212),
                selection_bg: Color32::from_rgb(30, 82, 84),
                selection_fg: Color32::from_rgb(210, 248, 244),
                text_primary: Color32::from_rgb(220, 226, 234),
                hyperlink: Color32::from_rgb(94, 214, 200),
                corner_radius: 7,
                palette: Palette {
                    match_bg: Color32::from_rgb(108, 86, 24),
                    current_match_bg: Color32::from_rgb(184, 122, 34),
                    match_fg: Color32::from_rgb(255, 244, 218),
                    dim: Color32::from_rgb(154, 164, 176),
                    faint: Color32::from_rgb(108, 118, 130),
                    warning: Color32::from_rgb(238, 182, 82),
                    error: Color32::from_rgb(238, 116, 116),
                    good: Color32::from_rgb(108, 206, 146),
                    online: Color32::from_rgb(112, 196, 238),
                },
            },

            // ── 1. Obsidian Pro ─────────────────────────────────────────────
            (ThemeChoice::Obsidian, PaletteChoice::Modern) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(18, 19, 24),
                window_fill: Color32::from_rgb(23, 25, 32),
                extreme_bg: Color32::from_rgb(13, 14, 18),
                surface_fill: Color32::from_rgb(30, 33, 43),
                border: Color32::from_rgb(48, 52, 68),
                accent: Color32::from_rgb(99, 102, 241),
                selection_bg: Color32::from_rgb(52, 56, 122),
                selection_fg: Color32::from_rgb(238, 242, 255),
                text_primary: Color32::from_rgb(241, 245, 249),
                hyperlink: Color32::from_rgb(129, 140, 248),
                corner_radius: 8,
                palette: Palette {
                    match_bg: Color32::from_rgb(92, 66, 18),
                    current_match_bg: Color32::from_rgb(176, 110, 18),
                    match_fg: Color32::from_rgb(254, 243, 199),
                    dim: Color32::from_rgb(148, 163, 184),
                    faint: Color32::from_rgb(100, 116, 139),
                    warning: Color32::from_rgb(245, 184, 72),
                    error: Color32::from_rgb(248, 113, 113),
                    good: Color32::from_rgb(52, 211, 153),
                    online: Color32::from_rgb(96, 165, 250),
                },
            },
            (ThemeChoice::Obsidian, PaletteChoice::Sober) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(19, 20, 24),
                window_fill: Color32::from_rgb(25, 26, 31),
                extreme_bg: Color32::from_rgb(14, 15, 18),
                surface_fill: Color32::from_rgb(33, 35, 42),
                border: Color32::from_rgb(50, 53, 62),
                accent: Color32::from_rgb(148, 163, 184),
                selection_bg: Color32::from_rgb(52, 58, 72),
                selection_fg: Color32::from_rgb(241, 245, 249),
                text_primary: Color32::from_rgb(232, 236, 242),
                hyperlink: Color32::from_rgb(165, 180, 204),
                corner_radius: 7,
                palette: Palette {
                    match_bg: Color32::from_rgb(84, 68, 28),
                    current_match_bg: Color32::from_rgb(154, 108, 36),
                    match_fg: Color32::from_rgb(250, 240, 214),
                    dim: Color32::from_rgb(148, 156, 170),
                    faint: Color32::from_rgb(98, 106, 118),
                    warning: Color32::from_rgb(228, 172, 74),
                    error: Color32::from_rgb(232, 112, 112),
                    good: Color32::from_rgb(96, 188, 138),
                    online: Color32::from_rgb(122, 172, 224),
                },
            },
            (ThemeChoice::Obsidian, PaletteChoice::Pleasant) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(21, 19, 28),
                window_fill: Color32::from_rgb(27, 25, 36),
                extreme_bg: Color32::from_rgb(15, 14, 21),
                surface_fill: Color32::from_rgb(35, 32, 46),
                border: Color32::from_rgb(56, 52, 72),
                accent: Color32::from_rgb(167, 139, 250),
                selection_bg: Color32::from_rgb(72, 56, 126),
                selection_fg: Color32::from_rgb(245, 240, 255),
                text_primary: Color32::from_rgb(238, 236, 248),
                hyperlink: Color32::from_rgb(196, 181, 253),
                corner_radius: 9,
                palette: Palette {
                    match_bg: Color32::from_rgb(102, 74, 34),
                    current_match_bg: Color32::from_rgb(184, 116, 44),
                    match_fg: Color32::from_rgb(254, 244, 218),
                    dim: Color32::from_rgb(164, 158, 186),
                    faint: Color32::from_rgb(112, 108, 134),
                    warning: Color32::from_rgb(246, 186, 92),
                    error: Color32::from_rgb(246, 122, 138),
                    good: Color32::from_rgb(110, 212, 162),
                    online: Color32::from_rgb(138, 184, 248),
                },
            },

            // ── 2. Papier Éditorial ─────────────────────────────────────────
            (ThemeChoice::Editorial, PaletteChoice::Modern) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(247, 244, 238),
                window_fill: Color32::from_rgb(251, 249, 245),
                extreme_bg: Color32::from_rgb(255, 254, 251),
                surface_fill: Color32::from_rgb(239, 234, 224),
                border: Color32::from_rgb(220, 212, 198),
                accent: Color32::from_rgb(194, 65, 12),
                selection_bg: Color32::from_rgb(252, 222, 204),
                selection_fg: Color32::from_rgb(124, 45, 18),
                text_primary: Color32::from_rgb(28, 25, 23),
                hyperlink: Color32::from_rgb(180, 58, 12),
                corner_radius: 7,
                palette: Palette {
                    match_bg: Color32::from_rgb(253, 230, 138),
                    current_match_bg: Color32::from_rgb(253, 186, 116),
                    match_fg: Color32::from_rgb(69, 26, 3),
                    dim: Color32::from_rgb(87, 83, 78),
                    faint: Color32::from_rgb(140, 133, 123),
                    warning: Color32::from_rgb(180, 83, 9),
                    error: Color32::from_rgb(185, 28, 28),
                    good: Color32::from_rgb(21, 128, 61),
                    online: Color32::from_rgb(3, 105, 161),
                },
            },
            (ThemeChoice::Editorial, PaletteChoice::Sober) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(244, 245, 240),
                window_fill: Color32::from_rgb(249, 250, 247),
                extreme_bg: Color32::from_rgb(254, 255, 253),
                surface_fill: Color32::from_rgb(233, 235, 227),
                border: Color32::from_rgb(210, 214, 202),
                accent: Color32::from_rgb(77, 124, 15),
                selection_bg: Color32::from_rgb(220, 235, 202),
                selection_fg: Color32::from_rgb(44, 72, 12),
                text_primary: Color32::from_rgb(32, 36, 30),
                hyperlink: Color32::from_rgb(63, 98, 18),
                corner_radius: 6,
                palette: Palette {
                    match_bg: Color32::from_rgb(245, 232, 160),
                    current_match_bg: Color32::from_rgb(230, 188, 96),
                    match_fg: Color32::from_rgb(40, 36, 14),
                    dim: Color32::from_rgb(92, 98, 86),
                    faint: Color32::from_rgb(142, 148, 136),
                    warning: Color32::from_rgb(161, 98, 7),
                    error: Color32::from_rgb(176, 42, 42),
                    good: Color32::from_rgb(42, 122, 58),
                    online: Color32::from_rgb(32, 108, 148),
                },
            },
            (ThemeChoice::Editorial, PaletteChoice::Pleasant) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(250, 245, 235),
                window_fill: Color32::from_rgb(253, 249, 242),
                extreme_bg: Color32::from_rgb(255, 253, 248),
                surface_fill: Color32::from_rgb(242, 234, 218),
                border: Color32::from_rgb(224, 212, 190),
                accent: Color32::from_rgb(146, 64, 14),
                selection_bg: Color32::from_rgb(248, 224, 184),
                selection_fg: Color32::from_rgb(100, 44, 10),
                text_primary: Color32::from_rgb(44, 34, 24),
                hyperlink: Color32::from_rgb(138, 68, 18),
                corner_radius: 8,
                palette: Palette {
                    match_bg: Color32::from_rgb(252, 228, 146),
                    current_match_bg: Color32::from_rgb(242, 178, 88),
                    match_fg: Color32::from_rgb(56, 30, 8),
                    dim: Color32::from_rgb(108, 92, 74),
                    faint: Color32::from_rgb(156, 140, 122),
                    warning: Color32::from_rgb(176, 94, 12),
                    error: Color32::from_rgb(182, 42, 38),
                    good: Color32::from_rgb(34, 126, 64),
                    online: Color32::from_rgb(26, 110, 156),
                },
            },

            // ── 3. Nordique Arctique ────────────────────────────────────────
            (ThemeChoice::Nordic, PaletteChoice::Modern) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(25, 32, 42),
                window_fill: Color32::from_rgb(31, 39, 51),
                extreme_bg: Color32::from_rgb(20, 26, 34),
                surface_fill: Color32::from_rgb(39, 49, 64),
                border: Color32::from_rgb(58, 72, 92),
                accent: Color32::from_rgb(56, 189, 248),
                selection_bg: Color32::from_rgb(32, 86, 124),
                selection_fg: Color32::from_rgb(224, 242, 254),
                text_primary: Color32::from_rgb(236, 239, 244),
                hyperlink: Color32::from_rgb(125, 211, 252),
                corner_radius: 10,
                palette: Palette {
                    match_bg: Color32::from_rgb(104, 86, 36),
                    current_match_bg: Color32::from_rgb(184, 134, 52),
                    match_fg: Color32::from_rgb(254, 243, 199),
                    dim: Color32::from_rgb(165, 180, 199),
                    faint: Color32::from_rgb(110, 126, 148),
                    warning: Color32::from_rgb(235, 203, 139),
                    error: Color32::from_rgb(191, 97, 106),
                    good: Color32::from_rgb(163, 190, 140),
                    online: Color32::from_rgb(129, 161, 193),
                },
            },
            (ThemeChoice::Nordic, PaletteChoice::Sober) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(29, 36, 46),
                window_fill: Color32::from_rgb(36, 44, 56),
                extreme_bg: Color32::from_rgb(22, 28, 36),
                surface_fill: Color32::from_rgb(44, 54, 68),
                border: Color32::from_rgb(62, 74, 92),
                accent: Color32::from_rgb(129, 161, 193),
                selection_bg: Color32::from_rgb(56, 76, 102),
                selection_fg: Color32::from_rgb(236, 239, 244),
                text_primary: Color32::from_rgb(229, 233, 240),
                hyperlink: Color32::from_rgb(136, 192, 208),
                corner_radius: 8,
                palette: Palette {
                    match_bg: Color32::from_rgb(98, 84, 42),
                    current_match_bg: Color32::from_rgb(168, 128, 58),
                    match_fg: Color32::from_rgb(252, 244, 218),
                    dim: Color32::from_rgb(158, 172, 190),
                    faint: Color32::from_rgb(108, 122, 140),
                    warning: Color32::from_rgb(225, 190, 124),
                    error: Color32::from_rgb(198, 108, 116),
                    good: Color32::from_rgb(152, 186, 142),
                    online: Color32::from_rgb(136, 178, 210),
                },
            },
            (ThemeChoice::Nordic, PaletteChoice::Pleasant) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(26, 34, 45),
                window_fill: Color32::from_rgb(32, 42, 54),
                extreme_bg: Color32::from_rgb(20, 27, 36),
                surface_fill: Color32::from_rgb(40, 52, 66),
                border: Color32::from_rgb(58, 76, 94),
                accent: Color32::from_rgb(94, 234, 212),
                selection_bg: Color32::from_rgb(32, 92, 96),
                selection_fg: Color32::from_rgb(220, 250, 246),
                text_primary: Color32::from_rgb(236, 242, 248),
                hyperlink: Color32::from_rgb(143, 224, 214),
                corner_radius: 10,
                palette: Palette {
                    match_bg: Color32::from_rgb(104, 88, 38),
                    current_match_bg: Color32::from_rgb(184, 138, 56),
                    match_fg: Color32::from_rgb(254, 246, 216),
                    dim: Color32::from_rgb(164, 182, 198),
                    faint: Color32::from_rgb(112, 130, 146),
                    warning: Color32::from_rgb(238, 202, 134),
                    error: Color32::from_rgb(212, 114, 124),
                    good: Color32::from_rgb(134, 214, 174),
                    online: Color32::from_rgb(122, 196, 238),
                },
            },

            // ── 4. Terminal Émeraude ─────────────────────────────────────────
            (ThemeChoice::Emerald, PaletteChoice::Modern) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(10, 14, 13),
                window_fill: Color32::from_rgb(15, 21, 19),
                extreme_bg: Color32::from_rgb(6, 9, 8),
                surface_fill: Color32::from_rgb(21, 30, 27),
                border: Color32::from_rgb(34, 68, 56),
                accent: Color32::from_rgb(16, 185, 129),
                selection_bg: Color32::from_rgb(18, 78, 58),
                selection_fg: Color32::from_rgb(209, 250, 229),
                text_primary: Color32::from_rgb(236, 253, 245),
                hyperlink: Color32::from_rgb(52, 211, 153),
                corner_radius: 4,
                palette: Palette {
                    match_bg: Color32::from_rgb(20, 92, 66),
                    current_match_bg: Color32::from_rgb(168, 124, 22),
                    match_fg: Color32::from_rgb(167, 243, 208),
                    dim: Color32::from_rgb(156, 163, 175),
                    faint: Color32::from_rgb(107, 114, 128),
                    warning: Color32::from_rgb(250, 204, 21),
                    error: Color32::from_rgb(248, 113, 113),
                    good: Color32::from_rgb(52, 211, 153),
                    online: Color32::from_rgb(45, 212, 191),
                },
            },
            (ThemeChoice::Emerald, PaletteChoice::Sober) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(13, 17, 16),
                window_fill: Color32::from_rgb(19, 24, 22),
                extreme_bg: Color32::from_rgb(9, 12, 11),
                surface_fill: Color32::from_rgb(26, 33, 30),
                border: Color32::from_rgb(46, 58, 52),
                accent: Color32::from_rgb(110, 168, 142),
                selection_bg: Color32::from_rgb(38, 66, 56),
                selection_fg: Color32::from_rgb(232, 244, 238),
                text_primary: Color32::from_rgb(224, 234, 229),
                hyperlink: Color32::from_rgb(118, 194, 162),
                corner_radius: 4,
                palette: Palette {
                    match_bg: Color32::from_rgb(48, 86, 68),
                    current_match_bg: Color32::from_rgb(152, 118, 36),
                    match_fg: Color32::from_rgb(218, 244, 230),
                    dim: Color32::from_rgb(148, 160, 154),
                    faint: Color32::from_rgb(98, 108, 104),
                    warning: Color32::from_rgb(226, 182, 74),
                    error: Color32::from_rgb(228, 112, 112),
                    good: Color32::from_rgb(98, 192, 144),
                    online: Color32::from_rgb(96, 184, 176),
                },
            },
            (ThemeChoice::Emerald, PaletteChoice::Pleasant) => ThemeSpec {
                dark: true,
                panel_fill: Color32::from_rgb(14, 21, 19),
                window_fill: Color32::from_rgb(20, 29, 26),
                extreme_bg: Color32::from_rgb(10, 15, 14),
                surface_fill: Color32::from_rgb(28, 40, 36),
                border: Color32::from_rgb(44, 72, 62),
                accent: Color32::from_rgb(110, 231, 183),
                selection_bg: Color32::from_rgb(30, 84, 68),
                selection_fg: Color32::from_rgb(224, 252, 240),
                text_primary: Color32::from_rgb(232, 248, 242),
                hyperlink: Color32::from_rgb(110, 231, 183),
                corner_radius: 5,
                palette: Palette {
                    match_bg: Color32::from_rgb(34, 96, 74),
                    current_match_bg: Color32::from_rgb(176, 132, 42),
                    match_fg: Color32::from_rgb(222, 252, 238),
                    dim: Color32::from_rgb(154, 176, 168),
                    faint: Color32::from_rgb(102, 122, 115),
                    warning: Color32::from_rgb(242, 198, 86),
                    error: Color32::from_rgb(242, 122, 122),
                    good: Color32::from_rgb(110, 231, 183),
                    online: Color32::from_rgb(94, 214, 204),
                },
            },

            // ── 5. Solaire Brume ────────────────────────────────────────────
            (ThemeChoice::Daylight, PaletteChoice::Modern) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(248, 250, 252),
                window_fill: Color32::WHITE,
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(238, 242, 246),
                border: Color32::from_rgb(212, 220, 230),
                accent: Color32::from_rgb(37, 99, 235),
                selection_bg: Color32::from_rgb(219, 234, 254),
                selection_fg: Color32::from_rgb(30, 64, 175),
                text_primary: Color32::from_rgb(15, 23, 42),
                hyperlink: Color32::from_rgb(37, 99, 235),
                corner_radius: 9,
                palette: Palette {
                    match_bg: Color32::from_rgb(254, 240, 138),
                    current_match_bg: Color32::from_rgb(253, 224, 71),
                    match_fg: Color32::from_rgb(113, 63, 18),
                    dim: Color32::from_rgb(71, 85, 105),
                    faint: Color32::from_rgb(148, 163, 184),
                    warning: Color32::from_rgb(202, 138, 4),
                    error: Color32::from_rgb(220, 38, 38),
                    good: Color32::from_rgb(22, 163, 74),
                    online: Color32::from_rgb(2, 132, 199),
                },
            },
            (ThemeChoice::Daylight, PaletteChoice::Sober) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(246, 247, 249),
                window_fill: Color32::from_rgb(252, 253, 254),
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(236, 239, 244),
                border: Color32::from_rgb(206, 212, 220),
                accent: Color32::from_rgb(71, 85, 105),
                selection_bg: Color32::from_rgb(224, 229, 236),
                selection_fg: Color32::from_rgb(30, 41, 59),
                text_primary: Color32::from_rgb(30, 41, 59),
                hyperlink: Color32::from_rgb(51, 65, 85),
                corner_radius: 7,
                palette: Palette {
                    match_bg: Color32::from_rgb(248, 232, 162),
                    current_match_bg: Color32::from_rgb(232, 190, 92),
                    match_fg: Color32::from_rgb(52, 38, 12),
                    dim: Color32::from_rgb(88, 98, 112),
                    faint: Color32::from_rgb(144, 154, 168),
                    warning: Color32::from_rgb(176, 112, 16),
                    error: Color32::from_rgb(192, 48, 48),
                    good: Color32::from_rgb(32, 138, 76),
                    online: Color32::from_rgb(44, 116, 174),
                },
            },
            (ThemeChoice::Daylight, PaletteChoice::Pleasant) => ThemeSpec {
                dark: false,
                panel_fill: Color32::from_rgb(249, 249, 254),
                window_fill: Color32::from_rgb(253, 253, 255),
                extreme_bg: Color32::WHITE,
                surface_fill: Color32::from_rgb(240, 241, 250),
                border: Color32::from_rgb(214, 218, 234),
                accent: Color32::from_rgb(79, 70, 229),
                selection_bg: Color32::from_rgb(224, 225, 254),
                selection_fg: Color32::from_rgb(55, 48, 163),
                text_primary: Color32::from_rgb(24, 28, 48),
                hyperlink: Color32::from_rgb(79, 70, 229),
                corner_radius: 10,
                palette: Palette {
                    match_bg: Color32::from_rgb(254, 236, 148),
                    current_match_bg: Color32::from_rgb(248, 192, 76),
                    match_fg: Color32::from_rgb(66, 38, 8),
                    dim: Color32::from_rgb(90, 96, 124),
                    faint: Color32::from_rgb(148, 154, 180),
                    warning: Color32::from_rgb(194, 122, 14),
                    error: Color32::from_rgb(208, 48, 68),
                    good: Color32::from_rgb(26, 146, 86),
                    online: Color32::from_rgb(46, 124, 214),
                },
            },

            // `System` is already resolved above, so this arm is unreachable.
            (ThemeChoice::System, _) => unreachable!(),
        }
    }
}

/// Colours that are not part of egui's own visuals.
#[derive(Clone, Copy)]
pub struct Palette {
    /// Background of a query match in text.
    pub match_bg: Color32,
    /// Background of the match the preview is positioned at.
    pub current_match_bg: Color32,
    /// Text colour on top of either match background.
    pub match_fg: Color32,
    /// Secondary text: paths, sizes, dates.
    pub dim: Color32,
    /// Even dimmer: hints and separators.
    pub faint: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub good: Color32,
    /// The cloud on the icon of a file that is kept online.
    pub online: Color32,
}

impl Palette {
    pub fn for_theme(
        theme: ThemeChoice,
        palette: PaletteChoice,
        visuals: &egui::Visuals,
    ) -> Palette {
        ThemeSpec::resolve(theme, palette, visuals.dark_mode).palette
    }

    #[allow(dead_code)]
    pub fn of(visuals: &egui::Visuals) -> Palette {
        Self::for_theme(ThemeChoice::System, PaletteChoice::Modern, visuals)
    }
}

fn apply_style(style: &mut egui::Style, theme: ThemeChoice, choice: PaletteChoice, dark: bool) {
    let spec = ThemeSpec::resolve(theme, choice, dark);
    let mut visuals = if spec.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = spec.panel_fill;
    visuals.window_fill = spec.window_fill;
    visuals.extreme_bg_color = spec.extreme_bg;
    visuals.faint_bg_color = spec.surface_fill;
    visuals.selection.bg_fill = spec.selection_bg;
    visuals.selection.stroke = egui::Stroke::new(1.0, spec.selection_fg);
    visuals.hyperlink_color = spec.hyperlink;
    visuals.window_stroke = egui::Stroke::new(1.0, spec.border);

    let r = spec.corner_radius;
    visuals.window_corner_radius = egui::CornerRadius::same(r.saturating_add(2));
    visuals.menu_corner_radius = egui::CornerRadius::same(r);

    visuals.widgets.noninteractive.fg_stroke.color = spec.text_primary;
    visuals.widgets.noninteractive.bg_fill = spec.panel_fill;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, spec.border);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(r);

    visuals.widgets.inactive.bg_fill = spec.surface_fill;
    visuals.widgets.inactive.weak_bg_fill = spec.surface_fill;
    visuals.widgets.inactive.fg_stroke.color = spec.text_primary;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, spec.border);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(r);

    visuals.widgets.hovered.bg_fill = spec.selection_bg;
    visuals.widgets.hovered.weak_bg_fill = spec.selection_bg;
    visuals.widgets.hovered.fg_stroke.color = spec.text_primary;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, spec.accent);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(r);

    visuals.widgets.active.bg_fill = spec.selection_bg;
    visuals.widgets.active.weak_bg_fill = spec.selection_bg;
    visuals.widgets.active.fg_stroke.color = spec.selection_fg;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5, spec.accent);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(r);

    visuals.widgets.open.bg_fill = spec.surface_fill;
    visuals.widgets.open.weak_bg_fill = spec.surface_fill;
    visuals.widgets.open.fg_stroke.color = spec.text_primary;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, spec.accent);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(r);

    style.visuals = visuals;
}

/// Fonts that make good interface text, most preferred first. The first one
/// that exists is used; otherwise egui's bundled font stays.
fn system_ui_font_candidates() -> Vec<std::path::PathBuf> {
    let mut list = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let fonts = std::path::Path::new(&windir).join("Fonts");
        list.push(fonts.join("segoeui.ttf"));
        list.push(fonts.join("tahoma.ttf"));
        list.push(fonts.join("arial.ttf"));
    } else if cfg!(target_os = "macos") {
        list.push("/System/Library/Fonts/SFNS.ttf".into());
        list.push("/System/Library/Fonts/Helvetica.ttc".into());
    } else {
        list.extend(unix_ui_font_candidates(
            std::env::var_os("XDG_DATA_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
            std::env::var_os("XDG_DATA_DIRS").as_deref(),
        ));
    }
    list
}

/// Candidate Linux/Unix UI font files resolved through `XDG_DATA_HOME` and
/// `XDG_DATA_DIRS` (defaulting to `/usr/local/share` and `/usr/share` per the
/// XDG Base Directory specification) rather than hardcoded `/usr/share/fonts`
/// paths.
fn unix_ui_font_candidates(
    xdg_data_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
    xdg_data_dirs: Option<&std::ffi::OsStr>,
) -> Vec<std::path::PathBuf> {
    let mut bases: Vec<std::path::PathBuf> = Vec::new();
    if let Some(dir) = xdg_data_home.filter(|d| !d.is_empty()) {
        bases.push(std::path::PathBuf::from(dir));
    } else if let Some(home) = home.filter(|h| !h.is_empty()) {
        bases.push(std::path::Path::new(home).join(".local").join("share"));
    }
    let dirs = xdg_data_dirs.filter(|d| !d.is_empty());
    match dirs {
        Some(dirs) => {
            bases.extend(std::env::split_paths(dirs).filter(|p| !p.as_os_str().is_empty()))
        }
        None => bases.extend([
            std::path::PathBuf::from("/usr/local/share"),
            std::path::PathBuf::from("/usr/share"),
        ]),
    }

    let relative = [
        "truetype/inter/Inter-Regular.ttf",
        "inter/Inter-Regular.ttf",
        "opentype/inter/Inter-Regular.otf",
        "truetype/noto/NotoSans-Regular.ttf",
        "noto/NotoSans-Regular.ttf",
        "google-noto/NotoSans-Regular.ttf",
        "truetype/ubuntu/Ubuntu-R.ttf",
        "ubuntu/Ubuntu-R.ttf",
        "truetype/open-sans/OpenSans-Regular.ttf",
        "open-sans/OpenSans-Regular.ttf",
        "truetype/liberation2/LiberationSans-Regular.ttf",
        "truetype/liberation/LiberationSans-Regular.ttf",
        "liberation-sans/LiberationSans-Regular.ttf",
        "liberation/LiberationSans-Regular.ttf",
        "TTF/LiberationSans-Regular.ttf",
    ];
    let mut list = Vec::with_capacity(bases.len() * relative.len());
    for rel in relative {
        for base in &bases {
            list.push(base.join("fonts").join(rel));
        }
    }
    list
}

fn system_mono_font_candidates() -> Vec<std::path::PathBuf> {
    let mut list = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let fonts = std::path::Path::new(&windir).join("Fonts");
        list.push(fonts.join("consola.ttf"));
    }
    list
}

fn first_readable(candidates: Vec<std::path::PathBuf>) -> Option<Vec<u8>> {
    candidates.into_iter().find_map(|path| {
        // A font file is a few hundred kilobytes; refuse anything absurd.
        let size = std::fs::metadata(&path).ok()?.len();
        if size == 0 || size > 32 << 20 {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        log::debug!("interface font: {}", path.display());
        Some(bytes)
    })
}

/// Install fonts and the base style for both themes.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = first_readable(system_ui_font_candidates()) {
        fonts
            .font_data
            .insert("system-ui".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "system-ui".into());
    }
    if let Some(bytes) = first_readable(system_mono_font_candidates()) {
        fonts
            .font_data
            .insert("system-mono".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "system-mono".into());
    }
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::proportional(21.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll.floating = false;
        style.spacing.scroll.bar_width = 14.0;
        style.spacing.scroll.floating_width = 10.0;
        style.spacing.scroll.handle_min_length = 36.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
        style.interaction.selectable_labels = true;
    });
    ThemeChoice::System.apply(PaletteChoice::Modern, ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_and_palette_has_labels_and_distinct_swatches() {
        for theme in ThemeChoice::ALL {
            assert!(!theme.label(Language::English).is_empty());
            assert!(!theme.label(Language::French).is_empty());
            assert!(!theme.description(Language::French).is_empty());
            let mut accents = Vec::new();
            for palette in PaletteChoice::ALL {
                assert!(!palette.label_for(theme, Language::English).is_empty());
                assert!(!palette.label_for(theme, Language::French).is_empty());
                let colors = theme.preview_colors(palette);
                accents.push(colors[2]);
            }
            // Each theme offers 3 distinct accent palettes.
            assert_ne!(accents[0], accents[1], "{theme:?}");
            assert_ne!(accents[1], accents[2], "{theme:?}");
            assert_ne!(accents[0], accents[2], "{theme:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_ui_fonts_follow_xdg_data_dirs_and_default_to_standard_paths() {
        use std::ffi::OsStr;
        let default_paths = unix_ui_font_candidates(None, Some(OsStr::new("/home/me")), None);
        assert_eq!(
            default_paths[0],
            std::path::PathBuf::from(
                "/home/me/.local/share/fonts/truetype/inter/Inter-Regular.ttf"
            )
        );
        assert_eq!(
            default_paths[1],
            std::path::PathBuf::from("/usr/local/share/fonts/truetype/inter/Inter-Regular.ttf")
        );
        assert_eq!(
            default_paths[2],
            std::path::PathBuf::from("/usr/share/fonts/truetype/inter/Inter-Regular.ttf")
        );

        let custom = unix_ui_font_candidates(
            Some(OsStr::new("/custom/data")),
            Some(OsStr::new("/home/me")),
            Some(OsStr::new("/nix/share:/opt/share")),
        );
        assert_eq!(
            custom[0],
            std::path::PathBuf::from("/custom/data/fonts/truetype/inter/Inter-Regular.ttf")
        );
        assert_eq!(
            custom[1],
            std::path::PathBuf::from("/nix/share/fonts/truetype/inter/Inter-Regular.ttf")
        );
        assert_eq!(
            custom[2],
            std::path::PathBuf::from("/opt/share/fonts/truetype/inter/Inter-Regular.ttf")
        );
    }
}
