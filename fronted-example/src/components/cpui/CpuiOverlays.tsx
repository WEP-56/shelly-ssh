import React, { useEffect, useRef, useState } from 'react';
import { Check, X } from 'lucide-react';
import { useCpui } from './CpuiContext';
import { CpuiButton } from './CpuiButton';

/* ----------------------------- CpuiDialog ----------------------------- */
export const CpuiDialog: React.FC<{
  open: boolean;
  onClose: () => void;
  title?: string;
  description?: string;
  width?: number;
  children: React.ReactNode;
}> = ({ open, onClose, title, description, width = 380, children }) => {
  const { theme, t } = useCpui();

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="absolute inset-0 z-40 flex items-center justify-center p-4"
      style={{ fontFamily: theme.fontFamily }}
    >
      {/* Scrim */}
      <div
        onClick={onClose}
        style={{ backgroundColor: theme.scrim }}
        className="absolute inset-0 animate-cpui-scrim"
      />
      {/* Dialog Card Box */}
      <div
        role="dialog"
        aria-modal="true"
        style={{
          width: Math.min(width, 460),
          maxWidth: '100%',
          maxHeight: '88%',
          backgroundColor: theme.surfaceElevated,
          borderRadius: theme.radiusLg,
          boxShadow: theme.shadowLg,
          padding: 18,
          color: theme.foreground,
        }}
        className="relative z-10 flex flex-col gap-3.5 overflow-y-auto cpui-scroll animate-cpui-dialog"
      >
        {(title || description) && (
          <div className="flex flex-col gap-1 pr-6">
            {title && (
              <h2
                className="cpui-desktop-chrome font-semibold tracking-tight m-0"
                style={{
                  fontSize: (theme.fontSize + theme.fontSizeHeading) / 2,
                  color: theme.foreground,
                }}
              >
                {title}
              </h2>
            )}
            {description && (
              <p
                className="cpui-desktop-chrome m-0"
                style={{
                  fontSize: theme.fontSizeSm + 1,
                  color: theme.mutedForeground,
                }}
              >
                {description}
              </p>
            )}
          </div>
        )}
        <button
          type="button"
          onClick={onClose}
          aria-label={t('common.close')}
          style={{
            color: theme.mutedForeground,
            borderRadius: theme.radiusSm,
          }}
          className="cpui-desktop-chrome absolute top-3.5 right-3.5 w-6 h-6 inline-flex items-center justify-center border-0 bg-transparent hover:opacity-75"
        >
          <X size={14} strokeWidth={1.75} />
        </button>
        {children}
      </div>
    </div>
  );
};

/* -------------------------- CpuiAlertDialog --------------------------- */
export const CpuiAlertDialog: React.FC<{
  open: boolean;
  onCancel: () => void;
  onConfirm: () => void;
  title: string;
  description?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}> = ({
  open,
  onCancel,
  onConfirm,
  title,
  description,
  confirmLabel = 'Confirm',
  cancelLabel = 'Cancel',
  danger = false,
}) => {
  const { theme } = useCpui();

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onCancel();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onCancel]);

  if (!open) return null;

  return (
    <div
      className="absolute inset-0 z-50 flex items-center justify-center p-4"
      style={{ fontFamily: theme.fontFamily }}
    >
      <div
        onClick={onCancel}
        style={{ backgroundColor: theme.scrim }}
        className="absolute inset-0 animate-cpui-scrim"
      />
      <div
        role="alertdialog"
        aria-modal="true"
        style={{
          width: 340,
          maxWidth: '100%',
          backgroundColor: theme.surfaceElevated,
          borderRadius: theme.radiusLg,
          boxShadow: theme.shadowLg,
          padding: 18,
          color: theme.foreground,
        }}
        className="relative z-10 flex flex-col gap-3.5 animate-cpui-dialog"
      >
        <div className="flex flex-col gap-1">
          <h3
            className="cpui-desktop-chrome font-semibold m-0"
            style={{ fontSize: theme.fontSize + 1.5 }}
          >
            {title}
          </h3>
          {description && (
            <p
              className="cpui-desktop-chrome m-0 leading-relaxed"
              style={{ fontSize: theme.fontSize, color: theme.mutedForeground }}
            >
              {description}
            </p>
          )}
        </div>
        <div className="flex items-center justify-end gap-2">
          <CpuiButton variant="secondary" onClick={onCancel}>
            {cancelLabel}
          </CpuiButton>
          <CpuiButton variant={danger ? 'danger' : 'primary'} onClick={onConfirm}>
            {confirmLabel}
          </CpuiButton>
        </div>
      </div>
    </div>
  );
};

