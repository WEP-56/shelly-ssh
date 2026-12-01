import React, { useLayoutEffect, useRef, useState } from 'react';
import {
  Columns2,
  FolderClosed,
  PanelLeft,
  Plus,
  Search,
  Settings,
  Terminal,
  X,
  Zap,
} from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiButton, CpuiTooltip } from '../cpui/CpuiButton';
import { CpuiPopover } from '../cpui/CpuiOverlays';
import type { SessionTab, SnippetItem } from '../../data/sshData';

interface NativeTitlebarProps {
  sessions: SessionTab[];
  activeSessionId: string;
  sidebarOpen: boolean;
  sftpOpen: boolean;
  splitActive: boolean;
  snippets: SnippetItem[];
  isMaximized: boolean;
  ideMode?: boolean;
  onSelectSession: (id: string) => void;
  onCloseSession: (id: string) => void;
  onToggleSidebar: () => void;
  onToggleSplit: () => void;
  onToggleSftp: () => void;
  onToggleIdeMode?: () => void;
  onOpenCommandPalette: () => void;
  onOpenSettings: () => void;
  onRunSnippet: (command: string) => void;
  onToggleMaximize: () => void;
  onTrafficAction: (action: 'close' | 'minimize' | 'zoom') => void;
}

export const NativeTitlebar: React.FC<NativeTitlebarProps> = ({
  sessions,
  activeSessionId,
  sidebarOpen,
  sftpOpen,
  splitActive,
  snippets,
  isMaximized,
  ideMode = false,
  onSelectSession,
  onCloseSession,
  onToggleSidebar,
  onToggleSplit,
  onToggleSftp,
  onToggleIdeMode,
  onOpenCommandPalette,
  onOpenSettings,
  onRunSnippet,
  onToggleMaximize,
  onTrafficAction,
}) => {
  const { theme, t } = useCpui();
  const [snippetsOpen, setSnippetsOpen] = useState(false);
  const snippetsBtnRef = useRef<HTMLButtonElement>(null);

  const isMac = theme.os === 'macos';
  const height = isMac ? 40 : 38;

  return (
    <header
      onDoubleClick={onToggleMaximize}
      style={{
        height,
        backgroundColor: theme.background,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome relative z-20 flex items-center justify-between px-2.5 shrink-0"
    >
      {/* Left: OS Controls (macOS) or App Icon (Windows) + Sidebar + Tabs */}
      <div className="flex items-center gap-2 min-w-0 flex-1">
        {isMac ? (
          <MacTrafficLights onAction={onTrafficAction} />
        ) : (
          <div className="flex items-center gap-1.5 pl-1 pr-0.5 shrink-0">
            <span
              style={{
                width: 18,
                height: 18,
                borderRadius: 5,
                backgroundColor: theme.accent,
                color: theme.accentForeground,
              }}
              className="inline-flex items-center justify-center"
            >
              <Terminal size={11} strokeWidth={2.1} />
            </span>
          </div>
        )}

        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          active={sidebarOpen}
          tooltip={sidebarOpen ? t('rail.hide') : t('rail.show')}
          shortcut={isMac ? '⌘\\' : 'Ctrl+\\'}
          onClick={onToggleSidebar}
          icon={<PanelLeft size={14} strokeWidth={1.7} />}
        />

        {/* CPUI Sliding Tab Strip for Open SSH Sessions */}
        <SessionTabStrip
          sessions={sessions}
          activeSessionId={activeSessionId}
          onSelect={onSelectSession}
          onClose={onCloseSession}
        />

        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          tooltip={t('title.quickConnect')}
          shortcut={isMac ? '⌘K' : 'Ctrl+K'}
          onClick={onOpenCommandPalette}
          icon={<Plus size={14} strokeWidth={1.8} />}
        />
      </div>

      {/* Right: Minimal Action Box + Windows Caption Buttons */}
      <div
        className="flex items-center gap-1 shrink-0"
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          tooltip={t('title.quickJump')}
          shortcut={isMac ? '⌘K' : 'Ctrl+K'}
          onClick={onOpenCommandPalette}
          icon={<Search size={13.5} strokeWidth={1.7} />}
        />

        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          active={splitActive}
          tooltip={t('title.splitPane')}
          shortcut={isMac ? '⌘D' : 'Ctrl+D'}
          onClick={onToggleSplit}
          icon={<Columns2 size={13.5} strokeWidth={1.7} />}
        />

        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          active={sftpOpen && !ideMode}
          tooltip={t('title.files')}
          shortcut={isMac ? '⌘E' : 'Ctrl+E'}
          onClick={onToggleSftp}
          icon={<FolderClosed size={13.5} strokeWidth={1.7} />}
        />

        {onToggleIdeMode && (
          <CpuiButton
            variant={ideMode ? 'soft' : 'ghost'}
            size="small"
            iconOnly
            active={ideMode}
            tooltip={ideMode ? t('title.exitIde') : t('title.remoteIde')}
            shortcut={isMac ? '⌘I' : 'Ctrl+I'}
            onClick={onToggleIdeMode}
            icon={
              <svg width="13.5" height="13.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <polyline points="16 18 22 12 16 6" />
                <polyline points="8 6 2 12 8 18" />
              </svg>
            }
          />
        )}

        <div className="relative">
          <CpuiButton
            ref={snippetsBtnRef}
            variant="ghost"
            size="small"
            iconOnly
            active={snippetsOpen}
            tooltip={t('title.snippets')}
            tooltipAlign="end"
            onClick={() => setSnippetsOpen((o) => !o)}
            icon={<Zap size={13.5} strokeWidth={1.7} />}
          />
          <CpuiPopover
            open={snippetsOpen}
            onClose={() => setSnippetsOpen(false)}
            anchorRef={snippetsBtnRef}
            width={236}
            align="end"
          >
            <div className="flex flex-col gap-1">
              <div
                style={{
                  fontSize: theme.fontSizeSm,
                  color: theme.mutedForeground,
                  paddingLeft: 6,
                  paddingBottom: 2,
                }}
                className="font-semibold"
              >
                {t('snippets.title')}
              </div>
              {snippets.map((item) => (
                <SnippetRow
                  key={item.id}
                  item={item}
                  onRun={() => {
                    onRunSnippet(item.command);
                    setSnippetsOpen(false);
                  }}
                />
              ))}
            </div>
          </CpuiPopover>
        </div>

        <CpuiButton
          variant="ghost"
          size="small"
          iconOnly
          tooltip={t('title.preferences')}
          tooltipAlign="end"
          shortcut={isMac ? '⌘,' : 'Ctrl+,'}
          onClick={onOpenSettings}
          icon={<Settings size={13.5} strokeWidth={1.7} />}
        />

        {!isMac && (
          <WindowsCaptionControls
            isMaximized={isMaximized}
            onMinimize={() => onTrafficAction('minimize')}
            onMaximize={onToggleMaximize}
            onClose={() => onTrafficAction('close')}
          />
        )}
      </div>
    </header>
  );
};

/* ------------------------- Sliding Session Tabs ------------------------ */
const SessionTabStrip: React.FC<{
  sessions: SessionTab[];
  activeSessionId: string;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
}> = ({ sessions, activeSessionId, onSelect, onClose }) => {
  const { theme } = useCpui();
  const trackRef = useRef<HTMLDivElement>(null);
  const itemRefs = useRef<Record<string, HTMLDivElement | null>>({});
  const [mark, setMark] = useState<{ left: number; width: number } | null>(null);

  useLayoutEffect(() => {
    const activeEl = itemRefs.current[activeSessionId];
    if (activeEl) {
      setMark({
        left: activeEl.offsetLeft,
        width: activeEl.offsetWidth,
      });
    } else {
      setMark(null);
    }
  }, [activeSessionId, sessions, theme.fontSize]);

  if (sessions.length === 0) return null;

  return (
    <div
      ref={trackRef}
      style={{
        height: 28,
        padding: 3,
        borderRadius: theme.radius,
        backgroundColor: theme.muted,
      }}
      className="relative flex items-stretch gap-0.5 max-w-[440px] min-w-0 overflow-x-auto cpui-scroll"
      onDoubleClick={(e) => e.stopPropagation()}
    >
      {/* CPUI sliding surface pill */}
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
            transition:
              'left 170ms cubic-bezier(0.22, 1, 0.36, 1), width 170ms cubic-bezier(0.22, 1, 0.36, 1)',
          }}
          className="absolute pointer-events-none"
        />
      )}

      {sessions.map((sess) => {
        const active = sess.id === activeSessionId;
        const connected = sess.primary.connectionState === 'connected';
        const connecting = sess.primary.connectionState === 'connecting';

        return (
          <div
            key={sess.id}
            ref={(el) => {
              itemRefs.current[sess.id] = el;
            }}
            onClick={() => onSelect(sess.id)}
            style={{
              borderRadius: theme.radiusSm,
              paddingLeft: 9,
              paddingRight: 6,
              fontSize: theme.fontSizeSm + 0.5,
              color: active ? theme.foreground : theme.mutedForeground,
              transition: 'color 120ms ease',
            }}
            className="group relative z-10 flex items-center gap-1.5 min-w-[82px] max-w-[144px] shrink-0"
          >
            <span
              style={{
                width: 5,
                height: 5,
                borderRadius: 9999,
                backgroundColor: connecting
                  ? theme.warning
                  : connected
                  ? theme.success
                  : theme.mutedForeground,
                opacity: connected || connecting ? 0.9 : 0.45,
              }}
              className="shrink-0"
            />
            <span className="truncate flex-1 font-medium">{sess.title}</span>
            {sessions.length > 1 && (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onClose(sess.id);
                }}
                aria-label={`Close ${sess.title}`}
                style={{ color: theme.mutedForeground }}
                className={`cpui-desktop-chrome w-4 h-4 rounded-sm inline-flex items-center justify-center border-0 bg-transparent transition-opacity ${
                  active ? 'opacity-55 hover:opacity-100' : 'opacity-0 group-hover:opacity-65 hover:!opacity-100'
                }`}
              >
                <X size={10.5} strokeWidth={2} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
};

/* ------------------------- Snippet Popover Row ------------------------- */
const SnippetRow: React.FC<{ item: SnippetItem; onRun: () => void }> = ({
  item,
  onRun,
}) => {
  const { theme, t } = useCpui();
  const [hovered, setHovered] = useState(false);
  const translated = t(`snippet.${item.id}`);
  const label = translated === `snippet.${item.id}` ? item.label : translated;

  return (
    <button
      type="button"
      onClick={onRun}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        borderRadius: theme.radiusSm,
        backgroundColor: hovered ? theme.muted : 'transparent',
        padding: '6px 8px',
        transition: 'background-color 100ms ease',
      }}
      className="cpui-desktop-chrome w-full flex flex-col items-start gap-0.5 border-0 outline-none text-left"
    >
      <span
        style={{ fontSize: theme.fontSize, color: theme.foreground }}
        className="font-medium"
      >
        {label}
      </span>
      <span
        style={{
          fontSize: theme.fontSizeSm,
          color: theme.mutedForeground,
          fontFamily: theme.monoFamily,
        }}
        className="truncate w-full"
      >
        {item.command}
      </span>
    </button>
  );
};

/* ------------------------- macOS Traffic Lights ------------------------ */
const MacTrafficLights: React.FC<{
  onAction: (action: 'close' | 'minimize' | 'zoom') => void;
}> = ({ onAction }) => {
  const { t } = useCpui();
  const [hovered, setHovered] = useState(false);

  return (
    <div
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onDoubleClick={(e) => e.stopPropagation()}
      className="flex items-center gap-[7px] pl-1 pr-1.5 shrink-0"
    >
      <CpuiTooltip text={t('title.closeWindow')} align="start">
        <button
          type="button"
          onClick={() => onAction('close')}
          aria-label={t('title.closeWindow')}
          style={{ backgroundColor: '#FF5F57' }}
          className="cpui-desktop-chrome w-3 h-3 rounded-full border-0 p-0 inline-flex items-center justify-center shadow-[inset_0_0_0_0.5px_rgba(0,0,0,0.14)]"
        >
          {hovered && (
            <svg width="6" height="6" viewBox="0 0 6 6">
              <path d="M1 1L5 5M5 1L1 5" stroke="#4D0000" strokeWidth="1.2" strokeLinecap="round" />
            </svg>
          )}
        </button>
      </CpuiTooltip>
      <CpuiTooltip text={t('title.minimize')}>
        <button
          type="button"
          onClick={() => onAction('minimize')}
          aria-label={t('title.minimize')}
          style={{ backgroundColor: '#FEBC2E' }}
          className="cpui-desktop-chrome w-3 h-3 rounded-full border-0 p-0 inline-flex items-center justify-center shadow-[inset_0_0_0_0.5px_rgba(0,0,0,0.14)]"
        >
          {hovered && (
            <svg width="6" height="6" viewBox="0 0 6 6">
              <path d="M1 3H5" stroke="#6B4200" strokeWidth="1.2" strokeLinecap="round" />
            </svg>
          )}
        </button>
      </CpuiTooltip>
      <CpuiTooltip text={t('title.zoom')}>
        <button
          type="button"
          onClick={() => onAction('zoom')}
          aria-label={t('title.zoom')}
          style={{ backgroundColor: '#28C840' }}
          className="cpui-desktop-chrome w-3 h-3 rounded-full border-0 p-0 inline-flex items-center justify-center shadow-[inset_0_0_0_0.5px_rgba(0,0,0,0.14)]"
        >
          {hovered && (
            <svg width="6" height="6" viewBox="0 0 6 6">
              <path d="M1.2 4.8L4.8 1.2M2.5 1.2H4.8V3.5M3.5 4.8H1.2V2.5" stroke="#004D0F" strokeWidth="1.05" strokeLinecap="round" strokeLinejoin="round" fill="none" />
            </svg>
          )}
        </button>
      </CpuiTooltip>
    </div>
  );
};

/* ----------------------- Windows Caption Controls ---------------------- */
const WindowsCaptionControls: React.FC<{
  isMaximized: boolean;
  onMinimize: () => void;
  onMaximize: () => void;
  onClose: () => void;
}> = ({ isMaximized, onMinimize, onMaximize, onClose }) => {
  const { theme, t } = useCpui();
  const [hoverBtn, setHoverBtn] = useState<'min' | 'max' | 'close' | null>(null);

  return (
    <div className="flex items-stretch h-[38px] ml-1.5 -mr-2.5 shrink-0">
      <button
        type="button"
        onClick={onMinimize}
        onMouseEnter={() => setHoverBtn('min')}
        onMouseLeave={() => setHoverBtn(null)}
        aria-label={t('title.minimize')}
        style={{
          width: 42,
          backgroundColor: hoverBtn === 'min' ? theme.muted : 'transparent',
          color: theme.foreground,
          transition: 'background-color 100ms ease',
        }}
        className="cpui-desktop-chrome inline-flex items-center justify-center border-0 outline-none"
      >
        <svg width="10" height="10" viewBox="0 0 10 10">
          <line x1="1" y1="5" x2="9" y2="5" stroke="currentColor" strokeWidth="1" />
        </svg>
      </button>

      <button
        type="button"
        onClick={onMaximize}
        onMouseEnter={() => setHoverBtn('max')}
        onMouseLeave={() => setHoverBtn(null)}
        aria-label={isMaximized ? t('title.restore') : t('title.zoom')}
        style={{
          width: 42,
          backgroundColor: hoverBtn === 'max' ? theme.muted : 'transparent',
          color: theme.foreground,
          transition: 'background-color 100ms ease',
        }}
        className="cpui-desktop-chrome inline-flex items-center justify-center border-0 outline-none"
      >
        {isMaximized ? (
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
            <rect x="1.5" y="3" width="5.5" height="5.5" stroke="currentColor" strokeWidth="1" />
            <path d="M3 3V1.5H8.5V7H7" stroke="currentColor" strokeWidth="1" />
          </svg>
        ) : (
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none">
            <rect x="1.5" y="1.5" width="7" height="7" stroke="currentColor" strokeWidth="1" />
          </svg>
        )}
      </button>

      <button
        type="button"
        onClick={onClose}
        onMouseEnter={() => setHoverBtn('close')}
        onMouseLeave={() => setHoverBtn(null)}
        aria-label={t('common.close')}
        style={{
          width: 44,
          backgroundColor: hoverBtn === 'close' ? '#C42B1C' : 'transparent',
          color: hoverBtn === 'close' ? '#FFFFFF' : theme.foreground,
          transition: 'background-color 100ms ease, color 100ms ease',
        }}
        className="cpui-desktop-chrome inline-flex items-center justify-center border-0 outline-none"
      >
        <svg width="10" height="10" viewBox="0 0 10 10">
          <path d="M1.5 1.5L8.5 8.5M8.5 1.5L1.5 8.5" stroke="currentColor" strokeWidth="1.05" />
        </svg>
      </button>
    </div>
  );
};
