import { useEffect, useState } from 'react';
import { Code2, Play, Plus, Trash2 } from 'lucide-react';
import { PG_COMMON_TYPES } from '@/lib/sqlHelpers';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type {
  DesignerCheckSpec,
  DesignerColumnSpec,
  DesignerForeignKeySpec,
  DesignerIndexSpec,
  TableDesignerSpec,
  TableDetails,
} from '@/types/database';

export function TableDesigner({
  connectionId,
  database,
  schema,
  table,
  isNew,
  existingDetails,
  onApplied,
}: {
  connectionId: string;
  database: string;
  schema: string;
  table: string;
  isNew: boolean;
  existingDetails: TableDetails | null;
  onApplied: (newTableName: string) => void;
}) {
  const pushToast = useAppStore((s) => s.pushToast);
  const refreshSchemaObjects = useAppStore((s) => s.refreshSchemaObjects);
  const refreshAutocomplete = useAppStore((s) => s.refreshAutocomplete);

  const [spec, setSpec] = useState<TableDesignerSpec>(() =>
    buildInitialSpec(schema, table, isNew, existingDetails),
  );
  const [section, setSection] = useState<'columns' | 'fks' | 'indexes' | 'checks'>('columns');
  const [ddlPreview, setDdlPreview] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setSpec(buildInitialSpec(schema, table, isNew, existingDetails));
  }, [schema, table, isNew, existingDetails]);

  useEffect(() => {
    let cancelled = false;
    api
      .previewTableDdl(connectionId, database, spec, isNew)
      .then((ddl) => {
        if (!cancelled) setDdlPreview(ddl);
      })
      .catch((e) => {
        if (!cancelled) setDdlPreview(`-- Error: ${extractErrorMessage(e)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [connectionId, database, spec, isNew]);

  const updateCol = (i: number, patch: Partial<DesignerColumnSpec>) => {
    setSpec((s) => ({
      ...s,
      columns: s.columns.map((c, idx) => (idx === i ? { ...c, ...patch } : c)),
    }));
  };

  const addCol = () => {
    setSpec((s) => ({
      ...s,
      columns: [
        ...s.columns,
        {
          originalName: null,
          name: `col_${s.columns.length + 1}`,
          dataType: 'TEXT',
          nullable: true,
          defaultValue: null,
          isPrimaryKey: false,
          isUnique: false,
          isIdentity: false,
          comment: null,
        },
      ],
    }));
  };

  const handleApply = async () => {
    if (!ddlPreview.trim() || ddlPreview.startsWith('-- No schema changes')) {
      pushToast('info', 'No schema changes to apply');
      return;
    }
    setBusy(true);
    try {
      await api.executeDdl(connectionId, database, ddlPreview);
      pushToast('success', isNew ? `Created table ${spec.schema}.${spec.table}` : `Altered table ${spec.schema}.${spec.table}`);
      await Promise.all([
        refreshSchemaObjects(connectionId, database, spec.schema),
        refreshAutocomplete(connectionId, database),
      ]);
      onApplied(spec.table);
    } catch (e) {
      pushToast('error', 'DDL execution failed', extractErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)] overflow-hidden">
      {/* Header controls */}
      <div className="shrink-0 flex flex-wrap items-center gap-3 px-4 py-2.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)]">
        <div className="flex items-center gap-2">
          <span className="text-[11.5px] text-[var(--text-muted)]">Table:</span>
          <span className="font-mono text-[12px] text-amber-400">{spec.schema}.</span>
          <input
            value={spec.table}
            disabled={!isNew}
            onChange={(e) => setSpec((s) => ({ ...s, table: e.target.value }))}
            className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2.5 py-1 text-[12.5px] font-mono disabled:opacity-60"
          />
        </div>
        <input
          value={spec.comment ?? ''}
          onChange={(e) => setSpec((s) => ({ ...s, comment: e.target.value || null }))}
          placeholder="Table comment (optional)"
          className="flex-1 min-w-[200px] max-w-sm rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2.5 py-1 text-[12px]"
        />
        <button
          disabled={busy}
          onClick={handleApply}
          className="ml-auto px-4 py-1.5 rounded bg-blue-600 hover:bg-blue-500 disabled:opacity-50 text-white text-[12px] font-medium flex items-center gap-1.5"
        >
          <Play className="w-3.5 h-3.5" />
          {isNew ? 'Create Table' : 'Apply Changes'}
        </button>
      </div>

      {/* Section tabs */}
      <div className="shrink-0 flex border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 text-[12px]">
        {[
          { id: 'columns' as const, label: `Columns (${spec.columns.length})` },
          { id: 'fks' as const, label: `Foreign Keys (${spec.foreignKeys.length})` },
          { id: 'indexes' as const, label: `Indexes (${spec.indexes.length})` },
          { id: 'checks' as const, label: `Checks (${spec.checks.length})` },
        ].map((t) => (
          <button
            key={t.id}
            onClick={() => setSection(t.id)}
            className={`px-3 py-2 border-b-2 ${
              section === t.id
                ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
            }`}
          >
            {t.label}
          </button>
        ))}
      </div>

      {/* Designer Grid */}
      <div className="flex-1 min-h-0 overflow-auto p-3">
        {section === 'columns' && (
          <div className="space-y-2">
            <table className="w-full border-collapse text-[12px]">
              <thead>
                <tr className="border-b border-[var(--border-strong)] text-[11px] text-[var(--text-muted)] text-left">
                  <th className="py-1.5 px-2">Name</th>
                  <th className="py-1.5 px-2">Data Type</th>
                  <th className="py-1.5 px-2 text-center">PK</th>
                  <th className="py-1.5 px-2 text-center">Nullable</th>
                  <th className="py-1.5 px-2 text-center">Unique</th>
                  <th className="py-1.5 px-2 text-center">Identity</th>
                  <th className="py-1.5 px-2">Default</th>
                  <th className="py-1.5 px-2">Comment</th>
                  <th className="w-9" />
                </tr>
              </thead>
              <tbody>
                {spec.columns.map((c, i) => (
                  <tr key={i} className="border-b border-[var(--border-subtle)]/70">
                    <td className="py-1 px-1.5">
                      <input
                        value={c.name}
                        onChange={(e) => updateCol(i, { name: e.target.value })}
                        className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                      />
                    </td>
                    <td className="py-1 px-1.5">
                      <input
                        list="pg-types-list"
                        value={c.dataType}
                        onChange={(e) => updateCol(i, { dataType: e.target.value })}
                        className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                      />
                    </td>
                    <td className="text-center">
                      <input
                        type="checkbox"
                        checked={c.isPrimaryKey}
                        onChange={(e) =>
                          updateCol(i, { isPrimaryKey: e.target.checked, nullable: e.target.checked ? false : c.nullable })
                        }
                        className="accent-amber-500"
                      />
                    </td>
                    <td className="text-center">
                      <input
                        type="checkbox"
                        checked={c.nullable}
                        disabled={c.isPrimaryKey}
                        onChange={(e) => updateCol(i, { nullable: e.target.checked })}
                        className="accent-blue-500"
                      />
                    </td>
                    <td className="text-center">
                      <input
                        type="checkbox"
                        checked={c.isUnique}
                        onChange={(e) => updateCol(i, { isUnique: e.target.checked })}
                        className="accent-emerald-500"
                      />
                    </td>
                    <td className="text-center">
                      <input
                        type="checkbox"
                        checked={c.isIdentity}
                        onChange={(e) => updateCol(i, { isIdentity: e.target.checked })}
                        className="accent-violet-500"
                      />
                    </td>
                    <td className="py-1 px-1.5">
                      <input
                        value={c.defaultValue ?? ''}
                        disabled={c.isIdentity}
                        onChange={(e) => updateCol(i, { defaultValue: e.target.value || null })}
                        placeholder="e.g. NOW()"
                        className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono disabled:opacity-40"
                      />
                    </td>
                    <td className="py-1 px-1.5">
                      <input
                        value={c.comment ?? ''}
                        onChange={(e) => updateCol(i, { comment: e.target.value || null })}
                        className="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1"
                      />
                    </td>
                    <td className="text-center">
                      <button
                        onClick={() =>
                          setSpec((s) => ({ ...s, columns: s.columns.filter((_, j) => j !== i) }))
                        }
                        className="p-1 rounded hover:bg-[var(--bg-hover)] text-rose-400"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <datalist id="pg-types-list">
              {PG_COMMON_TYPES.map((t) => (
                <option key={t} value={t} />
              ))}
            </datalist>
            <button
              onClick={addCol}
              className="px-3 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
            >
              <Plus className="w-3.5 h-3.5 text-emerald-400" /> Add Column
            </button>
          </div>
        )}

        {section === 'fks' && (
          <div className="space-y-2">
            {spec.foreignKeys.map((fk, i) => (
              <div key={i} className="grid grid-cols-7 gap-2 items-center p-2 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
                <input
                  value={fk.name}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)),
                    }))
                  }
                  placeholder="Constraint name"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={fk.sourceColumns.join(', ')}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) =>
                        j === i ? { ...x, sourceColumns: e.target.value.split(',').map((z) => z.trim()).filter(Boolean) } : x,
                      ),
                    }))
                  }
                  placeholder="Source col"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={fk.targetSchema}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) => (j === i ? { ...x, targetSchema: e.target.value } : x)),
                    }))
                  }
                  placeholder="Target schema"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={fk.targetTable}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) => (j === i ? { ...x, targetTable: e.target.value } : x)),
                    }))
                  }
                  placeholder="Target table"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={fk.targetColumns.join(', ')}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) =>
                        j === i ? { ...x, targetColumns: e.target.value.split(',').map((z) => z.trim()).filter(Boolean) } : x,
                      ),
                    }))
                  }
                  placeholder="Target col"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <select
                  value={fk.onDelete}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      foreignKeys: s.foreignKeys.map((x, j) => (j === i ? { ...x, onDelete: e.target.value } : x)),
                    }))
                  }
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1"
                >
                  {['NO ACTION', 'RESTRICT', 'CASCADE', 'SET NULL', 'SET DEFAULT'].map((a) => (
                    <option key={a} value={a}>
                      ON DELETE {a}
                    </option>
                  ))}
                </select>
                <button
                  onClick={() =>
                    setSpec((s) => ({ ...s, foreignKeys: s.foreignKeys.filter((_, j) => j !== i) }))
                  }
                  className="p-1 justify-self-center rounded hover:bg-[var(--bg-hover)] text-rose-400"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
            <button
              onClick={() => {
                const newFk: DesignerForeignKeySpec = {
                  name: `fk_${spec.table}_${spec.foreignKeys.length + 1}`,
                  sourceColumns: [spec.columns[0]?.name ?? ''],
                  targetSchema: spec.schema,
                  targetTable: '',
                  targetColumns: ['id'],
                  onDelete: 'NO ACTION',
                  onUpdate: 'NO ACTION',
                };
                setSpec((s) => ({ ...s, foreignKeys: [...s.foreignKeys, newFk] }));
              }}
              className="px-3 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
            >
              <Plus className="w-3.5 h-3.5 text-emerald-400" /> Add Foreign Key
            </button>
          </div>
        )}

        {section === 'indexes' && (
          <div className="space-y-2">
            {spec.indexes.map((idx, i) => (
              <div key={i} className="grid grid-cols-5 gap-2 items-center p-2 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
                <input
                  value={idx.name}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      indexes: s.indexes.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)),
                    }))
                  }
                  placeholder="Index name"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={idx.columns.join(', ')}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      indexes: s.indexes.map((x, j) =>
                        j === i ? { ...x, columns: e.target.value.split(',').map((z) => z.trim()).filter(Boolean) } : x,
                      ),
                    }))
                  }
                  placeholder="col1, col2"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <select
                  value={idx.method}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      indexes: s.indexes.map((x, j) => (j === i ? { ...x, method: e.target.value } : x)),
                    }))
                  }
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                >
                  {['btree', 'hash', 'gin', 'gist', 'brin'].map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
                <label className="flex items-center gap-1.5 justify-center">
                  <input
                    type="checkbox"
                    checked={idx.isUnique}
                    onChange={(e) =>
                      setSpec((s) => ({
                        ...s,
                        indexes: s.indexes.map((x, j) => (j === i ? { ...x, isUnique: e.target.checked } : x)),
                      }))
                    }
                    className="accent-blue-500"
                  />
                  Unique
                </label>
                <button
                  onClick={() => setSpec((s) => ({ ...s, indexes: s.indexes.filter((_, j) => j !== i) }))}
                  className="p-1 justify-self-center rounded hover:bg-[var(--bg-hover)] text-rose-400"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
            <button
              onClick={() => {
                const newIdx: DesignerIndexSpec = {
                  name: `idx_${spec.table}_${spec.indexes.length + 1}`,
                  columns: [spec.columns[0]?.name ?? ''],
                  method: 'btree',
                  isUnique: false,
                };
                setSpec((s) => ({ ...s, indexes: [...s.indexes, newIdx] }));
              }}
              className="px-3 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
            >
              <Plus className="w-3.5 h-3.5 text-emerald-400" /> Add Index
            </button>
          </div>
        )}

        {section === 'checks' && (
          <div className="space-y-2">
            {spec.checks.map((chk, i) => (
              <div key={i} className="grid grid-cols-[200px_1fr_36px] gap-2 items-center p-2 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
                <input
                  value={chk.name}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      checks: s.checks.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)),
                    }))
                  }
                  placeholder="chk_name"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <input
                  value={chk.expression}
                  onChange={(e) =>
                    setSpec((s) => ({
                      ...s,
                      checks: s.checks.map((x, j) => (j === i ? { ...x, expression: e.target.value } : x)),
                    }))
                  }
                  placeholder="e.g. price >= 0"
                  className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono"
                />
                <button
                  onClick={() => setSpec((s) => ({ ...s, checks: s.checks.filter((_, j) => j !== i) }))}
                  className="p-1 justify-self-center rounded hover:bg-[var(--bg-hover)] text-rose-400"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
            <button
              onClick={() => {
                const newChk: DesignerCheckSpec = {
                  name: `chk_${spec.table}_${spec.checks.length + 1}`,
                  expression: '',
                };
                setSpec((s) => ({ ...s, checks: [...s.checks, newChk] }));
              }}
              className="px-3 py-1.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
            >
              <Plus className="w-3.5 h-3.5 text-emerald-400" /> Add Check Constraint
            </button>
          </div>
        )}
      </div>

      {/* Live DDL Preview */}
      <div className="h-[190px] shrink-0 flex flex-col border-t border-[var(--border-strong)] bg-[var(--bg-input)]">
        <div className="h-7 shrink-0 flex items-center gap-1.5 px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[11px] font-medium text-[var(--text-secondary)]">
          <Code2 className="w-3.5 h-3.5 text-cyan-400" /> Live DDL Preview
        </div>
        <pre className="flex-1 overflow-auto p-3 font-mono text-[11.5px] text-sky-300 selectable whitespace-pre-wrap">
          {ddlPreview}
        </pre>
      </div>
    </div>
  );
}

function buildInitialSpec(
  schema: string,
  table: string,
  isNew: boolean,
  existing: TableDetails | null,
): TableDesignerSpec {
  if (isNew || !existing) {
    return {
      schema,
      table: table || 'new_table',
      comment: null,
      columns: [
        {
          originalName: null,
          name: 'id',
          dataType: 'BIGINT',
          nullable: false,
          defaultValue: null,
          isPrimaryKey: true,
          isUnique: true,
          isIdentity: true,
          comment: null,
        },
        {
          originalName: null,
          name: 'name',
          dataType: 'TEXT',
          nullable: false,
          defaultValue: null,
          isPrimaryKey: false,
          isUnique: false,
          isIdentity: false,
          comment: null,
        },
        {
          originalName: null,
          name: 'created_at',
          dataType: 'TIMESTAMPTZ',
          nullable: false,
          defaultValue: 'NOW()',
          isPrimaryKey: false,
          isUnique: false,
          isIdentity: false,
          comment: null,
        },
      ],
      foreignKeys: [],
      indexes: [],
      checks: [],
    };
  }

  return {
    schema: existing.schema,
    table: existing.name,
    comment: existing.comment,
    columns: existing.columns.map((c) => ({
      originalName: c.name,
      name: c.name,
      dataType: c.dataType,
      nullable: c.nullable,
      defaultValue: c.defaultValue,
      isPrimaryKey: c.isPrimaryKey,
      isUnique: c.isUnique,
      isIdentity: c.isIdentity,
      comment: c.comment,
    })),
    foreignKeys: existing.foreignKeys.map((fk) => ({
      name: fk.name,
      sourceColumns: fk.sourceColumns,
      targetSchema: fk.targetSchema,
      targetTable: fk.targetTable,
      targetColumns: fk.targetColumns,
      onDelete: fk.onDelete,
      onUpdate: fk.onUpdate,
    })),
    indexes: existing.indexes
      .filter((i) => !i.isPrimary)
      .map((i) => ({
        name: i.name,
        columns: i.columns,
        method: i.method,
        isUnique: i.isUnique,
      })),
    checks: existing.constraints
      .filter((c) => c.constraintType === 'CHECK')
      .map((c) => ({
        name: c.name,
        expression: c.definition.replace(/^CHECK\s*\((.*)\)$/i, '$1'),
      })),
  };
}
