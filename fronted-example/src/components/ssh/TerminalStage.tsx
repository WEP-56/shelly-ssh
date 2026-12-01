import React, { useEffect, useRef, useState } from 'react';
import { RotateCw } from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiSpinner } from '../cpui/CpuiButton';
import type { CursorStyle } from '../../theme/cpuiTheme';
import type { HostProfile, SessionTab, TerminalPane } from '../../data/sshData';

interface TerminalStageProps {
  session: SessionTab | undefined;
  host: HostProfile | undefined;
  terminalFontSize: number;
  cursorStyle: CursorStyle;
  onRunCommand: (paneKey: 'primary' | 'secondary', command: string) => void;
  onClearPane: (paneKey: 'primary' | 'secondary') => void;
  onInterruptPane: (paneKey: 'primary' | 'secondary', draft: string) => void;
  onFocusPane: (paneKey: 'primary' | 'secondary') => void;
  onReconnect: (paneKey: 'primary' | 'secondary') => void;
  onTerminalContextMenu: (
    paneKey: 'primary' | 'secondary',
    e: React.MouseEvent
  ) => void;
  onOpenQuickConnect: () => void;
}

const KNOWN_COMMANDS = [
  'ls',
  'ls -la',
  'pwd',
  'cd',
  'cat',
  'whoami',
  'uname -a',
  'uptime',
  'df -h',
  'docker ps',
  'ss -tlnp',
  'ping',
  'clear',
  'help',
  'exit',
];

export const TerminalStage: React.FC<TerminalStageProps> = ({
  session,
  host,
  terminalFontSize,
  cursorStyle,
  onRunCommand,
  onClearPane,
  onInterruptPane,
  onFocusPane,
  onReconnect,
  onTerminalContextMenu,
  onOpenQuickConnect,
}) => {
  const { theme, t } = useCpui();

  if (!session || !host) {
    return (
      <div
        style={{
          backgroundColor: theme.terminalBg,
          borderRadius: theme.radiusLg,
          boxShadow: theme.terminalShadow,
          color: theme.terminalMuted,
          fontFamily: theme.fontFamily,
        }}
        className="flex-1 h-full flex flex-col items-center justify-center gap-3 p-6"
      >
        <div
          style={{
            fontSize: theme.fontSize + 1,
            color: theme.terminalFg,
          }}
          className="font-medium"
        >
          {t('terminal.noSession')}
        </div>
        <div
          style={{
            fontSize: theme.fontSizeSm,
            color: theme.terminalMuted,
            marginTop: -4,
          }}
        >
          {t('terminal.noSessionDesc')}
        </div>
        <button
          type="button"
          onClick={onOpenQuickConnect}
          style={{
            backgroundColor: theme.terminalSurface,
            color: theme.terminalFg,
            borderRadius: theme.radius,
            fontSize: theme.fontSizeSm + 1,
          }}
          className="cpui-desktop-chrome px-3 py-1.5 border-0 outline-none hover:opacity-90"
        >
          {t('terminal.connectHost')} (⌘K)
        </button>
      </div>
    );
  }

  return (
    <div className="flex-1 h-full min-w-0 flex gap-2">
      <TerminalBox
        pane={session.primary}
        host={host}
        isActive={!session.splitMode || session.activePane === 'primary'}
        showSplitFocus={session.splitMode}
        terminalFontSize={terminalFontSize}
        cursorStyle={cursorStyle}
        onFocus={() => onFocusPane('primary')}
        onRunCommand={(cmd) => onRunCommand('primary', cmd)}
        onClear={() => onClearPane('primary')}
        onInterrupt={(draft) => onInterruptPane('primary', draft)}
        onReconnect={() => onReconnect('primary')}
        onContextMenu={(e) => onTerminalContextMenu('primary', e)}
      />

      {session.splitMode && session.secondary && (
        <TerminalBox
          pane={session.secondary}
          host={host}
          isActive={session.activePane === 'secondary'}
          showSplitFocus={true}
          terminalFontSize={terminalFontSize}
          cursorStyle={cursorStyle}
          onFocus={() => onFocusPane('secondary')}
          onRunCommand={(cmd) => onRunCommand('secondary', cmd)}
          onClear={() => onClearPane('secondary')}
          onInterrupt={(draft) => onInterruptPane('secondary', draft)}
          onReconnect={() => onReconnect('secondary')}
          onContextMenu={(e) => onTerminalContextMenu('secondary', e)}
        />
      )}
    </div>
  );
};

interface TerminalBoxProps {
  pane: TerminalPane;
  host: HostProfile;
  isActive: boolean;
  showSplitFocus: boolean;
  terminalFontSize: number;
  cursorStyle: CursorStyle;
  onFocus: () => void;
  onRunCommand: (command: string) => void;
  onClear: () => void;
  onInterrupt: (draft: string) => void;
  onReconnect: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}

