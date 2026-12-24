import { useState } from 'react';
import { FolderOpen, Upload, X } from 'lucide-react';
import { PG_COMMON_TYPES } from '@/lib/sqlHelpers';
import { api, extractErrorMessage, pickOpenFile } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ImportColumnMapping, ImportPreview } from '@/types/database';

export function ImportModal() {
  const modal = useAppStore((s) => s.importModal);
  const close = useAppStore((s) => s.closeImportModal);
  const refreshSchemaObjects = useAppStore((s) => s.refreshSchemaObjects);
  const refreshAutocomplete = useAppStore((s) => s.refreshAutocomplete);
  const pushToast = useAppStore((s) => s.pushToast);

  const [filePath, setFilePath] = useState('');
  const [format, setFormat] = useState<'csv' | 'json'>('csv');
  const [delimiter, setDelimiter] = useState(',');
  const [hasHeader, setHasHeader] = useState(true);
  const [targetSchema, setTargetSchema] = useState('public');
  const [targetTable, setTargetTable] = useState('');
  const [createTable, setCreateTable] = useState(true);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [mappings, setMappings] = useState<ImportColumnMapping[]>([]);
  const [busy, setBusy] = useState(false);

  if (!modal.open || !modal.connectionId) return null;

  const effectiveSchema = targetSchema || modal.schema || 'public';
  const effectiveTable = targetTable || modal.table || 'imported_data';

  const handleBrowse = async () => {
    const path = await pickOpenFile(['csv', 'tsv', 'json']);
    if (!path) return;
    const detectedFmt: 'csv' | 'json' = path.toLowerCase().endsWith('.json') ? 'json' : 'csv';
    setFilePath(path);
    setFormat(detectedFmt);
    if (!targetTable && !modal.table) {
      const base = path.split(/[/\\]/).pop()?.replace(/\.[^.]+$/, '') ?? 'imported_data';
      setTargetTable(base.replace(/[^A-Za-z0-9_]/g, '_').toLowerCase());
    }
    try {
      const prev = await api.previewImport(path, detectedFmt, hasHeader, delimiter);
      setPreview(prev);
      setMappings(
        prev.guessedColumns.map((g, i) => ({
          sourceIndex: i,
          targetColumn: g.sourceName.replace(/[^A-Za-z0-9_]/g, '_').toLowerCase(),
          dataType: g.inferredType,
          skip: false,
        })),
      );
    } catch (e) {
      pushToast('error', 'Failed to preview file', extractErrorMessage(e));
    }
  };

  const handleImport = async () => {
    if (!filePath || mappings.length === 0) return;
    setBusy(true);
    try {
      const res = await api.executeImport(modal.connectionId!, modal.database, {
        filePath,
        format,
        schema: effectiveSchema,
        table: effectiveTable,
        createTable,
        hasHeader,
        csvDelimiter: delimiter,
        batchSize: 100,
        mappings,
      });
      if (res.errors.length > 0) {
        pushToast('error', 'Import rolled back', res.errors[0]);
      } else {
        pushToast(
          'success',
          `Imported ${res.rowsInserted.toLocaleString()} rows into ${effectiveSchema}.${effectiveTable}`,
          `${res.durationMs}ms${res.createdTable ? ' (created table)' : ''}`,
        );
        await Promise.all([
          refreshSchemaObjects(modal.connectionId!, modal.database, effectiveSchema),
          refreshAutocomplete(modal.connectionId!, modal.database),
        ]);
        close();
      }
    } catch (e) {
      pushToast('error', 'Import failed', extractErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[155] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <div className="w-[740px] max-h-[86vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <h3 className="text-[14.5px] font-semibold">Import CSV / JSON</h3>
          <button onClick={close} className="p-1 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] rounded">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-4 text-[12px]">
          <div className="flex gap-2">
            <input
              value={filePath}
              readOnly
              placeholder="Choose a CSV or JSON file..."
              className="flex-1 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 font-mono"
            />
            <button
              onClick={handleBrowse}
              className="px-3.5 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] flex items-center gap-1.5"
            >
              <FolderOpen className="w-3.5 h-3.5" /> Browse File
            </button>
          </div>

          <div className="grid grid-cols-4 gap-3">
            <div>
              <label className="block text-[11px] text-[var(--text-muted)] mb-1">Schema</label>
              <input
                value={effectiveSchema}
                onChange={(e) => setTargetSchema(e.target.value)}
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2.5 py-1 font-mono"
              />
            </div>
            <div className="col-span-2">
              <label className="block text-[11px] text-[var(--text-muted)] mb-1">Target Table</label>
              <input
                value={effectiveTable}
                onChange={(e) => setTargetTable(e.target.value)}
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2.5 py-1 font-mono"
              />
            </div>
            <div className="flex items-end pb-1">
              <label className="flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={createTable}
                  onChange={(e) => setCreateTable(e.target.checked)}
                  className="accent-blue-500"
                />
                Create if missing
              </label>
            </div>
          </div>

          {format === 'csv' && (
            <div className="flex items-center gap-4">
              <label className="flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={hasHeader}
                  onChange={(e) => setHasHeader(e.target.checked)}
                  className="accent-blue-500"
                />
                First row is header
              </label>
              <div className="flex items-center gap-2">
                <span className="text-[var(--text-muted)]">Delimiter</span>
                <input
                  value={delimiter}
                  onChange={(e) => setDelimiter(e.target.value)}
                  className="w-16 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-0.5 font-mono"
                />
              </div>
            </div>
          )}

          {preview && (
            <>
              <div>
                <div className="text-[11.5px] font-medium text-[var(--text-secondary)] mb-1.5">
                  Column Mapping ({preview.totalRowsEstimate.toLocaleString()} rows detected)
                </div>
                <div className="border border-[var(--border-subtle)] rounded-md overflow-hidden">
                  <table className="w-full border-collapse text-[11.5px]">
                    <thead className="bg-[var(--bg-elevated)] text-[var(--text-muted)]">
                      <tr>
                        <th className="p-1.5 text-center w-12">Import</th>
                        <th className="p-1.5 text-left">Source Column</th>
                        <th className="p-1.5 text-left">Target Column</th>
                        <th className="p-1.5 text-left">PostgreSQL Type</th>
                      </tr>
                    </thead>
                    <tbody>
                      {mappings.map((m, i) => (
                        <tr key={i} className="border-t border-[var(--border-subtle)]">
                          <td className="p-1.5 text-center">
                            <input
                              type="checkbox"
                              checked={!m.skip}
                              onChange={(e) =>
                                setMappings((prev) =>
                                  prev.map((x, j) => (j === i ? { ...x, skip: !e.target.checked } : x)),
                                )
                              }
                              className="accent-blue-500"
                            />
                          </td>
                          <td className="p-1.5 font-mono text-[var(--text-secondary)]">
                            {preview.headers[m.sourceIndex]}
                          </td>
                          <td className="p-1.5">
                            <input
                              value={m.targetColumn}
                              onChange={(e) =>
                                setMappings((prev) =>
                                  prev.map((x, j) => (j === i ? { ...x, targetColumn: e.target.value } : x)),
                                )
                              }
                              className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-0.5 font-mono"
                            />
                          </td>
                          <td className="p-1.5">
                            <input
                              list="import-pg-types"
                              value={m.dataType}
                              onChange={(e) =>
                                setMappings((prev) =>
                                  prev.map((x, j) => (j === i ? { ...x, dataType: e.target.value } : x)),
                                )
                              }
                              className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-0.5 font-mono"
                            />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  <datalist id="import-pg-types">
                    {PG_COMMON_TYPES.map((t) => (
                      <option key={t} value={t} />
                    ))}
                  </datalist>
                </div>
              </div>

              <div>
                <div className="text-[11px] text-[var(--text-muted)] mb-1">Sample Preview (first rows)</div>
                <div className="overflow-x-auto border border-[var(--border-subtle)] rounded-md max-h-40">
                  <table className="w-max min-w-full font-mono text-[11px]">
                    <thead className="bg-[var(--bg-elevated)]">
                      <tr>
                        {preview.headers.map((h, i) => (
                          <th key={i} className="px-2 py-1 text-left border-r border-[var(--border-subtle)]">{h}</th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {preview.sampleRows.slice(0, 6).map((r, ri) => (
                        <tr key={ri} className="border-t border-[var(--border-subtle)]">
                          {r.map((c, ci) => (
                            <td key={ci} className="px-2 py-0.5 border-r border-[var(--border-subtle)] max-w-[160px] truncate">{c}</td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </>
          )}
        </div>

        <div className="flex justify-end gap-2 px-5 py-3 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <button onClick={close} className="px-3.5 py-1.5 rounded-md border border-[var(--border-strong)] text-[12px]">
            Cancel
          </button>
          <button
            disabled={busy || !preview}
            onClick={handleImport}
            className="px-4 py-1.5 rounded-md bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-[12px] font-medium flex items-center gap-1.5"
          >
            <Upload className="w-3.5 h-3.5" />
            {busy ? 'Importing...' : 'Execute Import'}
          </button>
        </div>
      </div>
    </div>
  );
}
