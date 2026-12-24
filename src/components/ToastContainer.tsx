import { AlertCircle, AlertTriangle, CheckCircle2, Copy, Info, X } from 'lucide-react';
import { copyToClipboard } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

export function ToastContainer() {
  const toasts = useAppStore((s) => s.toasts);
  const dismissToast = useAppStore((s) => s.dismissToast);

  if (toasts.length === 0) return null;

  return (
    <div className="fixed bottom-4 right-4 z-[200] flex flex-col gap-2 w-[360px] pointer-events-none">
      {toasts.map((t) => {
        const icon =
          t.kind === 'success' ? (
            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
          ) : t.kind === 'error' ? (
            <AlertCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
          ) : t.kind === 'warning' ? (
            <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
          ) : (
            <Info className="w-4 h-4 text-blue-400 shrink-0 mt-0.5" />
          );
        const border =
          t.kind === 'success'
            ? 'border-emerald-500/40'
            : t.kind === 'error'
              ? 'border-rose-500/40'
              : t.kind === 'warning'
                ? 'border-amber-500/40'
                : 'border-blue-500/40';
        return (
          <div
            key={t.id}
            className={`pointer-events-auto flex items-start gap-2.5 rounded-lg border ${border} bg-[var(--bg-elevated)] px-3 py-2.5 shadow-xl`}
          >
            {icon}
            <div className="min-w-0 flex-1">
              <div className="text-[12.5px] font-medium text-[var(--text-primary)] leading-snug selectable select-text cursor-text">
                {t.title}
              </div>
              {t.detail && (
                <div className="mt-0.5 text-[11.5px] text-[var(--text-secondary)] break-words leading-snug selectable select-text cursor-text">
                  {t.detail}
                </div>
              )}
            </div>
            {(t.kind === 'error' || t.kind === 'warning') && (
              <button
                onClick={async () => {
                  const text = t.detail ? `${t.title}\n${t.detail}` : t.title;
                  await copyToClipboard(text);
                }}
                className="text-[var(--text-muted)] hover:text-[var(--text-primary)] p-0.5 rounded"
                title="Copy message"
              >
                <Copy className="w-3.5 h-3.5" />
              </button>
            )}
            <button
              onClick={() => dismissToast(t.id)}
              className="text-[var(--text-muted)] hover:text-[var(--text-primary)] p-0.5 rounded"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