/* ----------------------------- CpuiPopover ---------------------------- */
export const CpuiPopover: React.FC<{
  open: boolean;
  onClose: () => void;
  anchorRef: React.RefObject<HTMLElement | null>;
  width?: number;
  align?: 'start' | 'end';
  children: React.ReactNode;
}> = ({ open, onClose, anchorRef, width = 260, align = 'end', children }) => {
  const { theme } = useCpui();
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        panelRef.current &&
        !panelRef.current.contains(target) &&
        !anchorRef.current?.contains(target)
      ) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open, onClose, anchorRef]);

  if (!open) return null;

  return (
    <div
      ref={panelRef}
      style={{
        width,
        backgroundColor: theme.surfaceElevated,
        borderRadius: theme.radiusLg,
        boxShadow: theme.shadowLg,
        padding: 10,
        fontFamily: theme.fontFamily,
        color: theme.foreground,
        right: align === 'end' ? 0 : undefined,
        left: align === 'start' ? 0 : undefined,
      }}
      className="absolute top-full mt-1.5 z-40 flex flex-col gap-2 animate-cpui-popover"
    >
      {children}
    </div>
  );
};

/* --------------------------- CpuiContextMenu -------------------------- */
export interface ContextMenuItem {
  id: string;
  label: string;
  icon?: React.ReactNode;
  danger?: boolean;
  shortcut?: string;
  separatorBefore?: boolean;
  onSelect: () => void;
}

export const CpuiContextMenu: React.FC<{
  position: { x: number; y: number } | null;
  items: ContextMenuItem[];
  onClose: () => void;
}> = ({ position, items, onClose }) => {
  const { theme } = useCpui();
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!position) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [position, onClose]);

  if (!position) return null;

  return (
    <div
      ref={menuRef}
      role="menu"
      style={{
        left: position.x,
        top: position.y,
        minWidth: 164,
        backgroundColor: theme.surfaceElevated,
        borderRadius: theme.radiusLg,
        boxShadow: theme.shadowLg,
        padding: 4,
        fontFamily: theme.fontFamily,
      }}
      className="absolute z-50 flex flex-col gap-0.5 animate-cpui-popover"
    >
      {items.map((item) => (
        <React.Fragment key={item.id}>
          {item.separatorBefore && <div className="h-1" />}
          <MenuRowButton
            label={item.label}
            icon={item.icon}
            danger={item.danger}
            shortcut={item.shortcut}
            onClick={() => {
              item.onSelect();
              onClose();
            }}
          />
        </React.Fragment>
      ))}
    </div>
  );
};

const MenuRowButton: React.FC<{
  label: string;
  icon?: React.ReactNode;
  danger?: boolean;
  shortcut?: string;
  onClick: () => void;
}> = ({ label, icon, danger, shortcut, onClick }) => {
  const { theme } = useCpui();
  const [hovered, setHovered] = useState(false);

  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        minHeight: theme.rowHeight,
        paddingLeft: 8,
        paddingRight: 8,
        gap: 8,
        borderRadius: theme.radiusSm,
        backgroundColor: hovered
          ? danger
            ? 'rgba(200, 55, 55, 0.1)'
            : theme.muted
          : 'transparent',
        color: danger ? theme.danger : theme.foreground,
        fontSize: theme.fontSize,
        transition: 'background-color 90ms ease',
      }}
      className="cpui-desktop-chrome w-full flex items-center justify-between border-0 outline-none text-left"
    >
      <span className="flex items-center gap-2 truncate">
        {icon && <span className="inline-flex items-center opacity-80">{icon}</span>}
        <span className="truncate">{label}</span>
      </span>
      {shortcut && (
        <span
          style={{ fontSize: theme.fontSizeSm, color: theme.mutedForeground }}
          className="ml-3 shrink-0"
        >
          {shortcut}
        </span>
      )}
    </button>
  );
};

/* ------------------------- CpuiToastContainer ------------------------- */
export const CpuiToastContainer: React.FC = () => {
  const { theme, toasts, dismissToast } = useCpui();
  if (toasts.length === 0) return null;

  return (
    <div
      className="absolute bottom-3.5 right-3.5 z-50 flex flex-col items-end gap-1.5 pointer-events-none"
      style={{ fontFamily: theme.fontFamily }}
    >
      {toasts.map((toast) => (
        <div
          key={toast.id}
          onClick={() => dismissToast(toast.id)}
          style={{
            backgroundColor: theme.surfaceElevated,
            color:
              toast.tone === 'danger'
                ? theme.danger
                : toast.tone === 'success'
                ? theme.success
                : theme.foreground,
            borderRadius: theme.radius,
            boxShadow: theme.shadowLg,
            fontSize: theme.fontSizeSm + 1,
            paddingLeft: 10,
            paddingRight: 10,
            paddingTop: 6,
            paddingBottom: 6,
          }}
          className="cpui-desktop-chrome pointer-events-auto flex items-center gap-1.5 font-medium animate-cpui-popover"
        >
          {toast.tone === 'success' && <Check size={13} strokeWidth={2} />}
          <span>{toast.message}</span>
        </div>
      ))}
    </div>
  );
};
