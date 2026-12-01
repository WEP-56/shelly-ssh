import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Check, Eye, EyeOff, X } from 'lucide-react';
import { useCpui } from './CpuiContext';

/* ----------------------------- CpuiField ----------------------------- */
export const CpuiField: React.FC<{
  label: string;
  description?: string;
  required?: boolean;
  children: React.ReactNode;
}> = ({ label, description, required, children }) => {
  const { theme } = useCpui();
  return (
    <div className="flex flex-col" style={{ gap: 5 }}>
      <div className="flex items-center justify-between">
        <label
          className="cpui-desktop-chrome font-medium"
          style={{
            fontSize: theme.fontSizeSm + 1,
            color: theme.foreground,
            fontFamily: theme.fontFamily,
          }}
        >
          {label}
          {required && (
            <span style={{ color: theme.danger }} className="ml-0.5">
              *
            </span>
          )}
        </label>
        {description && (
          <span
            className="cpui-desktop-chrome"
            style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}
          >
            {description}
          </span>
        )}
      </div>
      {children}
    </div>
  );
};

/* --------------------------- CpuiTextInput --------------------------- */
export interface CpuiTextInputProps {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  icon?: React.ReactNode;
  clearable?: boolean;
  password?: boolean;
  revealable?: boolean;
  size?: 'small' | 'default' | 'large';
  surface?: 'muted' | 'raised';
  mono?: boolean;
  autoFocus?: boolean;
  disabled?: boolean;
  type?: string;
  onSubmit?: () => void;
  className?: string;
}

export const CpuiTextInput: React.FC<CpuiTextInputProps> = ({
  value,
  onChange,
  placeholder,
  icon,
  clearable = false,
  password = false,
  revealable = false,
  size = 'default',
  surface = 'muted',
  mono = false,
  autoFocus = false,
  disabled = false,
  type = 'text',
  onSubmit,
  className = '',
}) => {
  const { theme, t } = useCpui();
  const [focused, setFocused] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [revealed, setRevealed] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (autoFocus) {
      window.setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [autoFocus]);

  const height =
    size === 'small'
      ? theme.controlHeightSm
      : size === 'large'
      ? theme.controlHeightLg
      : theme.controlHeight;

  const fontSize = size === 'small' ? theme.fontSizeSm : theme.fontSize;

  const bg =
    surface === 'raised'
      ? theme.surface
      : hovered || focused
      ? theme.mutedDeep
      : theme.muted;

  const shadow = focused
    ? `0 0 0 3px ${theme.ring}`
    : surface === 'raised'
    ? theme.shadowSm
    : 'none';

  const inputType = password ? (revealed ? 'text' : 'password') : type;

  return (
    <div
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onClick={() => inputRef.current?.focus()}
      style={{
        height,
        borderRadius: theme.radius,
        backgroundColor: bg,
        boxShadow: shadow,
        opacity: disabled ? 0.5 : 1,
        transition: 'background-color 120ms ease, box-shadow 120ms ease',
      }}
      className={`flex items-center gap-2 px-2.5 w-full ${className}`}
    >
      {icon && (
        <span
          style={{ color: focused ? theme.foreground : theme.mutedForeground }}
          className="inline-flex items-center shrink-0 transition-colors duration-120"
        >
          {icon}
        </span>
      )}
      <input
        ref={inputRef}
        type={inputType}
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        onChange={(e) => onChange(e.target.value)}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && onSubmit) {
            e.preventDefault();
            onSubmit();
          }
        }}
        style={{
          fontSize,
          fontFamily: mono ? theme.monoFamily : theme.fontFamily,
          color: theme.foreground,
          caretColor: theme.accent,
        }}
        className="cpui-selectable w-full bg-transparent border-0 outline-none placeholder:opacity-55 min-w-0"
      />
      {clearable && value.length > 0 && !disabled && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            onChange('');
            inputRef.current?.focus();
          }}
          style={{ color: theme.mutedForeground }}
          className="cpui-desktop-chrome inline-flex items-center justify-center w-4 h-4 rounded-sm hover:opacity-80"
          aria-label={t('common.clearField')}
        >
          <X size={12} strokeWidth={1.8} />
        </button>
      )}
      {password && revealable && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            setRevealed((r) => !r);
          }}
          style={{ color: theme.mutedForeground }}
          className="cpui-desktop-chrome inline-flex items-center justify-center w-4 h-4 rounded-sm hover:opacity-80"
          aria-label={revealed ? 'Hide' : 'Show'}
        >
          {revealed ? <EyeOff size={13} strokeWidth={1.7} /> : <Eye size={13} strokeWidth={1.7} />}
        </button>
      )}
    </div>
  );
};

