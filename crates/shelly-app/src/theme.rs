//! Shelly 主题系统：1:1 复刻 `fronted-example/src/theme/cpuiTheme.ts` 的无分割线暖纸（Paper）与曜石黑（Obsidian）色板。

use cpui::{Appearance, Color, Theme};
use shelly_domain::{AppearanceMode, TerminalTone};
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

pub fn to_cpui_appearance(mode: AppearanceMode) -> Appearance {
    match mode {
        AppearanceMode::Paper => Appearance::Light,
        AppearanceMode::Obsidian => Appearance::Dark,
    }
}

pub fn terminal_palette(appearance: AppearanceMode, tone: TerminalTone) -> TerminalPalette {
    let is_dark_ui = appearance == AppearanceMode::Obsidian;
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
            selection: Color::hex(0xF2EFE8).alpha(0.18),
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
            selection: Color::hex(0x161615).alpha(0.12),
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
