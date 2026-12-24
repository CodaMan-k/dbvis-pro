import { CheckCircle2, Clock, Play, Trash2, XCircle } from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

export function HistoryPanel() {
  const history = useAppStore((s) => s.history);
  const refreshHistory = useAppStore((s) => s.refreshHistory);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const handleClear = async () => {
    try {
      await api.clearHistory();
      await refreshHistory();
    } catch (e) {
      pushToast('error', 'Failed to clear history', extractErrorMessage(e));
    }
  };

  return (
    <div className="flex flex-col h-full">
      <div className="flex items-center justify-between px-3 py-1.5 border-b border-[var(--border-subtle)] text-[11px] text-[var(--text-muted)]">
        <span>{history.length} queries</span>
        {history.length > 0 && (
          <button
            onClick={handleClear}
            className="flex items-center gap-1 hover:text-rose-400 transition-colors"
          >
            <Trash2 className="w-3 h-3" /> Clear
          </button>
        )}
      </div>

      {history.length === 0 ? (
        <div className="p-4 text-center text-[12px] text-[var(--text-muted)]">
          <Clock className="w-6 h-6 mx-auto mb-2 opacity-40" />
          Executed queries will appear here automatically.
        </div>
      ) : (
        <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
          {history.map((h) => (
            <div
              key={h.id}
              onClick={() =>
                openSqlTab({
                  connectionId: h.connectionId,
                  database: h.database,
                  sql: h.sql,
                })
              }
              className="group rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] hover:border-blue-500/40 p-2 cursor-pointer"
            >
              <div className="flex items-center justify-between gap-2 text-[10.5px]">
                <span className="flex items-center gap-1 text-[var(--text-secondary)] truncate">
                  {h.status === 'ok' ? (
                    <CheckCircle2 className="w-3 h-3 text-emerald-400 shrink-0" />
                  ) : (
                    <XCircle className="w-3 h-3 text-rose-400 shrink-0" />
                  )}
                  <span className="truncate">{h.database}</span>
                </span>
                <span className="text-[var(--text-muted)] tabular-nums shrink-0 flex items-center gap-1">
                  {h.durationMs}ms
                  <Play className="w-2.5 h-2.5 opacity-0 group-hover:opacity-100 text-blue-400" />
                </span>
              </div>
              <pre className="mt-1 text-[10.5px] font-mono text-[var(--text-primary)] line-clamp-2 whitespace-pre-wrap break-all">
                {h.sql}
              </pre>
              {h.error && (
                <div className="mt-1 text-[10px] text-rose-400 truncate">{h.error}</div>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
