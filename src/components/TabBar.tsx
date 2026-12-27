import {
  Activity,
  FileCode2,
  GitFork,
  Home,
  Plus,
  Table2,
  Workflow,
  X,
} from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import type { WorkspaceTab } from '@/types/workspace';

function tabIcon(kind: WorkspaceTab['kind']) {
  switch (kind) {
    case 'welcome':
      return <Home className="w-3.5 h-3.5 text-blue-400 shrink-0" />;
    case 'sql':
      return <FileCode2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />;
    case 'table':
      return <Table2 className="w-3.5 h-3.5 text-sky-400 shrink-0" />;
    case 'erd':
      return <GitFork className="w-3.5 h-3.5 text-cyan-400 shrink-0" />;
    case 'query-builder':
      return <Workflow className="w-3.5 h-3.5 text-violet-400 shrink-0" />;
    case 'monitor':
      return <Activity className="w-3.5 h-3.5 text-amber-400 shrink-0" />;
  }
}

export function TabBar() {
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const closeTab = useAppStore((s) => s.closeTab);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const connections = useAppStore((s) => s.connections);
  const activeConnections = useAppStore((s) => s.activeConnections);

  const currentTab = tabs.find((t) => t.id === activeTabId);
  const firstActive = Object.values(activeConnections)[0];
  const ctxConnId = currentTab?.connectionId || firstActive?.connectionId;
  const ctxDb = currentTab?.database || (ctxConnId ? activeConnections[ctxConnId]?.database : undefined);

  return (
    <div className="h-9 shrink-0 flex items-center overflow-x-auto bg-[var(--bg-panel)] border-b border-[var(--border-subtle)] select-none">
      {tabs.map((tab) => {
        const active = tab.id === activeTabId;
        const connColor = tab.connectionId
          ? connections.find((c) => c.id === tab.connectionId)?.color
          : undefined;
        return (
          <div
            key={tab.id}
            onClick={() => setActiveTab(tab.id)}
            onAuxClick={(e) => {
              if (e.button === 1 && tabs.length > 1) {
                e.preventDefault();
                closeTab(tab.id);
              }
            }}
            className={`group relative h-full flex items-center gap-1.5 px-3 border-r border-[var(--border-subtle)] cursor-pointer text-[12px] max-w-[230px] shrink-0 transition-colors ${
              active
                ? 'bg-[var(--bg-app)] text-[var(--text-primary)] font-medium'
                : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]/70 hover:text-[var(--text-secondary)]'
            }`}
          >
            {active && (
              <span
                className="absolute top-0 left-0 right-0 h-[2px]"
                style={{ backgroundColor: connColor || 'var(--accent)' }}
              />
            )}
            {tabIcon(tab.kind)}
            <span className="truncate">{tab.title}</span>
            {tabs.length > 1 && (
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  closeTab(tab.id);
                }}
                className="ml-1 p-0.5 rounded opacity-45 group-hover:opacity-100 hover:bg-[var(--bg-active)] transition-opacity"
                title="Close tab (Ctrl+W)"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>
        );
      })}

      <button
        onClick={() => openSqlTab({ connectionId: ctxConnId, database: ctxDb })}
        className="h-7 w-7 ml-1 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors shrink-0"
        title="New SQL Tab (Ctrl+N)"
      >
        <Plus className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}
