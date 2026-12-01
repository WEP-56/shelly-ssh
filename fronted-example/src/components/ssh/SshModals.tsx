import React, { useEffect, useMemo, useState } from 'react';
import {
  Columns2,
  FolderClosed,
  Plus,
  Search,
  Settings,
  Terminal,
} from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiButton } from '../cpui/CpuiButton';
import {
  CpuiField,
  CpuiKbd,
  CpuiSelect,
  CpuiSwitch,
  CpuiTabs,
  CpuiTextInput,
} from '../cpui/CpuiControls';
import { CpuiDialog } from '../cpui/CpuiOverlays';
import type {
  AppearanceMode,
  CursorStyle,
  PlatformOS,
  TerminalTone,
} from '../../theme/cpuiTheme';
import type { AuthMethod, HostProfile } from '../../data/sshData';
import type { Locale } from '../../i18n';

/* ====================== Command Palette (⌘K) ====================== */
interface CommandPaletteProps {
  open: boolean;
  hosts: HostProfile[];
  onClose: () => void;
  onConnectHost: (host: HostProfile) => void;
  onQuickAdHoc: (target: string) => void;
  onNewHost: () => void;
  onToggleSplit: () => void;
  onToggleSftp: () => void;
  onToggleIdeMode?: () => void;
  onOpenSettings: () => void;
}

