import { useCallback, useEffect, useState } from 'react';
import {
  BarChart2,
  Code2,
  Copy,
  Edit3,
  FileCode2,
  Info,
  RefreshCw,
  Table2,
  Trash2,
} from 'lucide-react';
import { api, copyToClipboard, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { TableDetails, TableStats } from '@/types/database';
import type { TableSubTab, WorkspaceTab } from '@/types/workspace';
import { TableDataEditor } from '@/components/TableDataEditor';
import { TableDesigner } from '@/components/TableDesigner';

export function TableWorkspaceTab({ tab }: { tab: WorkspaceTab }) {
  const updateTab = useAppStore((s) => s.updateTab);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const [subTab, setSubTab] = useState<TableSubTab>(
    tab.isNewTable ? 'designer' : tab.tableSubTab ?? 'data',
  );
  const [details, setDetails] = useState<TableDetails | null>(null);
  const [ddl, setDdl] = useState('');
  const [stats, setStats] = useState<TableStats | null>(null);

  const connId = tab.connectionId ?? '';
  const db = tab.database ?? '';
  const schema = tab.schema ?? 'public';
  const table = tab.table ?? '';
  const objectType = tab.objectType ?? 'table';
  const isNew = !!tab.isNewTable;

  const loadMeta = useCallback(async () => {
    if (isNew || !connId || !table) return;
    try {
      const [det, ddlText] = await Promise.all([
        api.getTableDetails(connId, db, schema, table),
        api.getObjectDdl(connId, db, objectType, schema, table, tab.oid),
      ]);
      setDetails(det);
      setDdl(ddlText);
      if (objectType === 'table') {
        const st = await api.getTableStats(connId, db, schema, table).catch(() => null);
        setStats(st);
      }
    } catch (e) {
      pushToast('error', `Failed to load metadata for ${schema}.${table}`, extractErrorMessage(e));
    }
  }, [connId, db, schema, table, objectType, tab.oid, isNew, pushToast]);

  useEffect(() => {
    loadMeta();
  }, [loadMeta]);

  const handleSelectSubTab = (next: TableSubTab) => {
    setSubTab(next);
    updateTab(tab.id, { tableSubTab: next });
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)] overflow-hidden">
      {/* Sub-tab header */}
      <div className="h-9 shrink-0 flex items-center gap-1 px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[12px]">
        <span className="font-mono font-semibold text-[var(--text-primary)] mr-3">
          {isNew ? `New Table in ${schema}` : `${schema}.${table}`}
        </span>
        {!isNew && (
          <>
            {[
              { id: 'data' as const, label: 'Data', icon: Table2 },
              { id: 'structure' as const, label: 'Structure', icon: Info },
              ...(objectType === 'table'
                ? [{ id: 'designer' as const, label: 'Designer', icon: Edit3 }]
                : []),
              { id: 'ddl' as const, label: 'DDL', icon: Code2 },
              ...(objectType === 'table'
                ? [{ id: 'stats' as const, label: 'Stats', icon: BarChart2 }]
                : []),
            ].map((t) => {
              const Icon = t.icon;
              return (
                <button
                  key={t.id}
                  onClick={() => handleSelectSubTab(t.id)}
                  className={`h-full px-2.5 flex items-center gap-1.5 border-b-2 transition-colors ${
                    subTab === t.id
                      ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                      : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" /> {t.label}
                </button>
              );
            })}
          </>
        )}
      </div>

      <div className="flex-1 min-h-0 overflow-hidden">
        {subTab === 'data' && !isNew && (
          <TableDataEditor connectionId={connId} database={db} schema={schema} table={table} />
        )}

        {subTab === 'designer' && (
          <TableDesigner
            connectionId={connId}
            database={db}
            schema={schema}
            table={table}
            isNew={isNew}
            existingDetails={details}
            onApplied={(newName) => {
              updateTab(tab.id, {
                table: newName,
                title: `${schema}.${newName}`,
                isNewTable: false,
                tableSubTab: 'data',
              });
              setSubTab('data');
              setTimeout(loadMeta, 100);
            }}
          />
        )}

        {subTab === 'structure' && details && (
          <div className="h-full overflow-y-auto p-4 space-y-5 text-[12px]">
            <div>
              <h3 className="text-[12px] font-semibold uppercase tracking-wider text-[var(--text-muted)] mb-2">
                Columns ({details.columns.length})
              </h3>
              <table className="w-full border-collapse border border-[var(--border-subtle)] font-mono">
                <thead className="bg-[var(--bg-elevated)] font-sans text-[11px] text-[var(--text-secondary)]">
                  <tr>
                    <th className="p-2 text-left border-b border-r border-[var(--border-subtle)]">#</th>
                    <th className="p-2 text-left border-b border-r border-[var(--border-subtle)]">Name</th>
                    <th className="p-2 text-left border-b border-r border-[var(--border-subtle)]">Type</th>
                    <th className="p-2 text-center border-b border-r border-[var(--border-subtle)]">Nullable</th>
                    <th className="p-2 text-left border-b border-r border-[var(--border-subtle)]">Default</th>
                    <th className="p-2 text-left border-b border-[var(--border-subtle)]">Keys / Ref</th>
                  </tr>
                </thead>
                <tbody>
                  {details.columns.map((c) => (
                    <tr key={c.name} className="border-b border-[var(--border-subtle)]/70">
                      <td className="p-2 text-[var(--text-muted)] border-r border-[var(--border-subtle)]">{c.ordinalPosition}</td>
                      <td className="p-2 font-medium text-[var(--text-primary)] border-r border-[var(--border-subtle)]">{c.name}</td>
                      <td className="p-2 text-sky-400 border-r border-[var(--border-subtle)]">{c.dataType}</td>
                      <td className="p-2 text-center border-r border-[var(--border-subtle)]">{c.nullable ? 'YES' : 'NO'}</td>
                      <td className="p-2 text-[var(--text-secondary)] border-r border-[var(--border-subtle)]">{c.defaultValue ?? '—'}</td>
                      <td className="p-2">
                        {c.isPrimaryKey && (
                          <span className="mr-1 text-[10px] px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-400">PK</span>
                        )}
                        {c.isUnique && !c.isPrimaryKey && (
                          <span className="mr-1 text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400">UQ</span>
                        )}
                        {c.isForeignKey && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded bg-blue-500/20 text-blue-400">
                            FK → {c.fkTargetSchema}.{c.fkTargetTable}.{c.fkTargetColumn}
                          </span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            {details.indexes.length > 0 && (
              <div>
                <h3 className="text-[12px] font-semibold uppercase tracking-wider text-[var(--text-muted)] mb-2">
                  Indexes ({details.indexes.length})
                </h3>
                <div className="space-y-1.5">
                  {details.indexes.map((idx) => (
                    <div key={idx.name} className="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-2.5">
                      <div className="flex items-center gap-2 font-medium">
                        <span>{idx.name}</span>
                        <span className="text-[10px] px-1.5 py-0.5 rounded bg-[var(--bg-elevated)] font-mono text-[var(--text-secondary)]">{idx.method}</span>
                        {idx.isPrimary && <span className="text-[10px] px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-400">PRIMARY</span>}
                        {idx.isUnique && !idx.isPrimary && <span className="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400">UNIQUE</span>}
                        <span className="ml-auto text-[11px] text-[var(--text-muted)]">{idx.sizePretty}</span>
                      </div>
                      <pre className="mt-1 text-[11px] font-mono text-[var(--text-muted)] selectable">{idx.definition}</pre>
                    </div>
                  ))}
                </div>
              </div>
            )}

            {details.triggers.length > 0 && (
              <div>
                <h3 className="text-[12px] font-semibold uppercase tracking-wider text-[var(--text-muted)] mb-2">
                  Triggers ({details.triggers.length})
                </h3>
                <div className="space-y-1.5">
                  {details.triggers.map((tr) => (
                    <div key={tr.name} className="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-2.5">
                      <div className="font-medium">{tr.name} <span className="text-[11px] text-violet-400">({tr.timing} {tr.event})</span></div>
                      <pre className="mt-1 text-[11px] font-mono text-[var(--text-muted)] selectable">{tr.definition}</pre>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}

        {subTab === 'ddl' && (
          <div className="flex flex-col h-full">
            <div className="shrink-0 flex items-center gap-2 px-3 py-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)]">
              <button
                onClick={async () => {
                  await copyToClipboard(ddl);
                  pushToast('success', 'DDL copied to clipboard');
                }}
                className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1"
              >
                <Copy className="w-3.5 h-3.5" /> Copy DDL
              </button>
              <button
                onClick={() => openSqlTab({ connectionId: connId, database: db, sql: ddl, title: `${table}.sql` })}
                className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1"
              >
                <FileCode2 className="w-3.5 h-3.5 text-emerald-400" /> Open in SQL Tab
              </button>
            </div>
            <pre className="flex-1 overflow-auto p-4 font-mono text-[12.5px] text-sky-300 bg-[var(--bg-input)] selectable whitespace-pre-wrap">
              {ddl || '-- Loading DDL...'}
            </pre>
          </div>
        )}

        {subTab === 'stats' && stats && (
          <div className="h-full overflow-y-auto p-5 space-y-5">
            <div className="grid grid-cols-4 gap-3">
              {[
                { label: 'Total Size', val: stats.totalSizePretty },
                { label: 'Table Data', val: stats.tableSizePretty },
                { label: 'Indexes Size', val: stats.indexesSizePretty },
                { label: 'TOAST Size', val: stats.toastSizePretty },
                { label: 'Live Tuples', val: stats.liveTuples.toLocaleString() },
                { label: 'Dead Tuples', val: stats.deadTuples.toLocaleString() },
                { label: 'Seq Scans', val: stats.seqScan.toLocaleString() },
                { label: 'Index Scans', val: stats.idxScan.toLocaleString() },
              ].map((card) => (
                <div key={card.label} className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
                  <div className="text-[11px] text-[var(--text-muted)]">{card.label}</div>
                  <div className="text-lg font-semibold tabular-nums mt-0.5">{card.val}</div>
                </div>
              ))}
            </div>

            <div className="flex items-center gap-2">
              <button
                onClick={async () => {
                  try {
                    await api.vacuumAnalyzeTable(connId, db, schema, table);
                    pushToast('success', 'VACUUM ANALYZE complete');
                    loadMeta();
                  } catch (e) {
                    pushToast('error', 'Failed', extractErrorMessage(e));
                  }
                }}
                className="px-3 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
              >
                <RefreshCw className="w-3.5 h-3.5 text-emerald-400" /> VACUUM ANALYZE
              </button>
              <button
                onClick={async () => {
                  if (!window.confirm(`TRUNCATE all rows from "${schema}"."${table}"?`)) return;
                  try {
                    await api.truncateTable(connId, db, schema, table, false);
                    pushToast('success', `Truncated ${schema}.${table}`);
                    loadMeta();
                  } catch (e) {
                    pushToast('error', 'Failed', extractErrorMessage(e));
                  }
                }}
                className="px-3 py-1.5 rounded border border-rose-500/40 text-rose-400 hover:bg-rose-500/15 text-[12px] flex items-center gap-1.5"
              >
                <Trash2 className="w-3.5 h-3.5" /> Truncate Table
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
