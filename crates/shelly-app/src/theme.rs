//! Shelly 主题系统：1:1 复刻 `fronted-example/src/theme/cpuiTheme.ts` 的无分割线暖纸（Paper）与曜石黑（Obsidian）色板。

use cpui::{Appearance, Color, Theme};
use shelly_domain::{AppearanceMode, AppearanceSetting, TerminalTone};
use shelly_editor::TokenKind;

/// 终端区域专属色板（支持在 Paper 浅色界面下嵌套高对比 Sumi Ink 墨黑终端或同色系纸白终端）。
#[derive(Debug, Clone, Copy)]
pub struct TerminalPalette {
    pub is_dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub fg: Color,
    pub muted: Color,
    pub dim: Color,
    pub prompt: Color,
    pub error: Color,
    pub success: Color,
    pub selection: Color,
}

/// 代码编辑器语法高亮色板。
#[derive(Debug, Clone, Copy)]
pub struct SyntaxPalette {
    pub plain: Color,
    pub comment: Color,
    pub string: Color,
    pub keyword: Color,
    pub key: Color,
    pub number: Color,
    pub operator: Color,
}

impl SyntaxPalette {
    pub fn color_for(&self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Plain => self.plain,
            TokenKind::Comment => self.comment,
            TokenKind::String => self.string,
            TokenKind::Keyword => self.keyword,
            TokenKind::Key => self.key,
            TokenKind::Number => self.number,
            TokenKind::Operator => self.operator,
        }
    }
}

/// 生成 Paper（档案暖纸白）主题。
///
/// 将 `border` 设为与 `muted` 同色系，实现原型“零硬分割线、纯靠色块与阴影分层”的设计感。
pub fn paper_theme(compact: bool) -> Theme {
    let base = Theme {
        background: Color::hex(0xF3F0E9),
        foreground: Color::hex(0x161615),
        surface: Color::hex(0xFFFFFF),
        muted: Color::hex(0xEAE6DD),
        muted_foreground: Color::hex(0x706D64),
        border: Color::hex(0xEAE6DD),
        border_strong: Color::hex(0xDCD7CC),
        accent: Color::hex(0x181817),
        accent_hover: Color::hex(0x2B2B29),
        accent_active: Color::hex(0x0B0B0A),
        accent_foreground: Color::hex(0xFCFBF8),
        secondary: Color::hex(0xE5E1D7),
        secondary_foreground: Color::hex(0x161615),
        danger: Color::hex(0xC83737),
        danger_hover: Color::hex(0xB32D2D),
        danger_active: Color::hex(0x992424),
        danger_foreground: Color::hex(0xFFFFFF),
        success: Color::hex(0x2E7D55),
        success_foreground: Color::hex(0xFFFFFF),
        warning: Color::hex(0xB57B24),
        warning_foreground: Color::hex(0xFFFFFF),
        ring: Color::hex(0x161615).alpha(0.15),
        shadow: Color::hex(0x161410).alpha(0.07),
        scrim: Color::hex(0x14120F).alpha(0.24),
        tooltip: Color::hex(0x181817),
        tooltip_foreground: Color::hex(0xFAF8F3),
        selection: Color::hex(0x161615).alpha(0.12),
        radius_sm: 4.0,
        radius: 6.0,
        radius_lg: 10.0,
        ..Theme::light()
    };
    if compact { base.compact() } else { base }
}

