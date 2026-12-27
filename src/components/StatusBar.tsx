import { Database, Layers, Shield, ShieldAlert } from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';

export function StatusBar() {
  const activeConnections = useAppStore((s) => s.activeConnections);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const vaultStatus = useAppStore((s) => s.vaultStatus);

  const activeList = Object.values(activeConnections);
  const currentTab = tabs.find((t) => t.id === activeTabId);
  const currentConn = currentTab?.connectionId
    ? activeConnections[currentTab.connectionId]
    : activeList[0];

  return (
    <footer className="h-6 shrink-0 flex items-center justify-between px-3 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[11px] text-[var(--text-muted)] select-none">
      <div className="flex items-center gap-3 min-w-0">
        <span className="inline-flex items-center gap-1.5 truncate">
          <span
            className={`w-2 h-2 rounded-full shrink-0 ${
              activeList.length > 0
                ? 'bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.7)]'
                : 'bg-[var(--border-strong)]'
            }`}
          />
          {currentConn ? (
            <span className="truncate text-[var(--text-secondary)]">
              {currentConn.profileName}
              <span className="text-[var(--text-muted)] font-mono ml-1">/{currentConn.database}</span>
            </span>
          ) : (
            <span>No active connection</span>
          )}
        </span>

        {currentTab && (
          <span className="hidden sm:inline-flex items-center gap-1 pl-3 border-l border-[var(--border-subtle)]">
            <Layers className="w-3 h-3 text-[var(--text-muted)]" />
            <span className="capitalize">{currentTab.kind.replace('-', ' ')}</span>
            <span className="text-[var(--text-muted)]">· {tabs.length} tabs</span>
          </span>
        )}
      </div>

      <div className="flex items-center gap-3 shrink-0">
        <span className="hidden md:inline-flex items-center gap-1.5">
          <kbd className="kbd-chip">Ctrl+B</kbd>
          <span>Sidebar</span>
          <kbd className="kbd-chip ml-1">Ctrl+N</kbd>
          <span>New SQL</span>
          <kbd className="kbd-chip ml-1">Ctrl+W</kbd>
          <span>Close Tab</span>
        </span>

        <span className="inline-flex items-center gap-1 pl-3 border-l border-[var(--border-subtle)]">
          {vaultStatus?.protected ? (
            <>
              <Shield className="w-3 h-3 text-emerald-400" />
              <span className="text-[var(--text-secondary)]">Vault Encrypted</span>
            </>
          ) : (
            <>
              <ShieldAlert className="w-3 h-3 text-amber-400" />
              <span>Vault Open</span>
            </>
          )}
        </span>

        <span className="inline-flex items-center gap-1 pl-3 border-l border-[var(--border-subtle)]">
          <Database className="w-3 h-3 text-blue-400" />
          <span className="tabular-nums">{activeList.length} live</span>
        </span>
      </div>
    </footer>
  );
}
