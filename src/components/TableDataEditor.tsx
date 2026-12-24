import { useCallback, useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  Eye,
  Filter,
  Maximize2,
  Plus,
  RefreshCw,
  Save,
  Trash2,
  Undo2,
  Upload,
  X,
} from 'lucide-react';
import { formatCellValue } from '@/lib/sqlHelpers';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type {
  ColumnInfo,
  FilterCondition,
  RowMutation,
  SortSpec,
  TableDataResponse,
} from '@/types/database';
import { CellEditorModal } from '@/components/CellEditorModal';

const OPERATORS = ['=', '!=', '<', '<=', '>', '>=', 'ILIKE', 'NOT ILIKE', 'LIKE', 'IN', 'IS NULL', 'IS NOT NULL'];

interface PendingInsert {
  tempId: string;
  values: Record<string, unknown>;
}

export function TableDataEditor({
  connectionId,
  database,
  schema,
  table,
}: {
  connectionId: string;
  database: string;
  schema: string;
  table: string;
}) {
  const pushToast = useAppStore((s) => s.pushToast);
  const openExportModal = useAppStore((s) => s.openExportModal);
  const openImportModal = useAppStore((s) => s.openImportModal);

  const [data, setData] = useState<TableDataResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [limit, setLimit] = useState(100);
  const [offset, setOffset] = useState(0);
  const [sortBy, setSortBy] = useState<SortSpec[]>([]);
  const [filters, setFilters] = useState<FilterCondition[]>([]);
  const [filterLogic, setFilterLogic] = useState<'AND' | 'OR'>('AND');
  const [showFilters, setShowFilters] = useState(false);

  // Pending edits
  const [edits, setEdits] = useState<Record<number, Record<string, unknown>>>({});
  const [deletes, setDeletes] = useState<Record<number, boolean>>({});
  const [inserts, setInserts] = useState<PendingInsert[]>([]);

  // Inline editing & modal
  const [editingCell, setEditingCell] = useState<{
    rowKind: 'existing' | 'insert';
    rowKey: number | string;
    col: ColumnInfo;
    value: string;
  } | null>(null);
  const [inspectCell, setInspectCell] = useState<{
    rowKind: 'existing' | 'insert';
    rowKey: number | string;
    col: ColumnInfo;
    value: unknown;
  } | null>(null);
  const [sqlPreview, setSqlPreview] = useState<string[] | null>(null);
  const [committing, setCommitting] = useState(false);

  const loadData = useCallback(
    async (opts?: { nextOffset?: number; nextSort?: SortSpec[]; nextFilters?: FilterCondition[] }) => {
      setLoading(true);
      try {
        const res = await api.fetchTableData(connectionId, database, {
          schema,
          table,
          limit,
          offset: opts?.nextOffset ?? offset,
          sortBy: opts?.nextSort ?? sortBy,
          filters: (opts?.nextFilters ?? filters).filter((f) => f.column),
          filterLogic,
        });
        setData(res);
        setEdits({});
        setDeletes({});
        setInserts([]);
      } catch (e) {
        pushToast('error', `Failed to load ${schema}.${table}`, extractErrorMessage(e));
      } finally {
        setLoading(false);
      }
    },
    [connectionId, database, schema, table, limit, offset, sortBy, filters, filterLogic, pushToast],
  );

  useEffect(() => {
    loadData({ nextOffset: 0 });
  }, [connectionId, database, schema, table, limit]);

  const pendingCount =
    Object.keys(edits).length +
    Object.values(deletes).filter(Boolean).length +
    inserts.length;

  const buildMutations = (): RowMutation[] => {
    if (!data) return [];
    const muts: RowMutation[] = [];

    for (const [rowIdxStr, changes] of Object.entries(edits)) {
      const idx = Number(rowIdxStr);
      if (deletes[idx] || Object.keys(changes).length === 0) continue;
      const origRow = data.rows[idx];
      if (!origRow) continue;
      const keyValues: Record<string, unknown> = {};
      for (const pk of data.primaryKeys) {
        const ci = data.columns.findIndex((c) => c.name === pk);
        if (ci >= 0) keyValues[pk] = origRow[ci];
      }
      muts.push({
        kind: 'update',
        keyValues,
        ctid: data.ctids[idx] ?? null,
        changes,
      });
    }

    for (const [rowIdxStr, isDel] of Object.entries(deletes)) {
      if (!isDel) continue;
      const idx = Number(rowIdxStr);
      const origRow = data.rows[idx];
      if (!origRow) continue;
      const keyValues: Record<string, unknown> = {};
      for (const pk of data.primaryKeys) {
        const ci = data.columns.findIndex((c) => c.name === pk);
        if (ci >= 0) keyValues[pk] = origRow[ci];
      }
      muts.push({
        kind: 'delete',
        keyValues,
        ctid: data.ctids[idx] ?? null,
      });
    }

    for (const ins of inserts) {
      muts.push({ kind: 'insert', values: ins.values });
    }

    return muts;
  };

  const handlePreviewSql = async () => {
    const muts = buildMutations();
    if (muts.length === 0) return;
    try {
      const sqls = await api.previewTableMutations(connectionId, database, schema, table, muts);
      setSqlPreview(sqls);
    } catch (e) {
      pushToast('error', 'SQL preview failed', extractErrorMessage(e));
    }
  };

  const handleCommit = async () => {
    const muts = buildMutations();
    if (muts.length === 0) return;
    setCommitting(true);
    try {
      const res = await api.applyTableMutations(connectionId, database, schema, table, muts);
      setSqlPreview(null);
      pushToast(
        'success',
        `Committed ${res.affectedRows} row change(s)`,
        `+${res.inserted} / ~${res.updated} / -${res.deleted} (${res.executionMs}ms)`,
      );
      await loadData();
    } catch (e) {
      pushToast('error', 'Commit rolled back', extractErrorMessage(e));
    } finally {
      setCommitting(false);
    }
  };

  const handleDiscard = () => {
    setEdits({});
    setDeletes({});
    setInserts([]);
  };

  const setCellValue = (
    rowKind: 'existing' | 'insert',
    rowKey: number | string,
    colName: string,
    newValue: unknown,
  ) => {
    if (rowKind === 'insert') {
      setInserts((prev) =>
        prev.map((ins) =>
          ins.tempId === rowKey
            ? { ...ins, values: { ...ins.values, [colName]: newValue } }
            : ins,
        ),
      );
    } else {
      const rIdx = Number(rowKey);
      const ci = data?.columns.findIndex((c) => c.name === colName) ?? -1;
      const orig = ci >= 0 ? data?.rows[rIdx]?.[ci] : undefined;
      setEdits((prev) => {
        const nextRow = { ...(prev[rIdx] ?? {}) };
        if (JSON.stringify(newValue) === JSON.stringify(orig)) {
          delete nextRow[colName];
        } else {
          nextRow[colName] = newValue;
        }
        const copy = { ...prev };
        if (Object.keys(nextRow).length === 0) delete copy[rIdx];
        else copy[rIdx] = nextRow;
        return copy;
      });
    }
  };

  const coerceInput = (raw: string, col: ColumnInfo): unknown => {
    if (raw === '') return col.nullable ? null : '';
    const t = col.dataType.toLowerCase();
    if (t === 'boolean' || t === 'bool') {
      if (raw.toLowerCase() === 'true' || raw === '1') return true;
      if (raw.toLowerCase() === 'false' || raw === '0') return false;
    }
    if (t === 'integer' || t === 'smallint' || t === 'int4' || t === 'int2') {
      const n = Number(raw);
      if (Number.isInteger(n)) return n;
    }
    if (t.includes('json')) {
      try {
        return JSON.parse(raw);
      } catch {
        return raw;
      }
    }
    return raw;
  };

  const handleSort = (colName: string) => {
    const existing = sortBy[0];
    const next: SortSpec[] =
      existing?.column === colName
        ? existing.direction === 'ASC'
          ? [{ column: colName, direction: 'DESC' }]
          : []
        : [{ column: colName, direction: 'ASC' }];
    setSortBy(next);
    setOffset(0);
    loadData({ nextOffset: 0, nextSort: next });
  };

  const addRow = () => {
    if (!data?.isEditable) return;
    setInserts((prev) => [
      ...prev,
      { tempId: `ins-${Date.now()}-${Math.random()}`, values: {} },
    ]);
  };

  const duplicateRow = (idx: number) => {
    if (!data?.isEditable) return;
    const orig = data.rows[idx];
    const values: Record<string, unknown> = {};
    data.columns.forEach((col, ci) => {
      if (!col.isIdentity && !col.isPrimaryKey) {
        values[col.name] = orig[ci];
      }
    });
    setInserts((prev) => [...prev, { tempId: `ins-${Date.now()}-${Math.random()}`, values }]);
  };

  const totalPages = data ? Math.max(1, Math.ceil(data.totalCount / limit)) : 1;
  const currentPage = Math.floor(offset / limit) + 1;

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)]">
      {/* Toolbar */}
      <div className="shrink-0 flex flex-wrap items-center gap-1.5 px-3 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[12px]">
        <button
          onClick={() => loadData()}
          className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[var(--text-secondary)]"
          title="Refresh"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
        </button>

        <button
          onClick={() => setShowFilters((v) => !v)}
          className={`h-7 px-2 rounded flex items-center gap-1 text-[11.5px] border ${
            showFilters || filters.length > 0
              ? 'border-blue-500/50 bg-blue-500/15 text-blue-300'
              : 'border-transparent hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]'
          }`}
        >
          <Filter className="w-3.5 h-3.5" /> Filter
          {filters.length > 0 && ` (${filters.length})`}
        </button>

        {data?.isEditable && (
          <>
            <div className="h-5 w-px bg-[var(--border-subtle)] mx-0.5" />
            <button
              onClick={addRow}
              className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[11.5px] text-emerald-400"
            >
              <Plus className="w-3.5 h-3.5" /> Add Row
            </button>
            {pendingCount > 0 && (
              <>
                <button
                  onClick={handlePreviewSql}
                  className="h-7 px-2.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[11.5px]"
                >
                  <Eye className="w-3.5 h-3.5" /> Preview SQL
                </button>
                <button
                  disabled={committing}
                  onClick={handleCommit}
                  className="h-7 px-2.5 rounded bg-emerald-600 hover:bg-emerald-500 text-white font-medium flex items-center gap-1 text-[11.5px]"
                >
                  <Save className="w-3.5 h-3.5" /> Commit ({pendingCount})
                </button>
                <button
                  onClick={handleDiscard}
                  className="h-7 px-2 rounded border border-rose-500/40 text-rose-400 hover:bg-rose-500/15 flex items-center gap-1 text-[11.5px]"
                >
                  <Undo2 className="w-3.5 h-3.5" /> Discard
                </button>
              </>
            )}
          </>
        )}

        <div className="ml-auto flex items-center gap-1.5">
          <button
            onClick={() =>
              openImportModal({ connectionId, database, schema, table })
            }
            className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[11.5px] text-[var(--text-secondary)]"
          >
            <Upload className="w-3.5 h-3.5" /> Import
          </button>
          <button
            onClick={() =>
              openExportModal({
                connectionId,
                database,
                schema,
                table,
                defaultFileName: table,
              })
            }
            className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[11.5px] text-[var(--text-secondary)]"
          >
            <Download className="w-3.5 h-3.5" /> Export
          </button>
        </div>
      </div>

      {/* Filter Bar */}
      {showFilters && data && (
        <div className="shrink-0 px-3 py-2 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] space-y-2 text-[12px]">
          <div className="flex items-center gap-2">
            <select
              value={filterLogic}
              onChange={(e) => setFilterLogic(e.target.value as 'AND' | 'OR')}
              className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 text-[11.5px]"
            >
              <option value="AND">Match ALL (AND)</option>
              <option value="OR">Match ANY (OR)</option>
            </select>
            <button
              onClick={() =>
                setFilters((f) => [
                  ...f,
                  { column: data.columns[0]?.name ?? '', operator: '=', value: '' },
                ])
              }
              className="px-2 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1"
            >
              <Plus className="w-3 h-3" /> Add Condition
            </button>
            <button
              onClick={() => {
                setOffset(0);
                loadData({ nextOffset: 0, nextFilters: filters });
              }}
              className="px-3 py-1 rounded bg-blue-600 hover:bg-blue-500 text-white text-[11.5px] font-medium"
            >
              Apply Filter
            </button>
            {filters.length > 0 && (
              <button
                onClick={() => {
                  setFilters([]);
                  setOffset(0);
                  loadData({ nextOffset: 0, nextFilters: [] });
                }}
                className="px-2 py-1 rounded text-rose-400 hover:bg-rose-500/10 text-[11.5px]"
              >
                Clear
              </button>
            )}
          </div>
          {filters.map((flt, i) => (
            <div key={i} className="flex items-center gap-2">
              <select
                value={flt.column}
                onChange={(e) =>
                  setFilters((prev) =>
                    prev.map((x, j) => (j === i ? { ...x, column: e.target.value } : x)),
                  )
                }
                className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono text-[11.5px]"
              >
                {data.columns.map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name}
                  </option>
                ))}
              </select>
              <select
                value={flt.operator}
                onChange={(e) =>
                  setFilters((prev) =>
                    prev.map((x, j) => (j === i ? { ...x, operator: e.target.value } : x)),
                  )
                }
                className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono text-[11.5px]"
              >
                {OPERATORS.map((op) => (
                  <option key={op} value={op}>
                    {op}
                  </option>
                ))}
              </select>
              {flt.operator !== 'IS NULL' && flt.operator !== 'IS NOT NULL' && (
                <input
                  value={flt.value}
                  onChange={(e) =>
                    setFilters((prev) =>
                      prev.map((x, j) => (j === i ? { ...x, value: e.target.value } : x)),
                    )
                  }
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      setOffset(0);
                      loadData({ nextOffset: 0, nextFilters: filters });
                    }
                  }}
                  placeholder={flt.operator === 'IN' ? 'a, b, c' : 'Value...'}
                  className="flex-1 max-w-xs rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2.5 py-1 font-mono text-[11.5px]"
                />
              )}
              <button
                onClick={() => setFilters((prev) => prev.filter((_, j) => j !== i))}
                className="p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Grid */}
      <div className="flex-1 overflow-auto">
        {!data ? (
          <div className="h-full flex items-center justify-center text-[var(--text-muted)] text-[12px]">
            {loading ? 'Loading rows...' : 'No data loaded.'}
          </div>
        ) : (
          <table className="w-max min-w-full border-collapse text-[12px] font-mono">
            <thead className="sticky top-0 z-10 bg-[var(--bg-elevated)]">
              <tr className="border-b border-[var(--border-strong)]">
                <th className="w-16 px-2 py-1.5 text-center text-[10.5px] text-[var(--text-muted)] border-r border-[var(--border-subtle)] font-sans">
                  #
                </th>
                {data.columns.map((col) => {
                  const activeSort = sortBy.find((s) => s.column === col.name);
                  return (
                    <th
                      key={col.name}
                      onClick={() => handleSort(col.name)}
                      className="px-2.5 py-1.5 text-left border-r border-[var(--border-subtle)] cursor-pointer hover:bg-[var(--bg-hover)] select-none min-w-[120px] max-w-[300px]"
                    >
                      <div className="flex items-center justify-between gap-1.5 font-sans">
                        <span className="font-medium text-[var(--text-primary)] truncate flex items-center gap-1">
                          {col.isPrimaryKey && (
                            <span className="text-[9px] px-1 rounded bg-amber-500/20 text-amber-400 font-bold">
                              PK
                            </span>
                          )}
                          {col.isForeignKey && (
                            <span className="text-[9px] px-1 rounded bg-blue-500/20 text-blue-400 font-bold">
                              FK
                            </span>
                          )}
                          {col.name}
                        </span>
                        {activeSort &&
                          (activeSort.direction === 'ASC' ? (
                            <ArrowUp className="w-3 h-3 text-blue-400 shrink-0" />
                          ) : (
                            <ArrowDown className="w-3 h-3 text-blue-400 shrink-0" />
                          ))}
                      </div>
                      <div className="text-[10px] font-normal text-[var(--text-muted)] truncate">
                        {col.dataType}
                        {!col.nullable && ' NOT NULL'}
                      </div>
                    </th>
                  );
                })}
              </tr>
            </thead>
            <tbody>
              {/* Pending Inserts */}
              {inserts.map((ins, i) => (
                <tr
                  key={ins.tempId}
                  style={{ backgroundColor: 'var(--row-inserted)' }}
                  className="border-b border-[var(--border-subtle)]"
                >
                  <td className="px-1.5 py-1 text-center border-r border-[var(--border-subtle)] font-sans">
                    <div className="flex items-center justify-center gap-1">
                      <span className="text-[10px] font-bold text-emerald-400">+{i + 1}</span>
                      <button
                        onClick={() => setInserts((p) => p.filter((x) => x.tempId !== ins.tempId))}
                        className="text-rose-400 hover:text-rose-300"
                        title="Remove new row"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  </td>
                  {data.columns.map((col) => {
                    const val = ins.values[col.name];
                    const isEditing =
                      editingCell?.rowKind === 'insert' &&
                      editingCell.rowKey === ins.tempId &&
                      editingCell.col.name === col.name;
                    return (
                      <td
                        key={col.name}
                        onDoubleClick={() =>
                          setEditingCell({
                            rowKind: 'insert',
                            rowKey: ins.tempId,
                            col,
                            value: formatCellValue(val),
                          })
                        }
                        className="px-2.5 py-1 border-r border-[var(--border-subtle)] max-w-[280px] truncate cursor-text"
                      >
                        {isEditing ? (
                          <input
                            autoFocus
                            value={editingCell.value}
                            onChange={(e) => setEditingCell({ ...editingCell, value: e.target.value })}
                            onBlur={() => {
                              setCellValue('insert', ins.tempId, col.name, coerceInput(editingCell.value, col));
                              setEditingCell(null);
                            }}
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                setCellValue('insert', ins.tempId, col.name, coerceInput(editingCell.value, col));
                                setEditingCell(null);
                              } else if (e.key === 'Escape') {
                                setEditingCell(null);
                              }
                            }}
                            className="w-full bg-[var(--bg-input)] border border-blue-500 rounded px-1 py-0.5 focus:outline-none"
                          />
                        ) : val === undefined ? (
                          <span className="text-[10px] italic text-emerald-300/70">DEFAULT</span>
                        ) : val === null ? (
                          <span className="null-pill">NULL</span>
                        ) : (
                          formatCellValue(val)
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}

              {/* Existing Rows */}
              {data.rows.map((row, rIdx) => {
                const isDeleted = !!deletes[rIdx];
                const rowEdits = edits[rIdx];
                return (
                  <tr
                    key={rIdx}
                    style={{
                      backgroundColor: isDeleted
                        ? 'var(--row-deleted)'
                        : rIdx % 2 === 1
                          ? 'var(--row-alt)'
                          : undefined,
                    }}
                    className={`border-b border-[var(--border-subtle)]/70 hover:bg-[var(--bg-hover)] ${
                      isDeleted ? 'line-through opacity-70' : ''
                    }`}
                  >
                    <td className="px-1.5 py-1 text-center border-r border-[var(--border-subtle)] font-sans">
                      <div className="flex items-center justify-center gap-1">
                        <span className="text-[10.5px] text-[var(--text-muted)] tabular-nums">
                          {offset + rIdx + 1}
                        </span>
                        {data.isEditable && (
                          <>
                            <button
                              onClick={() => duplicateRow(rIdx)}
                              className="opacity-30 hover:opacity-100 text-[var(--text-secondary)]"
                              title="Duplicate row"
                            >
                              <Copy className="w-2.5 h-2.5" />
                            </button>
                            <button
                              onClick={() =>
                                setDeletes((p) => ({ ...p, [rIdx]: !p[rIdx] }))
                              }
                              className={`${
                                isDeleted ? 'opacity-100 text-emerald-400' : 'opacity-30 hover:opacity-100 text-rose-400'
                              }`}
                              title={isDeleted ? 'Undo delete' : 'Mark for deletion'}
                            >
                              {isDeleted ? <Undo2 className="w-2.5 h-2.5" /> : <Trash2 className="w-2.5 h-2.5" />}
                            </button>
                          </>
                        )}
                      </div>
                    </td>
                    {data.columns.map((col, cIdx) => {
                      const modified = rowEdits && Object.prototype.hasOwnProperty.call(rowEdits, col.name);
                      const val = modified ? rowEdits[col.name] : row[cIdx];
                      const isNull = val === null || val === undefined;
                      const isEditing =
                        editingCell?.rowKind === 'existing' &&
                        editingCell.rowKey === rIdx &&
                        editingCell.col.name === col.name;

                      return (
                        <td
                          key={col.name}
                          style={modified ? { backgroundColor: 'var(--row-modified)' } : undefined}
                          onDoubleClick={() => {
                            if (!data.isEditable || isDeleted) {
                              setInspectCell({ rowKind: 'existing', rowKey: rIdx, col, value: val });
                              return;
                            }
                            if (col.dataType.toLowerCase().includes('json') || col.dataType.toLowerCase() === 'bytea') {
                              setInspectCell({ rowKind: 'existing', rowKey: rIdx, col, value: val });
                              return;
                            }
                            setEditingCell({
                              rowKind: 'existing',
                              rowKey: rIdx,
                              col,
                              value: isNull ? '' : formatCellValue(val),
                            });
                          }}
                          className="group/cell px-2.5 py-1 border-r border-[var(--border-subtle)]/70 max-w-[280px] truncate"
                        >
                          {isEditing ? (
                            <input
                              autoFocus
                              value={editingCell.value}
                              onChange={(e) => setEditingCell({ ...editingCell, value: e.target.value })}
                              onBlur={() => {
                                setCellValue('existing', rIdx, col.name, coerceInput(editingCell.value, col));
                                setEditingCell(null);
                              }}
                              onKeyDown={(e) => {
                                if (e.key === 'Enter') {
                                  setCellValue('existing', rIdx, col.name, coerceInput(editingCell.value, col));
                                  setEditingCell(null);
                                } else if (e.key === 'Escape') {
                                  setEditingCell(null);
                                }
                              }}
                              className="w-full bg-[var(--bg-input)] border border-blue-500 rounded px-1 py-0.5 focus:outline-none"
                            />
                          ) : (
                            <div className="flex items-center justify-between gap-1">
                              <span
                                className={`truncate flex-1 selectable ${
                                  typeof val === 'number'
                                    ? 'text-amber-300'
                                    : typeof val === 'boolean'
                                      ? 'text-violet-300'
                                      : ''
                                }`}
                              >
                                {isNull ? <span className="null-pill">NULL</span> : formatCellValue(val)}
                              </span>
                              <button
                                onClick={() => setInspectCell({ rowKind: 'existing', rowKey: rIdx, col, value: val })}
                                className="opacity-0 group-hover/cell:opacity-70 hover:!opacity-100 p-0.5 rounded text-[var(--text-muted)] shrink-0"
                                title="Edit / inspect cell"
                              >
                                <Maximize2 className="w-2.5 h-2.5" />
                              </button>
                            </div>
                          )}
                        </td>
                      );
                    })}
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </div>

      {/* Pagination Footer */}
      <div className="h-9 shrink-0 flex items-center justify-between px-3 border-t border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px] text-[var(--text-secondary)]">
        <div className="flex items-center gap-3">
          <span className="tabular-nums">
            {data ? `${data.totalCount.toLocaleString()} total rows · ${data.executionMs} ms` : ''}
          </span>
          {data && !data.isEditable && (
            <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-400">
              View (read-only)
            </span>
          )}
          {data && data.isEditable && data.primaryKeys.length === 0 && (
            <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-blue-500/15 text-blue-400">
              No PK (ctid editing)
            </span>
          )}
        </div>

        <div className="flex items-center gap-2">
          <select
            value={limit}
            onChange={(e) => {
              setLimit(Number(e.target.value));
              setOffset(0);
            }}
            className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-1.5 py-0.5 text-[11px]"
          >
            {[50, 100, 250, 500, 1000].map((n) => (
              <option key={n} value={n}>
                {n} / page
              </option>
            ))}
          </select>
          <button
            disabled={offset <= 0 || loading}
            onClick={() => {
              const next = Math.max(0, offset - limit);
              setOffset(next);
              loadData({ nextOffset: next });
            }}
            className="p-1 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-40"
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>
          <span className="tabular-nums text-[11px]">
            Page {currentPage} / {totalPages}
          </span>
          <button
            disabled={!data || offset + limit >= data.totalCount || loading}
            onClick={() => {
              const next = offset + limit;
              setOffset(next);
              loadData({ nextOffset: next });
            }}
            className="p-1 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-40"
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Cell Editor Modal */}
      {inspectCell && (
        <CellEditorModal
          open
          columnName={inspectCell.col.name}
          dataType={inspectCell.col.dataType}
          value={inspectCell.value}
          editable={Boolean(data?.isEditable && !(inspectCell.rowKind === 'existing' && deletes[Number(inspectCell.rowKey)]))}
          onClose={() => setInspectCell(null)}
          onSave={(newVal) =>
            setCellValue(inspectCell.rowKind, inspectCell.rowKey, inspectCell.col.name, newVal)
          }
        />
      )}

      {/* SQL Preview / Confirm Modal */}
      {sqlPreview && (
        <div className="fixed inset-0 z-[160] flex items-center justify-center bg-black/65">
          <div className="w-[660px] max-h-[80vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
            <div className="flex items-center justify-between px-4 py-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
              <h3 className="text-[14px] font-semibold">Pending SQL Changes ({sqlPreview.length})</h3>
              <button onClick={() => setSqlPreview(null)} className="p-1 text-[var(--text-muted)]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <pre className="flex-1 overflow-auto p-4 font-mono text-[12px] text-emerald-300 bg-[var(--bg-input)] selectable whitespace-pre-wrap">
              {`BEGIN;\n${sqlPreview.join('\n')}\nCOMMIT;`}
            </pre>
            <div className="flex justify-end gap-2 px-4 py-3 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
              <button
                onClick={() => setSqlPreview(null)}
                className="px-3 py-1.5 rounded border border-[var(--border-strong)] text-[12px]"
              >
                Cancel
              </button>
              <button
                disabled={committing}
                onClick={handleCommit}
                className="px-4 py-1.5 rounded bg-emerald-600 hover:bg-emerald-500 text-white text-[12px] font-medium"
              >
                {committing ? 'Committing...' : 'Execute Transaction'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
