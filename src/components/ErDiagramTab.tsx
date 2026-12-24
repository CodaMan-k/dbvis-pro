import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Background,
  Controls,
  Handle,
  MarkerType,
  MiniMap,
  Position,
  ReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import { toPng, toSvg } from 'html-to-image';
import { Download, KeyRound, Link2, RefreshCw, Search, Table2 } from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ErdGraph, ErdNode } from '@/types/database';
import type { WorkspaceTab } from '@/types/workspace';

interface ErdNodeData extends Record<string, unknown> {
  tableNode: ErdNode;
  highlighted: boolean;
  onOpenTable: (schema: string, table: string) => void;
}

function ErdTableNode({ data }: NodeProps<Node<ErdNodeData>>) {
  const { tableNode, highlighted, onOpenTable } = data;
  return (
    <div
      className={`w-[235px] rounded-lg border bg-[var(--bg-panel)] shadow-xl overflow-hidden text-[11px] ${
        highlighted ? 'border-cyan-400 ring-2 ring-cyan-500/30' : 'border-[var(--border-strong)]'
      }`}
    >
      <Handle type="target" position={Position.Left} className="!bg-cyan-400 !w-2 !h-2" />
      <div
        onDoubleClick={() => onOpenTable(tableNode.schema, tableNode.table)}
        className="px-2.5 py-1.5 bg-[var(--bg-elevated)] border-b border-[var(--border-subtle)] flex items-center justify-between cursor-pointer hover:bg-[var(--bg-hover)]"
        title="Double-click to open table"
      >
        <span className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)] truncate">
          <Table2 className="w-3.5 h-3.5 text-sky-400 shrink-0" />
          {tableNode.table}
        </span>
        <span className="text-[10px] text-[var(--text-muted)] tabular-nums">
          ~{tableNode.estimatedRows}
        </span>
      </div>
      <div className="divide-y divide-[var(--border-subtle)]/50 max-h-[260px] overflow-y-auto">
        {tableNode.columns.map((c) => (
          <div key={c.name} className="px-2.5 py-1 flex items-center justify-between gap-2 font-mono text-[10.5px]">
            <span className="flex items-center gap-1.5 truncate text-[var(--text-primary)]">
              {c.isPrimaryKey ? (
                <KeyRound className="w-3 h-3 text-amber-400 shrink-0" />
              ) : c.isForeignKey ? (
                <Link2 className="w-3 h-3 text-blue-400 shrink-0" />
              ) : (
                <span className="w-3 shrink-0" />
              )}
              <span className="truncate">{c.name}</span>
            </span>
            <span className="text-[9.5px] text-[var(--text-muted)] truncate shrink-0">
              {c.dataType}
            </span>
          </div>
        ))}
      </div>
      <Handle type="source" position={Position.Right} className="!bg-blue-400 !w-2 !h-2" />
    </div>
  );
}

const nodeTypes = { erdTable: ErdTableNode };

