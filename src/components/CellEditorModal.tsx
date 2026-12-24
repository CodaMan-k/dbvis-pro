import { useState } from 'react';
import { Braces, Copy, FileText, Hash, X } from 'lucide-react';
import { copyToClipboard } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

interface CellEditorModalProps {
  open: boolean;
  columnName: string;
  dataType: string;
  value: unknown;
  editable?: boolean;
  onClose: () => void;
  onSave?: (newValue: unknown) => void;
}

export function CellEditorModal({
  open,
  columnName,
  dataType,
  value,
  editable = false,
  onClose,
  onSave,
}: CellEditorModalProps) {
  const pushToast = useAppStore((s) => s.pushToast);

  const isJson =
    dataType.toLowerCase().includes('json') ||
    (typeof value === 'object' && value !== null);
  const isBinary =
    dataType.toLowerCase() === 'bytea' ||
    (typeof value === 'string' && value.startsWith('\\x'));

  const initialText =
    value === null || value === undefined
      ? ''
      : typeof value === 'string'
        ? value
        : JSON.stringify(value, null, 2);

  const [text, setText] = useState(initialText);
  const [isNull, setIsNull] = useState(value === null || value === undefined);
  const [mode, setMode] = useState<'text' | 'json' | 'hex'>(
    isJson ? 'json' : isBinary ? 'hex' : 'text',
  );
  const [error, setError] = useState('');

  if (!open) return null;

  const formatHexDump = (hexStr: string) => {
    const clean = hexStr.replace(/^\\x/i, '').replace(/\s+/g, '');
    const lines: string[] = [];
    for (let i = 0; i < clean.length; i += 32) {
      const slice = clean.slice(i, i + 32);
      const bytes: string[] = [];
      let ascii = '';
      for (let j = 0; j < slice.length; j += 2) {
        const b = slice.slice(j, j + 2);
        bytes.push(b.padEnd(2, ' '));
        const code = parseInt(b, 16);
        ascii += code >= 32 && code <= 126 ? String.fromCharCode(code) : '.';
      }
      const offset = (i / 2).toString(16).padStart(8, '0');
      lines.push(`${offset}  ${bytes.join(' ').padEnd(47, ' ')}  |${ascii}|`);
    }
    return lines.join('\n') || '(empty binary)';
  };

  const handleSave = () => {
    if (!onSave) return;
    if (isNull) {
      onSave(null);
      onClose();
      return;
    }
    if (isJson) {
      try {
        const parsed = JSON.parse(text);
        onSave(parsed);
        onClose();
      } catch (e) {
        setError(`Invalid JSON: ${(e as Error).message}`);
      }
      return;
    }
    onSave(text);
    onClose();
  };

  const handlePrettifyJson = () => {
    try {
      setText(JSON.stringify(JSON.parse(text), null, 2));
      setError('');
    } catch (e) {
      setError(`Invalid JSON: ${(e as Error).message}`);
    }
  };

  return (
    <div className="fixed inset-0 z-[160] flex items-center justify-center bg-black/65 backdrop-blur-xs">
      <div className="w-[680px] max-h-[82vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
        <div className="flex items-center justify-between px-4 py-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-mono font-semibold text-[13px] truncate">{columnName}</span>
            <span className="text-[10.5px] font-mono px-1.5 py-0.5 rounded bg-blue-500/15 text-blue-400">
              {dataType}
            </span>
          </div>
          <div className="flex items-center gap-1">
            <button
              onClick={async () => {
                await copyToClipboard(isNull ? 'NULL' : text);
                pushToast('success', 'Copied cell value');
              }}
              className="p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
              title="Copy"
            >
              <Copy className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={onClose}
              className="p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between px-4 py-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)]">
          <div className="flex items-center gap-1">
            {[
              { id: 'text' as const, label: 'Text', icon: FileText },
              { id: 'json' as const, label: 'JSON', icon: Braces },
              { id: 'hex' as const, label: 'Hex Dump', icon: Hash },
            ].map((m) => {
              const Icon = m.icon;
              return (
                <button
                  key={m.id}
                  onClick={() => setMode(m.id)}
                  className={`px-2.5 py-1 rounded text-[11.5px] flex items-center gap-1 ${
                    mode === m.id
                      ? 'bg-[var(--bg-active)] text-[var(--text-primary)] font-medium'
                      : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
                  }`}
                >
                  <Icon className="w-3 h-3" /> {m.label}
                </button>
              );
            })}
          </div>
          <div className="flex items-center gap-3">
            {mode === 'json' && !isNull && (
              <button
                onClick={handlePrettifyJson}
                className="text-[11.5px] text-blue-400 hover:underline"
              >
                Format JSON
              </button>
            )}
            {editable && (
              <label className="flex items-center gap-1.5 text-[12px] text-[var(--text-secondary)] cursor-pointer">
                <input
                  type="checkbox"
                  checked={isNull}
                  onChange={(e) => setIsNull(e.target.checked)}
                  className="accent-blue-500"
                />
                Set NULL
              </label>
            )}
          </div>
        </div>

        {error && (
          <div className="mx-4 mt-3 px-3 py-1.5 rounded bg-rose-500/15 border border-rose-500/40 text-[12px] text-rose-300">
            {error}
          </div>
        )}

        <div className="flex-1 p-4 min-h-[260px] overflow-auto">
          {isNull ? (
            <div className="h-full flex items-center justify-center text-[var(--text-muted)] italic font-mono">
              NULL
            </div>
          ) : mode === 'hex' ? (
            <pre className="w-full h-full font-mono text-[11.5px] leading-relaxed text-[var(--text-primary)] bg-[var(--bg-input)] border border-[var(--border-subtle)] rounded-md p-3 overflow-auto selectable">
              {formatHexDump(text)}
            </pre>
          ) : (
            <textarea
              value={text}
              readOnly={!editable}
              onChange={(e) => {
                setText(e.target.value);
                setError('');
              }}
              className="w-full h-full min-h-[260px] font-mono text-[12.5px] leading-relaxed text-[var(--text-primary)] bg-[var(--bg-input)] border border-[var(--border-subtle)] rounded-md p-3 focus:outline-none focus:border-blue-500 resize-none"
            />
          )}
        </div>

        <div className="flex items-center justify-between px-4 py-2.5 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <span className="text-[11px] text-[var(--text-muted)]">
            {isNull ? 'NULL' : `${text.length} chars`}
          </span>
          <div className="flex items-center gap-2">
            <button
              onClick={onClose}
              className="px-3 py-1 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px]"
            >
              Close
            </button>
            {editable && onSave && (
              <button
                onClick={handleSave}
                className="px-3.5 py-1 rounded-md bg-blue-600 hover:bg-blue-500 text-[12px] font-medium text-white"
              >
                Apply Value
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
