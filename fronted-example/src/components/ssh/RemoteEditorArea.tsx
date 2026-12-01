import React, { useState } from 'react';
import {
  Code2,
  FileCode,
  Play,
  Save,
  X,
} from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiButton, CpuiTooltip } from '../cpui/CpuiButton';
import type { EditorDocument, HostProfile } from '../../data/sshData';

interface RemoteEditorAreaProps {
  documents: EditorDocument[];
  activeDocId: string;
  host: HostProfile | undefined;
  onSelectDoc: (id: string) => void;
  onCloseDoc: (id: string) => void;
  onChangeContent: (id: string, newContent: string) => void;
  onSaveDoc: (id: string) => void;
  onRunFileInTerminal: (doc: EditorDocument) => void;
}

export const RemoteEditorArea: React.FC<RemoteEditorAreaProps> = ({
  documents,
  activeDocId,
  host,
  onSelectDoc,
  onCloseDoc,
  onChangeContent,
  onSaveDoc,
  onRunFileInTerminal,
}) => {
  const { theme, t } = useCpui();
  const [cursorPos, setCursorPos] = useState({ line: 1, col: 1 });

  const activeDoc =
    documents.find((d) => d.id === activeDocId) ?? documents[0];

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
      e.preventDefault();
      if (activeDoc) {
        onSaveDoc(activeDoc.id);
      }
    }
  };

  const handleTextareaChange = (
    e: React.ChangeEvent<HTMLTextAreaElement>
  ) => {
    if (!activeDoc) return;
    onChangeContent(activeDoc.id, e.target.value);
    updateCursor(e.target);
  };

  const updateCursor = (el: HTMLTextAreaElement) => {
    const textBefore = el.value.substring(0, el.selectionStart);
    const lines = textBefore.split('\n');
    setCursorPos({
      line: lines.length,
      col: (lines[lines.length - 1]?.length ?? 0) + 1,
    });
  };

  if (!activeDoc) {
    return (
      <div
        style={{
          backgroundColor: theme.surface,
          borderRadius: theme.radiusLg,
          boxShadow: theme.shadowSm,
          fontFamily: theme.fontFamily,
        }}
        className="flex-1 min-h-0 flex flex-col items-center justify-center gap-2 p-6"
      >
        <span
          style={{
            width: 38,
            height: 38,
            borderRadius: theme.radiusLg,
            backgroundColor: theme.muted,
            color: theme.mutedForeground,
          }}
          className="inline-flex items-center justify-center"
        >
          <Code2 size={20} strokeWidth={1.75} />
        </span>
        <div
          style={{ fontSize: theme.fontSize + 1, color: theme.foreground }}
          className="font-medium"
        >
          {t('editor.noFile')}
        </div>
        <p
          style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}
          className="m-0 text-center"
        >
          {t('editor.noFileDesc')}
        </p>
      </div>
    );
  }

  const lines = activeDoc.content.split('\n');
  const lineCount = Math.max(1, lines.length);

  return (
    <div
      style={{
        backgroundColor: theme.surface,
        borderRadius: theme.radiusLg,
        boxShadow: theme.shadowSm,
        fontFamily: theme.fontFamily,
      }}
      className="flex-1 min-h-0 flex flex-col overflow-hidden"
    >
      {/* Document Tab Bar (Zero harsh lines, CPUI pill tabs) */}
      <div
        style={{
          height: 34,
          backgroundColor: theme.muted,
          paddingLeft: 4,
          paddingRight: 6,
        }}
        className="cpui-desktop-chrome flex items-center justify-between gap-2 shrink-0 select-none overflow-x-auto cpui-scroll"
      >
        <div className="flex items-center gap-1 min-w-0">
          {documents.map((doc) => {
            const active = doc.id === activeDoc.id;
            return (
              <div
                key={doc.id}
                onClick={() => onSelectDoc(doc.id)}
                style={{
                  height: 26,
                  borderRadius: theme.radiusSm,
                  backgroundColor: active ? theme.surface : 'transparent',
                  boxShadow: active ? theme.shadowSm : 'none',
                  color: active ? theme.foreground : theme.mutedForeground,
                  paddingLeft: 8,
                  paddingRight: 6,
                  fontSize: theme.fontSizeSm,
                  transition: 'background-color 100ms ease, color 100ms ease',
                }}
                className="group flex items-center gap-1.5 shrink-0 cursor-pointer"
              >
                <FileCode size={12} strokeWidth={1.8} className="shrink-0" />
                <span className="font-medium truncate max-w-[120px]">
                  {doc.name}
                </span>

                {doc.isModified && (
                  <span
                    style={{
                      width: 5,
                      height: 5,
                      borderRadius: 9999,
                      backgroundColor: theme.warning,
                    }}
                    className="shrink-0"
                    title={t('common.unsaved')}
                  />
                )}

                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onCloseDoc(doc.id);
                  }}
                  aria-label={`Close ${doc.name}`}
                  style={{ color: theme.mutedForeground }}
                  className={`w-3.5 h-3.5 rounded-sm inline-flex items-center justify-center border-0 bg-transparent hover:opacity-100 ${
                    active ? 'opacity-65' : 'opacity-0 group-hover:opacity-65'
                  }`}
                >
                  <X size={10} strokeWidth={2} />
                </button>
              </div>
            );
          })}
        </div>

        {/* Action icons right of tab bar */}
        <div className="flex items-center gap-1 shrink-0">
          <CpuiTooltip text={t('editor.run')} shortcut="Exec">
            <CpuiButton
              variant="ghost"
              size="small"
              iconOnly
              onClick={() => onRunFileInTerminal(activeDoc)}
              icon={<Play size={12} strokeWidth={2} />}
            />
          </CpuiTooltip>

          <CpuiTooltip text={t('editor.save')} shortcut={theme.os === 'macos' ? '⌘S' : 'Ctrl+S'}>
            <CpuiButton
              variant={activeDoc.isModified ? 'primary' : 'ghost'}
              size="small"
              iconOnly={!activeDoc.isModified}
              onClick={() => onSaveDoc(activeDoc.id)}
              icon={<Save size={12} strokeWidth={1.8} />}
            >
              {activeDoc.isModified ? 'Save' : ''}
            </CpuiButton>
          </CpuiTooltip>
        </div>
      </div>

      {/* Breadcrumb Path Bar */}
      <div
        style={{
          padding: '4px 12px',
          fontSize: theme.fontSizeSm - 0.5,
          color: theme.mutedForeground,
          backgroundColor: theme.surfaceElevated,
        }}
        className="cpui-desktop-chrome flex items-center justify-between shrink-0"
      >
        <div className="flex items-center gap-1.5 truncate">
          <span className="font-medium" style={{ color: theme.foreground }}>
            {host?.alias ?? t('common.remote')}
          </span>
          <span>❯</span>
          <span className="font-mono">{activeDoc.path}</span>
        </div>
        <div className="flex items-center gap-3 shrink-0 font-mono text-xs">
          <span>{activeDoc.language}</span>
          <span>{t('common.encoding')}</span>
          <span>
            {t('editor.lineColumn', { line: cursorPos.line, col: cursorPos.col })}
          </span>
        </div>
      </div>

      {/* Code Editing Area with Line Numbers (zero harsh line dividers) */}
      <div
        style={{
          backgroundColor: theme.surface,
          fontFamily: theme.monoFamily,
          fontSize: theme.fontSize,
        }}
        className="flex-1 min-h-0 flex overflow-hidden relative"
      >
        {/* Line Numbers Gutter */}
        <div
          style={{
            width: 44,
            backgroundColor: theme.surface,
            color: theme.mutedForeground,
            opacity: 0.55,
            paddingTop: 8,
            paddingBottom: 8,
            fontSize: theme.fontSizeSm + 0.5,
            lineHeight: '21px',
            userSelect: 'none',
          }}
          className="shrink-0 flex flex-col items-end pr-2.5 overflow-hidden text-right font-mono"
        >
          {Array.from({ length: lineCount }).map((_, i) => (
            <div key={i}>{i + 1}</div>
          ))}
        </div>

        {/* Monospace Code Editor Textarea */}
        <div className="relative flex-1 h-full overflow-hidden">
          <textarea
            value={activeDoc.content}
            onChange={handleTextareaChange}
            onKeyDown={handleKeyDown}
            onClick={(e) => updateCursor(e.currentTarget)}
            onKeyUp={(e) => updateCursor(e.currentTarget)}
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            wrap="off"
            style={{
              fontFamily: theme.monoFamily,
              fontSize: theme.fontSize,
              lineHeight: '21px',
              color: theme.foreground,
              caretColor: theme.accent,
              paddingTop: 8,
              paddingBottom: 8,
              paddingLeft: 6,
              paddingRight: 16,
            }}
            className="cpui-selectable cpui-scroll w-full h-full bg-transparent border-0 outline-none resize-none overflow-auto"
          />
        </div>
      </div>
    </div>
  );
};
