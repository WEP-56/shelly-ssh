import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Columns2,
  Copy,
  Edit3,
  Eraser,
  RotateCw,
  Terminal,
  Trash2,
} from 'lucide-react';
import {
  buildCpuiTheme,
  type AppearanceMode,
  type CursorStyle,
  type PlatformOS,
  type TerminalTone,
} from './theme/cpuiTheme';
import { CpuiProvider, useCpui } from './components/cpui/CpuiContext';
import { CpuiTabs } from './components/cpui/CpuiControls';
import {
  CpuiAlertDialog,
  CpuiContextMenu,
  CpuiToastContainer,
  type ContextMenuItem,
} from './components/cpui/CpuiOverlays';
import { NativeTitlebar } from './components/ssh/NativeTitlebar';
import { HostRail } from './components/ssh/HostRail';
import { TerminalStage } from './components/ssh/TerminalStage';
import { SftpBox } from './components/ssh/SftpBox';
import { RemoteEditorArea } from './components/ssh/RemoteEditorArea';
import { ResizableBottomTerminal } from './components/ssh/ResizableBottomTerminal';
import {
  CommandPaletteModal,
  HostEditorDialog,
  PreferencesDialog,
} from './components/ssh/SshModals';
import {
  INITIAL_HOSTS,
  INITIAL_SNIPPETS,
  createInitialSession,
  executeVirtualCommand,
  findRemoteFile,
  getHostFiles,
  inferLanguage,
  type EditorDocument,
  type HostProfile,
  type RemoteFile,
  type SessionTab,
  type TerminalPane,
} from './data/sshData';
import { detectLocale, type Locale } from './i18n';

export function App() {
  const [os, setOs] = useState<PlatformOS>(() => {
    if (typeof navigator !== 'undefined' && /Win/i.test(navigator.platform)) {
      return 'windows';
    }
    return 'macos';
  });
  const [appearance, setAppearance] = useState<AppearanceMode>('paper');
  const [terminalTone, setTerminalTone] = useState<TerminalTone>('ink');
  const [compact, setCompact] = useState<boolean>(true);
  const [terminalFontSize, setTerminalFontSize] = useState<number>(13);
  const [cursorStyle, setCursorStyle] = useState<CursorStyle>('block');
  const [locale, setLocale] = useState<Locale>(() => {
    try {
      const saved = window.localStorage.getItem('sumi.locale');
      if (saved === 'zh-CN' || saved === 'en') return saved;
    } catch {
      // Storage unavailable: follow the system.
    }
    return detectLocale();
  });

  useEffect(() => {
    document.documentElement.lang = locale;
    try {
      window.localStorage.setItem('sumi.locale', locale);
    } catch {
      // Persisting the preference is optional.
    }
  }, [locale]);

  const theme = useMemo(
    () =>
      buildCpuiTheme({
        os,
        appearance,
        terminalTone,
        compact,
        terminalFontSize,
      }),
    [os, appearance, terminalTone, compact, terminalFontSize]
  );

  return (
    <CpuiProvider theme={theme} locale={locale}>
      <SumiDesktopWorkspace
        os={os}
        onChangeOs={setOs}
        appearance={appearance}
        onChangeAppearance={setAppearance}
        terminalTone={terminalTone}
        onChangeTerminalTone={setTerminalTone}
        compact={compact}
        onChangeCompact={setCompact}
        terminalFontSize={terminalFontSize}
        onChangeTerminalFontSize={setTerminalFontSize}
        cursorStyle={cursorStyle}
        onChangeCursorStyle={setCursorStyle}
        locale={locale}
        onChangeLocale={setLocale}
      />
    </CpuiProvider>
  );
}

interface WorkspaceProps {
  os: PlatformOS;
  onChangeOs: (os: PlatformOS) => void;
  appearance: AppearanceMode;
  onChangeAppearance: (a: AppearanceMode) => void;
  terminalTone: TerminalTone;
  onChangeTerminalTone: (t: TerminalTone) => void;
  compact: boolean;
  onChangeCompact: (c: boolean) => void;
  terminalFontSize: number;
  onChangeTerminalFontSize: (s: number) => void;
  cursorStyle: CursorStyle;
  onChangeCursorStyle: (c: CursorStyle) => void;
  locale: Locale;
  onChangeLocale: (l: Locale) => void;
}