/* ----------------------------- CpuiSelect ----------------------------- */
export interface CpuiSelectOption<T extends string> {
  value: T;
  label: string;
}

export function CpuiSelect<T extends string>({
  value,
  options,
  onChange,
  size = 'default',
  surface = 'muted',
  width,
}: {
  value: T;
  options: CpuiSelectOption<T>[];
  onChange: (value: T) => void;
  size?: 'small' | 'default' | 'large';
  surface?: 'muted' | 'raised';
  width?: number | string;
}) {
  const { theme } = useCpui();
  const [open, setOpen] = useState(false);
  const [hovered, setHovered] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (!containerRef.current?.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  const height =
    size === 'small'
      ? theme.controlHeightSm
      : size === 'large'
      ? theme.controlHeightLg
      : theme.controlHeight;
  const fontSize = size === 'small' ? theme.fontSizeSm : theme.fontSize;
  const current = options.find((o) => o.value === value);

  const bg =
    surface === 'raised'
      ? theme.surface
      : hovered || open
      ? theme.mutedDeep
      : theme.muted;

  return (
    <div ref={containerRef} className="relative" style={{ width: width ?? '100%' }}>
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        style={{
          height,
          borderRadius: theme.radius,
          backgroundColor: bg,
          color: theme.foreground,
          fontSize,
          fontFamily: theme.fontFamily,
          boxShadow: open
            ? `0 0 0 3px ${theme.ring}`
            : surface === 'raised'
            ? theme.shadowSm
            : 'none',
          transition: 'background-color 120ms ease, box-shadow 120ms ease',
        }}
        className="cpui-desktop-chrome w-full px-2.5 flex items-center justify-between gap-2 border-0 outline-none"
      >
        <span className="truncate">{current?.label ?? ''}</span>
        {/* CPUI's exact 10x6 chevron */}
        <svg width="10" height="6" viewBox="0 0 10 6" className="shrink-0" aria-hidden="true">
          <path
            d="M1 1L5 5L9 1"
            fill="none"
            stroke={theme.mutedForeground}
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>

      {open && (
        <div
          role="listbox"
          style={{
            backgroundColor: theme.surfaceElevated,
            borderRadius: theme.radiusLg,
            boxShadow: theme.shadowLg,
            padding: 4,
            fontFamily: theme.fontFamily,
          }}
          className="absolute left-0 right-0 top-full mt-1.5 z-50 flex flex-col gap-0.5 animate-cpui-popover"
        >
          {options.map((opt) => {
            const selected = opt.value === value;
            return (
              <SelectOptionRow
                key={opt.value}
                label={opt.label}
                selected={selected}
                onSelect={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
              />
            );
          })}
        </div>
      )}
    </div>
  );
}

const SelectOptionRow: React.FC<{
  label: string;
  selected: boolean;
  onSelect: () => void;
}> = ({ label, selected, onSelect }) => {
  const { theme } = useCpui();
  const [hovered, setHovered] = useState(false);

  return (
    <button
      type="button"
      onClick={onSelect}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        minHeight: theme.rowHeight,
        borderRadius: theme.radiusSm,
        backgroundColor: selected || hovered ? theme.muted : 'transparent',
        color: theme.foreground,
        fontSize: theme.fontSize,
        paddingLeft: 8,
        paddingRight: 8,
        transition: 'background-color 100ms ease',
      }}
      className="cpui-desktop-chrome w-full flex items-center justify-between gap-2 border-0 outline-none text-left"
    >
      <span className="truncate font-normal">{label}</span>
      {selected && <Check size={13} strokeWidth={2} style={{ color: theme.foreground }} />}
    </button>
  );
};

