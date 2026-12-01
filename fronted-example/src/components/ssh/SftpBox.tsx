import React, { useState } from 'react';
import {
  ArrowLeftRight,
  ChevronRight,
  Code2,
  Download,
  FileCode,
  FilePlus,
  Folder,
  FolderOpen,
  Upload,
  X,
} from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiButton } from '../cpui/CpuiButton';
import type { HostProfile, RemoteFile } from '../../data/sshData';
import { getHostFiles } from '../../data/sshData';

interface SftpBoxProps {
  host: HostProfile | undefined;
  isIdeMode?: boolean;
  selectedFileId?: string;
  onClose?: () => void;
  onOpenInTerminal: (command: string) => void;
  onEnterIdeMode?: () => void;
  onExitIdeMode?: () => void;
  onOpenFile?: (file: RemoteFile) => void;
}

export const SftpBox: React.FC<SftpBoxProps> = ({
  host,
  isIdeMode = false,
  selectedFileId,
  onClose,
  onOpenInTerminal,
  onEnterIdeMode,
  onExitIdeMode,
  onOpenFile,
}) => {
  const { theme, t, pushToast } = useCpui();
  const [internalSelectedId, setInternalSelectedId] = useState<string>('f-compose');
  const [expanded, setExpanded] = useState<Record<string, boolean>>({
    'f-srv': true,
    'm-proj': true,
  });

  const activeSelectedId = selectedFileId ?? internalSelectedId;

  if (!host) return null;

  const tree = getHostFiles(host.id);

  const toggleExpand = (id: string) => {
    setExpanded((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const handleDownload = (file: RemoteFile) => {
    pushToast(t('files.saved', { file: file.name }), 'success');
  };

  const handleItemClick = (file: RemoteFile) => {
    setInternalSelectedId(file.id);
    if (file.type === 'file' && onOpenFile) {
      onOpenFile(file);
    }
  };

  const handleNewFilePrompt = () => {
    pushToast(t('files.newFileCreated', { host: host.alias }), 'success');
  };

  return (
    <aside
      style={{
        width: isIdeMode ? 212 : 224,
        backgroundColor: isIdeMode ? theme.muted : theme.surface,
        borderRadius: theme.radiusLg,
        boxShadow: isIdeMode ? 'none' : theme.shadowMd,
        padding: 8,
        fontFamily: theme.fontFamily,
      }}
      className={`cpui-desktop-chrome h-full flex flex-col gap-2 shrink-0 overflow-hidden ${
        isIdeMode ? '' : 'animate-cpui-popover'
      }`}
    >
      {/* Compact Top Header — Contains the Remote IDE Entrance! */}
      <div className="flex items-center justify-between pl-1.5 pr-0.5 pt-0.5 shrink-0">
        <div className="flex items-center gap-1.5 min-w-0">
          <span
            style={{ fontSize: theme.fontSizeSm + 1, color: theme.foreground }}
            className="font-semibold truncate"
          >
            {isIdeMode ? t('files.explorer') : t('files.files')}
          </span>
          {isIdeMode && (
            <span
              style={{
                fontSize: theme.fontSizeSm - 1,
                color: theme.mutedForeground,
                backgroundColor: theme.surface,
                padding: '1px 5px',
                borderRadius: theme.radiusSm,
              }}
              className="font-mono truncate"
            >
              {t('common.remote')}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {/* THE UNIQUE VS CODE REMOTE IDE MODE ENTRANCE */}
          {!isIdeMode && onEnterIdeMode && (
            <CpuiButton
              variant="soft"
              size="small"
              icon={<Code2 size={13} strokeWidth={1.8} />}
              tooltip={t('title.remoteIde')}
              shortcut={theme.os === 'macos' ? '⌘I' : 'Ctrl+I'}
              onClick={onEnterIdeMode}
            >
              IDE
            </CpuiButton>
          )}

          {isIdeMode && onExitIdeMode && (
            <CpuiButton
              variant="ghost"
              size="small"
              iconOnly
              tooltip={t('title.exitIde')}
              onClick={onExitIdeMode}
              icon={<ArrowLeftRight size={12.5} strokeWidth={1.8} />}
            />
          )}

          {isIdeMode && (
            <CpuiButton
              variant="ghost"
              size="small"
              iconOnly
              tooltip={t('files.newFile')}
              onClick={handleNewFilePrompt}
              icon={<FilePlus size={12.5} strokeWidth={1.75} />}
            />
          )}

          <CpuiButton
            variant="ghost"
            size="small"
            iconOnly
            tooltip={t('common.upload')}
            onClick={() => pushToast(t('files.uploaded', { host: host.alias }), 'success')}
            icon={<Upload size={12.5} strokeWidth={1.75} />}
          />

          {!isIdeMode && onClose && (
            <CpuiButton
              variant="ghost"
              size="small"
              iconOnly
              tooltip={t('files.close')}
              onClick={onClose}
              icon={<X size={12.5} strokeWidth={1.75} />}
            />
          )}
        </div>
      </div>

      {/* CPUI Tree file list */}
      <div className="flex-1 overflow-y-auto cpui-scroll flex flex-col gap-0.5 pr-0.5">
        {tree.map((node) => (
          <FileTreeNode
            key={node.id}
            node={node}
            depth={0}
            selectedId={activeSelectedId}
            expanded={expanded}
            isIdeMode={isIdeMode}
            onToggle={toggleExpand}
            onSelect={handleItemClick}
            onDoubleClick={(n) => {
              if (n.type === 'dir') {
                toggleExpand(n.id);
              } else {
                if (isIdeMode && onOpenFile) {
                  onOpenFile(n);
                } else {
                  onOpenInTerminal(`cat ${n.name}`);
                }
              }
            }}
            onDownload={handleDownload}
          />
        ))}
      </div>

      {/* Quiet bottom helper pill */}
      <div
        style={{
          backgroundColor: isIdeMode ? theme.surface : theme.muted,
          borderRadius: theme.radius,
          padding: '5px 8px',
          fontSize: theme.fontSizeSm,
          color: theme.mutedForeground,
        }}
        className="flex items-center justify-between shrink-0"
      >
        <span className="truncate">{host.alias}</span>
        <span style={{ fontFamily: theme.monoFamily }}>
          {isIdeMode ? `SSH ${t('common.remote')}` : 'SFTP'}
        </span>
      </div>
    </aside>
  );
};

const FileTreeNode: React.FC<{
  node: RemoteFile;
  depth: number;
  selectedId: string;
  expanded: Record<string, boolean>;
  isIdeMode?: boolean;
  onToggle: (id: string) => void;
  onSelect: (node: RemoteFile) => void;
  onDoubleClick: (node: RemoteFile) => void;
  onDownload: (node: RemoteFile) => void;
}> = ({
  node,
  depth,
  selectedId,
  expanded,
  isIdeMode = false,
  onToggle,
  onSelect,
  onDoubleClick,
  onDownload,
}) => {
  const { theme, t } = useCpui();
  const [hovered, setHovered] = useState(false);

  const isDir = node.type === 'dir';
  const isOpen = !!expanded[node.id];
  const isSelected = selectedId === node.id;

  const rowBg = isSelected
    ? theme.surface
    : hovered
    ? isIdeMode
      ? theme.secondary
      : theme.muted
    : 'transparent';

  return (
    <div className="flex flex-col gap-0.5">
      <div
        onClick={() => {
          onSelect(node);
          if (isDir) onToggle(node.id);
        }}
        onDoubleClick={() => onDoubleClick(node)}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        style={{
          minHeight: theme.rowHeight,
          paddingLeft: 6 + depth * 12,
          paddingRight: 6,
          borderRadius: theme.radiusSm,
          backgroundColor: rowBg,
          boxShadow: isSelected && isIdeMode ? theme.shadowSm : 'none',
          color: isSelected ? theme.foreground : theme.foreground,
          fontSize: theme.fontSize,
          transition: 'background-color 100ms ease, box-shadow 100ms ease',
        }}
        className="group flex items-center gap-1.5 cursor-pointer"
      >
        {isDir ? (
          <ChevronRight
            size={11.5}
            strokeWidth={1.9}
            style={{
              color: theme.mutedForeground,
              transform: isOpen ? 'rotate(90deg)' : 'rotate(0deg)',
              transition: 'transform 120ms ease',
            }}
            className="shrink-0"
          />
        ) : (
          <span className="w-2.5 shrink-0" />
        )}

        <span style={{ color: theme.mutedForeground }} className="inline-flex shrink-0">
          {isDir ? (
            isOpen ? (
              <FolderOpen size={13} strokeWidth={1.7} />
            ) : (
              <Folder size={13} strokeWidth={1.7} />
            )
          ) : (
            <FileCode size={13} strokeWidth={1.7} />
          )}
        </span>

        <span
          className="truncate flex-1"
          style={{ fontWeight: isSelected ? 500 : 400 }}
        >
          {node.name}
        </span>

        {!isDir && (
          <span className="inline-flex items-center shrink-0">
            {hovered && !isIdeMode ? (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onDownload(node);
                }}
                style={{ color: theme.foreground }}
                className="cpui-desktop-chrome w-5 h-5 rounded-sm inline-flex items-center justify-center border-0 bg-transparent hover:opacity-75"
                title={t('common.download')}
              >
                <Download size={11.5} strokeWidth={1.8} />
              </button>
            ) : (
              <span
                style={{
                  fontSize: theme.fontSizeSm - 1,
                  color: theme.mutedForeground,
                  fontFamily: theme.monoFamily,
                  opacity: 0.7,
                }}
              >
                {node.size}
              </span>
            )}
          </span>
        )}
      </div>

      {isDir && isOpen && node.children && (
        <div className="flex flex-col gap-0.5">
          {node.children.map((child) => (
            <FileTreeNode
              key={child.id}
              node={child}
              depth={depth + 1}
              selectedId={selectedId}
              expanded={expanded}
              isIdeMode={isIdeMode}
              onToggle={onToggle}
              onSelect={onSelect}
              onDoubleClick={onDoubleClick}
              onDownload={onDownload}
            />
          ))}
        </div>
      )}
    </div>
  );
};
