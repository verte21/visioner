use std::sync::atomic::{AtomicU8, Ordering};

use c4_model::{AccentTone, EntityKind, EntityPath};
use rune::{Color, TextStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum C4AltitudeLevel {
    C1Context,
    C2Containers,
    C3Components,
    C4Code,
}

pub const ALL_ALTITUDE_LEVELS: [C4AltitudeLevel; 4] = [
    C4AltitudeLevel::C1Context,
    C4AltitudeLevel::C2Containers,
    C4AltitudeLevel::C3Components,
    C4AltitudeLevel::C4Code,
];

impl C4AltitudeLevel {
    pub fn from_scope_depth(depth: usize) -> Self {
        match depth {
            0 => Self::C1Context,
            1 => Self::C2Containers,
            2 => Self::C3Components,
            _ => Self::C4Code,
        }
    }

    pub fn from_active_scope(scope: Option<&EntityPath>) -> Self {
        match scope {
            None => Self::C1Context,
            Some(path) => Self::from_scope_depth(path.depth()),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::C1Context => 0,
            Self::C2Containers => 1,
            Self::C3Components => 2,
            Self::C4Code => 3,
        }
    }

    pub fn accent_tone(self) -> AccentTone {
        match self {
            Self::C1Context => AccentTone::Blue,
            Self::C2Containers => AccentTone::Cyan,
            Self::C3Components => AccentTone::Violet,
            Self::C4Code => AccentTone::Emerald,
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::C1Context => "C1",
            Self::C2Containers => "C2",
            Self::C3Components => "C3",
            Self::C4Code => "C4",
        }
    }

    pub fn stage_noun(self) -> &'static str {
        match self {
            Self::C1Context => "Context",
            Self::C2Containers => "Containers",
            Self::C3Components => "Components",
            Self::C4Code => "Code",
        }
    }

    pub fn full_label(self) -> &'static str {
        match self {
            Self::C1Context => "C1 Context",
            Self::C2Containers => "C2 Containers",
            Self::C3Components => "C3 Components",
            Self::C4Code => "C4 Code",
        }
    }

    pub fn boundary_badge_label(self) -> &'static str {
        match self {
            Self::C1Context => "C1 CONTEXT",
            Self::C2Containers => "C2 CONTAINERS",
            Self::C3Components => "C3 COMPONENTS",
            Self::C4Code => "C4 CODE",
        }
    }
}

pub const RADIUS_ISLAND: f32 = 13.0;
pub const RADIUS_CARD: f32 = 12.0;
pub const RADIUS_SUBPANEL: f32 = 9.0;
pub const RADIUS_CONTROL: f32 = 7.0;
pub const RADIUS_BADGE: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageThemeId {
    #[default]
    MidnightObsidian,
    CatppuccinMocha,
    TokyoNight,
    Dracula,
    GruvboxDark,
    Nord,
    RosePine,
    KanagawaWave,
    GitHubDark,
    CatppuccinLatte,
}

pub const ALL_STAGE_THEMES: [StageThemeId; 10] = [
    StageThemeId::MidnightObsidian,
    StageThemeId::CatppuccinMocha,
    StageThemeId::TokyoNight,
    StageThemeId::Dracula,
    StageThemeId::GruvboxDark,
    StageThemeId::Nord,
    StageThemeId::RosePine,
    StageThemeId::KanagawaWave,
    StageThemeId::GitHubDark,
    StageThemeId::CatppuccinLatte,
];

static ACTIVE_THEME_IDX: AtomicU8 = AtomicU8::new(0);

