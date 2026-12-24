import {
  Activity,
  FileCode2,
  GitFork,
  Home,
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
  const connections = useAppStore((s) => s.connections);

  return (
    <div className="h-9 shrink-0 flex items-center overflow-x-auto bg-[var(--bg-panel)] border-b border-[var(--border-subtle)]">
      {tabs.map((tab) => {
        const active = tab.id === activeTabId;
        const connColor = tab.connectionId
          ? connections.find((c) => c.id === tab.connectionId)?.color
          : undefined;
        return (
          <div
            key={tab.id}
            onClick={() => setActiveTab(tab.id)}
            className={`group relative h-full flex items-center gap-1.5 px-3 border-r border-[var(--border-subtle)] cursor-pointer text-[12px] max-w-[220px] shrink-0 transition-colors ${
              active
                ? 'bg-[var(--bg-app)] text-[var(--text-primary)] font-medium'
                : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-secondary)]'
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
                className="ml-1 p-0.5 rounded opacity-60 group-hover:opacity-100 hover:bg-[var(--bg-active)]"
                title="Close tab"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