/* ----------------------------- CpuiSwitch ----------------------------- */
export const CpuiSwitch: React.FC<{
  checked: boolean;
  onChange: (checked: boolean) => void;
  label?: string;
  disabled?: boolean;
}> = ({ checked, onChange, label, disabled = false }) => {
  const { theme } = useCpui();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => !disabled && onChange(!checked)}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={(e) => {
        if (e.target.matches(':focus-visible')) setFocused(true);
      }}
      onBlur={() => setFocused(false)}
      style={{
        opacity: disabled ? 0.5 : 1,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome inline-flex items-center gap-2 border-0 outline-none bg-transparent p-0"
    >
      {/* CPUI exact 36x20 rounded-10 track */}
      <span
        style={{
          width: 36,
          height: 20,
          borderRadius: 10,
          backgroundColor: checked
            ? hovered
              ? theme.accentHover
              : theme.accent
            : hovered
            ? theme.secondaryHover
            : theme.secondary,
          boxShadow: focused ? `0 0 0 3px ${theme.ring}` : 'none',
          transition: 'background-color 120ms ease, box-shadow 120ms ease',
        }}
        className="relative inline-flex items-center shrink-0 p-[2px]"
      >
        <span
          style={{
            width: 16,
            height: 16,
            borderRadius: 9999,
            backgroundColor: checked ? theme.accentForeground : theme.surface,
            boxShadow: theme.shadowSm,
            transform: checked ? 'translateX(16px)' : 'translateX(0px)',
            transition: 'transform 140ms cubic-bezier(0.22, 1, 0.36, 1)',
          }}
        />
      </span>
      {label && (
        <span style={{ fontSize: theme.fontSize, color: theme.foreground }}>{label}</span>
      )}
    </button>
  );
};

/* ------------------------------ CpuiTabs ------------------------------ */
export interface CpuiTabOption<T extends string> {
  value: T;
  label: string;
}