impl StageThemeId {
    pub fn slug(self) -> &'static str {
        match self {
            Self::MidnightObsidian => "midnight",
            Self::CatppuccinMocha => "catppuccin-mocha",
            Self::TokyoNight => "tokyo-night",
            Self::Dracula => "dracula",
            Self::GruvboxDark => "gruvbox-dark",
            Self::Nord => "nord",
            Self::RosePine => "rose-pine",
            Self::KanagawaWave => "kanagawa",
            Self::GitHubDark => "github-dark",
            Self::CatppuccinLatte => "catppuccin-latte",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::MidnightObsidian => "Midnight Obsidian",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::TokyoNight => "Tokyo Night",
            Self::Dracula => "Dracula",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::Nord => "Nord",
            Self::RosePine => "Rosé Pine",
            Self::KanagawaWave => "Kanagawa Wave",
            Self::GitHubDark => "GitHub Dark",
            Self::CatppuccinLatte => "Catppuccin Latte",
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::CatppuccinLatte)
    }

    pub fn index(self) -> usize {
        ALL_STAGE_THEMES
            .iter()
            .position(|&candidate| candidate == self)
            .unwrap_or(0)
    }

    pub fn from_index(idx: usize) -> Self {
        ALL_STAGE_THEMES[idx % ALL_STAGE_THEMES.len()]
    }

    pub fn next(self) -> Self {
        Self::from_index((self.index() + 1) % ALL_STAGE_THEMES.len())
    }

    pub fn prev(self) -> Self {
        Self::from_index((self.index() + ALL_STAGE_THEMES.len() - 1) % ALL_STAGE_THEMES.len())
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw
            .trim()
            .to_ascii_lowercase()
            .replace(['_', ' '], "-")
            .replace('é', "e");
        match normalized.as_str() {
            "midnight" | "midnight-obsidian" | "default" | "obsidian" => {
                Some(Self::MidnightObsidian)
            }
            "catppuccin" | "catppuccin-mocha" | "mocha" => Some(Self::CatppuccinMocha),
            "tokyo" | "tokyo-night" | "tokyonight" => Some(Self::TokyoNight),
            "dracula" => Some(Self::Dracula),
            "gruvbox" | "gruvbox-dark" => Some(Self::GruvboxDark),
            "nord" => Some(Self::Nord),
            "rose-pine" | "rosepine" => Some(Self::RosePine),
            "kanagawa" | "kanagawa-wave" => Some(Self::KanagawaWave),
            "github" | "github-dark" => Some(Self::GitHubDark),
            "catppuccin-latte" | "latte" | "light" => Some(Self::CatppuccinLatte),
            _ => None,
        }
    }

    pub fn swatch_colors(self) -> [Color; 5] {
        let pal = palette_for(self);
        [
            pal.canvas_bg,
            pal.surface_elevated,
            accent_color_for(self, AccentTone::Blue),
            accent_color_for(self, AccentTone::Emerald),
            accent_color_for(self, AccentTone::Violet),
        ]
    }
}

pub fn set_active_theme(theme: StageThemeId) {
    ACTIVE_THEME_IDX.store(theme.index() as u8, Ordering::Relaxed);
}

pub fn active_theme() -> StageThemeId {
    StageThemeId::from_index(ACTIVE_THEME_IDX.load(Ordering::Relaxed) as usize)
}

pub struct StagePalette {
    pub canvas_bg: Color,
    pub scrim_backdrop: Color,
    pub grid_dot_major: Color,
    pub grid_dot_minor: Color,
    pub surface: Color,
    pub surface_sheen_top: Color,
    pub surface_elevated: Color,
    pub surface_glass: Color,
    pub surface_inset: Color,
    pub surface_neighbor: Color,
    pub hairline_subtle: Color,
    pub hairline_hover: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub control_idle_fill: Color,
    pub control_hover_fill: Color,
    pub control_press_fill: Color,
    pub shadow_key: Color,
    pub shadow_ambient: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub on_solid_accent: Color,
    pub edge_default: Color,
    pub edge_highlight: Color,
    pub packet_glow: Color,
    pub packet_core: Color,
    pub todo_coral: Color,
}

fn srgb_channel_to_linear(channel: u8) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn srgb_rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color {
        r: srgb_channel_to_linear(r),
        g: srgb_channel_to_linear(g),
        b: srgb_channel_to_linear(b),
        a: a.clamp(0.0, 1.0),
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    srgb_rgba(r, g, b, 1.0)
}