const TerminalBox: React.FC<TerminalBoxProps> = ({
  pane,
  host,
  isActive,
  showSplitFocus,
  terminalFontSize,
  cursorStyle,
  onFocus,
  onRunCommand,
  onClear,
  onInterrupt,
  onReconnect,
  onContextMenu,
}) => {
  const { theme, t } = useCpui();
  const [input, setInput] = useState('');
  const [histIdx, setHistIdx] = useState<number>(-1);
  const [isFocused, setIsFocused] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [pane.entries.length, pane.connectionState]);

  useEffect(() => {
    if (isActive && pane.connectionState === 'connected') {
      inputRef.current?.focus({ preventScroll: true });
    }
  }, [isActive, pane.id, pane.connectionState]);

  const promptPrefix = `${host.username}@${host.alias}:${pane.cwd}`;

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      const cmd = input;
      setInput('');
      setHistIdx(-1);
      onRunCommand(cmd);
      return;
    }

    if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (pane.history.length === 0) return;
      const nextIdx =
        histIdx === -1 ? pane.history.length - 1 : Math.max(0, histIdx - 1);
      setHistIdx(nextIdx);
      setInput(pane.history[nextIdx] ?? '');
      return;
    }

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (histIdx === -1) return;
      if (histIdx >= pane.history.length - 1) {
        setHistIdx(-1);
        setInput('');
      } else {
        const nextIdx = histIdx + 1;
        setHistIdx(nextIdx);
        setInput(pane.history[nextIdx] ?? '');
      }
      return;
    }

    if (e.key === 'Tab') {
      e.preventDefault();
      const trimmed = input.trimStart();
      if (!trimmed) return;
      const match = KNOWN_COMMANDS.find((c) => c.startsWith(trimmed));
      if (match) setInput(match);
      return;
    }

    if (e.ctrlKey && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      onClear();
      return;
    }

    if (e.ctrlKey && e.key.toLowerCase() === 'c') {
      e.preventDefault();
      const draft = input;
      setInput('');
      setHistIdx(-1);
      onInterrupt(draft);
    }
  };

  return (
    <div
      onClick={() => {
        onFocus();
        if (window.getSelection()?.toString()) return;
        inputRef.current?.focus();
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        onFocus();
        onContextMenu(e);
      }}
      style={{
        backgroundColor: theme.terminalBg,
        borderRadius: theme.radiusLg,
        boxShadow: theme.terminalShadow,
        opacity: showSplitFocus && !isActive ? 0.84 : 1,
        transition: 'opacity 140ms ease, background-color 160ms ease',
      }}
      className="relative flex-1 h-full min-w-0 flex flex-col overflow-hidden"
    >
      {/* Whisper-quiet top-right session chip (zero heavy header bar) */}
      <div className="absolute top-2.5 right-3 z-10 flex items-center gap-1.5 pointer-events-auto">
        {pane.connectionState === 'connecting' ? (
          <span
            style={{
              backgroundColor: theme.terminalSurface,
              color: theme.terminalMuted,
              fontSize: theme.fontSizeSm - 0.5,
              borderRadius: 9999,
              fontFamily: theme.monoFamily,
            }}
            className="cpui-desktop-chrome inline-flex items-center gap-1.5 px-2 py-0.5"
          >
            <CpuiSpinner size={10} color={theme.terminalMuted} />
            <span>{t('terminal.handshake')}</span>
          </span>
        ) : pane.connectionState === 'disconnected' ? (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onReconnect();
            }}
            style={{
              backgroundColor: theme.terminalSurface,
              color: theme.terminalFg,
              fontSize: theme.fontSizeSm - 0.5,
              borderRadius: 9999,
              fontFamily: theme.fontFamily,
            }}
            className="cpui-desktop-chrome inline-flex items-center gap-1 px-2.5 py-0.5 border-0 outline-none hover:opacity-85"
          >
            <RotateCw size={10} strokeWidth={2} />
            <span>{t('terminal.reconnect')}</span>
          </button>
        ) : (
          <span
            style={{
              backgroundColor: theme.terminalSurface,
              color: theme.terminalMuted,
              fontSize: theme.fontSizeSm - 0.5,
              borderRadius: 9999,
              fontFamily: theme.monoFamily,
            }}
            className="cpui-desktop-chrome inline-flex items-center gap-1.5 px-2 py-0.5 opacity-60 hover:opacity-100 transition-opacity"
          >
            <span
              style={{
                width: 4.5,
                height: 4.5,
                borderRadius: 9999,
                backgroundColor: theme.success,
              }}
            />
            <span>{host.latencyMs}ms</span>
          </span>
        )}
      </div>

      {/* Scrollable terminal canvas */}
      <div
        ref={scrollRef}
        style={{
          fontFamily: theme.monoFamily,
          fontSize: terminalFontSize,
          lineHeight: 1.56,
          color: theme.terminalFg,
        }}
        className={`cpui-selectable flex-1 overflow-y-auto px-4 pt-3.5 pb-4 cpui-scroll ${
          theme.terminalIsDark ? 'cpui-scroll-dark' : ''
        }`}
      >
        <div className="flex flex-col gap-0.5">
          {pane.entries.map((entry) => {
            if (entry.kind === 'command') {
              return (
                <div key={entry.id} className="whitespace-pre-wrap break-all">
                  <span style={{ color: theme.terminalMuted }}>
                    {entry.prompt}{' '}
                  </span>
                  <span style={{ color: theme.terminalDim }} className="mr-1.5">
                    ❯
                  </span>
                  <span style={{ color: theme.terminalPrompt }} className="font-medium">
                    {entry.text}
                  </span>
                </div>
              );
            }

            if (entry.kind === 'dim') {
              return (
                <div
                  key={entry.id}
                  style={{ color: theme.terminalMuted }}
                  className="whitespace-pre-wrap break-words"
                >
                  {entry.text}
                </div>
              );
            }

            if (entry.kind === 'error') {
              return (
                <div
                  key={entry.id}
                  style={{
                    color: theme.terminalIsDark ? '#E87C7C' : theme.danger,
                  }}
                  className="whitespace-pre-wrap break-words"
                >
                  {entry.text}
                </div>
              );
            }

            return (
              <div
                key={entry.id}
                style={{ color: theme.terminalFg, opacity: 0.92 }}
                className="whitespace-pre-wrap break-words"
              >
                {entry.text}
              </div>
            );
          })}
        </div>

        {/* Active interactive prompt line */}
        {pane.connectionState === 'connected' && (
          <div className="relative flex items-baseline mt-0.5 whitespace-pre-wrap break-all">
            <span style={{ color: theme.terminalMuted }}>{promptPrefix} </span>
            <span style={{ color: theme.terminalDim }} className="mr-1.5">
              ❯
            </span>

            <span className="relative inline-flex items-center flex-1 min-w-[20px]">
              {/* Rendered command text + native block/bar/underline caret */}
              <span style={{ color: theme.terminalPrompt }} className="font-medium">
                {input}
              </span>
              <TerminalCaret
                style={cursorStyle}
                active={isFocused && isActive}
                fontSize={terminalFontSize}
                color={theme.terminalPrompt}
                bgColor={theme.terminalBg}
              />

              {/* Transparent real input layered seamlessly over prompt */}
              <input
                ref={inputRef}
                type="text"
                value={input}
                onChange={(e) => setInput(e.target.value)}
                onKeyDown={handleKeyDown}
                onFocus={() => setIsFocused(true)}
                onBlur={() => setIsFocused(false)}
                spellCheck={false}
                autoComplete="off"
                autoCapitalize="off"
                aria-label="SSH Terminal Input"
                style={{
                  fontFamily: theme.monoFamily,
                  fontSize: terminalFontSize,
                  caretColor: 'transparent',
                }}
                className="absolute inset-0 w-full h-full opacity-0 border-0 outline-none bg-transparent cursor-text"
              />
            </span>
          </div>
        )}
      </div>
    </div>
  );
};

