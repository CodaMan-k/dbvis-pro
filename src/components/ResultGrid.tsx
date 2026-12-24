import { useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { ArrowDown, ArrowUp, Copy, Download, Maximize2, Search } from 'lucide-react';
import {
  formatCellValue,
  rowsToCsv,
  rowsToJson,
  rowsToMarkdown,
  rowsToSqlInserts,
} from '@/lib/sqlHelpers';
import { copyToClipboard } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ResultColumn } from '@/types/database';
import { CellEditorModal } from '@/components/CellEditorModal';

interface ResultGridProps {
  columns: ResultColumn[];
  rows: unknown[][];
  isTruncated?: boolean;
  executionMs?: number;
  onExport?: () => void;
}

export function ResultGrid({
  columns,
  rows,
  isTruncated = false,
  executionMs,
  onExport,
}: ResultGridProps) {
  const pushToast = useAppStore((s) => s.pushToast);
  const parentRef = useRef<HTMLDivElement>(null);
  const [search, setSearch] = useState('');
  const [sortCol, setSortCol] = useState<number | null>(null);
  const [sortDir, setSortDir] = useState<'asc' | 'desc'>('asc');
  const [copyMenu, setCopyMenu] = useState(false);
  const [inspectCell, setInspectCell] = useState<{
    col: ResultColumn;
    value: unknown;
  } | null>(null);

  const filteredRows = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = q
      ? rows.filter((r) => r.some((c) => formatCellValue(c).toLowerCase().includes(q)))
      : rows;

    if (sortCol !== null) {
      list = [...list].sort((a, b) => {
        const av = a[sortCol];
        const bv = b[sortCol];
        if (av === null || av === undefined) return sortDir === 'asc' ? 1 : -1;
        if (bv === null || bv === undefined) return sortDir === 'asc' ? -1 : 1;
        if (typeof av === 'number' && typeof bv === 'number') {
          return sortDir === 'asc' ? av - bv : bv - av;
        }
        const sa = formatCellValue(av);
        const sb = formatCellValue(bv);
        return sortDir === 'asc' ? sa.localeCompare(sb) : sb.localeCompare(sa);
      });
    }
    return list;
  }, [rows, search, sortCol, sortDir]);

  const rowVirtualizer = useVirtualizer({
    count: filteredRows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 28,
    overscan: 15,
  });

  const colWidths = useMemo(
    () =>
      columns.map((c) => {
        let maxLen = c.name.length + c.typeName.length * 0.6;
        for (let i = 0; i < Math.min(rows.length, 30); i++) {
          const v = formatCellValue(rows[i]?.[columns.indexOf(c)]);
          if (v.length > maxLen) maxLen = v.length;
        }
        return Math.min(Math.max(maxLen * 8.2 + 28, 100), 320);
      }),
    [columns, rows],
  );

  const totalWidth = colWidths.reduce((a, b) => a + b, 48);

  const handleSort = (idx: number) => {
    if (sortCol === idx) {
      setSortDir((d) => (d === 'asc' ? 'desc' : 'asc'));
    } else {
      setSortCol(idx);
      setSortDir('asc');
    }
  };

  const handleCopyAs = async (fmt: 'csv' | 'tsv' | 'json' | 'sql' | 'md') => {
    setCopyMenu(false);
    const headers = columns.map((c) => c.name);
    const text =
      fmt === 'csv'
        ? rowsToCsv(headers, filteredRows, ',')
        : fmt === 'tsv'
          ? rowsToCsv(headers, filteredRows, '\t')
          : fmt === 'json'
            ? rowsToJson(headers, filteredRows)
            : fmt === 'sql'
              ? rowsToSqlInserts('"results"', headers, filteredRows)
              : rowsToMarkdown(headers, filteredRows);
    await copyToClipboard(text);
    pushToast('success', `Copied ${filteredRows.length} rows as ${fmt.toUpperCase()}`);
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)]">
      {/* Mini Toolbar */}
      <div className="h-8 shrink-0 flex items-center justify-between px-2.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] gap-2">
        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="w-3 h-3 absolute left-2 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Quick filter..."
              className="w-44 pl-6 pr-2 py-0.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-input)] text-[11.5px] focus:outline-none focus:border-blue-500"
            />
          </div>
          <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
            {filteredRows.length.toLocaleString()} rows
            {isTruncated && ' (truncated)'}
            {executionMs !== undefined && ` · ${executionMs} ms`}
          </span>
        </div>

        <div className="flex items-center gap-1 relative">
          <button
            onClick={() => setCopyMenu((v) => !v)}
            className="h-6 px-2 rounded text-[11px] flex items-center gap-1 hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
          >
            <Copy className="w-3 h-3" /> Copy As
          </button>
          {copyMenu && (
            <div
              className="absolute right-12 top-7 z-40 w-36 rounded-md border border-[var(--border-strong)] bg-[var(--bg-elevated)] py-1 shadow-xl"
              onMouseLeave={() => setCopyMenu(false)}
            >
              {(['csv', 'tsv', 'json', 'sql', 'md'] as const).map((fmt) => (
                <button
                  key={fmt}
                  onClick={() => handleCopyAs(fmt)}
                  className="w-full text-left px-3 py-1 text-[11.5px] hover:bg-[var(--bg-hover)] uppercase"
                >
                  {fmt}
                </button>
              ))}
            </div>
          )}
          {onExport && (
            <button
              onClick={onExport}
              className="h-6 px-2 rounded text-[11px] flex items-center gap-1 hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
            >
              <Download className="w-3 h-3" /> Export
            </button>
          )}
        </div>
      </div>

      {/* Virtualized Table */}
      <div ref={parentRef} className="flex-1 overflow-auto relative">
        <div style={{ width: Math.max(totalWidth, 400), minWidth: '100%' }}>
          {/* Sticky Header */}
          <div className="sticky top-0 z-10 flex border-b border-[var(--border-strong)] bg-[var(--bg-elevated)] text-[11.5px] font-medium">
            <div className="w-12 shrink-0 px-2 py-1.5 text-right text-[var(--text-muted)] border-r border-[var(--border-subtle)] select-none">
              #
            </div>
            {columns.map((col, idx) => (
              <div
                key={`${col.name}-${idx}`}
                style={{ width: colWidths[idx] }}
                onClick={() => handleSort(idx)}
                className="shrink-0 px-2.5 py-1 border-r border-[var(--border-subtle)] cursor-pointer hover:bg-[var(--bg-hover)] flex items-center justify-between gap-1 overflow-hidden"
                title={`${col.name} (${col.typeName})`}
              >
                <div className="min-w-0">
                  <div className="truncate text-[var(--text-primary)] leading-tight">{col.name}</div>
                  <div className="text-[9.5px] font-mono text-[var(--text-muted)] truncate leading-tight">
                    {col.typeName}
                  </div>
                </div>
                {sortCol === idx &&
                  (sortDir === 'asc' ? (
                    <ArrowUp className="w-3 h-3 text-blue-400 shrink-0" />
                  ) : (
                    <ArrowDown className="w-3 h-3 text-blue-400 shrink-0" />
                  ))}
              </div>
            ))}
          </div>

          {/* Virtual Rows */}
          <div style={{ height: rowVirtualizer.getTotalSize(), position: 'relative' }}>
            {rowVirtualizer.getVirtualItems().map((vr) => {
              const row = filteredRows[vr.index];
              const isAlt = vr.index % 2 === 1;
              return (
                <div
                  key={vr.index}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    height: vr.size,
                    transform: `translateY(${vr.start}px)`,
                    backgroundColor: isAlt ? 'var(--row-alt)' : 'transparent',
                  }}
                  className="flex border-b border-[var(--border-subtle)]/70 hover:bg-[var(--bg-hover)] text-[12px] font-mono"
                >
                  <div className="w-12 shrink-0 px-2 flex items-center justify-end text-[10.5px] text-[var(--text-muted)] border-r border-[var(--border-subtle)] tabular-nums">
                    {vr.index + 1}
                  </div>
                  {columns.map((col, ci) => {
                    const val = row[ci];
                    const isNull = val === null || val === undefined;
                    const display = formatCellValue(val);
                    const isNum = typeof val === 'number';
                    return (
                      <div
                        key={ci}
                        style={{ width: colWidths[ci] }}
                        onDoubleClick={() => setInspectCell({ col, value: val })}
                        className={`group/cell shrink-0 px-2.5 flex items-center justify-between gap-1 border-r border-[var(--border-subtle)]/70 overflow-hidden selectable ${
                          isNum ? 'text-amber-300' : typeof val === 'boolean' ? 'text-violet-300' : 'text-[var(--text-primary)]'
                        }`}
                        title={isNull ? 'NULL' : display.slice(0, 500)}
                      >
                        <span className="truncate flex-1">
                          {isNull ? <span className="null-pill">NULL</span> : display}
                        </span>
                        <button
                          onClick={() => setInspectCell({ col, value: val })}
                          className="opacity-0 group-hover/cell:opacity-70 hover:!opacity-100 p-0.5 rounded shrink-0 text-[var(--text-muted)]"
                          title="Inspect cell"
                        >
                          <Maximize2 className="w-2.5 h-2.5" />
                        </button>
                      </div>
                    );
                  })}
                </div>
              );
            })}
          </div>
        </div>
      </div>

      {inspectCell && (
        <CellEditorModal
          open
          columnName={inspectCell.col.name}
          dataType={inspectCell.col.typeName}
          value={inspectCell.value}
          onClose={() => setInspectCell(null)}
        />
      )}
    </div>
  );
}