#[allow(clippy::too_many_arguments)]
fn build_dark_palette(
    canvas: (u8, u8, u8),
    surface: (u8, u8, u8),
    elevated: (u8, u8, u8),
    inset: (u8, u8, u8),
    text_primary: (u8, u8, u8),
    text_secondary: (u8, u8, u8),
    text_muted: (u8, u8, u8),
    border_strong: (u8, u8, u8),
    edge_highlight: (u8, u8, u8),
    packet_core: (u8, u8, u8),
    todo_coral: (u8, u8, u8),
) -> StagePalette {
    StagePalette {
        canvas_bg: rgb(canvas.0, canvas.1, canvas.2),
        scrim_backdrop: srgb_rgba(
            canvas.0.saturating_sub(6),
            canvas.1.saturating_sub(6),
            canvas.2.saturating_sub(6),
            0.64,
        ),
        grid_dot_major: srgb_rgba(text_muted.0, text_muted.1, text_muted.2, 0.42),
        grid_dot_minor: srgb_rgba(text_muted.0, text_muted.1, text_muted.2, 0.22),
        surface: srgb_rgba(surface.0, surface.1, surface.2, 0.97),
        surface_sheen_top: srgb_rgba(255, 255, 255, 0.045),
        surface_elevated: srgb_rgba(elevated.0, elevated.1, elevated.2, 0.98),
        surface_glass: srgb_rgba(surface.0, surface.1, surface.2, 0.86),
        surface_inset: srgb_rgba(inset.0, inset.1, inset.2, 0.80),
        surface_neighbor: srgb_rgba(
            ((canvas.0 as u16 + surface.0 as u16) / 2) as u8,
            ((canvas.1 as u16 + surface.1 as u16) / 2) as u8,
            ((canvas.2 as u16 + surface.2 as u16) / 2) as u8,
            0.93,
        ),
        hairline_subtle: srgb_rgba(255, 255, 255, 0.085),
        hairline_hover: srgb_rgba(255, 255, 255, 0.18),
        border_subtle: srgb_rgba(text_secondary.0, text_secondary.1, text_secondary.2, 0.18),
        border_strong: srgb_rgba(border_strong.0, border_strong.1, border_strong.2, 0.84),
        control_idle_fill: srgb_rgba(255, 255, 255, 0.055),
        control_hover_fill: srgb_rgba(255, 255, 255, 0.115),
        control_press_fill: srgb_rgba(255, 255, 255, 0.165),
        shadow_key: srgb_rgba(0, 0, 0, 0.52),
        shadow_ambient: srgb_rgba(0, 0, 0, 0.28),
        text_primary: rgb(text_primary.0, text_primary.1, text_primary.2),
        text_secondary: rgb(text_secondary.0, text_secondary.1, text_secondary.2),
        text_muted: rgb(text_muted.0, text_muted.1, text_muted.2),
        on_solid_accent: rgb(255, 255, 255),
        edge_default: srgb_rgba(text_secondary.0, text_secondary.1, text_secondary.2, 0.72),
        edge_highlight: rgb(edge_highlight.0, edge_highlight.1, edge_highlight.2),
        packet_glow: srgb_rgba(edge_highlight.0, edge_highlight.1, edge_highlight.2, 0.36),
        packet_core: rgb(packet_core.0, packet_core.1, packet_core.2),
        todo_coral: rgb(todo_coral.0, todo_coral.1, todo_coral.2),
    }
}

