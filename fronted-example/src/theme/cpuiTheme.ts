export type PlatformOS = 'macos' | 'windows';
export type AppearanceMode = 'paper' | 'obsidian';
export type TerminalTone = 'ink' | 'paper';
export type CursorStyle = 'block' | 'bar' | 'underline';

export interface CpuiTheme {
  isDark: boolean;
  os: PlatformOS;
  compact: boolean;

  // Studio desk background outside the compact desktop box
  deskBg: string;

  // CPUI semantic color roles
  background: string;
  foreground: string;
  surface: string;
  surfaceElevated: string;
  muted: string;
  mutedDeep: string;
  mutedForeground: string;
  secondary: string;
  secondaryHover: string;
  secondaryForeground: string;
  accent: string;
  accentHover: string;
  accentActive: string;
  accentForeground: string;
  danger: string;
  dangerHover: string;
  dangerForeground: string;
  success: string;
  warning: string;
  ring: string;
  scrim: string;
  tooltip: string;
  tooltipForeground: string;
  selection: string;

  // Shadows (used instead of harsh line dividers)
  shadowSm: string;
  shadowMd: string;
  shadowLg: string;
  windowShadow: string;
  insetHighlight: string;

  // Terminal box colors
  terminalBg: string;
  terminalSurface: string;
  terminalFg: string;
  terminalMuted: string;
  terminalDim: string;
  terminalPrompt: string;
  terminalSelection: string;
  terminalShadow: string;
  terminalIsDark: boolean;

  // CPUI geometry & typography tokens
  fontFamily: string;
  monoFamily: string;
  fontSize: number;
  fontSizeSm: number;
  fontSizeHeading: number;
  radiusSm: number;
  radius: number;
  radiusLg: number;
  controlHeightSm: number;
  controlHeight: number;
  controlHeightLg: number;
  rowHeight: number;
  spacing: number;
}

