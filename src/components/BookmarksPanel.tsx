import { Bookmark, Play, Trash2 } from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

export function BookmarksPanel() {
  const bookmarks = useAppStore((s) => s.bookmarks);
  const refreshBookmarks = useAppStore((s) => s.refreshBookmarks);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const handleDelete = async (id: string) => {
    try {
      await api.deleteBookmark(id);
      await refreshBookmarks();
    } catch (e) {
      pushToast('error', 'Failed to delete bookmark', extractErrorMessage(e));
    }
  };

  if (bookmarks.length === 0) {
    return (
      <div className="p-4 text-center text-[12px] text-[var(--text-muted)]">
        <Bookmark className="w-6 h-6 mx-auto mb-2 opacity-40" />
        No saved SQL bookmarks yet. Click the bookmark icon in any SQL tab to save reusable scripts.
      </div>
    );
  }

  return (
    <div className="p-2 space-y-1.5 overflow-y-auto">
      {bookmarks.map((bm) => (
        <div
          key={bm.id}
          className="group rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)] p-2"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-[12px] font-medium truncate text-[var(--text-primary)]">
              {bm.name}
            </span>
            <div className="flex items-center gap-0.5 opacity-70 group-hover:opacity-100">
              <button
                onClick={() =>
                  openSqlTab({
                    connectionId: bm.connectionId ?? undefined,
                    database: bm.database ?? undefined,
                    sql: bm.sql,
                    title: bm.name,
                  })
                }
                className="p-1 rounded hover:bg-[var(--bg-hover)] text-emerald-400"
                title="Open in SQL Tab"
              >
                <Play className="w-3 h-3" />
              </button>
              <button
                onClick={() => handleDelete(bm.id)}
                className="p-1 rounded hover:bg-[var(--bg-hover)] text-rose-400"
                title="Delete"
              >
                <Trash2 className="w-3 h-3" />
              </button>
            </div>
          </div>
          {bm.folder && (
            <div className="text-[10.5px] text-blue-400 mt-0.5">{bm.folder}</div>
          )}
          <pre className="mt-1 text-[10.5px] font-mono text-[var(--text-muted)] line-clamp-2 whitespace-pre-wrap break-all">
            {bm.sql}
          </pre>
        </div>
      ))}
    </div>
  );
}