pub fn palette_for(theme: StageThemeId) -> StagePalette {
    match theme {
        StageThemeId::MidnightObsidian => StagePalette {
            canvas_bg: srgb_rgba(9, 12, 18, 1.0),
            scrim_backdrop: srgb_rgba(4, 6, 10, 0.62),
            grid_dot_major: srgb_rgba(71, 88, 118, 0.42),
            grid_dot_minor: srgb_rgba(52, 66, 92, 0.24),
            surface: srgb_rgba(17, 23, 35, 0.97),
            surface_sheen_top: srgb_rgba(255, 255, 255, 0.045),
            surface_elevated: srgb_rgba(22, 30, 46, 0.98),
            surface_glass: srgb_rgba(16, 22, 34, 0.84),
            surface_inset: srgb_rgba(10, 14, 22, 0.76),
            surface_neighbor: srgb_rgba(14, 18, 28, 0.92),
            hairline_subtle: srgb_rgba(255, 255, 255, 0.085),
            hairline_hover: srgb_rgba(255, 255, 255, 0.17),
            border_subtle: srgb_rgba(148, 168, 204, 0.16),
            border_strong: srgb_rgba(96, 165, 250, 0.82),
            control_idle_fill: srgb_rgba(255, 255, 255, 0.055),
            control_hover_fill: srgb_rgba(255, 255, 255, 0.115),
            control_press_fill: srgb_rgba(255, 255, 255, 0.165),
            shadow_key: srgb_rgba(0, 0, 0, 0.52),
            shadow_ambient: srgb_rgba(0, 0, 0, 0.28),
            text_primary: srgb_rgba(241, 245, 249, 1.0),
            text_secondary: srgb_rgba(163, 179, 204, 1.0),
            text_muted: srgb_rgba(108, 124, 152, 1.0),
            on_solid_accent: rgb(255, 255, 255),
            edge_default: srgb_rgba(122, 145, 184, 0.76),
            edge_highlight: srgb_rgba(56, 189, 248, 1.0),
            packet_glow: srgb_rgba(34, 211, 238, 0.36),
            packet_core: srgb_rgba(103, 232, 249, 1.0),
            todo_coral: srgb_rgba(251, 113, 133, 1.0),
        },
        StageThemeId::CatppuccinMocha => build_dark_palette(
            (17, 17, 27),
            (30, 30, 46),
            (49, 50, 68),
            (24, 24, 37),
            (205, 214, 244),
            (166, 173, 200),
            (127, 132, 156),
            (137, 180, 250),
            (116, 199, 236),
            (137, 220, 235),
            (243, 139, 168),
        ),
        StageThemeId::TokyoNight => build_dark_palette(
            (22, 22, 30),
            (26, 27, 38),
            (36, 40, 59),
            (18, 19, 27),
            (192, 202, 245),
            (169, 177, 214),
            (108, 119, 164),
            (122, 162, 247),
            (125, 207, 255),
            (180, 249, 248),
            (247, 118, 142),
        ),
        StageThemeId::Dracula => build_dark_palette(
            (30, 31, 41),
            (40, 42, 54),
            (52, 55, 70),
            (25, 26, 33),
            (248, 248, 242),
            (194, 199, 221),
            (116, 130, 176),
            (189, 147, 249),
            (139, 233, 253),
            (196, 246, 255),
            (255, 85, 85),
        ),
        StageThemeId::GruvboxDark => build_dark_palette(
            (29, 32, 33),
            (40, 40, 40),
            (56, 52, 49),
            (32, 32, 32),
            (235, 219, 178),
            (213, 196, 161),
            (146, 131, 116),
            (131, 165, 152),
            (142, 192, 124),
            (250, 189, 47),
            (251, 73, 52),
        ),
        StageThemeId::Nord => build_dark_palette(
            (36, 41, 51),
            (46, 52, 64),
            (59, 66, 82),
            (39, 44, 54),
            (236, 239, 244),
            (216, 222, 233),
            (136, 148, 171),
            (129, 161, 193),
            (136, 192, 208),
            (143, 188, 187),
            (191, 97, 106),
        ),
        StageThemeId::RosePine => build_dark_palette(
            (25, 23, 36),
            (31, 29, 46),
            (42, 39, 63),
            (22, 20, 32),
            (224, 222, 244),
            (176, 172, 204),
            (122, 118, 150),
            (196, 167, 231),
            (156, 207, 216),
            (235, 188, 186),
            (235, 111, 146),
        ),
        StageThemeId::KanagawaWave => build_dark_palette(
            (22, 22, 29),
            (31, 31, 40),
            (42, 42, 55),
            (25, 25, 33),
            (220, 215, 186),
            (184, 179, 154),
            (124, 122, 114),
            (126, 156, 216),
            (127, 180, 202),
            (163, 212, 213),
            (255, 93, 98),
        ),
        StageThemeId::GitHubDark => build_dark_palette(
            (13, 17, 23),
            (22, 27, 34),
            (33, 38, 45),
            (17, 22, 29),
            (230, 237, 243),
            (158, 167, 179),
            (110, 118, 129),
            (88, 166, 255),
            (57, 197, 207),
            (121, 192, 255),
            (248, 81, 73),
        ),
        StageThemeId::CatppuccinLatte => StagePalette {
            canvas_bg: rgb(239, 241, 245),
            scrim_backdrop: srgb_rgba(30, 35, 56, 0.36),
            grid_dot_major: srgb_rgba(124, 127, 147, 0.36),
            grid_dot_minor: srgb_rgba(140, 143, 161, 0.22),
            surface: srgb_rgba(255, 255, 255, 0.98),
            surface_sheen_top: srgb_rgba(255, 255, 255, 0.45),
            surface_elevated: srgb_rgba(255, 255, 255, 0.99),
            surface_glass: srgb_rgba(248, 249, 252, 0.92),
            surface_inset: srgb_rgba(230, 233, 239, 0.92),
            surface_neighbor: srgb_rgba(242, 244, 248, 0.95),
            hairline_subtle: srgb_rgba(76, 79, 105, 0.16),
            hairline_hover: srgb_rgba(76, 79, 105, 0.32),
            border_subtle: srgb_rgba(108, 111, 133, 0.26),
            border_strong: srgb_rgba(30, 102, 245, 0.85),
            control_idle_fill: srgb_rgba(76, 79, 105, 0.065),
            control_hover_fill: srgb_rgba(76, 79, 105, 0.13),
            control_press_fill: srgb_rgba(76, 79, 105, 0.19),
            shadow_key: srgb_rgba(30, 35, 56, 0.14),
            shadow_ambient: srgb_rgba(30, 35, 56, 0.08),
            text_primary: rgb(35, 38, 56),
            text_secondary: rgb(82, 86, 112),
            text_muted: rgb(124, 127, 147),
            on_solid_accent: rgb(255, 255, 255),
            edge_default: srgb_rgba(108, 111, 133, 0.78),
            edge_highlight: rgb(4, 165, 229),
            packet_glow: srgb_rgba(30, 102, 245, 0.30),
            packet_core: rgb(30, 102, 245),
            todo_coral: rgb(210, 15, 57),
        },
    }
}

