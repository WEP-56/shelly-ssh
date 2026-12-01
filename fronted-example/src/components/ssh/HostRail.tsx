import React, { useMemo, useState } from 'react';
import { Plus, Search } from 'lucide-react';
import { useCpui } from '../cpui/CpuiContext';
import { CpuiButton } from '../cpui/CpuiButton';
import {
  CpuiSidebarItem,
  CpuiSidebarLabel,
  CpuiTextInput,
} from '../cpui/CpuiControls';
import type { HostProfile } from '../../data/sshData';

interface HostRailProps {
  hosts: HostProfile[];
  selectedHostId: string;
  activeSessionHostIds: string[];
  onConnectHost: (host: HostProfile, forceNewTab?: boolean) => void;
  onNewHost: () => void;
  onHostContextMenu: (host: HostProfile, e: React.MouseEvent) => void;
}

export const HostRail: React.FC<HostRailProps> = ({
  hosts,
  selectedHostId,
  activeSessionHostIds,
  onConnectHost,
  onNewHost,
  onHostContextMenu,
}) => {
  const { theme, t } = useCpui();
  const [query, setQuery] = useState('');

  const grouped = useMemo(() => {
    const q = query.trim().toLowerCase();
    const filtered = q
      ? hosts.filter(
          (h) =>
            h.alias.toLowerCase().includes(q) ||
            h.hostname.toLowerCase().includes(q) ||
            h.group.toLowerCase().includes(q)
        )
      : hosts;

    const map = new Map<string, HostProfile[]>();
    for (const h of filtered) {
      const list = map.get(h.group) ?? [];
      list.push(h);
      map.set(h.group, list);
    }
    return Array.from(map.entries());
  }, [hosts, query]);

  return (
    <aside
      style={{
        width: 192,
        backgroundColor: theme.muted,
        borderRadius: theme.radiusLg,
        padding: 8,
        fontFamily: theme.fontFamily,
      }}
      className="cpui-desktop-chrome relative flex flex-col gap-2 shrink-0 h-full overflow-hidden"
    >
      {/* Compact raised filter input */}
      <CpuiTextInput
        value={query}
        onChange={setQuery}
        placeholder={t('rail.filterPlaceholder')}
        size="small"
        surface="raised"
        clearable
        icon={<Search size={12.5} strokeWidth={1.8} />}
      />

      {/* Minimal host list: only status dot + alias */}
      <div className="flex-1 overflow-y-auto cpui-scroll flex flex-col gap-0.5 pr-0.5">
        {grouped.map(([group, items]) => (
          <div key={group} className="flex flex-col gap-0.5 mb-1">
            <CpuiSidebarLabel>
              {t(`group.${group}`) === `group.${group}` ? group : t(`group.${group}`)}
            </CpuiSidebarLabel>
            {items.map((host) => {
              const isSelected = host.id === selectedHostId;
              const isLive = activeSessionHostIds.includes(host.id);
              const dotColor = isLive
                ? theme.success
                : host.status === 'online'
                ? theme.foreground
                : theme.mutedForeground;

              return (
                <CpuiSidebarItem
                  key={host.id}
                  label={host.alias}
                  selected={isSelected}
                  onClick={() => onConnectHost(host, false)}
                  onDoubleClick={() => onConnectHost(host, true)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    onHostContextMenu(host, e);
                  }}
                  icon={
                    <span
                      style={{
                        width: 6,
                        height: 6,
                        borderRadius: 9999,
                        backgroundColor: dotColor,
                        opacity: isLive ? 1 : host.status === 'online' ? 0.55 : 0.28,
                      }}
                    />
                  }
                  rightSlot={isLive ? '●' : undefined}
                />
              );
            })}
          </div>
        ))}

        {grouped.length === 0 && (
          <div
            style={{
              fontSize: theme.fontSizeSm,
              color: theme.mutedForeground,
              padding: '20px 8px',
            }}
            className="text-center"
          >
            {t('common.noHosts')}
          </div>
        )}
      </div>

      {/* Bottom minimalist New Host action */}
      <CpuiButton
        variant="soft"
        size="small"
        wFill
        icon={<Plus size={13} strokeWidth={1.8} />}
        onClick={onNewHost}
      >
        {t('rail.newHost')}
      </CpuiButton>
    </aside>
  );
};
