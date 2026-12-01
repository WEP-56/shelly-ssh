import React, { useEffect, useRef, useState } from 'react';
import { useCpui } from './CpuiContext';

export const CpuiSpinner: React.FC<{ size?: number; color?: string }> = ({
  size = 14,
  color,
}) => {
  const { theme } = useCpui();
  const [head, setHead] = useState(0);

  useEffect(() => {
    const id = window.setInterval(() => {
      setHead((h) => (h + 1) % 8);
    }, 95);
    return () => window.clearInterval(id);
  }, []);

  const strokeColor = color ?? theme.mutedForeground;
  const c = size / 2;

  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      className="shrink-0"
      aria-hidden="true"
    >
      {Array.from({ length: 8 }).map((_, i) => {
        const angle = (i / 8) * Math.PI * 2;
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        const age = (head + 8 - i) % 8;
        const alpha = 1 - (age / 8) * 0.85;
        return (
          <line
            key={i}
            x1={c + size * 0.22 * cos}
            y1={c + size * 0.22 * sin}
            x2={c + size * 0.44 * cos}
            y2={c + size * 0.44 * sin}
            stroke={strokeColor}
            strokeWidth={Math.max(1.25, size * 0.1)}
            strokeLinecap="round"
            opacity={alpha}
          />
        );
      })}
    </svg>
  );
};

export interface CpuiTooltipProps {
  text?: string;
  shortcut?: string;
  children: React.ReactElement;
  side?: 'bottom' | 'top';
  align?: 'center' | 'start' | 'end';
}

export const CpuiTooltip: React.FC<CpuiTooltipProps> = ({
  text,
  shortcut,
  children,
  side = 'bottom',
  align = 'center',
}) => {
  const { theme } = useCpui();
  const [visible, setVisible] = useState(false);
  const timerRef = useRef<number | null>(null);

  if (!text) return children;

  const show = () => {
    if (timerRef.current) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => setVisible(true), 220);
  };

  const hide = () => {
    if (timerRef.current) window.clearTimeout(timerRef.current);
    setVisible(false);
  };

  return (
    <span
      className="relative inline-flex items-center"
      onMouseEnter={show}
      onMouseLeave={hide}
      onMouseDown={hide}
    >
      {children}
      {visible && (
        <span
          role="tooltip"
          style={{
            backgroundColor: theme.tooltip,
            color: theme.tooltipForeground,
            fontSize: theme.fontSizeSm,
            borderRadius: theme.radiusSm,
            boxShadow: theme.shadowMd,
            fontFamily: theme.fontFamily,
          }}
          className={`pointer-events-none absolute z-50 whitespace-nowrap px-2 py-1 flex items-center gap-1.5 font-medium animate-cpui-popover ${
            align === 'end'
              ? 'right-0'
              : align === 'start'
              ? 'left-0'
              : 'left-1/2 -translate-x-1/2'
          } ${side === 'bottom' ? 'top-full mt-1.5' : 'bottom-full mb-1.5'}`}
        >
          <span>{text}</span>
          {shortcut && (
            <span
              style={{
                opacity: 0.72,
                fontSize: theme.fontSizeSm - 1,
              }}
              className="font-mono"
            >
              {shortcut}
            </span>
          )}
        </span>
      )}
    </span>
  );
};

export type CpuiButtonVariant = 'primary' | 'secondary' | 'soft' | 'ghost' | 'danger';
export type CpuiButtonSize = 'small' | 'default' | 'large';

export interface CpuiButtonProps
  extends Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'children'> {
  variant?: CpuiButtonVariant;
  size?: CpuiButtonSize;
  icon?: React.ReactNode;
  iconEnd?: React.ReactNode;
  iconOnly?: boolean;
  loading?: boolean;
  wFill?: boolean;
  active?: boolean;
  tooltip?: string;
  shortcut?: string;
  tooltipSide?: 'bottom' | 'top';
  tooltipAlign?: 'center' | 'start' | 'end';
  children?: React.ReactNode;
}