pub fn palette() -> StagePalette {
    palette_for(active_theme())
}

pub fn accent_color_for(theme: StageThemeId, tone: AccentTone) -> Color {
    match theme {
        StageThemeId::MidnightObsidian => match tone {
            AccentTone::Blue => rgb(59, 130, 246),
            AccentTone::Cyan => rgb(6, 182, 212),
            AccentTone::Emerald => rgb(16, 185, 129),
            AccentTone::Amber => rgb(245, 158, 11),
            AccentTone::Rose => rgb(244, 63, 94),
            AccentTone::Violet => rgb(139, 92, 246),
            AccentTone::Indigo => rgb(99, 102, 241),
            AccentTone::Slate => rgb(148, 163, 184),
        },
        StageThemeId::CatppuccinMocha => match tone {
            AccentTone::Blue => rgb(137, 180, 250),
            AccentTone::Cyan => rgb(116, 199, 236),
            AccentTone::Emerald => rgb(166, 227, 161),
            AccentTone::Amber => rgb(250, 179, 135),
            AccentTone::Rose => rgb(243, 139, 168),
            AccentTone::Violet => rgb(203, 166, 247),
            AccentTone::Indigo => rgb(180, 190, 254),
            AccentTone::Slate => rgb(166, 173, 200),
        },
        StageThemeId::TokyoNight => match tone {
            AccentTone::Blue => rgb(122, 162, 247),
            AccentTone::Cyan => rgb(125, 207, 255),
            AccentTone::Emerald => rgb(158, 206, 106),
            AccentTone::Amber => rgb(224, 175, 104),
            AccentTone::Rose => rgb(247, 118, 142),
            AccentTone::Violet => rgb(187, 154, 247),
            AccentTone::Indigo => rgb(125, 136, 232),
            AccentTone::Slate => rgb(154, 165, 206),
        },
        StageThemeId::Dracula => match tone {
            AccentTone::Blue => rgb(114, 164, 242),
            AccentTone::Cyan => rgb(139, 233, 253),
            AccentTone::Emerald => rgb(80, 250, 123),
            AccentTone::Amber => rgb(255, 184, 108),
            AccentTone::Rose => rgb(255, 85, 85),
            AccentTone::Violet => rgb(189, 147, 249),
            AccentTone::Indigo => rgb(255, 121, 198),
            AccentTone::Slate => rgb(168, 176, 204),
        },
        StageThemeId::GruvboxDark => match tone {
            AccentTone::Blue => rgb(131, 165, 152),
            AccentTone::Cyan => rgb(142, 192, 124),
            AccentTone::Emerald => rgb(184, 187, 38),
            AccentTone::Amber => rgb(250, 189, 47),
            AccentTone::Rose => rgb(251, 73, 52),
            AccentTone::Violet => rgb(211, 134, 155),
            AccentTone::Indigo => rgb(254, 128, 25),
            AccentTone::Slate => rgb(168, 153, 132),
        },
        StageThemeId::Nord => match tone {
            AccentTone::Blue => rgb(129, 161, 193),
            AccentTone::Cyan => rgb(136, 192, 208),
            AccentTone::Emerald => rgb(163, 190, 140),
            AccentTone::Amber => rgb(235, 203, 139),
            AccentTone::Rose => rgb(191, 97, 106),
            AccentTone::Violet => rgb(180, 142, 173),
            AccentTone::Indigo => rgb(94, 129, 172),
            AccentTone::Slate => rgb(165, 177, 198),
        },
        StageThemeId::RosePine => match tone {
            AccentTone::Blue => rgb(62, 143, 176),
            AccentTone::Cyan => rgb(156, 207, 216),
            AccentTone::Emerald => rgb(114, 195, 168),
            AccentTone::Amber => rgb(246, 193, 119),
            AccentTone::Rose => rgb(235, 111, 146),
            AccentTone::Violet => rgb(196, 167, 231),
            AccentTone::Indigo => rgb(235, 188, 186),
            AccentTone::Slate => rgb(144, 140, 170),
        },
        StageThemeId::KanagawaWave => match tone {
            AccentTone::Blue => rgb(126, 156, 216),
            AccentTone::Cyan => rgb(122, 168, 159),
            AccentTone::Emerald => rgb(152, 187, 108),
            AccentTone::Amber => rgb(230, 195, 132),
            AccentTone::Rose => rgb(255, 93, 98),
            AccentTone::Violet => rgb(149, 127, 184),
            AccentTone::Indigo => rgb(127, 180, 202),
            AccentTone::Slate => rgb(160, 157, 142),
        },
        StageThemeId::GitHubDark => match tone {
            AccentTone::Blue => rgb(88, 166, 255),
            AccentTone::Cyan => rgb(57, 197, 207),
            AccentTone::Emerald => rgb(63, 185, 80),
            AccentTone::Amber => rgb(210, 153, 34),
            AccentTone::Rose => rgb(248, 81, 73),
            AccentTone::Violet => rgb(188, 140, 255),
            AccentTone::Indigo => rgb(121, 192, 255),
            AccentTone::Slate => rgb(139, 148, 158),
        },
        StageThemeId::CatppuccinLatte => match tone {
            AccentTone::Blue => rgb(30, 102, 245),
            AccentTone::Cyan => rgb(4, 165, 229),
            AccentTone::Emerald => rgb(64, 160, 43),
            AccentTone::Amber => rgb(223, 142, 29),
            AccentTone::Rose => rgb(210, 15, 57),
            AccentTone::Violet => rgb(136, 57, 239),
            AccentTone::Indigo => rgb(114, 135, 253),
            AccentTone::Slate => rgb(108, 111, 133),
        },
    }
}

