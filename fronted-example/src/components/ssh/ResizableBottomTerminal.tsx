import React, { useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  Columns2,
  Eraser,
  Maximize2,
  Minimize2,
  Terminal,
} from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiTooltip } from '../cpui/CpuiButton';
import { TerminalStage } from './TerminalStage';
import type { CursorStyle } from '../../theme/cpuiTheme';
import type { HostProfile, SessionTab } from '../../data/sshData';

interface ResizableBottomTerminalProps {
  height: number;
  onHeightChange: (h: number) => void;
  session: SessionTab | undefined;
  host: HostProfile | undefined;
  terminalFontSize: number;
  cursorStyle: CursorStyle;
  onRunCommand: (paneKey: 'primary' | 'secondary', command: string) => void;
  onClearPane: (paneKey: 'primary' | 'secondary') => void;
  onInterruptPane: (paneKey: 'primary' | 'secondary', draft: string) => void;
  onFocusPane: (paneKey: 'primary' | 'secondary') => void;
  onReconnect: (paneKey: 'primary' | 'secondary') => void;
  onToggleSplit: () => void;
  onTerminalContextMenu: (
    paneKey: 'primary' | 'secondary',
    e: React.MouseEvent
  ) => void;
  onOpenQuickConnect: () => void;
}

export const ResizableBottomTerminal: React.FC<ResizableBottomTerminalProps> = ({
  height,
  onHeightChange,
  session,
  host,
  terminalFontSize,
  cursorStyle,
  onRunCommand,
  onClearPane,
  onInterruptPane,
  onFocusPane,
  onReconnect,
  onToggleSplit,
  onTerminalContextMenu,
  onOpenQuickConnect,
}) => {
  const { theme, t } = useCpui();
  const [isDragging, setIsDragging] = useState(false);
  const [isCollapsed, setIsCollapsed] = useState(false);
  const dragStartYRef = useRef(0);
  const dragStartHRef = useRef(height);

  const startDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    setIsDragging(true);
    dragStartYRef.current = e.clientY;
    dragStartHRef.current = height;

    const onPointerMove = (ev: MouseEvent) => {
      // Dragging upward increases height, downward decreases height
      const delta = dragStartYRef.current - ev.clientY;
      const nextH = Math.max(110, Math.min(380, dragStartHRef.current + delta));
      onHeightChange(nextH);
    };

    const onPointerUp = () => {
      setIsDragging(false);
      window.removeEventListener('mousemove', onPointerMove);
      window.removeEventListener('mouseup', onPointerUp);
    };

    window.addEventListener('mousemove', onPointerMove);
    window.addEventListener('mouseup', onPointerUp);
  };

  const isMaximized = height >= 360;

  const toggleMaximizeHeight = () => {
    if (isMaximized) {
      onHeightChange(180);
    } else {
      onHeightChange(360);
      setIsCollapsed(false);
    }
  };

  const toggleCollapse = () => {
    setIsCollapsed((v) => !v);
  };

  const effectiveHeight = isCollapsed ? 28 : height;

  return (
    <div
      style={{
        height: effectiveHeight,
        minHeight: effectiveHeight,
        maxHeight: effectiveHeight,
        backgroundColor: theme.terminalBg,
        borderRadius: theme.radiusLg,
        boxShadow: theme.terminalShadow,
        transition: isDragging ? 'none' : 'height 160ms cubic-bezier(0.22, 1, 0.36, 1)',
      }}
      className="flex flex-col overflow-hidden shrink-0 relative"
    >
      {/* Draggable Grip Bar (CPUI Drawer Handle styling, 36x4 pill) */}
      <div
        onMouseDown={startDrag}
        style={{
          height: 28,
          backgroundColor: theme.terminalSurface,
          cursor: 'ns-resize',
        }}
        className="cpui-desktop-chrome flex items-center justify-between px-2 select-none shrink-0"
      >
        {/* Left terminal title chip */}
        <div className="flex items-center gap-2">
          <span
            style={{
              color: theme.terminalFg,
              fontSize: theme.fontSizeSm,
              fontFamily: theme.fontFamily,
            }}
            className="font-medium flex items-center gap-1.5"
          >
            <Terminal size={12.5} strokeWidth={2} style={{ color: theme.terminalMuted }} />
            <span>{t('terminal.title')}</span>
          </span>

          {host && (
            <span
              style={{
                fontSize: theme.fontSizeSm - 1,
                color: theme.terminalMuted,
                fontFamily: theme.monoFamily,
              }}
              className="opacity-75"
            >
              {host.username}@{host.alias} ({host.latencyMs}ms)
            </span>
          )}
        </div>

        {/* Center: CPUI drawer pill grip handle */}
        <div
          aria-hidden="true"
          style={{
            width: 36,
            height: 4,
            borderRadius: 2,
            backgroundColor: isDragging ? theme.accent : theme.terminalMuted,
            opacity: isDragging ? 1 : 0.45,
            transition: 'background-color 120ms ease, opacity 120ms ease',
          }}
          className="hover:opacity-100"
        />

        {/* Right quick actions */}
        <div
          className="flex items-center gap-0.5"
          onMouseDown={(e) => e.stopPropagation()}
        >
          <CpuiTooltip text={t('terminal.split')}>
            <button
              type="button"
              onClick={onToggleSplit}
              style={{
                color: session?.splitMode ? theme.accent : theme.terminalMuted,
                borderRadius: theme.radiusSm,
              }}
              className="w-5 h-5 inline-flex items-center justify-center border-0 bg-transparent hover:opacity-100 hover:text-white"
            >
              <Columns2 size={12} strokeWidth={1.8} />
            </button>
          </CpuiTooltip>

          <CpuiTooltip text={t('terminal.clear')} shortcut="Ctrl+L">
            <button
              type="button"
              onClick={() => onClearPane(session?.activePane ?? 'primary')}
              style={{
                color: theme.terminalMuted,
                borderRadius: theme.radiusSm,
              }}
              className="w-5 h-5 inline-flex items-center justify-center border-0 bg-transparent hover:opacity-100 hover:text-white"
            >
              <Eraser size={12} strokeWidth={1.8} />
            </button>
          </CpuiTooltip>

          <CpuiTooltip text={isMaximized ? t('terminal.restore') : t('terminal.expand')}>
            <button
              type="button"
              onClick={toggleMaximizeHeight}
              style={{
                color: theme.terminalMuted,
                borderRadius: theme.radiusSm,
              }}
              className="w-5 h-5 inline-flex items-center justify-center border-0 bg-transparent hover:opacity-100 hover:text-white"
            >
              {isMaximized ? <Minimize2 size={12} strokeWidth={1.8} /> : <Maximize2 size={12} strokeWidth={1.8} />}
            </button>
          </CpuiTooltip>

          <CpuiTooltip text={isCollapsed ? t('terminal.show') : t('terminal.collapse')}>
            <button
              type="button"
              onClick={toggleCollapse}
              style={{
                color: theme.terminalMuted,
                borderRadius: theme.radiusSm,
              }}
              className="w-5 h-5 inline-flex items-center justify-center border-0 bg-transparent hover:opacity-100 hover:text-white"
            >
              {isCollapsed ? <ChevronUp size={12} strokeWidth={2} /> : <ChevronDown size={12} strokeWidth={2} />}
            </button>
          </CpuiTooltip>
        </div>
      </div>

      {/* Embedded Terminal Stage */}
      {!isCollapsed && (
        <div className="flex-1 min-h-0 overflow-hidden">
          <TerminalStage
            session={session}
            host={host}
            terminalFontSize={terminalFontSize}
            cursorStyle={cursorStyle}
            onRunCommand={onRunCommand}
            onClearPane={onClearPane}
            onInterruptPane={onInterruptPane}
            onFocusPane={onFocusPane}
            onReconnect={onReconnect}
            onTerminalContextMenu={onTerminalContextMenu}
            onOpenQuickConnect={onOpenQuickConnect}
          />
        </div>
      )}
    </div>
  );
};
