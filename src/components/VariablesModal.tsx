import { useState } from 'react';
import { Play, X } from 'lucide-react';

interface VariablesModalProps {
  open: boolean;
  variables: string[];
  onCancel: () => void;
  onExecute: (values: Record<string, string>) => void;
}

export function VariablesModal({ open, variables, onCancel, onExecute }: VariablesModalProps) {
  const [values, setValues] = useState<Record<string, string>>({});

  if (!open) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const out: Record<string, string> = {};
    for (const v of variables) {
      out[v] = values[v] ?? '';
    }
    onExecute(out);
  };

  return (
    <div className="fixed inset-0 z-[160] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <form
        onSubmit={handleSubmit}
        className="w-[460px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] p-5 shadow-2xl space-y-4"
      >
        <div className="flex items-center justify-between">
          <h3 className="text-[14.5px] font-semibold">Script Variables</h3>
          <button
            type="button"
            onClick={onCancel}
            className="p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <p className="text-[12px] text-[var(--text-muted)]">
          Provide values for detected placeholders (quote strings like <span className="font-mono">'active'</span> if needed).
        </p>
        <div className="space-y-2.5 max-h-[320px] overflow-y-auto">
          {variables.map((v, idx) => (
            <div key={v}>
              <label className="block text-[11.5px] font-mono text-blue-400 mb-1">
                {v}
              </label>
              <input
                autoFocus={idx === 0}
                value={values[v] ?? ''}
                onChange={(e) => setValues((p) => ({ ...p, [v]: e.target.value }))}
                placeholder={`Value for ${v}`}
                className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[12.5px] font-mono focus:outline-none focus:border-blue-500"
              />
            </div>
          ))}
        </div>
        <div className="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onClick={onCancel}
            className="px-3 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px]"
          >
            Cancel
          </button>
          <button
            type="submit"
            className="px-4 py-1.5 rounded-md bg-emerald-600 hover:bg-emerald-500 text-[12px] font-medium text-white flex items-center gap-1.5"
          >
            <Play className="w-3.5 h-3.5" /> Execute
          </button>
        </div>
      </form>
    </div>
  );
}