const TerminalCaret: React.FC<{
  style: CursorStyle;
  active: boolean;
  fontSize: number;
  color: string;
  bgColor: string;
}> = ({ style, active, fontSize, color }) => {
  const h = Math.round(fontSize * 1.25);
  const w = Math.max(7, Math.round(fontSize * 0.56));

  if (!active) {
    return (
      <span
        aria-hidden="true"
        style={{
          width: style === 'bar' ? 1.5 : w,
          height: style === 'underline' ? 1.5 : h,
          border: style === 'block' ? `1px solid ${color}` : undefined,
          backgroundColor: style === 'block' ? 'transparent' : color,
          opacity: 0.4,
          marginLeft: 1,
        }}
        className="inline-block align-middle"
      />
    );
  }

  if (style === 'bar') {
    return (
      <span
        aria-hidden="true"
        style={{
          width: 2,
          height: h,
          backgroundColor: color,
          marginLeft: 1,
        }}
        className="inline-block align-middle animate-cpui-caret"
      />
    );
  }

  if (style === 'underline') {
    return (
      <span
        aria-hidden="true"
        style={{
          width: w,
          height: 2,
          backgroundColor: color,
          marginLeft: 1,
          marginTop: h - 4,
        }}
        className="inline-block align-baseline animate-cpui-caret"
      />
    );
  }

  return (
    <span
      aria-hidden="true"
      style={{
        width: w,
        height: h,
        backgroundColor: color,
        borderRadius: 1.5,
        marginLeft: 1,
      }}
      className="inline-block align-middle animate-cpui-caret"
    />
  );
};
