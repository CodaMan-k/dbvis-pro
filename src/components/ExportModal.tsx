import { useState } from 'react';
import { Download, X } from 'lucide-react';
import { api, extractErrorMessage, pickSaveFile } from '@/lib/tauri';
import { formatBytes } from '@/lib/sqlHelpers';
import { useAppStore } from '@/store/useAppStore';

type ExportFmt = 'csv' | 'tsv' | 'json' | 'sql' | 'xml' | 'xlsx' | 'markdown';

export function ExportModal() {
  const modal = useAppStore((s) => s.exportModal);
  const close = useAppStore((s) => s.closeExportModal);
  const pushToast = useAppStore((s) => s.pushToast);

  const [format, setFormat] = useState<ExportFmt>('csv');
  const [includeHeaders, setIncludeHeaders] = useState(true);
  const [delimiter, setDelimiter] = useState(',');
  const [batchSize, setBatchSize] = useState(100);
  const [maxRows, setMaxRows] = useState(100000);
  const [busy, setBusy] = useState(false);

  if (!modal.open || !modal.connectionId) return null;

  const handleExport = async () => {
    const ext = format === 'markdown' ? 'md' : format;
    const filePath = await pickSaveFile(`${modal.defaultFileName || 'export'}.${ext}`, [ext]);
    if (!filePath) return;

    setBusy(true);
    try {
      const res = await api.exportData(modal.connectionId!, modal.database, {
        format,
        filePath,
        schema: modal.schema ?? null,
        table: modal.table ?? null,
        sql: modal.sql ?? null,
        includeHeaders,
        csvDelimiter: delimiter,
        sqlBatchSize: batchSize,
        maxRows,
      });
      pushToast(
        'success',
        `Exported ${res.rowsExported.toLocaleString()} rows`,
        `${formatBytes(res.bytesWritten)} written in ${res.durationMs}ms`,
      );
      close();
    } catch (e) {
      pushToast('error', 'Export failed', extractErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[155] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <div className="w-[460px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] p-5 shadow-2xl space-y-4">
        <div className="flex items-center justify-between">
          <h3 className="text-[14.5px] font-semibold">Export Data</h3>
          <button onClick={close} className="p-1 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] rounded">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="text-[12px] text-[var(--text-secondary)]">
          Source:{' '}
          <span className="font-mono text-blue-400">
            {modal.table ? `${modal.schema}.${modal.table}` : 'Query Result'}
          </span>
        </div>

        <div className="grid grid-cols-4 gap-2">
          {(['csv', 'xlsx', 'json', 'sql', 'xml', 'tsv', 'markdown'] as ExportFmt[]).map((fmt) => (
            <button
              key={fmt}
              onClick={() => setFormat(fmt)}
              className={`py-2 rounded-md border text-[11.5px] font-medium uppercase transition-colors ${
                format === fmt
                  ? 'border-blue-500 bg-blue-500/20 text-blue-300'
                  : 'border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]'
              }`}
            >
              {fmt === 'markdown' ? 'MD' : fmt}
            </button>
          ))}
        </div>

        <div className="space-y-2.5 text-[12px]">
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={includeHeaders}
              onChange={(e) => setIncludeHeaders(e.target.checked)}
              className="accent-blue-500"
            />
            Include column headers
          </label>
          {format === 'csv' && (
            <div className="flex items-center gap-3">
              <span className="text-[var(--text-secondary)] w-28">Delimiter</span>
              <input
                value={delimiter}
                onChange={(e) => setDelimiter(e.target.value)}
                className="w-20 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono"
              />
            </div>
          )}
          {format === 'sql' && (
            <div className="flex items-center gap-3">
              <span className="text-[var(--text-secondary)] w-28">Batch Size</span>
              <input
                type="number"
                value={batchSize}
                onChange={(e) => setBatchSize(Number(e.target.value) || 100)}
                className="w-24 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono"
              />
            </div>
          )}
          <div className="flex items-center gap-3">
            <span className="text-[var(--text-secondary)] w-28">Max Rows</span>
            <input
              type="number"
              value={maxRows}
              onChange={(e) => setMaxRows(Number(e.target.value) || 100000)}
              className="w-32 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono"
            />
          </div>
        </div>

        <div className="flex justify-end gap-2 pt-2">
          <button
            onClick={close}
            className="px-3.5 py-1.5 rounded-md border border-[var(--border-strong)] text-[12px]"
          >
            Cancel
          </button>
          <button
            disabled={busy}
            onClick={handleExport}
            className="px-4 py-1.5 rounded-md bg-blue-600 hover:bg-blue-500 disabled:opacity-50 text-white text-[12px] font-medium flex items-center gap-1.5"
          >
            <Download className="w-3.5 h-3.5" />
            {busy ? 'Exporting...' : 'Choose File & Export'}
          </button>
        </div>
      </div>
    </div>
  );
}