export function ErDiagramTab({ tab }: { tab: WorkspaceTab }) {
  const schemasCache = useAppStore((s) => s.schemasCache);
  const openTableTab = useAppStore((s) => s.openTableTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const connId = tab.connectionId ?? '';
  const db = tab.database ?? '';
  const [schema, setSchema] = useState(tab.schema ?? 'public');
  const [graph, setGraph] = useState<ErdGraph | null>(null);
  const [layoutDir, setLayoutDir] = useState<'LR' | 'TB'>('LR');
  const [search, setSearch] = useState('');
  const [loading, setLoading] = useState(false);
  const flowRef = useRef<HTMLDivElement>(null);

  const schemas = schemasCache[`${connId}::${db}`] ?? [];

  const loadGraph = useCallback(async () => {
    if (!connId || !schema) return;
    setLoading(true);
    try {
      const g = await api.getErdGraph(connId, db, schema);
      setGraph(g);
    } catch (e) {
      pushToast('error', `Failed to load ERD for ${schema}`, extractErrorMessage(e));
    } finally {
      setLoading(false);
    }
  }, [connId, db, schema, pushToast]);

  useEffect(() => {
    loadGraph();
  }, [loadGraph]);

  const { nodes, edges } = useMemo(() => {
    if (!graph) return { nodes: [] as Node<ErdNodeData>[], edges: [] as Edge[] };
    const dg = new dagre.graphlib.Graph();
    dg.setDefaultEdgeLabel(() => ({}));
    dg.setGraph({ rankdir: layoutDir, nodesep: 60, ranksep: 90 });

    const q = search.trim().toLowerCase();
    for (const n of graph.nodes) {
      const estH = Math.min(34 + n.columns.length * 23, 300);
      dg.setNode(n.id, { width: 235, height: estH });
    }
    for (const e of graph.edges) {
      dg.setEdge(e.source, e.target);
    }
    dagre.layout(dg);

    const outNodes: Node<ErdNodeData>[] = graph.nodes.map((n) => {
      const pos = dg.node(n.id);
      const estH = Math.min(34 + n.columns.length * 23, 300);
      return {
        id: n.id,
        type: 'erdTable',
        position: { x: pos.x - 117, y: pos.y - estH / 2 },
        data: {
          tableNode: n,
          highlighted: Boolean(q && n.table.toLowerCase().includes(q)),
          onOpenTable: (sch, tbl) =>
            openTableTab({ connectionId: connId, database: db, schema: sch, table: tbl, subTab: 'data' }),
        },
      };
    });

    const outEdges: Edge[] = graph.edges.map((e) => ({
      id: e.id,
      source: e.source,
      target: e.target,
      label: `${e.sourceColumn} → ${e.targetColumn}`,
      labelStyle: { fill: '#94a3b8', fontSize: 10, fontFamily: 'monospace' },
      labelBgStyle: { fill: '#12151e', fillOpacity: 0.9 },
      style: { stroke: '#38bdf8', strokeWidth: 1.5 },
      markerEnd: { type: MarkerType.ArrowClosed, color: '#38bdf8', width: 14, height: 14 },
    }));

    return { nodes: outNodes, edges: outEdges };
  }, [graph, layoutDir, search, connId, db, openTableTab]);

  const exportImage = async (fmt: 'png' | 'svg') => {
    if (!flowRef.current) return;
    try {
      const dataUrl =
        fmt === 'png'
          ? await toPng(flowRef.current, { backgroundColor: '#0c0e14' })
          : await toSvg(flowRef.current, { backgroundColor: '#0c0e14' });
      const a = document.createElement('a');
      a.href = dataUrl;
      a.download = `erd-${schema}.${fmt}`;
      a.click();
    } catch {
      pushToast('error', `Failed to export ${fmt.toUpperCase()}`);
    }
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)]">
      <div className="h-10 shrink-0 flex items-center gap-2.5 px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[12px]">
        <select
          value={schema}
          onChange={(e) => setSchema(e.target.value)}
          className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 font-mono text-[11.5px]"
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

        <div className="relative">
          <Search className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Highlight table..."
            className="w-44 pl-7 pr-2 py-1 rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] text-[11.5px]"
          />
        </div>

        <button
          onClick={() => setLayoutDir((d) => (d === 'LR' ? 'TB' : 'LR'))}
          className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px]"
        >
          Layout: {layoutDir}
        </button>

        <button
          onClick={loadGraph}
          className="p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
          title="Refresh ERD"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
        </button>

        <span className="text-[11px] text-[var(--text-muted)] ml-1">
          {graph ? `${graph.nodes.length} tables · ${graph.edges.length} relations` : ''}
        </span>

        <div className="ml-auto flex items-center gap-1.5">
          <button
            onClick={() => exportImage('png')}
            className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1"
          >
            <Download className="w-3 h-3" /> PNG
          </button>
          <button
            onClick={() => exportImage('svg')}
            className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1"
          >
            <Download className="w-3 h-3" /> SVG
          </button>
        </div>
      </div>

      <div className="flex-1 min-h-0" ref={flowRef}>
        {graph && graph.nodes.length === 0 ? (
          <div className="h-full flex items-center justify-center text-[var(--text-muted)] text-[12.5px]">
            No tables found in schema <span className="font-mono ml-1">{schema}</span>.
          </div>
        ) : (
          <ReactFlow
            key={`${schema}-${layoutDir}-${graph?.nodes.length ?? 0}`}
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            fitView
            minZoom={0.15}
            maxZoom={2}
          >
            <Background gap={20} size={1} color="rgba(148,163,184,0.12)" />
            <Controls />
            <MiniMap nodeColor="#38bdf8" maskColor="rgba(12,14,20,0.75)" />
          </ReactFlow>
        )}
      </div>
    </div>
  );
}