export const CommandPaletteModal: React.FC<CommandPaletteProps> = ({
  open,
  hosts,
  onClose,
  onConnectHost,
  onQuickAdHoc,
  onNewHost,
  onToggleSplit,
  onToggleSftp,
  onToggleIdeMode,
  onOpenSettings,
}) => {
  const { theme, t } = useCpui();
  const [query, setQuery] = useState('');
  const [cursor, setCursor] = useState(0);

  useEffect(() => {
    if (open) {
      setQuery('');
      setCursor(0);
    }
  }, [open]);

  const items = useMemo(() => {
    const q = query.trim();
    const ql = q.toLowerCase();
    const list: {
      id: string;
      label: string;
      hint?: string;
      icon: React.ReactNode;
      run: () => void;
    }[] = [];

    if (q.includes('@') || /^\d+\.\d+/.test(q)) {
      list.push({
        id: 'adhoc',
        label: `ssh ${q}`,
        hint: t('palette.connect'),
        icon: <Terminal size={13.5} strokeWidth={1.75} />,
        run: () => {
          onQuickAdHoc(q);
          onClose();
        },
      });
    }

    hosts
      .filter(
        (h) =>
          !ql ||
          h.alias.toLowerCase().includes(ql) ||
          h.hostname.toLowerCase().includes(ql) ||
          h.username.toLowerCase().includes(ql)
      )
      .forEach((h) => {
        list.push({
          id: h.id,
          label: h.alias,
          hint: `${h.username}@${h.hostname}`,
          icon: (
            <span
              style={{
                width: 6,
                height: 6,
                borderRadius: 9999,
                backgroundColor:
                  h.status === 'connected' ? theme.success : theme.mutedForeground,
              }}
            />
          ),
          run: () => {
            onConnectHost(h);
            onClose();
          },
        });
      });

    const actions = [
      {
        id: 'act-new',
        label: t('palette.newHost'),
        hint: t('newHost.title'),
        icon: <Plus size={13.5} strokeWidth={1.75} />,
        run: () => {
          onClose();
          onNewHost();
        },
      },
      {
        id: 'act-split',
        label: t('palette.split'),
        hint: theme.os === 'macos' ? '⌘D' : 'Ctrl+D',
        icon: <Columns2 size={13.5} strokeWidth={1.75} />,
        run: () => {
          onToggleSplit();
          onClose();
        },
      },
      {
        id: 'act-sftp',
        label: t('palette.sftp'),
        hint: theme.os === 'macos' ? '⌘E' : 'Ctrl+E',
        icon: <FolderClosed size={13.5} strokeWidth={1.75} />,
        run: () => {
          onToggleSftp();
          onClose();
        },
      },
      {
        id: 'act-ide',
        label: t('palette.ide'),
        hint: theme.os === 'macos' ? '⌘I' : 'Ctrl+I',
        icon: <Terminal size={13.5} strokeWidth={1.75} />,
        run: () => {
          onToggleIdeMode?.();
          onClose();
        },
      },
      {
        id: 'act-prefs',
        label: t('palette.prefs'),
        hint: theme.os === 'macos' ? '⌘,' : 'Ctrl+,',
        icon: <Settings size={13.5} strokeWidth={1.75} />,
        run: () => {
          onClose();
          onOpenSettings();
        },
      },
    ];

    actions
      .filter((a) => !ql || a.label.toLowerCase().includes(ql))
      .forEach((a) => list.push(a));

    return list;
  }, [query, hosts, theme, t, onConnectHost, onQuickAdHoc, onClose, onNewHost, onToggleSplit, onToggleSftp, onToggleIdeMode, onOpenSettings]);

  useEffect(() => {
    setCursor(0);
  }, [items.length]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setCursor((c) => (items.length ? (c + 1) % items.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setCursor((c) => (items.length ? (c - 1 + items.length) % items.length : 0));
      } else if (e.key === 'Enter' && items[cursor]) {
        e.preventDefault();
        items[cursor].run();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, items, cursor, onClose]);

  if (!open) return null;

  return (
    <div
      className="absolute inset-0 z-50 flex items-start justify-center pt-14 px-4"
      style={{ fontFamily: theme.fontFamily }}
    >
      <div
        onClick={onClose}
        style={{ backgroundColor: theme.scrim }}
        className="absolute inset-0 animate-cpui-scrim"
      />
      <div
        style={{
          width: 390,
          maxWidth: '100%',
          backgroundColor: theme.surfaceElevated,
          borderRadius: theme.radiusLg,
          boxShadow: theme.shadowLg,
          padding: 10,
        }}
        className="relative z-10 flex flex-col gap-2 animate-cpui-dialog"
      >
        <CpuiTextInput
          value={query}
          onChange={setQuery}
          placeholder={t('palette.placeholder')}
          autoFocus
          clearable
          icon={<Search size={13.5} strokeWidth={1.8} />}
        />

        <div className="max-h-[248px] overflow-y-auto cpui-scroll flex flex-col gap-0.5">
          {items.map((item, idx) => {
            const active = idx === cursor;
            return (
              <button
                key={item.id}
                type="button"
                onMouseEnter={() => setCursor(idx)}
                onClick={item.run}
                style={{
                  minHeight: theme.rowHeight + 2,
                  paddingLeft: 8,
                  paddingRight: 8,
                  borderRadius: theme.radiusSm,
                  backgroundColor: active ? theme.muted : 'transparent',
                  color: theme.foreground,
                  fontSize: theme.fontSize,
                }}
                className="cpui-desktop-chrome w-full flex items-center justify-between gap-2 border-0 outline-none text-left"
              >
                <span className="flex items-center gap-2.5 truncate">
                  <span className="inline-flex items-center justify-center w-3.5 shrink-0">
                    {item.icon}
                  </span>
                  <span className="truncate font-medium">{item.label}</span>
                </span>
                {item.hint && (
                  <span
                    style={{
                      fontSize: theme.fontSizeSm,
                      color: theme.mutedForeground,
                      fontFamily: theme.monoFamily,
                    }}
                    className="shrink-0"
                  >
                    {item.hint}
                  </span>
                )}
              </button>
            );
          })}
          {items.length === 0 && (
            <div
              style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}
              className="py-6 text-center"
            >
              {t('palette.empty')}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

/* ======================== Host Editor Dialog ======================== */
export const HostEditorDialog: React.FC<{
  open: boolean;
  editingHost: HostProfile | null;
  onClose: () => void;
  onSave: (host: Omit<HostProfile, 'id' | 'status' | 'latencyMs' | 'osLabel'> & { id?: string }) => void;
}> = ({ open, editingHost, onClose, onSave }) => {
  const { t } = useCpui();
  const [alias, setAlias] = useState('');
  const [group, setGroup] = useState('Production');
  const [hostname, setHostname] = useState('');
  const [port, setPort] = useState('22');
  const [username, setUsername] = useState('root');
  const [authMethod, setAuthMethod] = useState<AuthMethod>('ed25519');

  useEffect(() => {
    if (open) {
      if (editingHost) {
        setAlias(editingHost.alias);
        setGroup(editingHost.group);
        setHostname(editingHost.hostname);
        setPort(String(editingHost.port));
        setUsername(editingHost.username);
        setAuthMethod(editingHost.authMethod);
      } else {
        setAlias('');
        setGroup('Production');
        setHostname('');
        setPort('22');
        setUsername('deploy');
        setAuthMethod('ed25519');
      }
    }
  }, [open, editingHost]);

  const canSave = alias.trim().length > 0 && hostname.trim().length > 0;

  const submit = () => {
    if (!canSave) return;
    onSave({
      id: editingHost?.id,
      alias: alias.trim(),
      group: group.trim() || 'General',
      hostname: hostname.trim(),
      port: Number(port) || 22,
      username: username.trim() || 'root',
      authMethod,
    });
    onClose();
  };

  return (
    <CpuiDialog
      open={open}
      onClose={onClose}
      title={editingHost ? t('newHost.editTitle') : t('newHost.title')}
      width={368}
    >
      <div className="flex flex-col gap-3">
        <div className="grid grid-cols-2 gap-2.5">
          <CpuiField label={t('newHost.alias')} required>
            <CpuiTextInput
              value={alias}
              onChange={setAlias}
              placeholder="prod-tokyo"
              autoFocus
              onSubmit={submit}
            />
          </CpuiField>
          <CpuiField label={t('newHost.group')}>
            <CpuiTextInput
              value={group}
              onChange={setGroup}
              placeholder={t('newHost.groupPlaceholder')}
              onSubmit={submit}
            />
          </CpuiField>
        </div>

        <div className="grid grid-cols-[1fr_76px] gap-2.5">
          <CpuiField label={t('newHost.host')} required>
            <CpuiTextInput
              value={hostname}
              onChange={setHostname}
              placeholder="10.24.8.14"
              mono
              onSubmit={submit}
            />
          </CpuiField>
          <CpuiField label={t('newHost.port')}>
            <CpuiTextInput
              value={port}
              onChange={(v) => setPort(v.replace(/\D/g, ''))}
              placeholder="22"
              mono
              onSubmit={submit}
            />
          </CpuiField>
        </div>

        <div className="grid grid-cols-2 gap-2.5">
          <CpuiField label={t('newHost.username')}>
            <CpuiTextInput
              value={username}
              onChange={setUsername}
              placeholder="deploy"
              mono
              onSubmit={submit}
            />
          </CpuiField>
          <CpuiField label={t('newHost.auth')}>
            <CpuiSelect<AuthMethod>
              value={authMethod}
              onChange={setAuthMethod}
              options={[
                { value: 'ed25519', label: t('newHost.key') },
                { value: 'agent', label: t('newHost.agent') },
                { value: 'password', label: t('newHost.password') },
              ]}
            />
          </CpuiField>
        </div>

        <div className="flex items-center justify-end gap-2 pt-1">
          <CpuiButton variant="secondary" onClick={onClose}>
            {t('common.cancel')}
          </CpuiButton>
          <CpuiButton variant="primary" disabled={!canSave} onClick={submit}>
            {editingHost ? t('common.save') : t('newHost.add')}
          </CpuiButton>
        </div>
      </div>
    </CpuiDialog>
  );
};

/* ======================== Preferences Dialog ======================== */
export const PreferencesDialog: React.FC<{
  open: boolean;
  onClose: () => void;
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
}> = ({
  open,
  onClose,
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
  const { theme, t } = useCpui();
  const [tab, setTab] = useState<'appearance' | 'terminal' | 'keys'>('appearance');

  return (
    <CpuiDialog open={open} onClose={onClose} title={t('prefs.title')} width={376}>
      <div className="flex flex-col gap-3.5">
        <CpuiTabs
          value={tab}
          onChange={setTab}
          small
          tabs={[
            { value: 'appearance', label: t('prefs.windowTab') },
            { value: 'terminal', label: t('prefs.terminalTab') },
            { value: 'keys', label: t('prefs.shortcutsTab') },
          ]}
        />

        {tab === 'appearance' && (
          <div className="flex flex-col gap-3">
            <SettingRow label={t('prefs.platform')} note={t('prefs.platformNote')}>
              <CpuiSelect<PlatformOS>
                value={os}
                onChange={onChangeOs}
                size="small"
                width={126}
                options={[
                  { value: 'macos', label: 'macOS' },
                  { value: 'windows', label: 'Windows' },
                ]}
              />
            </SettingRow>

            <SettingRow label={t('prefs.appearance')} note={t('prefs.appearanceNote')}>
              <CpuiSelect<AppearanceMode>
                value={appearance}
                onChange={onChangeAppearance}
                size="small"
                width={126}
                options={[
                  { value: 'paper', label: t('preview.paper') },
                  { value: 'obsidian', label: t('preview.obsidian') },
                ]}
              />
            </SettingRow>

            <SettingRow label={t('prefs.terminalSurface')} note={t('prefs.terminalSurfaceNote')}>
              <CpuiSelect<TerminalTone>
                value={terminalTone}
                onChange={onChangeTerminalTone}
                size="small"
                width={126}
                options={[
                  { value: 'ink', label: t('prefs.inkShell') },
                  { value: 'paper', label: t('prefs.paperShell') },
                ]}
              />
            </SettingRow>

            <SettingRow label={t('prefs.compact')} note={t('prefs.compactNote')}>
              <CpuiSwitch checked={compact} onChange={onChangeCompact} />
            </SettingRow>

            {/* New language setting item */}
            <SettingRow label={t('prefs.language')} note={t('prefs.languageNote')}>
              <CpuiTabs<Locale>
                value={locale}
                onChange={onChangeLocale}
                small
                tabs={[
                  { value: 'zh-CN', label: t('lang.zh') },
                  { value: 'en', label: t('lang.en') },
                ]}
              />
            </SettingRow>
          </div>
        )}

        {tab === 'terminal' && (
          <div className="flex flex-col gap-3">
            <SettingRow label={t('prefs.monoSize')} note="IBM Plex Mono">
              <CpuiSelect<string>
                value={String(terminalFontSize)}
                onChange={(v) => onChangeTerminalFontSize(Number(v))}
                size="small"
                width={126}
                options={[
                  { value: '12', label: '12 px' },
                  { value: '13', label: '13 px' },
                  { value: '14', label: '14 px' },
                ]}
              />
            </SettingRow>

            <SettingRow label={t('prefs.cursorShape')}>
              <CpuiSelect<CursorStyle>
                value={cursorStyle}
                onChange={onChangeCursorStyle}
                size="small"
                width={126}
                options={[
                  { value: 'block', label: t('prefs.cursorBlock') },
                  { value: 'bar', label: t('prefs.cursorBar') },
                  { value: 'underline', label: t('prefs.cursorUnderline') },
                ]}
              />
            </SettingRow>
          </div>
        )}

        {tab === 'keys' && (
          <div className="flex flex-col gap-2">
            {[
              [t('prefs.shortcutQuick'), os === 'macos' ? '⌘ K' : 'Ctrl K'],
              [t('prefs.shortcutRail'), os === 'macos' ? '⌘ \\' : 'Ctrl \\'],
              [t('prefs.shortcutSplit'), os === 'macos' ? '⌘ D' : 'Ctrl D'],
              [t('prefs.shortcutFiles'), os === 'macos' ? '⌘ E' : 'Ctrl E'],
              [t('prefs.shortcutIde'), os === 'macos' ? '⌘ I' : 'Ctrl I'],
              [t('prefs.shortcutClear'), 'Ctrl L'],
            ].map(([name, key]) => (
              <div
                key={name}
                style={{
                  backgroundColor: theme.muted,
                  borderRadius: theme.radiusSm,
                  padding: '5px 8px',
                }}
                className="flex items-center justify-between"
              >
                <span style={{ fontSize: theme.fontSize, color: theme.foreground }}>
                  {name}
                </span>
                <CpuiKbd>{key}</CpuiKbd>
              </div>
            ))}
          </div>
        )}
      </div>
    </CpuiDialog>
  );
};

const SettingRow: React.FC<{
  label: string;
  note?: string;
  children: React.ReactNode;
}> = ({ label, note, children }) => {
  const { theme } = useCpui();
  return (
    <div className="flex items-center justify-between gap-3">
      <div className="flex flex-col">
        <span style={{ fontSize: theme.fontSize, color: theme.foreground }} className="font-medium">
          {label}
        </span>
        {note && (
          <span style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}>
            {note}
          </span>
        )}
      </div>
      {children}
    </div>
  );
};
