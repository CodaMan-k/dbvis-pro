import { useEffect, useMemo, useState } from 'react';
import {
  Background,
  Controls,
  Handle,
  Position,
  ReactFlow,
  type Connection,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react';
import { FileCode2, Play, Plus, Table2, Trash2, X } from 'lucide-react';
import { formatSql, quoteIdent } from '@/lib/sqlHelpers';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ErdGraph, ErdNode, QueryExecutionResult } from '@/types/database';
import type { WorkspaceTab } from '@/types/workspace';
import { ResultGrid } from '@/components/ResultGrid';

type JoinType = 'INNER JOIN' | 'LEFT JOIN' | 'RIGHT JOIN' | 'FULL OUTER JOIN';

interface QbEdgeItem {
  id: string;
  sourceTable: string;
  sourceCol: string;
  targetTable: string;
  targetCol: string;
  joinType: JoinType;
}

interface QbSelectItem {
  id: string;
  table: string;
  column: string;
  agg: '' | 'COUNT' | 'SUM' | 'AVG' | 'MIN' | 'MAX';
  alias: string;
}

interface QbWhereItem {
  expr: string;
}

interface QbNodeData extends Record<string, unknown> {
  tableNode: ErdNode;
  selectedCols: Set<string>;
  onToggleCol: (table: string, col: string) => void;
  onRemoveTable: (table: string) => void;
}

function QbTableNode({ data }: NodeProps<Node<QbNodeData>>) {
  const { tableNode, selectedCols, onToggleCol, onRemoveTable } = data;
  return (
    <div className="w-[215px] rounded-lg border border-violet-500/50 bg-[var(--bg-panel)] shadow-xl overflow-hidden text-[11px]">
      <Handle type="target" position={Position.Left} className="!bg-violet-400 !w-2.5 !h-2.5" />
      <div className="px-2.5 py-1.5 bg-[var(--bg-elevated)] border-b border-[var(--border-subtle)] flex items-center justify-between">
        <span className="font-semibold text-[var(--text-primary)] truncate flex items-center gap-1.5">
          <Table2 className="w-3.5 h-3.5 text-violet-400 shrink-0" />
          {tableNode.table}
        </span>
        <button
          onClick={() => onRemoveTable(tableNode.table)}
          className="text-[var(--text-muted)] hover:text-rose-400 p-0.5"
        >
          <X className="w-3 h-3" />
        </button>
      </div>
      <div className="max-h-[210px] overflow-y-auto py-1">
        {tableNode.columns.map((c) => {
          const checked = selectedCols.has(c.name);
          return (
            <label
              key={c.name}
              className="px-2.5 py-0.5 flex items-center gap-2 hover:bg-[var(--bg-hover)] cursor-pointer font-mono text-[10.5px]"
            >
              <input
                type="checkbox"
                checked={checked}
                onChange={() => onToggleCol(tableNode.table, c.name)}
                className="accent-violet-500"
              />
              <span className="truncate flex-1">{c.name}</span>
              <span className="text-[9.5px] text-[var(--text-muted)]">{c.isPrimaryKey ? 'PK' : ''}</span>
            </label>
          );
        })}
      </div>
      <Handle type="source" position={Position.Right} className="!bg-violet-400 !w-2.5 !h-2.5" />
    </div>
  );
}

const nodeTypes = { qbTable: QbTableNode };

