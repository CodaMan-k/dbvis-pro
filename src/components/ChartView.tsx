import { useMemo, useRef, useState } from 'react';
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Legend,
  Line,
  LineChart,
  Pie,
  PieChart,
  ResponsiveContainer,
  Scatter,
  ScatterChart,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { toPng } from 'html-to-image';
import { Download } from 'lucide-react';
import { formatCellValue } from '@/lib/sqlHelpers';
import type { ResultColumn } from '@/types/database';

const COLORS = ['#3b82f6', '#10b981', '#f59e0b', '#8b5cf6', '#ec4899', '#06b6d4', '#f43f5e'];

export function ChartView({
  columns,
  rows,
}: {
  columns: ResultColumn[];
  rows: unknown[][];
}) {
  const chartRef = useRef<HTMLDivElement>(null);
  const [chartType, setChartType] = useState<'bar' | 'line' | 'area' | 'pie' | 'scatter'>('bar');
  const [xCol, setXCol] = useState(columns[0]?.name ?? '');
  const numericCols = useMemo(
    () =>
      columns
        .filter((c, idx) => {
          const t = c.typeName.toLowerCase();
          if (t.includes('int') || t.includes('numeric') || t.includes('float') || t.includes('double') || t === 'real') {
            return true;
          }
          const sample = rows.slice(0, 10).map((r) => r[idx]).filter((v) => v !== null && v !== undefined);
          return sample.length > 0 && sample.every((v) => !Number.isNaN(Number(v)));
        })
        .map((c) => c.name),
    [columns, rows],
  );
  const [yCols, setYCols] = useState<string[]>(() =>
    numericCols.length > 0 ? [numericCols[0]] : columns[1] ? [columns[1].name] : [],
  );

  const chartData = useMemo(() => {
    const xIdx = columns.findIndex((c) => c.name === xCol);
    return rows.slice(0, 300).map((r) => {
      const obj: Record<string, string | number> = {
        __x: xIdx >= 0 ? formatCellValue(r[xIdx]) : '',
      };
      for (const yc of yCols) {
        const yIdx = columns.findIndex((c) => c.name === yc);
        const n = Number(yIdx >= 0 ? r[yIdx] : 0);
        obj[yc] = Number.isFinite(n) ? n : 0;
      }
      if (chartType === 'scatter' && xIdx >= 0) {
        obj.__xn = Number(r[xIdx]) || 0;
      }
      return obj;
    });
  }, [columns, rows, xCol, yCols, chartType]);

  const toggleYCol = (name: string) => {
    setYCols((prev) =>
      prev.includes(name) ? prev.filter((x) => x !== name) : [...prev, name],
    );
  };

  const exportPng = async () => {
    if (!chartRef.current) return;
    const url = await toPng(chartRef.current, { backgroundColor: '#0c0e14' });
    const a = document.createElement('a');
    a.href = url;
    a.download = 'query-chart.png';
    a.click();
  };

  if (columns.length === 0 || rows.length === 0) {
    return (
      <div className="h-full flex items-center justify-center text-[12px] text-[var(--text-muted)]">
        Run a query returning rows to visualize results as a chart.
      </div>
    );
  }

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)]">
      <div className="shrink-0 flex flex-wrap items-center gap-3 px-3 py-2 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11.5px]">
        <select
          value={chartType}
          onChange={(e) => setChartType(e.target.value as typeof chartType)}
          className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1"
        >
          <option value="bar">Bar Chart</option>
          <option value="line">Line Chart</option>
          <option value="area">Area Chart</option>
          <option value="pie">Pie / Donut</option>
          <option value="scatter">Scatter Plot</option>
        </select>

        <div className="flex items-center gap-1.5">
          <span className="text-[var(--text-muted)]">X Axis:</span>
          <select
            value={xCol}
            onChange={(e) => setXCol(e.target.value)}
            className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1"
          >
            {columns.map((c) => (
              <option key={c.name} value={c.name}>
                {c.name}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1.5 flex-wrap">
          <span className="text-[var(--text-muted)]">Y Series:</span>
          {columns.map((c) => {
            const active = yCols.includes(c.name);
            return (
              <button
                key={c.name}
                onClick={() => toggleYCol(c.name)}
                className={`px-2 py-0.5 rounded border text-[11px] transition-colors ${
                  active
                    ? 'border-blue-500 bg-blue-500/20 text-blue-300'
                    : 'border-[var(--border-subtle)] text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
                }`}
              >
                {c.name}
              </button>
            );
          })}
        </div>

        <button
          onClick={exportPng}
          className="ml-auto px-2 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] flex items-center gap-1"
        >
          <Download className="w-3 h-3" /> PNG
        </button>
      </div>

      <div className="flex-1 min-h-0 p-4" ref={chartRef}>
        <ResponsiveContainer width="100%" height="100%">
          {chartType === 'bar' ? (
            <BarChart data={chartData}>
              <CartesianGrid strokeDasharray="3 3" stroke="rgba(148,163,184,0.15)" />
              <XAxis dataKey="__x" tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <YAxis tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <Tooltip contentStyle={{ backgroundColor: '#181c28', borderColor: '#31394d', fontSize: 12 }} />
              <Legend />
              {yCols.map((y, i) => (
                <Bar key={y} dataKey={y} fill={COLORS[i % COLORS.length]} radius={[3, 3, 0, 0]} />
              ))}
            </BarChart>
          ) : chartType === 'line' ? (
            <LineChart data={chartData}>
              <CartesianGrid strokeDasharray="3 3" stroke="rgba(148,163,184,0.15)" />
              <XAxis dataKey="__x" tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <YAxis tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <Tooltip contentStyle={{ backgroundColor: '#181c28', borderColor: '#31394d', fontSize: 12 }} />
              <Legend />
              {yCols.map((y, i) => (
                <Line key={y} type="monotone" dataKey={y} stroke={COLORS[i % COLORS.length]} strokeWidth={2} dot={false} />
              ))}
            </LineChart>
          ) : chartType === 'area' ? (
            <AreaChart data={chartData}>
              <CartesianGrid strokeDasharray="3 3" stroke="rgba(148,163,184,0.15)" />
              <XAxis dataKey="__x" tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <YAxis tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <Tooltip contentStyle={{ backgroundColor: '#181c28', borderColor: '#31394d', fontSize: 12 }} />
              <Legend />
              {yCols.map((y, i) => (
                <Area
                  key={y}
                  type="monotone"
                  dataKey={y}
                  stroke={COLORS[i % COLORS.length]}
                  fill={COLORS[i % COLORS.length]}
                  fillOpacity={0.22}
                />
              ))}
            </AreaChart>
          ) : chartType === 'pie' ? (
            <PieChart>
              <Tooltip contentStyle={{ backgroundColor: '#181c28', borderColor: '#31394d', fontSize: 12 }} />
              <Legend />
              <Pie
                data={chartData.slice(0, 20)}
                dataKey={yCols[0] || '__x'}
                nameKey="__x"
                cx="50%"
                cy="50%"
                innerRadius="42%"
                outerRadius="72%"
                paddingAngle={2}
              >
                {chartData.slice(0, 20).map((_, i) => (
                  <Cell key={i} fill={COLORS[i % COLORS.length]} />
                ))}
              </Pie>
            </PieChart>
          ) : (
            <ScatterChart>
              <CartesianGrid strokeDasharray="3 3" stroke="rgba(148,163,184,0.15)" />
              <XAxis type="number" dataKey="__xn" name={xCol} tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <YAxis type="number" dataKey={yCols[0]} name={yCols[0]} tick={{ fill: '#94a3b8', fontSize: 11 }} />
              <Tooltip contentStyle={{ backgroundColor: '#181c28', borderColor: '#31394d', fontSize: 12 }} />
              <Scatter name={yCols[0]} data={chartData} fill="#3b82f6" />
            </ScatterChart>
          )}
        </ResponsiveContainer>
      </div>
    </div>
  );
}