export function buildCpuiTheme(options: {
  os: PlatformOS;
  appearance: AppearanceMode;
  terminalTone: TerminalTone;
  compact: boolean;
  terminalFontSize: number;
}): CpuiTheme {
  const { os, appearance, terminalTone, compact } = options;
  const isDark = appearance === 'obsidian';

  // CPUI platform native typography: 13px macOS / 14px Windows
  const fontSize = os === 'macos' ? 13 : 14;
  const fontSizeSm = os === 'macos' ? 11 : 12;
  const fontSizeHeading = os === 'macos' ? 16 : 17;

  // CPUI compact() vs default metrics
  const controlHeightSm = compact ? 22 : 24;
  const controlHeight = compact ? 28 : 32;
  const controlHeightLg = compact ? 35 : 40;
  const rowHeight = compact ? 25 : 28;
  const spacing = compact ? 6 : 8;

  const fontFamily =
    os === 'macos'
      ? '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", "PingFang SC", "Hiragino Sans GB", "Noto Sans SC", sans-serif'
      : '"Segoe UI Variable Text", "Segoe UI", "Inter", "Microsoft YaHei UI", "Noto Sans SC", sans-serif';

  const monoFamily =
    '"IBM Plex Mono", "SF Mono", "Menlo", "Cascadia Mono", "Consolas", monospace';

  const palette = isDark
    ? {
        deskBg: '#121211',
        background: '#191918',
        foreground: '#F3F1EC',
        surface: '#242422',
        surfaceElevated: '#2B2B28',
        muted: '#20201E',
        mutedDeep: '#151514',
        mutedForeground: '#8E8B82',
        secondary: '#2B2B28',
        secondaryHover: '#343430',
        secondaryForeground: '#F3F1EC',
        accent: '#F3F1EC',
        accentHover: '#FFFFFF',
        accentActive: '#DFDDD6',
        accentForeground: '#151514',
        danger: '#D94848',
        dangerHover: '#E55A5A',
        dangerForeground: '#FFFFFF',
        success: '#4EA874',
        warning: '#D49B42',
        ring: 'rgba(243, 241, 236, 0.22)',
        scrim: 'rgba(0, 0, 0, 0.52)',
        tooltip: '#F3F1EC',
        tooltipForeground: '#161615',
        selection: 'rgba(243, 241, 236, 0.16)',
        shadowSm: '0 1px 3px rgba(0, 0, 0, 0.36), 0 1px 1px rgba(0, 0, 0, 0.24)',
        shadowMd: '0 6px 18px rgba(0, 0, 0, 0.42), 0 2px 6px rgba(0, 0, 0, 0.28)',
        shadowLg: '0 16px 40px rgba(0, 0, 0, 0.56), 0 4px 12px rgba(0, 0, 0, 0.34)',
        windowShadow:
          '0 32px 80px -14px rgba(0, 0, 0, 0.72), 0 10px 28px -6px rgba(0, 0, 0, 0.48), inset 0 0.5px 0 rgba(255, 255, 255, 0.06)',
        insetHighlight: 'inset 0 0.5px 0 rgba(255, 255, 255, 0.05)',
      }
    : {
        // Paper + White + Sumi Black (Warm archival stationery feel)
        deskBg: '#E4E0D6',
        background: '#F3F0E9',
        foreground: '#161615',
        surface: '#FFFFFF',
        surfaceElevated: '#FFFFFF',
        muted: '#EAE6DD',
        mutedDeep: '#E2DDD3',
        mutedForeground: '#706D64',
        secondary: '#E5E1D7',
        secondaryHover: '#DCD7CC',
        secondaryForeground: '#161615',
        accent: '#181817',
        accentHover: '#2B2B29',
        accentActive: '#0B0B0A',
        accentForeground: '#FCFBF8',
        danger: '#C83737',
        dangerHover: '#B32D2D',
        dangerForeground: '#FFFFFF',
        success: '#2E7D55',
        warning: '#B57B24',
        ring: 'rgba(22, 22, 21, 0.15)',
        scrim: 'rgba(20, 18, 15, 0.24)',
        tooltip: '#181817',
        tooltipForeground: '#FAF8F3',
        selection: 'rgba(22, 22, 21, 0.12)',
        shadowSm: '0 1px 3px rgba(22, 20, 16, 0.06), 0 1px 1px rgba(22, 20, 16, 0.04)',
        shadowMd: '0 4px 14px rgba(22, 20, 16, 0.07), 0 1px 3px rgba(22, 20, 16, 0.04)',
        shadowLg: '0 16px 38px rgba(22, 20, 16, 0.12), 0 4px 10px rgba(22, 20, 16, 0.06)',
        windowShadow:
          '0 28px 68px -12px rgba(24, 21, 16, 0.22), 0 10px 24px -4px rgba(24, 21, 16, 0.1), inset 0 0.5px 0 rgba(255, 255, 255, 0.75)',
        insetHighlight: 'inset 0 0.5px 0 rgba(255, 255, 255, 0.65)',
      };

  const terminalIsDark = isDark || terminalTone === 'ink';
  const terminalPalette = terminalIsDark
    ? {
        terminalBg: isDark ? '#0F0F0E' : '#161615',
        terminalSurface: isDark ? '#171715' : '#1E1E1C',
        terminalFg: '#F2EFE8',
        terminalMuted: '#99958C',
        terminalDim: '#5B5852',
        terminalPrompt: '#FFFFFF',
        terminalSelection: 'rgba(242, 239, 232, 0.18)',
        terminalShadow: isDark
          ? '0 2px 10px rgba(0, 0, 0, 0.45), inset 0 0.5px 0 rgba(255, 255, 255, 0.04)'
          : '0 6px 20px rgba(22, 20, 16, 0.12), 0 1px 3px rgba(22, 20, 16, 0.08)',
      }
    : {
        terminalBg: '#FDFCF9',
        terminalSurface: '#F4F1EA',
        terminalFg: '#161615',
        terminalMuted: '#6D6A62',
        terminalDim: '#ABA79E',
        terminalPrompt: '#161615',
        terminalSelection: 'rgba(22, 22, 21, 0.12)',
        terminalShadow:
          '0 4px 16px rgba(22, 20, 16, 0.06), 0 1px 3px rgba(22, 20, 16, 0.04)',
      };

  return {
    isDark,
    os,
    compact,
    ...palette,
    ...terminalPalette,
    terminalIsDark,
    fontFamily,
    monoFamily,
    fontSize,
    fontSizeSm,
    fontSizeHeading,
    radiusSm: 4,
    radius: 6,
    radiusLg: 10,
    controlHeightSm,
    controlHeight,
    controlHeightLg,
    rowHeight,
    spacing,
  };
}