export function QueryBuilderTab({ tab }: { tab: WorkspaceTab }) {
  const schemasCache = useAppStore((s) => s.schemasCache);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const connId = tab.connectionId ?? '';
  const db = tab.database ?? '';
  const schemas = schemasCache[`${connId}::${db}`] ?? [];

  const [schema, setSchema] = useState(tab.schema ?? 'public');
  const [graph, setGraph] = useState<ErdGraph | null>(null);
  const [addedTables, setAddedTables] = useState<string[]>([]);
  const [positions, setPositions] = useState<Record<string, { x: number; y: number }>>({});
  const [selects, setSelects] = useState<QbSelectItem[]>([]);
  const [joins, setJoins] = useState<QbEdgeItem[]>([]);
  const [distinct, setDistinct] = useState(false);
  const [wheres, setWheres] = useState<QbWhereItem[]>([]);
  const [orderBy, setOrderBy] = useState('');
  const [limit, setLimit] = useState(100);
  const [bottomTab, setBottomTab] = useState<'sql' | 'results' | 'filters'>('sql');
  const [execResult, setExecResult] = useState<QueryExecutionResult | null>(null);
  const [running, setRunning] = useState(false);

  useEffect(() => {
    if (!connId || !schema) return;
    api
      .getErdGraph(connId, db, schema)
      .then((g) => setGraph(g))
      .catch((e) => pushToast('error', 'Failed to load schema tables', extractErrorMessage(e)));
  }, [connId, db, schema, pushToast]);

  const addTableToCanvas = (tableName: string) => {
    if (addedTables.includes(tableName)) return;
    const nextTables = [...addedTables, tableName];
    setAddedTables(nextTables);
    setPositions((p) => ({
      ...p,
      [tableName]: { x: 40 + (nextTables.length - 1) * 270, y: 40 + ((nextTables.length - 1) % 2) * 80 },
    }));

    // Auto-add FK joins between added tables
    if (graph) {
      const addedSet = new Set(nextTables);
      const newJoins: QbEdgeItem[] = [];
      for (const e of graph.edges) {
        const srcTbl = e.source.split('.')[1];
        const tgtTbl = e.target.split('.')[1];
        if (
          addedSet.has(srcTbl) &&
          addedSet.has(tgtTbl) &&
          (srcTbl === tableName || tgtTbl === tableName)
        ) {
          if (!joins.some((j) => j.id === e.id)) {
            newJoins.push({
              id: e.id,
              sourceTable: srcTbl,
              sourceCol: e.sourceColumn,
              targetTable: tgtTbl,
              targetCol: e.targetColumn,
              joinType: 'INNER JOIN',
            });
          }
        }
      }
      if (newJoins.length > 0) setJoins((prev) => [...prev, ...newJoins]);
    }
  };

  const removeTable = (tableName: string) => {
    setAddedTables((prev) => prev.filter((t) => t !== tableName));
    setSelects((prev) => prev.filter((s) => s.table !== tableName));
    setJoins((prev) => prev.filter((j) => j.sourceTable !== tableName && j.targetTable !== tableName));
  };

  const toggleCol = (tableName: string, colName: string) => {
    setSelects((prev) => {
      const exists = prev.some((s) => s.table === tableName && s.column === colName);
      if (exists) return prev.filter((s) => !(s.table === tableName && s.column === colName));
      return [...prev, { id: `${tableName}.${colName}`, table: tableName, column: colName, agg: '', alias: '' }];
    });
  };

  const handleConnect = (connection: Connection) => {
    if (!connection.source || !connection.target || connection.source === connection.target) return;
    const srcNode = graph?.nodes.find((n) => n.table === connection.source);
    const tgtNode = graph?.nodes.find((n) => n.table === connection.target);
    const srcCol = srcNode?.columns.find((c) => c.isForeignKey)?.name ?? srcNode?.columns[0]?.name ?? 'id';
    const tgtCol = tgtNode?.columns.find((c) => c.isPrimaryKey)?.name ?? tgtNode?.columns[0]?.name ?? 'id';
    setJoins((prev) => [
      ...prev,
      {
        id: `custom-${Date.now()}`,
        sourceTable: connection.source!,
        sourceCol: srcCol,
        targetTable: connection.target!,
        targetCol: tgtCol,
        joinType: 'LEFT JOIN',
      },
    ]);
  };

  const cycleJoinType = (edgeId: string) => {
    const order: JoinType[] = ['INNER JOIN', 'LEFT JOIN', 'RIGHT JOIN', 'FULL OUTER JOIN'];
    setJoins((prev) =>
      prev.map((j) =>
        j.id === edgeId ? { ...j, joinType: order[(order.indexOf(j.joinType) + 1) % order.length] } : j,
      ),
    );
  };

  const generatedSql = useMemo(() => {
    if (addedTables.length === 0) return '-- Add tables from the left list to build your SQL query visually.';
    const selectClause =
      selects.length === 0
        ? '*'
        : selects
            .map((s) => {
              const ref = `${quoteIdent(s.table)}.${quoteIdent(s.column)}`;
              const expr = s.agg ? `${s.agg}(${ref})` : ref;
              return s.alias.trim() ? `${expr} AS ${quoteIdent(s.alias.trim())}` : expr;
            })
            .join(', ');

    const baseTbl = addedTables[0];
    let sql = `SELECT ${distinct ? 'DISTINCT ' : ''}${selectClause}\nFROM ${quoteIdent(schema)}.${quoteIdent(baseTbl)}`;

    const joined = new Set<string>([baseTbl]);
    for (const j of joins) {
      if (!joined.has(j.targetTable) && joined.has(j.sourceTable)) {
        sql += `\n${j.joinType} ${quoteIdent(schema)}.${quoteIdent(j.targetTable)} ON ${quoteIdent(j.sourceTable)}.${quoteIdent(j.sourceCol)} = ${quoteIdent(j.targetTable)}.${quoteIdent(j.targetCol)}`;
        joined.add(j.targetTable);
      } else if (!joined.has(j.sourceTable) && joined.has(j.targetTable)) {
        sql += `\n${j.joinType} ${quoteIdent(schema)}.${quoteIdent(j.sourceTable)} ON ${quoteIdent(j.sourceTable)}.${quoteIdent(j.sourceCol)} = ${quoteIdent(j.targetTable)}.${quoteIdent(j.targetCol)}`;
        joined.add(j.sourceTable);
      }
    }
    for (const t of addedTables) {
      if (!joined.has(t)) {
        sql += `\nCROSS JOIN ${quoteIdent(schema)}.${quoteIdent(t)}`;
      }
    }

    const activeWheres = wheres.map((w) => w.expr.trim()).filter(Boolean);
    if (activeWheres.length > 0) {
      sql += `\nWHERE ${activeWheres.join(' AND ')}`;
    }

    const hasAgg = selects.some((s) => s.agg);
    if (hasAgg) {
      const groupCols = selects
        .filter((s) => !s.agg)
        .map((s) => `${quoteIdent(s.table)}.${quoteIdent(s.column)}`);
      if (groupCols.length > 0) {
        sql += `\nGROUP BY ${groupCols.join(', ')}`;
      }
    }

    if (orderBy.trim()) {
      sql += `\nORDER BY ${orderBy.trim()}`;
    }
    if (limit > 0) {
      sql += `\nLIMIT ${limit}`;
    }
    return formatSql(`${sql};`);
  }, [addedTables, selects, joins, distinct, wheres, orderBy, limit, schema]);

  const rfNodes: Node<QbNodeData>[] = useMemo(() => {
    if (!graph) return [];
    return addedTables
      .map((tName) => graph.nodes.find((n) => n.table === tName))
      .filter((n): n is ErdNode => !!n)
      .map((n) => ({
        id: n.table,
        type: 'qbTable',
        position: positions[n.table] ?? { x: 40, y: 40 },
        data: {
          tableNode: n,
          selectedCols: new Set(selects.filter((s) => s.table === n.table).map((s) => s.column)),
          onToggleCol: toggleCol,
          onRemoveTable: removeTable,
        },
      }));
  }, [graph, addedTables, positions, selects]);

  const rfEdges: Edge[] = useMemo(
    () =>
      joins.map((j) => ({
        id: j.id,
        source: j.sourceTable,
        target: j.targetTable,
        label: `${j.joinType.replace(' JOIN', '')} (${j.sourceCol}=${j.targetCol})`,
        labelStyle: { fill: '#e2e8f0', fontSize: 10, fontFamily: 'monospace' },
        labelBgStyle: { fill: '#4c1d95', fillOpacity: 0.9 },
        style: { stroke: '#a78bfa', strokeWidth: 2 },
      })),
    [joins],
  );

  const handleRun = async () => {
    if (addedTables.length === 0) return;
    setRunning(true);
    try {
      const res = await api.executeSql(connId, db, `qb-${tab.id}`, `qbq-${Date.now()}`, generatedSql, 1000);
      setExecResult(res);
      setBottomTab('results');
    } catch (e) {
      pushToast('error', 'Query failed', extractErrorMessage(e));
    } finally {
      setRunning(false);
    }
  };

  const firstResult = execResult?.statements.find((s) => s.columns.length > 0 && !s.error);

  return (
    <div className="flex h-full bg-[var(--bg-app)] overflow-hidden">
      {/* Left Table Picker */}
      <div className="w-[210px] shrink-0 border-r border-[var(--border-subtle)] bg-[var(--bg-panel)] flex flex-col">
        <div className="p-2 border-b border-[var(--border-subtle)]">
          <select
            value={schema}
            onChange={(e) => {
              setSchema(e.target.value);
              setAddedTables([]);
              setSelects([]);
              setJoins([]);
            }}
            className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 text-[11.5px] font-mono"
          >
            {schemas.length > 0 ? (
              schemas.map((s) => (
                <option key={s.name} value={s.name}>
                  {s.name}
                </option>
              ))
            ) : (
              <option value={schema}>{schema}</option>
            )}
          </select>
        </div>
        <div className="flex-1 overflow-y-auto p-1.5 space-y-0.5 text-[12px]">
          {(graph?.nodes ?? []).map((n) => {
            const added = addedTables.includes(n.table);
            return (
              <button
                key={n.id}
                onClick={() => addTableToCanvas(n.table)}
                disabled={added}
                className={`w-full flex items-center gap-1.5 px-2 py-1.5 rounded text-left ${
                  added
                    ? 'opacity-40 cursor-default'
                    : 'hover:bg-[var(--bg-hover)] text-[var(--text-primary)]'
                }`}
              >
                <Table2 className="w-3.5 h-3.5 text-violet-400 shrink-0" />
                <span className="truncate flex-1">{n.table}</span>
                {!added && <Plus className="w-3 h-3 text-[var(--text-muted)]" />}
              </button>
            );
          })}
        </div>
      </div>

      {/* Main Canvas + Bottom SQL/Results */}
      <div className="flex-1 flex flex-col min-w-0">
        {/* Toolbar */}
        <div className="h-9 shrink-0 flex items-center gap-2 px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[12px]">
          <label className="flex items-center gap-1.5 text-[11.5px] text-[var(--text-secondary)]">
            <input type="checkbox" checked={distinct} onChange={(e) => setDistinct(e.target.checked)} className="accent-violet-500" />
            DISTINCT
          </label>
          <span className="text-[11px] text-[var(--text-muted)]">Click a join edge to switch INNER / LEFT / RIGHT / FULL</span>
          <div className="ml-auto flex items-center gap-1.5">
            <button
              disabled={addedTables.length === 0}
              onClick={() => openSqlTab({ connectionId: connId, database: db, sql: generatedSql })}
              className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] disabled:opacity-40 text-[11.5px] flex items-center gap-1"
            >
              <FileCode2 className="w-3.5 h-3.5 text-blue-400" /> Open in SQL Tab
            </button>
            <button
              disabled={running || addedTables.length === 0}
              onClick={handleRun}
              className="px-3 py-1 rounded bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white text-[11.5px] font-medium flex items-center gap-1"
            >
              <Play className="w-3.5 h-3.5 fill-current" /> Run Query
            </button>
          </div>
        </div>

        {/* Canvas */}
        <div className="h-[52%] min-h-[200px] border-b border-[var(--border-subtle)]">
          <ReactFlow
            nodes={rfNodes}
            edges={rfEdges}
            nodeTypes={nodeTypes}
            onConnect={handleConnect}
            onEdgeClick={(_, edge) => cycleJoinType(edge.id)}
            onNodeDragStop={(_, node) =>
              setPositions((p) => ({ ...p, [node.id]: node.position }))
            }
            fitView
          >
            <Background gap={18} size={1} color="rgba(148,163,184,0.12)" />
            <Controls />
          </ReactFlow>
        </div>

        {/* Bottom Panel */}
        <div className="flex-1 min-h-0 flex flex-col">
          <div className="h-8 shrink-0 flex items-center gap-1 px-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
            {[
              { id: 'sql' as const, label: 'Live SQL' },
              { id: 'filters' as const, label: `Columns & Filters (${selects.length})` },
              ...(firstResult ? [{ id: 'results' as const, label: `Results (${firstResult.rows.length})` }] : []),
            ].map((t) => (
              <button
                key={t.id}
                onClick={() => setBottomTab(t.id)}
                className={`h-full px-2.5 border-b-2 ${
                  bottomTab === t.id
                    ? 'border-violet-500 text-[var(--text-primary)] font-medium'
                    : 'border-transparent text-[var(--text-muted)]'
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>

          <div className="flex-1 min-h-0 overflow-auto">
            {bottomTab === 'sql' && (
              <pre className="p-3 font-mono text-[12px] text-sky-300 selectable whitespace-pre-wrap">
                {generatedSql}
              </pre>
            )}

            {bottomTab === 'filters' && (
              <div className="p-3 space-y-3 text-[12px]">
                <div className="space-y-1.5">
                  <div className="text-[11px] font-semibold uppercase text-[var(--text-muted)]">Selected Columns & Aggregates</div>
                  {selects.map((s) => (
                    <div key={s.id} className="flex items-center gap-2">
                      <span className="font-mono text-[11.5px] w-48 truncate">{s.table}.{s.column}</span>
                      <select
                        value={s.agg}
                        onChange={(e) =>
                          setSelects((prev) =>
                            prev.map((x) => (x.id === s.id ? { ...x, agg: e.target.value as QbSelectItem['agg'] } : x)),
                          )
                        }
                        className="rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-0.5 text-[11px]"
                      >
                        <option value="">No aggregate</option>
                        <option value="COUNT">COUNT</option>
                        <option value="SUM">SUM</option>
                        <option value="AVG">AVG</option>
                        <option value="MIN">MIN</option>
                        <option value="MAX">MAX</option>
                      </select>
                      <input
                        value={s.alias}
                        onChange={(e) =>
                          setSelects((prev) =>
                            prev.map((x) => (x.id === s.id ? { ...x, alias: e.target.value } : x)),
                          )
                        }
                        placeholder="alias"
                        className="w-36 rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-0.5 font-mono text-[11px]"
                      />
                    </div>
                  ))}
                </div>
                <div className="flex items-center gap-3">
                  <button
                    onClick={() => setWheres((w) => [...w, { expr: '' }])}
                    className="px-2 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px]"
                  >
                    + WHERE clause
                  </button>
                  <input
                    value={orderBy}
                    onChange={(e) => setOrderBy(e.target.value)}
                    placeholder="ORDER BY (e.g. orders.ordered_at DESC)"
                    className="flex-1 max-w-sm rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono text-[11.5px]"
                  />
                  <label className="flex items-center gap-1.5 text-[11.5px]">
                    LIMIT
                    <input
                      type="number"
                      value={limit}
                      onChange={(e) => setLimit(Number(e.target.value) || 0)}
                      className="w-20 rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 font-mono text-[11.5px]"
                    />
                  </label>
                </div>
                {wheres.map((w, i) => (
                  <div key={i} className="flex items-center gap-2">
                    <input
                      value={w.expr}
                      onChange={(e) =>
                        setWheres((prev) => prev.map((x, j) => (j === i ? { expr: e.target.value } : x)))
                      }
                      placeholder='e.g. "orders"."total_amount" > 500'
                      className="flex-1 rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2.5 py-1 font-mono text-[11.5px]"
                    />
                    <button onClick={() => setWheres((prev) => prev.filter((_, j) => j !== i))} className="text-rose-400 p-1">
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}

            {bottomTab === 'results' && firstResult && (
              <ResultGrid columns={firstResult.columns} rows={firstResult.rows} executionMs={firstResult.executionMs} />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