const SumiDesktopWorkspace: React.FC<WorkspaceProps> = ({
  os,
  onChangeOs,
  appearance,
  onChangeAppearance,
  terminalTone,
  onChangeTerminalTone,
  compact,
  onChangeCompact,
  terminalFontSize,
  onChangeTerminalFontSize,
  cursorStyle,
  onChangeCursorStyle,
  locale,
  onChangeLocale,
}) => {
  const { theme, t, pushToast } = useCpui();

  const [hosts, setHosts] = useState<HostProfile[]>(INITIAL_HOSTS);
  const [sessions, setSessions] = useState<SessionTab[]>(() => [
    createInitialSession(INITIAL_HOSTS[0]),
    createInitialSession(INITIAL_HOSTS[3]),
  ]);
  const [activeSessionId, setActiveSessionId] = useState<string>(
    () => sessions[0]?.id ?? ''
  );

  // Layout mode: Classic SSH vs Remote IDE
  const [ideMode, setIdeMode] = useState<boolean>(false);
  const [bottomTerminalHeight, setBottomTerminalHeight] = useState<number>(190);

  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [sftpOpen, setSftpOpen] = useState(true);
  const [isMaximized, setIsMaximized] = useState(false);
  const [isMinimized, setIsMinimized] = useState(false);

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [editorState, setEditorState] = useState<{
    open: boolean;
    host: HostProfile | null;
  }>({ open: false, host: null });
  const [deleteTarget, setDeleteTarget] = useState<HostProfile | null>(null);

  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    items: ContextMenuItem[];
  } | null>(null);

  const activeSession = useMemo(
    () => sessions.find((s) => s.id === activeSessionId) ?? sessions[0],
    [sessions, activeSessionId]
  );

  const activeHost = useMemo(
    () => hosts.find((h) => h.id === activeSession?.hostId),
    [hosts, activeSession]
  );

  // Initial documents for Remote IDE mode
  const [documents, setDocuments] = useState<EditorDocument[]>(() => {
    const hostFiles = getHostFiles(INITIAL_HOSTS[0].id);
    const found1 = findRemoteFile(hostFiles, 'f-compose');
    const found2 = findRemoteFile(hostFiles, 'f-deploy');
    const docs: EditorDocument[] = [];
    if (found1 && found1.file.content) {
      docs.push({
        id: 'doc-compose',
        fileId: found1.file.id,
        name: found1.file.name,
        path: found1.fullPath,
        content: found1.file.content,
        isModified: false,
        language: inferLanguage(found1.file.name),
      });
    }
    if (found2 && found2.file.content) {
      docs.push({
        id: 'doc-deploy',
        fileId: found2.file.id,
        name: found2.file.name,
        path: found2.fullPath,
        content: found2.file.content,
        isModified: false,
        language: inferLanguage(found2.file.name),
      });
    }
    return docs;
  });

  const [activeDocId, setActiveDocId] = useState<string>('doc-compose');

  /* --------------------- Document & IDE Actions --------------------- */
  const handleOpenFile = useCallback(
    (file: RemoteFile) => {
      if (file.type === 'dir') return;
      const existing = documents.find((d) => d.fileId === file.id);
      if (existing) {
        setActiveDocId(existing.id);
        return;
      }

      const hostFiles = getHostFiles(activeHost?.id ?? 'h-tokyo');
      const found = findRemoteFile(hostFiles, file.id);
      const newDoc: EditorDocument = {
        id: `doc-${file.id}-${Date.now()}`,
        fileId: file.id,
        name: file.name,
        path: found?.fullPath ?? file.name,
        content: file.content ?? `# ${file.name}\n`,
        isModified: false,
        language: inferLanguage(file.name),
      };

      setDocuments((prev) => [...prev, newDoc]);
      setActiveDocId(newDoc.id);
    },
    [documents, activeHost]
  );

  const handleSaveDoc = useCallback(
    (docId: string) => {
      setDocuments((prev) =>
        prev.map((d) => (d.id === docId ? { ...d, isModified: false } : d))
      );
      const doc = documents.find((d) => d.id === docId);
      if (doc) {
        pushToast(
          t('toast.savedFile', {
            file: doc.name,
            host: activeHost?.alias ?? t('common.remote'),
          }),
          'success'
        );
      }
    },
    [documents, activeHost, pushToast, t]
  );

  const handleEnterIdeMode = useCallback(() => {
    setIdeMode(true);
    pushToast(t('toast.switchedIde'), 'neutral');
  }, [pushToast, t]);

  const handleExitIdeMode = useCallback(() => {
    setIdeMode(false);
    pushToast(t('toast.switchedClassic'), 'neutral');
  }, [pushToast, t]);

  /* --------------------- Session & SSH Actions --------------------- */
  const openHostSession = useCallback(
    (host: HostProfile, forceNewTab = false) => {
      if (!forceNewTab) {
        const existing = sessions.find((s) => s.hostId === host.id);
        if (existing) {
          setActiveSessionId(existing.id);
          return;
        }
      }

      const fresh = createInitialSession(host);
      fresh.primary = {
        id: `pane-${Date.now()}`,
        cwd: host.osLabel.startsWith('macOS') ? '~/Projects' : '/srv',
        connectionState: 'connecting',
        history: [],
        entries: [
          {
            id: `handshake-${Date.now()}`,
            kind: 'dim',
            text: `ssh ${host.username}@${host.hostname} -p ${host.port} (${host.authMethod})`,
          },
        ],
      };

      setSessions((prev) => [...prev, fresh]);
      setActiveSessionId(fresh.id);

      window.setTimeout(() => {
        setSessions((prev) =>
          prev.map((s) =>
            s.id === fresh.id
              ? {
                  ...s,
                  primary: {
                    ...s.primary,
                    connectionState: 'connected',
                    entries: [
                      ...s.primary.entries,
                      {
                        id: `ready-${Date.now()}`,
                        kind: 'dim',
                        text: `Authenticated · ${host.osLabel} (${host.latencyMs}ms)`,
                      },
                    ],
                  },
                }
              : s
          )
        );
      }, 360);
    },
    [sessions]
  );

  const handleQuickAdHoc = useCallback(
    (target: string) => {
      const [userPart, hostPart] = target.includes('@')
        ? target.split('@', 2)
        : ['root', target];
      const cleanHost = (hostPart || '10.0.0.1').trim();
      const cleanUser = (userPart || 'root').trim();
      const alias = cleanHost.split('.')[0] || cleanHost;

      const tempHost: HostProfile = {
        id: `adhoc-${Date.now()}`,
        alias,
        group: 'Quick',
        hostname: cleanHost,
        port: 22,
        username: cleanUser,
        authMethod: 'ed25519',
        latencyMs: 19,
        osLabel: 'Linux x86_64',
        status: 'connected',
      };

      setHosts((prev) => [...prev, tempHost]);
      openHostSession(tempHost, true);
    },
    [openHostSession]
  );

  const closeSession = useCallback(
    (id: string) => {
      setSessions((prev) => {
        if (prev.length <= 1) return prev;
        const idx = prev.findIndex((s) => s.id === id);
        const next = prev.filter((s) => s.id !== id);
        if (id === activeSessionId) {
          const fallback = next[Math.max(0, idx - 1)] ?? next[0];
          if (fallback) setActiveSessionId(fallback.id);
        }
        return next;
      });
    },
    [activeSessionId]
  );

  const toggleSplit = useCallback(() => {
    if (!activeSession || !activeHost) return;
    setSessions((prev) =>
      prev.map((s) => {
        if (s.id !== activeSession.id) return s;
        if (s.splitMode) {
          return { ...s, splitMode: false, activePane: 'primary' };
        }
        const secondaryPane: TerminalPane = s.secondary ?? {
          id: `pane-2-${Date.now()}`,
          cwd: s.primary.cwd,
          connectionState: 'connected',
          history: [],
          entries: [
            {
              id: `split-${Date.now()}`,
              kind: 'dim',
              text: `Split shell · ${activeHost.username}@${activeHost.alias}`,
            },
          ],
        };
        return {
          ...s,
          splitMode: true,
          activePane: 'secondary',
          secondary: secondaryPane,
        };
      })
    );
  }, [activeSession, activeHost]);

  const runCommandInPane = useCallback(
    (paneKey: 'primary' | 'secondary', rawCommand: string) => {
      if (!activeSession || !activeHost) return;
      setSessions((prev) =>
        prev.map((s) => {
          if (s.id !== activeSession.id) return s;
          const targetPane = paneKey === 'primary' ? s.primary : s.secondary;
          if (!targetPane) return s;

          const prompt = `${activeHost.username}@${activeHost.alias}:${targetPane.cwd}`;
          const result = executeVirtualCommand(rawCommand, activeHost, targetPane);

          const cmdEntry = {
            id: `cmd-${Date.now()}-${Math.random()}`,
            kind: 'command' as const,
            prompt,
            text: rawCommand,
          };

          const updatedPane: TerminalPane = {
            ...targetPane,
            cwd: result.nextCwd,
            connectionState: result.disconnect
              ? 'disconnected'
              : targetPane.connectionState,
            history:
              rawCommand.trim() &&
              targetPane.history[targetPane.history.length - 1] !== rawCommand.trim()
                ? [...targetPane.history, rawCommand.trim()]
                : targetPane.history,
            entries: result.clear
              ? []
              : [...targetPane.entries, cmdEntry, ...result.output],
          };

          return paneKey === 'primary'
            ? { ...s, primary: updatedPane }
            : { ...s, secondary: updatedPane };
        })
      );
    },
    [activeSession, activeHost]
  );

  const clearPane = useCallback(
    (paneKey: 'primary' | 'secondary') => {
      if (!activeSession) return;
      setSessions((prev) =>
        prev.map((s) => {
          if (s.id !== activeSession.id) return s;
          const pane = paneKey === 'primary' ? s.primary : s.secondary;
          if (!pane) return s;
          const updated = { ...pane, entries: [] };
          return paneKey === 'primary'
            ? { ...s, primary: updated }
            : { ...s, secondary: updated };
        })
      );
    },
    [activeSession]
  );

  const interruptPane = useCallback(
    (paneKey: 'primary' | 'secondary', draft: string) => {
      if (!activeSession || !activeHost) return;
      setSessions((prev) =>
        prev.map((s) => {
          if (s.id !== activeSession.id) return s;
          const pane = paneKey === 'primary' ? s.primary : s.secondary;
          if (!pane) return s;
          const prompt = `${activeHost.username}@${activeHost.alias}:${pane.cwd}`;
          const updated: TerminalPane = {
            ...pane,
            entries: [
              ...pane.entries,
              {
                id: `int-${Date.now()}`,
                kind: 'command',
                prompt,
                text: `${draft}^C`,
              },
            ],
          };
          return paneKey === 'primary'
            ? { ...s, primary: updated }
            : { ...s, secondary: updated };
        })
      );
    },
    [activeSession, activeHost]
  );

  const reconnectPane = useCallback(
    (paneKey: 'primary' | 'secondary') => {
      if (!activeSession || !activeHost) return;
      const sessId = activeSession.id;
      setSessions((prev) =>
        prev.map((s) => {
          if (s.id !== sessId) return s;
          const pane = paneKey === 'primary' ? s.primary : s.secondary;
          if (!pane) return s;
          const updated: TerminalPane = {
            ...pane,
            connectionState: 'connecting',
            entries: [
              ...pane.entries,
              {
                id: `reconn-${Date.now()}`,
                kind: 'dim',
                text: `Reconnecting to ${activeHost.hostname}…`,
              },
            ],
          };
          return paneKey === 'primary'
            ? { ...s, primary: updated }
            : { ...s, secondary: updated };
        })
      );

      window.setTimeout(() => {
        setSessions((prev) =>
          prev.map((s) => {
            if (s.id !== sessId) return s;
            const pane = paneKey === 'primary' ? s.primary : s.secondary;
            if (!pane) return s;
            const updated: TerminalPane = {
              ...pane,
              connectionState: 'connected',
              entries: [
                ...pane.entries,
                {
                  id: `reconn-ok-${Date.now()}`,
                  kind: 'dim',
                  text: `Connected (${activeHost.latencyMs}ms)`,
                },
              ],
            };
            return paneKey === 'primary'
              ? { ...s, primary: updated }
              : { ...s, secondary: updated };
          })
        );
      }, 360);
    },
    [activeSession, activeHost]
  );

  const handleRunFileInTerminal = useCallback(
    (doc: EditorDocument) => {
      if (!activeSession || !activeHost) return;
      const cmd = doc.name.endsWith('.sh') ? `./${doc.name}` : `cat ${doc.name}`;
      runCommandInPane(activeSession.activePane ?? 'primary', cmd);
      pushToast(t('toast.running', { file: doc.name }));
    },
    [activeSession, activeHost, runCommandInPane, pushToast, t]
  );

  /* ---------------------- Global Shortcuts ---------------------- */
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;
      const k = e.key.toLowerCase();

      if (k === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (e.key === '\\') {
        e.preventDefault();
        setSidebarOpen((v) => !v);
      } else if (k === 'd') {
        e.preventDefault();
        toggleSplit();
      } else if (k === 'e') {
        e.preventDefault();
        setSftpOpen((v) => !v);
      } else if (k === 'i') {
        e.preventDefault();
        setIdeMode((v) => !v);
      } else if (e.key === ',') {
        e.preventDefault();
        setSettingsOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [toggleSplit]);

  /* ---------------------- Host CRUD Handlers ---------------------- */
  const handleSaveHost = (
    payload: Omit<HostProfile, 'id' | 'status' | 'latencyMs' | 'osLabel'> & {
      id?: string;
    }
  ) => {
    if (payload.id) {
      setHosts((prev) =>
        prev.map((h) => (h.id === payload.id ? { ...h, ...payload } : h))
      );
      setSessions((prev) =>
        prev.map((s) =>
          s.hostId === payload.id ? { ...s, title: payload.alias } : s
        )
      );
      pushToast(t('toast.updated', { alias: payload.alias }), 'success');
    } else {
      const newHost: HostProfile = {
        ...payload,
        id: `h-${Date.now()}`,
        status: 'online',
        latencyMs: 22,
        osLabel: 'Linux x86_64',
      };
      setHosts((prev) => [...prev, newHost]);
      openHostSession(newHost, true);
      pushToast(t('toast.added', { alias: newHost.alias }), 'success');
    }
  };

  const handleDuplicateHost = (host: HostProfile) => {
    const copy: HostProfile = {
      ...host,
      id: `h-${Date.now()}`,
      alias: `${host.alias}-copy`,
      status: 'online',
    };
    setHosts((prev) => [...prev, copy]);
    pushToast(t('toast.duplicated', { alias: host.alias }));
  };

  const handleConfirmDelete = () => {
    if (!deleteTarget) return;
    const targetId = deleteTarget.id;
    const alias = deleteTarget.alias;
    setHosts((prev) => prev.filter((h) => h.id !== targetId));
    setDeleteTarget(null);
    pushToast(t('toast.removed', { alias }));
  };

  /* --------------------- Window-Scoped Menus ---------------------- */
  const openHostContextMenu = (host: HostProfile, e: React.MouseEvent) => {
    const rect = e.currentTarget
      .closest('[data-sumi-window]')
      ?.getBoundingClientRect();
    if (!rect) return;
    setContextMenu({
      x: Math.min(e.clientX - rect.left, rect.width - 175),
      y: Math.min(e.clientY - rect.top, rect.height - 150),
      items: [
        {
          id: 'open',
          label: t('menu.newTab'),
          icon: <Terminal size={13} strokeWidth={1.7} />,
          onSelect: () => openHostSession(host, true),
        },
        {
          id: 'edit',
          label: t('menu.editHost'),
          icon: <Edit3 size={13} strokeWidth={1.7} />,
          onSelect: () => setEditorState({ open: true, host }),
        },
        {
          id: 'dup',
          label: t('menu.duplicate'),
          icon: <Copy size={13} strokeWidth={1.7} />,
          onSelect: () => handleDuplicateHost(host),
        },
        {
          id: 'del',
          label: t('menu.remove'),
          icon: <Trash2 size={13} strokeWidth={1.7} />,
          danger: true,
          separatorBefore: true,
          onSelect: () => setDeleteTarget(host),
        },
      ],
    });
  };

  const openTerminalContextMenu = (
    paneKey: 'primary' | 'secondary',
    e: React.MouseEvent
  ) => {
    const rect = e.currentTarget
      .closest('[data-sumi-window]')
      ?.getBoundingClientRect();
    if (!rect) return;
    const selectedText = window.getSelection()?.toString() ?? '';

    setContextMenu({
      x: Math.min(e.clientX - rect.left, rect.width - 175),
      y: Math.min(e.clientY - rect.top, rect.height - 150),
      items: [
        {
          id: 'copy',
          label: selectedText ? t('menu.copySelection') : t('menu.copyHost'),
          icon: <Copy size={13} strokeWidth={1.7} />,
          onSelect: () => {
            const text = selectedText || activeHost?.hostname || '';
            navigator.clipboard?.writeText(text).catch(() => {});
            pushToast(t('toast.copied'));
          },
        },
        {
          id: 'split',
          label: activeSession?.splitMode ? t('menu.closeSplit') : t('menu.split'),
          icon: <Columns2 size={13} strokeWidth={1.7} />,
          shortcut: os === 'macos' ? '⌘D' : 'Ctrl+D',
          onSelect: toggleSplit,
        },
        {
          id: 'clear',
          label: t('menu.clearBuffer'),
          icon: <Eraser size={13} strokeWidth={1.7} />,
          shortcut: 'Ctrl+L',
          onSelect: () => clearPane(paneKey),
        },
        {
          id: 'reconnect',
          label: t('menu.reconnect'),
          icon: <RotateCw size={13} strokeWidth={1.7} />,
          separatorBefore: true,
          onSelect: () => reconnectPane(paneKey),
        },
      ],
    });
  };

  const activeSessionHostIds = useMemo(
    () => sessions.map((s) => s.hostId),
    [sessions]
  );

  return (
    <div
      style={{
        backgroundColor: theme.deskBg,
        fontFamily: theme.fontFamily,
        transition: 'background-color 180ms ease',
      }}
      className="w-full h-full flex flex-col items-center justify-center overflow-hidden"
    >
      {/* Minimized State Pill */}
      {isMinimized ? (
        <button
          type="button"
          onClick={() => setIsMinimized(false)}
          style={{
            backgroundColor: theme.surface,
            color: theme.foreground,
            borderRadius: theme.radiusLg,
            boxShadow: theme.shadowLg,
            fontSize: theme.fontSize,
          }}
          className="cpui-desktop-chrome px-4 py-2.5 flex items-center gap-2.5 border-0 outline-none animate-cpui-dialog"
        >
          <span
            style={{
              width: 8,
              height: 8,
              borderRadius: 9999,
              backgroundColor: theme.success,
            }}
          />
          <span className="font-medium">Sumi — {activeSession?.title ?? 'SSH'}</span>
          <span style={{ color: theme.mutedForeground, fontSize: theme.fontSizeSm }}>
            {t('minimized.restore')}
          </span>
        </button>
      ) : (
        /* ================= Native Desktop Window Frame ================= */
        <div
          data-sumi-window
          style={{
            width: isMaximized
              ? '100%'
              : ideMode
              ? 'min(1080px, calc(100vw - 32px))'
              : 'min(900px, calc(100vw - 32px))',
            height: isMaximized
              ? '100%'
              : ideMode
              ? 'min(680px, calc(100vh - 56px))'
              : 'min(580px, calc(100vh - 76px))',
            backgroundColor: theme.background,
            borderRadius: isMaximized ? 0 : os === 'macos' ? 12 : 8,
            boxShadow: isMaximized ? 'none' : theme.windowShadow,
            transition:
              'width 220ms cubic-bezier(0.22, 1, 0.36, 1), height 220ms cubic-bezier(0.22, 1, 0.36, 1), border-radius 180ms ease, background-color 160ms ease',
          }}
          className="relative flex flex-col overflow-hidden shrink-0"
        >
          {/* Native OS Titlebar with Integrated CPUI Tabs */}
          <NativeTitlebar
            sessions={sessions}
            activeSessionId={activeSession?.id ?? ''}
            sidebarOpen={sidebarOpen}
            sftpOpen={sftpOpen}
            splitActive={!!activeSession?.splitMode}
            snippets={INITIAL_SNIPPETS}
            isMaximized={isMaximized}
            ideMode={ideMode}
            onSelectSession={setActiveSessionId}
            onCloseSession={closeSession}
            onToggleSidebar={() => setSidebarOpen((v) => !v)}
            onToggleSplit={toggleSplit}
            onToggleSftp={() => setSftpOpen((v) => !v)}
            onToggleIdeMode={() => setIdeMode((v) => !v)}
            onOpenCommandPalette={() => setPaletteOpen(true)}
            onOpenSettings={() => setSettingsOpen(true)}
            onRunSnippet={(cmd) =>
              runCommandInPane(activeSession?.activePane ?? 'primary', cmd)
            }
            onToggleMaximize={() => setIsMaximized((v) => !v)}
            onTrafficAction={(action) => {
              if (action === 'minimize') setIsMinimized(true);
              if (action === 'zoom') setIsMaximized((v) => !v);
              if (action === 'close') {
                pushToast(t('toast.previewMode'));
              }
            }}
          />

          {/* Main Boxed Workspace (ZERO line dividers, pure color blocks & shadows) */}
          <main className="flex-1 min-h-0 flex gap-2 px-2 pb-2 pt-0.5 overflow-hidden">
            {/* Column 1: Original Host/Device Rail Unchanged ("原左侧设备栏不变") */}
            {sidebarOpen && (
              <HostRail
                hosts={hosts}
                selectedHostId={activeSession?.hostId ?? ''}
                activeSessionHostIds={activeSessionHostIds}
                onConnectHost={openHostSession}
                onNewHost={() => setEditorState({ open: true, host: null })}
                onHostContextMenu={openHostContextMenu}
              />
            )}

            {/* Morphing Window Layout: IDE Mode vs Classic SSH Mode */}
            {ideMode ? (
              <>
                {/* Column 2: File Tree Placed on the Left ("右侧栏文件树置入左侧") */}
                <SftpBox
                  host={activeHost}
                  isIdeMode={true}
                  selectedFileId={documents.find((d) => d.id === activeDocId)?.fileId}
                  onOpenInTerminal={(cmd) =>
                    runCommandInPane(activeSession?.activePane ?? 'primary', cmd)
                  }
                  onExitIdeMode={handleExitIdeMode}
                  onOpenFile={handleOpenFile}
                />

                {/* Right Area: Display & Editor Area on Top ("右侧变为显示区") + Resizable Terminal on Bottom ("底部变为终端，可伸缩") */}
                <div className="flex-1 min-w-0 flex flex-col gap-2 h-full overflow-hidden">
                  <RemoteEditorArea
                    documents={documents}
                    activeDocId={activeDocId}
                    host={activeHost}
                    onSelectDoc={setActiveDocId}
                    onCloseDoc={(id) => {
                      setDocuments((prev) => {
                        if (prev.length <= 1) return prev;
                        const next = prev.filter((d) => d.id !== id);
                        if (id === activeDocId) {
                          setActiveDocId(next[0]?.id ?? '');
                        }
                        return next;
                      });
                    }}
                    onChangeContent={(id, content) => {
                      setDocuments((prev) =>
                        prev.map((d) =>
                          d.id === id ? { ...d, content, isModified: true } : d
                        )
                      );
                    }}
                    onSaveDoc={handleSaveDoc}
                    onRunFileInTerminal={handleRunFileInTerminal}
                  />

                  <ResizableBottomTerminal
                    height={bottomTerminalHeight}
                    onHeightChange={setBottomTerminalHeight}
                    session={activeSession}
                    host={activeHost}
                    terminalFontSize={terminalFontSize}
                    cursorStyle={cursorStyle}
                    onRunCommand={runCommandInPane}
                    onClearPane={clearPane}
                    onInterruptPane={interruptPane}
                    onFocusPane={(paneKey) => {
                      if (!activeSession) return;
                      setSessions((prev) =>
                        prev.map((s) =>
                          s.id === activeSession.id
                            ? { ...s, activePane: paneKey }
                            : s
                        )
                      );
                    }}
                    onReconnect={reconnectPane}
                    onToggleSplit={toggleSplit}
                    onTerminalContextMenu={openTerminalContextMenu}
                    onOpenQuickConnect={() => setPaletteOpen(true)}
                  />
                </div>
              </>
            ) : (
              /* Classic SSH View: Full Terminal Stage + Optional Right SFTP Box */
              <>
                <TerminalStage
                  session={activeSession}
                  host={activeHost}
                  terminalFontSize={terminalFontSize}
                  cursorStyle={cursorStyle}
                  onRunCommand={runCommandInPane}
                  onClearPane={clearPane}
                  onInterruptPane={interruptPane}
                  onFocusPane={(paneKey) => {
                    if (!activeSession) return;
                    setSessions((prev) =>
                      prev.map((s) =>
                        s.id === activeSession.id ? { ...s, activePane: paneKey } : s
                      )
                    );
                  }}
                  onReconnect={reconnectPane}
                  onTerminalContextMenu={openTerminalContextMenu}
                  onOpenQuickConnect={() => setPaletteOpen(true)}
                />

                {sftpOpen && (
                  <SftpBox
                    host={activeHost}
                    isIdeMode={false}
                    onClose={() => setSftpOpen(false)}
                    onEnterIdeMode={handleEnterIdeMode}
                    onOpenInTerminal={(cmd) =>
                      runCommandInPane(activeSession?.activePane ?? 'primary', cmd)
                    }
                    onOpenFile={(file) => {
                      handleOpenFile(file);
                      setIdeMode(true);
                    }}
                  />
                )}
              </>
            )}
          </main>

          {/* Window-Scoped CPUI Modals, Menus & Toasts */}
          <CommandPaletteModal
            open={paletteOpen}
            hosts={hosts}
            onClose={() => setPaletteOpen(false)}
            onConnectHost={(h) => openHostSession(h, false)}
            onQuickAdHoc={handleQuickAdHoc}
            onNewHost={() => setEditorState({ open: true, host: null })}
            onToggleSplit={toggleSplit}
            onToggleSftp={() => setSftpOpen((v) => !v)}
            onToggleIdeMode={() => setIdeMode((v) => !v)}
            onOpenSettings={() => setSettingsOpen(true)}
          />

          <HostEditorDialog
            open={editorState.open}
            editingHost={editorState.host}
            onClose={() => setEditorState({ open: false, host: null })}
            onSave={handleSaveHost}
          />

          <PreferencesDialog
            open={settingsOpen}
            onClose={() => setSettingsOpen(false)}
            os={os}
            onChangeOs={onChangeOs}
            appearance={appearance}
            onChangeAppearance={onChangeAppearance}
            terminalTone={terminalTone}
            onChangeTerminalTone={onChangeTerminalTone}
            compact={compact}
            onChangeCompact={onChangeCompact}
            terminalFontSize={terminalFontSize}
            onChangeTerminalFontSize={onChangeTerminalFontSize}
            cursorStyle={cursorStyle}
            onChangeCursorStyle={onChangeCursorStyle}
            locale={locale}
            onChangeLocale={onChangeLocale}
          />

          <CpuiAlertDialog
            open={!!deleteTarget}
            title={t('menu.removeTitle', { alias: deleteTarget?.alias ?? '' })}
            description={t('menu.removeDesc')}
            confirmLabel={t('menu.remove')}
            cancelLabel={t('common.cancel')}
            danger
            onCancel={() => setDeleteTarget(null)}
            onConfirm={handleConfirmDelete}
          />

          <CpuiContextMenu
            position={
              contextMenu ? { x: contextMenu.x, y: contextMenu.y } : null
            }
            items={contextMenu?.items ?? []}
            onClose={() => setContextMenu(null)}
          />

          <CpuiToastContainer />
        </div>
      )}

      {/* Desk Preview Switcher (Outside the native window frame) */}
      {!isMaximized && (
        <div
          className="cpui-desktop-chrome mt-3.5 flex items-center gap-2 flex-wrap justify-center px-3"
          style={{ fontFamily: theme.fontFamily }}
        >
          {/* Direct Mode Switcher for Quick Preview */}
          <CpuiTabs<'classic' | 'ide'>
            value={ideMode ? 'ide' : 'classic'}
            onChange={(v) => {
              if (v === 'ide') handleEnterIdeMode();
              else handleExitIdeMode();
            }}
            small
            trackBg={theme.muted}
            tabs={[
              { value: 'classic', label: t('preview.classic') },
              { value: 'ide', label: t('preview.ide') },
            ]}
          />

          <CpuiTabs<Locale>
            value={locale}
            onChange={onChangeLocale}
            small
            trackBg={theme.muted}
            tabs={[
              { value: 'zh-CN', label: t('lang.zh') },
              { value: 'en', label: t('lang.en') },
            ]}
          />

          <CpuiTabs<PlatformOS>
            value={os}
            onChange={onChangeOs}
            small
            trackBg={theme.muted}
            tabs={[
              { value: 'macos', label: t('preview.macos') },
              { value: 'windows', label: t('preview.windows') },
            ]}
          />

          <CpuiTabs<AppearanceMode>
            value={appearance}
            onChange={onChangeAppearance}
            small
            trackBg={theme.muted}
            tabs={[
              { value: 'paper', label: t('preview.paper') },
              { value: 'obsidian', label: t('preview.obsidian') },
            ]}
          />

          {appearance === 'paper' && (
            <CpuiTabs<TerminalTone>
              value={terminalTone}
              onChange={onChangeTerminalTone}
              small
              trackBg={theme.muted}
              tabs={[
                { value: 'ink', label: t('preview.ink') },
                { value: 'paper', label: t('preview.paperShell') },
              ]}
            />
          )}
        </div>
      )}
    </div>
  );
};

export default App;