export const CpuiButton = React.forwardRef<HTMLButtonElement, CpuiButtonProps>(
  (
    {
      variant = 'secondary',
      size = 'default',
      icon,
      iconEnd,
      iconOnly = false,
      loading = false,
      wFill = false,
      active = false,
      disabled = false,
      tooltip,
      shortcut,
      tooltipSide = 'bottom',
      tooltipAlign = 'center',
      className = '',
      style,
      children,
      ...props
    },
    ref
  ) => {
    const { theme } = useCpui();
    const [hovered, setHovered] = useState(false);
    const [pressed, setPressed] = useState(false);
    const [focused, setFocused] = useState(false);

    const height =
      size === 'small'
        ? theme.controlHeightSm
        : size === 'large'
        ? theme.controlHeightLg
        : theme.controlHeight;

    const fontSize = size === 'small' ? theme.fontSizeSm : theme.fontSize;
    const px = size === 'small' ? 9 : size === 'large' ? 16 : 12;

    const isDisabled = disabled || loading;

    let bg = 'transparent';
    let fg = theme.foreground;
    let boxShadow = 'none';

    if (variant === 'primary') {
      bg = pressed ? theme.accentActive : hovered ? theme.accentHover : theme.accent;
      fg = theme.accentForeground;
      boxShadow = theme.shadowSm;
    } else if (variant === 'danger') {
      bg = hovered || pressed ? theme.dangerHover : theme.danger;
      fg = theme.dangerForeground;
      boxShadow = theme.shadowSm;
    } else if (variant === 'secondary') {
      bg = pressed || active ? theme.secondaryHover : hovered ? theme.secondaryHover : theme.secondary;
      fg = theme.secondaryForeground;
    } else if (variant === 'soft') {
      bg = active
        ? theme.surface
        : pressed
        ? theme.secondaryHover
        : hovered
        ? theme.surface
        : theme.surfaceElevated;
      fg = theme.foreground;
      boxShadow = theme.shadowSm;
    } else if (variant === 'ghost') {
      bg = active
        ? theme.secondary
        : pressed
        ? theme.secondaryHover
        : hovered
        ? theme.muted
        : 'transparent';
      fg = active || hovered ? theme.foreground : theme.mutedForeground;
    }

    if (focused) {
      boxShadow = boxShadow !== 'none' ? `${boxShadow}, 0 0 0 3px ${theme.ring}` : `0 0 0 3px ${theme.ring}`;
    }

    const buttonEl = (
      <button
        ref={ref}
        type={props.type ?? 'button'}
        disabled={isDisabled}
        onMouseEnter={(e) => {
          if (!isDisabled) setHovered(true);
          props.onMouseEnter?.(e);
        }}
        onMouseLeave={(e) => {
          setHovered(false);
          setPressed(false);
          props.onMouseLeave?.(e);
        }}
        onMouseDown={(e) => {
          if (!isDisabled) setPressed(true);
          props.onMouseDown?.(e);
        }}
        onMouseUp={(e) => {
          setPressed(false);
          props.onMouseUp?.(e);
        }}
        onFocus={(e) => {
          if (e.target.matches(':focus-visible')) setFocused(true);
          props.onFocus?.(e);
        }}
        onBlur={(e) => {
          setFocused(false);
          props.onBlur?.(e);
        }}
        style={{
          height,
          minWidth: iconOnly ? height : undefined,
          width: iconOnly ? height : wFill ? '100%' : undefined,
          paddingLeft: iconOnly ? 0 : px,
          paddingRight: iconOnly ? 0 : px,
          borderRadius: theme.radius,
          backgroundColor: bg,
          color: fg,
          fontSize,
          fontFamily: theme.fontFamily,
          boxShadow,
          opacity: isDisabled ? 0.5 : 1,
          transition: 'background-color 120ms ease, color 120ms ease, box-shadow 120ms ease, opacity 120ms ease',
          ...style,
        }}
        className={`cpui-desktop-chrome inline-flex items-center justify-center gap-1.5 font-medium border-0 outline-none shrink-0 whitespace-nowrap ${className}`}
        {...props}
      >
        {loading ? (
          <CpuiSpinner size={fontSize + 1} color={fg} />
        ) : (
          icon && <span className="inline-flex items-center justify-center shrink-0">{icon}</span>
        )}
        {!iconOnly && children && <span className="truncate">{children}</span>}
        {!iconOnly && iconEnd && (
          <span className="inline-flex items-center justify-center shrink-0">{iconEnd}</span>
        )}
      </button>
    );

    if (tooltip) {
      return (
        <CpuiTooltip
          text={tooltip}
          shortcut={shortcut}
          side={tooltipSide}
          align={tooltipAlign}
        >
          {buttonEl}
        </CpuiTooltip>
      );
    }

    return buttonEl;
  }
);

CpuiButton.displayName = 'CpuiButton';
