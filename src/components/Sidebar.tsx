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
      <div className="p-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] shrink-0">
        <div className="flex gap-1 p-0.5 rounded-lg bg-[var(--bg-app)]/80 border border-[var(--border-subtle)]">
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
                className={`flex-1 flex items-center justify-center gap-1.5 py-1.5 rounded-md text-[11.5px] font-medium transition-all ${
                  active
                    ? 'bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm border border-[var(--border-subtle)]'
                    : 'text-[var(--text-muted)] hover:text-[var(--text-secondary)] border border-transparent'
                }`}
              >
                <Icon className={`w-3.5 h-3.5 ${active ? 'text-blue-400' : ''}`} />
                {t.label}
              </button>
            );
          })}
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-hidden">
        {sidebarTab === 'explorer' && <ObjectTree />}
        {sidebarTab === 'bookmarks' && <BookmarksPanel />}
        {sidebarTab === 'history' && <HistoryPanel />}
      </div>
    </aside>
  );
}
