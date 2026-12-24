import { Bookmark, Clock, Database } from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import { ObjectTree } from '@/components/ObjectTree';
import { BookmarksPanel } from '@/components/BookmarksPanel';
import { HistoryPanel } from '@/components/HistoryPanel';

export function Sidebar({ width }: { width: number }) {
  const sidebarTab = useAppStore((s) => s.sidebarTab);
  const setSidebarTab = useAppStore((s) => s.setSidebarTab);

  return (
    <aside
      style={{ width }}
      className="shrink-0 flex flex-col border-r border-[var(--border-subtle)] bg-[var(--bg-panel)] h-full overflow-hidden"
    >
      <div className="flex border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] shrink-0">
        {[
          { id: 'explorer' as const, label: 'Objects', icon: Database },
          { id: 'bookmarks' as const, label: 'Bookmarks', icon: Bookmark },
          { id: 'history' as const, label: 'History', icon: Clock },
        ].map((t) => {
          const Icon = t.icon;
          const active = sidebarTab === t.id;
          return (
            <button
              key={t.id}
              onClick={() => setSidebarTab(t.id)}
              className={`flex-1 flex items-center justify-center gap-1 py-2 text-[11.5px] font-medium border-b-2 transition-colors ${
                active
                  ? 'border-blue-500 text-[var(--text-primary)]'
                  : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {t.label}
            </button>
          );
        })}
      </div>

      <div className="flex-1 min-h-0 overflow-hidden">
        {sidebarTab === 'explorer' && <ObjectTree />}
        {sidebarTab === 'bookmarks' && <BookmarksPanel />}
        {sidebarTab === 'history' && <HistoryPanel />}
      </div>
    </aside>
  );
}