pub fn accent_color(tone: AccentTone) -> Color {
    accent_color_for(active_theme(), tone)
}

pub fn accent_badge_text_color_for(theme: StageThemeId, tone: AccentTone) -> Color {
    match theme {
        StageThemeId::MidnightObsidian => match tone {
            AccentTone::Blue => rgb(147, 197, 253),
            AccentTone::Cyan => rgb(103, 232, 249),
            AccentTone::Emerald => rgb(110, 231, 183),
            AccentTone::Amber => rgb(252, 211, 77),
            AccentTone::Rose => rgb(253, 164, 175),
            AccentTone::Violet => rgb(196, 181, 253),
            AccentTone::Indigo => rgb(165, 180, 252),
            AccentTone::Slate => rgb(203, 213, 225),
        },
        StageThemeId::CatppuccinLatte => match tone {
            AccentTone::Blue => rgb(23, 78, 196),
            AccentTone::Cyan => rgb(3, 112, 160),
            AccentTone::Emerald => rgb(38, 116, 26),
            AccentTone::Amber => rgb(164, 96, 8),
            AccentTone::Rose => rgb(176, 12, 48),
            AccentTone::Violet => rgb(106, 38, 196),
            AccentTone::Indigo => rgb(72, 88, 206),
            AccentTone::Slate => rgb(82, 86, 112),
        },
        other => {
            let base = accent_color_for(other, tone);
            blend_color(base, rgb(255, 255, 255), 0.24, 1.0)
        }
    }
}