/// 生成 Obsidian（曜石深墨黑）主题。
pub fn obsidian_theme(compact: bool) -> Theme {
    let base = Theme {
        background: Color::hex(0x191918),
        foreground: Color::hex(0xF3F1EC),
        surface: Color::hex(0x242422),
        muted: Color::hex(0x20201E),
        muted_foreground: Color::hex(0x8E8B82),
        border: Color::hex(0x242422),
        border_strong: Color::hex(0x343430),
        accent: Color::hex(0xF3F1EC),
        accent_hover: Color::hex(0xFFFFFF),
        accent_active: Color::hex(0xDFDDD6),
        accent_foreground: Color::hex(0x151514),
        secondary: Color::hex(0x2B2B28),
        secondary_foreground: Color::hex(0xF3F1EC),
        danger: Color::hex(0xD94848),
        danger_hover: Color::hex(0xE55A5A),
        danger_active: Color::hex(0xB83838),
        danger_foreground: Color::hex(0xFFFFFF),
        success: Color::hex(0x4EA874),
        success_foreground: Color::hex(0x052E16),
        warning: Color::hex(0xD49B42),
        warning_foreground: Color::hex(0x2A1803),
        ring: Color::hex(0xF3F1EC).alpha(0.22),
        shadow: Color::hex(0x000000).alpha(0.42),
        scrim: Color::hex(0x000000).alpha(0.52),
        tooltip: Color::hex(0xF3F1EC),
        tooltip_foreground: Color::hex(0x161615),
        selection: Color::hex(0xF3F1EC).alpha(0.16),
        radius_sm: 4.0,
        radius: 6.0,
        radius_lg: 10.0,
        ..Theme::dark()
    };
    if compact { base.compact() } else { base }
}

/// Build the CPUI palette for any built-in theme while preserving Paper/Obsidian IDs.
pub fn appearance_theme(mode: AppearanceMode, compact: bool) -> Theme {
    let dark = mode.is_dark();
    let mut theme = if dark {
        obsidian_theme(false)
    } else {
        paper_theme(false)
    };
    let (background, foreground, surface, muted, muted_foreground, accent, secondary) = match mode {
        AppearanceMode::Paper => return if compact { theme.compact() } else { theme },
        AppearanceMode::Obsidian => return if compact { theme.compact() } else { theme },
        AppearanceMode::WincDay => (
            0xF4F5F7, 0x20242B, 0xFFFFFF, 0xE8EBEF, 0x68717E, 0x315A9B, 0xE1E6ED,
        ),
        AppearanceMode::WincPaper => (
            0xF3F0E8, 0x292720, 0xFCFAF5, 0xE8E3D8, 0x756F63, 0x755A30, 0xE4DED1,
        ),
        AppearanceMode::Sky => (
            0xF4F7FC, 0x1D2634, 0xFFFFFF, 0xE8EEF7, 0x65738A, 0x2862B8, 0xDFE8F5,
        ),
        AppearanceMode::PlainPaper => (
            0xF5F5F4, 0x222321, 0xFFFFFF, 0xE9E9E6, 0x6D706A, 0x343A38, 0xE2E4E0,
        ),
        AppearanceMode::Vermilion => (
            0xF7F3ED, 0x2D2822, 0xFFFCF8, 0xECE4D9, 0x776B5E, 0xA44728, 0xE8DCCE,
        ),
        AppearanceMode::Mist => (
            0xF1F4F3, 0x202A2B, 0xFCFEFD, 0xE3E9E7, 0x657371, 0x356E68, 0xDCE7E4,
        ),
        AppearanceMode::SnowVeil => (
            0xEDEFF2, 0x14171C, 0xFCFCFD, 0xE3E7ED, 0x4C5462, 0x194DA8, 0xDCE4F0,
        ),
        AppearanceMode::LinenVeil => (
            0xF0ECE4, 0x1C1814, 0xFDFBF7, 0xE8E0D4, 0x574E42, 0x7C4307, 0xE9DDCA,
        ),
        AppearanceMode::WincNight => (
            0x17191E, 0xE8EAF0, 0x242831, 0x1D2027, 0x969EAE, 0x82AAE8, 0x303642,
        ),
        AppearanceMode::WincSlate => (
            0x1B2025, 0xE4E9E8, 0x282F35, 0x21282D, 0x98A6A6, 0x83B5A8, 0x343D42,
        ),
        AppearanceMode::Ink => (
            0x191918, 0xF3F1EC, 0x242422, 0x20201E, 0x8E8B82, 0x8AB4F8, 0x2B2B28,
        ),
        AppearanceMode::Ember => (
            0x1D1917, 0xF3E9E3, 0x2A2320, 0x241E1B, 0xA89A92, 0xE59A68, 0x382923,
        ),
        AppearanceMode::Midnight => (
            0x101725, 0xE8EDF7, 0x1A2436, 0x151F30, 0x8C9BB6, 0x8CB4FF, 0x26334A,
        ),
        AppearanceMode::Dusk => (
            0x1D1924, 0xEEE8F5, 0x292333, 0x241E2D, 0xA89BB5, 0xC3A0E8, 0x372D41,
        ),
        AppearanceMode::NightVeil => (
            0x0A0B0D, 0xF4F5F8, 0x101114, 0x15171B, 0xA8AFBC, 0x8DBBFF, 0x242A34,
        ),
        AppearanceMode::UmberVeil => (
            0x0D0B09, 0xF8F5EF, 0x14110E, 0x191511, 0xB8AD9E, 0xF0B463, 0x30271E,
        ),
    };
    theme.background = Color::hex(background);
    theme.foreground = Color::hex(foreground);
    theme.surface = Color::hex(surface);
    theme.muted = Color::hex(muted);
    theme.border = Color::hex(muted);
    theme.border_strong = Color::hex(muted_foreground);
    theme.muted_foreground = Color::hex(muted_foreground);
    theme.accent = Color::hex(accent);
    theme.accent_hover = Color::hex(accent);
    theme.accent_active = Color::hex(accent);
    theme.accent_foreground = if dark {
        Color::hex(0x111318)
    } else {
        Color::hex(0xFFFFFF)
    };
    theme.secondary = Color::hex(secondary);
    theme.secondary_foreground = Color::hex(foreground);
    theme.selection = Color::hex(accent).alpha(if dark { 0.24 } else { 0.16 });
    if compact { theme.compact() } else { theme }
}