export function CpuiTabs<T extends string>({
  value,
  tabs,
  onChange,
  small = false,
  trackBg,
}: {
  value: T;
  tabs: CpuiTabOption<T>[];
  onChange: (value: T) => void;
  small?: boolean;
  trackBg?: string;
}) {
  const { theme } = useCpui();
  const containerRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const [mark, setMark] = useState<{ left: number; width: number } | null>(null);

  const activeIdx = tabs.findIndex((t) => t.value === value);

  useLayoutEffect(() => {
    const el = tabRefs.current[activeIdx];
    const parent = containerRef.current;
    if (el && parent) {
      setMark({
        left: el.offsetLeft,
        width: el.offsetWidth,
      });
    }
  }, [activeIdx, tabs, theme.fontSize, small]);

  const h = small ? theme.controlHeightSm + 2 : theme.controlHeight;
  const fs = small ? theme.fontSizeSm : theme.fontSize;

  return (
    <div
      ref={containerRef}
      role="tablist"
      style={{
        height: h,
        padding: 3,
        borderRadius: theme.radius,
        backgroundColor: trackBg ?? theme.muted,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome relative inline-flex items-stretch gap-1"
    >
      {/* CPUI sliding active pill mark */}
      {mark && (
        <div
          aria-hidden="true"
          style={{
            left: mark.left,
            width: mark.width,
            top: 3,
            bottom: 3,
            borderRadius: theme.radiusSm,
            backgroundColor: theme.surface,
            boxShadow: theme.shadowSm,
            transition: 'left 170ms cubic-bezier(0.22, 1, 0.36, 1), width 170ms cubic-bezier(0.22, 1, 0.36, 1)',
          }}
          className="absolute pointer-events-none"
        />
      )}
      {tabs.map((tab, i) => {
        const active = tab.value === value;
        return (
          <button
            key={tab.value}
            ref={(el) => {
              tabRefs.current[i] = el;
            }}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(tab.value)}
            style={{
              fontSize: fs,
              color: active ? theme.foreground : theme.mutedForeground,
              borderRadius: theme.radiusSm,
              paddingLeft: small ? 8 : 11,
              paddingRight: small ? 8 : 11,
              transition: 'color 120ms ease',
            }}
            className="relative z-10 inline-flex items-center justify-center font-medium border-0 outline-none bg-transparent whitespace-nowrap"
          >
            {tab.label}
          </button>
        );
      })}
    </div>
  );
}

/* -------------------------- CpuiSidebarItem --------------------------- */
export const CpuiSidebarLabel: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const { theme } = useCpui();
  return (
    <div
      style={{
        paddingLeft: 8,
        paddingRight: 8,
        paddingTop: 8,
        paddingBottom: 3,
        fontSize: theme.fontSizeSm,
        color: theme.mutedForeground,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome font-semibold tracking-wide truncate"
    >
      {children}
    </div>
  );
};

export const CpuiSidebarItem: React.FC<{
  label: string;
  selected?: boolean;
  icon?: React.ReactNode;
  rightSlot?: React.ReactNode;
  onClick?: () => void;
  onDoubleClick?: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}> = ({
  label,
  selected = false,
  icon,
  rightSlot,
  onClick,
  onDoubleClick,
  onContextMenu,
}) => {
  const { theme } = useCpui();
  const [hovered, setHovered] = useState(false);

  // Use raised white block on selection so sidebar groups stand out cleanly without lines
  const bg = selected
    ? theme.surface
    : hovered
    ? theme.secondary
    : 'transparent';

  return (
    <button
      type="button"
      onClick={onClick}
      onDoubleClick={onDoubleClick}
      onContextMenu={onContextMenu}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        minHeight: theme.rowHeight,
        paddingLeft: 8,
        paddingRight: 8,
        gap: 8,
        borderRadius: theme.radiusSm + 1,
        backgroundColor: bg,
        boxShadow: selected ? theme.shadowSm : 'none',
        color: selected ? theme.foreground : hovered ? theme.foreground : theme.mutedForeground,
        fontSize: theme.fontSize,
        fontFamily: theme.fontFamily,
        transition: 'background-color 110ms ease, color 110ms ease, box-shadow 110ms ease',
      }}
      className="cpui-desktop-chrome w-full flex items-center border-0 outline-none text-left"
    >
      {icon && <span className="inline-flex items-center shrink-0">{icon}</span>}
      <span
        className="truncate flex-1"
        style={{
          color: selected || hovered ? theme.foreground : theme.foreground,
          fontWeight: selected ? 500 : 400,
        }}
      >
        {label}
      </span>
      {rightSlot && (
        <span
          className="inline-flex items-center shrink-0"
          style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}
        >
          {rightSlot}
        </span>
      )}
    </button>
  );
};

/* ----------------------------- CpuiKbd ------------------------------ */
export const CpuiKbd: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const { theme } = useCpui();
  const cap = theme.fontSizeSm + 7;
  return (
    <kbd
      style={{
        height: cap,
        minWidth: cap,
        paddingLeft: 5,
        paddingRight: 5,
        borderRadius: theme.radiusSm,
        backgroundColor: theme.muted,
        color: theme.mutedForeground,
        fontSize: theme.fontSizeSm,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome inline-flex items-center justify-center font-medium"
    >
      {children}
    </kbd>
  );
};

/* ---------------------------- CpuiBadge ----------------------------- */
export const CpuiBadge: React.FC<{
  children: React.ReactNode;
  tone?: 'neutral' | 'success' | 'warning' | 'danger';
}> = ({ children, tone = 'neutral' }) => {
  const { theme } = useCpui();
  const bg =
    tone === 'success'
      ? 'rgba(46, 125, 85, 0.14)'
      : tone === 'warning'
      ? 'rgba(181, 123, 36, 0.15)'
      : tone === 'danger'
      ? 'rgba(200, 55, 55, 0.14)'
      : theme.muted;
  const fg =
    tone === 'success'
      ? theme.success
      : tone === 'warning'
      ? theme.warning
      : tone === 'danger'
      ? theme.danger
      : theme.mutedForeground;

  return (
    <span
      style={{
        backgroundColor: bg,
        color: fg,
        fontSize: theme.fontSizeSm,
        fontFamily: theme.fontFamily,
        paddingLeft: 7,
        paddingRight: 7,
        paddingTop: 1.5,
        paddingBottom: 1.5,
        borderRadius: 9999,
      }}
      className="cpui-desktop-chrome inline-flex items-center font-medium leading-tight"
    >
      {children}
    </span>
  );
};