pub fn accent_badge_text_color(tone: AccentTone) -> Color {
    accent_badge_text_color_for(active_theme(), tone)
}

pub fn entity_tone(kind: EntityKind, override_tone: Option<AccentTone>) -> AccentTone {
    if let Some(tone) = override_tone {
        return tone;
    }
    match kind {
        EntityKind::Actor => AccentTone::Indigo,
        EntityKind::ExternalSystem => AccentTone::Violet,
        EntityKind::SoftwareSystem => AccentTone::Blue,
        EntityKind::Service | EntityKind::WebApp | EntityKind::Mobile | EntityKind::Worker => {
            AccentTone::Cyan
        }
        EntityKind::Database | EntityKind::Storage => AccentTone::Emerald,
        EntityKind::Cache | EntityKind::Queue | EntityKind::Buffer => AccentTone::Amber,
        EntityKind::Component => AccentTone::Blue,
        EntityKind::State => AccentTone::Violet,
        EntityKind::Concept => AccentTone::Cyan,
    }
}

pub fn entity_accent(kind: EntityKind, override_tone: Option<AccentTone>) -> Color {
    accent_color(entity_tone(kind, override_tone))
}

pub fn entity_badge_ink(kind: EntityKind, override_tone: Option<AccentTone>) -> Color {
    accent_badge_text_color(entity_tone(kind, override_tone))
}

pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: (c.a * alpha).clamp(0.0, 1.0),
    }
}

pub fn blend_color(base: Color, tint: Color, ratio: f32, alpha: f32) -> Color {
    let t = ratio.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color {
        r: (base.r * inv + tint.r * t).clamp(0.0, 1.0),
        g: (base.g * inv + tint.g * t).clamp(0.0, 1.0),
        b: (base.b * inv + tint.b * t).clamp(0.0, 1.0),
        a: (base.a * alpha).clamp(0.0, 1.0),
    }
}

pub fn ui_font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh((size * 1.32).round())
}

pub fn ui_tabular_font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .lh((size * 1.32).round())
        .features("'tnum' 1")
}

pub fn code_mono_font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .mono()
        .lh((size * 1.44).round())
        .features("'tnum' 1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_ten_popular_themes_with_round_trip_slugs() {
        assert_eq!(ALL_STAGE_THEMES.len(), 10);
        for (idx, theme) in ALL_STAGE_THEMES.iter().enumerate() {
            assert_eq!(theme.index(), idx);
            assert_eq!(StageThemeId::parse(theme.slug()), Some(*theme));
            assert!(!theme.display_name().is_empty());
        }
        assert!(StageThemeId::CatppuccinLatte.is_light());
        assert!(!StageThemeId::CatppuccinMocha.is_light());
        assert_eq!(
            StageThemeId::MidnightObsidian.prev(),
            StageThemeId::CatppuccinLatte
        );
        assert_eq!(
            StageThemeId::CatppuccinLatte.next(),
            StageThemeId::MidnightObsidian
        );
    }

    #[test]
    fn dark_and_light_palettes_have_distinct_luminance() {
        let dark = palette_for(StageThemeId::CatppuccinMocha);
        let light = palette_for(StageThemeId::CatppuccinLatte);
        assert!(light.canvas_bg.r > dark.canvas_bg.r);
        assert!(light.text_primary.r < dark.text_primary.r);
    }
}
