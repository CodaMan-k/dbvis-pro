import { useMemo, useRef, useState } from 'react';
import {
  Background,
  Controls,
  Handle,
  Position,
  ReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import { toPng } from 'html-to-image';
import { AlertTriangle, Code2, Download, GitBranch } from 'lucide-react';
import { copyToClipboard } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

interface PlanNodeRaw {
  'Node Type': string;
  'Relation Name'?: string;
  'Index Name'?: string;
  'Alias'?: string;
  'Startup Cost'?: number;
  'Total Cost'?: number;
  'Plan Rows'?: number;
  'Actual Rows'?: number;
  'Actual Total Time'?: number;
  'Actual Loops'?: number;
  'Shared Hit Blocks'?: number;
  'Shared Read Blocks'?: number;
  'Filter'?: string;
  'Index Cond'?: string;
  'Hash Cond'?: string;
  'Join Type'?: string;
  Plans?: PlanNodeRaw[];
  [key: string]: unknown;
}

interface PlanNodeData extends Record<string, unknown> {
  raw: PlanNodeRaw;
  costPct: number;
  timePct: number;
  isMismatch: boolean;
  isSeqScanLarge: boolean;
}

function PlanFlowNode({ data }: NodeProps<Node<PlanNodeData>>) {
  const { raw, costPct, timePct, isMismatch, isSeqScanLarge } = data;
  const hot = timePct >= 40 || costPct >= 50 || isSeqScanLarge;
  const warn = !hot && (timePct >= 20 || costPct >= 25 || isMismatch);

  const borderClass = hot
    ? 'border-rose-500/80 shadow-rose-500/15'
    : warn
      ? 'border-amber-500/70 shadow-amber-500/10'
      : 'border-[var(--border-strong)]';

  const headerBg = hot
    ? 'bg-rose-500/20 text-rose-300'
    : warn
      ? 'bg-amber-500/15 text-amber-300'
      : 'bg-[var(--bg-elevated)] text-[var(--text-primary)]';

  return (
    <div className={`w-[270px] rounded-lg border ${borderClass} bg-[var(--bg-panel)] shadow-lg overflow-hidden text-[11px]`}>
      <Handle type="target" position={Position.Top} className="!bg-blue-500 !w-2 !h-2" />
      <div className={`px-3 py-1.5 font-semibold flex items-center justify-between gap-2 ${headerBg}`}>
        <span className="truncate">
          {raw['Node Type']}
          {raw['Join Type'] ? ` (${raw['Join Type']})` : ''}
        </span>
        {(hot || isMismatch) && <AlertTriangle className="w-3.5 h-3.5 shrink-0" />}
      </div>
      <div className="p-2.5 space-y-1 font-mono text-[10.5px]">
        {(raw['Relation Name'] || raw['Index Name']) && (
          <div className="text-sky-400 truncate">
            {raw['Relation Name'] ? `on ${raw['Relation Name']}` : ''}
            {raw['Index Name'] ? ` using ${raw['Index Name']}` : ''}
          </div>
        )}
        <div className="flex justify-between text-[var(--text-secondary)]">
          <span>Cost: {raw['Startup Cost'] ?? 0}..{raw['Total Cost'] ?? 0}</span>
          <span className="font-semibold text-[var(--text-primary)]">{costPct.toFixed(0)}%</span>
        </div>
        {raw['Actual Total Time'] !== undefined && (
          <div className="flex justify-between text-[var(--text-secondary)]">
            <span>Time: {raw['Actual Total Time'].toFixed(2)} ms × {raw['Actual Loops'] ?? 1}</span>
            <span className="font-semibold text-emerald-400">{timePct.toFixed(0)}%</span>
          </div>
        )}
        <div className="flex justify-between text-[var(--text-secondary)]">
          <span>Est rows: {raw['Plan Rows'] ?? 0}</span>
          {raw['Actual Rows'] !== undefined && (
            <span className={isMismatch ? 'text-amber-400 font-semibold' : 'text-[var(--text-primary)]'}>
              Act: {raw['Actual Rows']}
            </span>
          )}
        </div>
        {(raw['Shared Hit Blocks'] !== undefined || raw['Shared Read Blocks'] !== undefined) && (
          <div className="text-[var(--text-muted)]">
            Buffers: hit={raw['Shared Hit Blocks'] ?? 0} read={raw['Shared Read Blocks'] ?? 0}
          </div>
        )}
        {(raw['Index Cond'] || raw['Hash Cond'] || raw['Filter']) && (
          <div className="pt-1 border-t border-[var(--border-subtle)] text-[10px] text-[var(--text-muted)] line-clamp-2 break-all">
            {raw['Index Cond'] || raw['Hash Cond'] || raw['Filter']}
          </div>
        )}
      </div>
      <Handle type="source" position={Position.Bottom} className="!bg-blue-500 !w-2 !h-2" />
    </div>
  );
}

const nodeTypes = { planNode: PlanFlowNode };

export function ExplainPlanView({
  planJson,
  executionMs,
  analyzed,
}: {
  planJson: unknown;
  executionMs: number;
  analyzed: boolean;
}) {
  const pushToast = useAppStore((s) => s.pushToast);
  const flowRef = useRef<HTMLDivElement>(null);
  const [showRaw, setShowRaw] = useState(false);

  const { nodes, edges, planningTime, execTime } = useMemo(() => {
    const arr = Array.isArray(planJson) ? planJson : [planJson];
    const root = (arr[0] as Record<string, unknown>) || {};
    const topPlan = root['Plan'] as PlanNodeRaw | undefined;
    const pTime = typeof root['Planning Time'] === 'number' ? root['Planning Time'] : null;
    const eTime = typeof root['Execution Time'] === 'number' ? root['Execution Time'] : null;

    if (!topPlan) {
      return { nodes: [] as Node<PlanNodeData>[], edges: [] as Edge[], planningTime: pTime, execTime: eTime };
    }

    const totalCost = Math.max(topPlan['Total Cost'] ?? 1, 0.01);
    const totalTime = Math.max(topPlan['Actual Total Time'] ?? 1, 0.01);

    const g = new dagre.graphlib.Graph();
    g.setDefaultEdgeLabel(() => ({}));
    g.setGraph({ rankdir: 'TB', nodesep: 50, ranksep: 65 });

    const outNodes: Node<PlanNodeData>[] = [];
    const outEdges: Edge[] = [];
    let counter = 0;

    const visit = (plan: PlanNodeRaw, parentId?: string) => {
      const id = `p-${counter++}`;
      const childCost = (plan.Plans ?? []).reduce((s, c) => s + (c['Total Cost'] ?? 0), 0);
      const selfCost = Math.max((plan['Total Cost'] ?? 0) - childCost, 0);
      const costPct = (selfCost / totalCost) * 100;
      const selfTime = plan['Actual Total Time'] !== undefined
        ? Math.max(
            plan['Actual Total Time'] * (plan['Actual Loops'] ?? 1) -
              (plan.Plans ?? []).reduce(
                (s, c) => s + (c['Actual Total Time'] ?? 0) * (c['Actual Loops'] ?? 1),
                0,
              ),
            0,
          )
        : 0;
      const timePct = analyzed ? (selfTime / totalTime) * 100 : 0;
      const est = Math.max(plan['Plan Rows'] ?? 1, 1);
      const act = plan['Actual Rows'];
      const isMismatch = act !== undefined && (act / est >= 10 || est / Math.max(act, 1) >= 10);
      const isSeqScanLarge =
        plan['Node Type'] === 'Seq Scan' && ((plan['Actual Rows'] ?? plan['Plan Rows'] ?? 0) >= 1000);

      outNodes.push({
        id,
        type: 'planNode',
        position: { x: 0, y: 0 },
        data: { raw: plan, costPct, timePct, isMismatch, isSeqScanLarge },
      });
      g.setNode(id, { width: 270, height: 150 });

      if (parentId) {
        outEdges.push({
          id: `${parentId}-${id}`,
          source: parentId,
          target: id,
          animated: timePct >= 30,
          style: { stroke: '#4b5563', strokeWidth: 1.5 },
        });
        g.setEdge(parentId, id);
      }

      for (const child of plan.Plans ?? []) {
        visit(child, id);
      }
    };

    visit(topPlan);
    dagre.layout(g);

    const laidOut = outNodes.map((n) => {
      const pos = g.node(n.id);
      return {
        ...n,
        position: { x: pos.x - 135, y: pos.y - 75 },
      };
    });

    return { nodes: laidOut, edges: outEdges, planningTime: pTime, execTime: eTime };
  }, [planJson, analyzed]);

  const exportPng = async () => {
    if (!flowRef.current) return;
    try {
      const url = await toPng(flowRef.current, { backgroundColor: '#0c0e14' });
      const a = document.createElement('a');
      a.href = url;
      a.download = 'explain-plan.png';
      a.click();
    } catch {
      pushToast('error', 'Failed to export PNG');
    }
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)]">
      <div className="h-8 shrink-0 flex items-center justify-between px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
        <div className="flex items-center gap-3">
          <span className="font-medium text-blue-400">
            {analyzed ? 'EXPLAIN ANALYZE' : 'EXPLAIN'}
          </span>
          {planningTime !== null && (
            <span className="text-[var(--text-secondary)]">
              Planning: <strong className="text-[var(--text-primary)]">{planningTime.toFixed(2)} ms</strong>
            </span>
          )}
          {execTime !== null && (
            <span className="text-[var(--text-secondary)]">
              Execution: <strong className="text-emerald-400">{execTime.toFixed(2)} ms</strong>
            </span>
          )}
          <span className="text-[var(--text-muted)]">Round-trip: {executionMs} ms</span>
        </div>
        <div className="flex items-center gap-1">
          <button
            onClick={() => setShowRaw((v) => !v)}
            className="h-6 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[var(--text-secondary)]"
          >
            {showRaw ? <GitBranch className="w-3 h-3" /> : <Code2 className="w-3 h-3" />}
            {showRaw ? 'Visual Tree' : 'Raw JSON'}
          </button>
          <button
            onClick={async () => {
              await copyToClipboard(JSON.stringify(planJson, null, 2));
              pushToast('success', 'Copied explain JSON');
            }}
            className="h-6 px-2 rounded hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
          >
            Copy JSON
          </button>
          {!showRaw && (
            <button
              onClick={exportPng}
              className="h-6 px-2 rounded hover:bg-[var(--bg-hover)] flex items-center gap-1 text-[var(--text-secondary)]"
            >
              <Download className="w-3 h-3" /> PNG
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 min-h-0" ref={flowRef}>
        {showRaw ? (
          <pre className="h-full overflow-auto p-3 font-mono text-[11.5px] text-[var(--text-primary)] selectable">
            {JSON.stringify(planJson, null, 2)}
          </pre>
        ) : (
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            fitView
            nodesDraggable
            minZoom={0.2}
            maxZoom={1.5}
          >
            <Background gap={18} size={1} color="rgba(148,163,184,0.12)" />
            <Controls />
          </ReactFlow>
        )}
      </div>
    </div>
  );
}