pub fn to_cpui_appearance(setting: AppearanceSetting) -> Appearance {
    match setting {
        AppearanceSetting::System => Appearance::System,
        AppearanceSetting::Light => Appearance::Light,
        AppearanceSetting::Dark => Appearance::Dark,
    }
}

pub fn terminal_palette(appearance: AppearanceMode, tone: TerminalTone) -> TerminalPalette {
    let is_dark_ui = appearance.is_dark();
    let accent = appearance_theme(appearance, false).accent;
    let term_dark = is_dark_ui || tone == TerminalTone::Ink;
    if term_dark {
        TerminalPalette {
            is_dark: true,
            bg: if is_dark_ui {
                Color::hex(0x0F0F0E)
            } else {
                Color::hex(0x161615)
            },
            surface: if is_dark_ui {
                Color::hex(0x171715)
            } else {
                Color::hex(0x1E1E1C)
            },
            fg: Color::hex(0xF2EFE8),
            muted: Color::hex(0x99958C),
            dim: Color::hex(0x5B5852),
            prompt: Color::hex(0xFFFFFF),
            error: Color::hex(0xE87C7C),
            success: Color::hex(0x4EA874),
            selection: accent.alpha(0.28),
        }
    } else {
        TerminalPalette {
            is_dark: false,
            bg: Color::hex(0xFDFCF9),
            surface: Color::hex(0xF4F1EA),
            fg: Color::hex(0x161615),
            muted: Color::hex(0x6D6A62),
            dim: Color::hex(0xABA79E),
            prompt: Color::hex(0x161615),
            error: Color::hex(0xC83737),
            success: Color::hex(0x2E7D55),
            selection: accent.alpha(0.18),
        }
    }
}

pub fn syntax_palette(is_dark: bool) -> SyntaxPalette {
    if is_dark {
        SyntaxPalette {
            plain: Color::hex(0xF3F1EC),
            comment: Color::hex(0x76736B),
            string: Color::hex(0x88C096),
            keyword: Color::hex(0xE09F67),
            key: Color::hex(0x8AB4F8),
            number: Color::hex(0xD4A5E6),
            operator: Color::hex(0x9E9B93),
        }
    } else {
        SyntaxPalette {
            plain: Color::hex(0x161615),
            comment: Color::hex(0x8A867C),
            string: Color::hex(0x246B47),
            keyword: Color::hex(0x9E4718),
            key: Color::hex(0x1E4F91),
            number: Color::hex(0x6E388A),
            operator: Color::hex(0x6E6A61),
        }
    }
}
