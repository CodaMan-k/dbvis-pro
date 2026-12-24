import { useCallback, useEffect, useRef, useState } from 'react';
import Editor, { type OnMount } from '@monaco-editor/react';
import type * as Monaco from 'monaco-editor';
import {
  AlignLeft,
  BarChart3,
  BookmarkPlus,
  Copy,
  GitBranch,
  MessageSquareText,
  Play,
  PlayCircle,
  Square,
  Table2,
  X,
} from 'lucide-react';
import {
  extractSqlVariables,
  formatSql,
  substituteSqlVariables,
} from '@/lib/sqlHelpers';
import { api, copyToClipboard, extractErrorMessage } from '@/lib/tauri';
import { setActiveAutocompleteCatalog } from '@/lib/monacoSetup';
import { useAppStore } from '@/store/useAppStore';
import type { ExplainResult, QueryExecutionResult, StatementResult } from '@/types/database';
import type { WorkspaceTab } from '@/types/workspace';
import { ResultGrid } from '@/components/ResultGrid';
import { ExplainPlanView } from '@/components/ExplainPlanView';
import { ChartView } from '@/components/ChartView';
import { VariablesModal } from '@/components/VariablesModal';

function formatStatementMessage(st: StatementResult): string {
  const lines: string[] = [
    `Statement #${st.index + 1} (line ${st.startLine}) — ${st.commandTag} (${st.executionMs} ms)`,
  ];
  if (st.error) {
    lines.push(`${st.error.code ? `[${st.error.code}] ` : ''}${st.error.message}`);
    if (st.error.detail) lines.push(`Detail: ${st.error.detail}`);
    if (st.error.hint) lines.push(`Hint: ${st.error.hint}`);
    if (st.error.position !== null && st.error.position !== undefined) {
      lines.push(`Position: ${st.error.position}`);
    }
    if (st.sql.trim()) {
      lines.push(`SQL:\n${st.sql.trim()}`);
    }
  } else if (st.sql.trim()) {
    lines.push(st.sql.trim());
  }
  return lines.join('\n');
}

export function SqlCommanderTab({ tab }: { tab: WorkspaceTab }) {
  const theme = useAppStore((s) => s.theme);
  const connections = useAppStore((s) => s.connections);
  const activeConnections = useAppStore((s) => s.activeConnections);
  const databasesCache = useAppStore((s) => s.databasesCache);
  const autocompleteCache = useAppStore((s) => s.autocompleteCache);
  const updateTab = useAppStore((s) => s.updateTab);
  const refreshBookmarks = useAppStore((s) => s.refreshBookmarks);
  const refreshHistory = useAppStore((s) => s.refreshHistory);
  const refreshSchemas = useAppStore((s) => s.refreshSchemas);
  const refreshAutocomplete = useAppStore((s) => s.refreshAutocomplete);
  const openExportModal = useAppStore((s) => s.openExportModal);
  const pushToast = useAppStore((s) => s.pushToast);

  const editorRef = useRef<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const [sql, setSql] = useState(tab.sql ?? '');
  const [running, setRunning] = useState(false);
  const [activeQueryId, setActiveQueryId] = useState<string | null>(null);
  const [txStatus, setTxStatus] = useState<'idle' | 'in_tx' | 'failed'>('idle');
  const [result, setResult] = useState<QueryExecutionResult | null>(null);
  const [explainResult, setExplainResult] = useState<ExplainResult | null>(null);
  const [bottomTab, setBottomTab] = useState<string>('messages');
  const [splitPct, setSplitPct] = useState(46);
  const [pendingVars, setPendingVars] = useState<{
    vars: string[];
    sqlText: string;
    mode: 'run' | 'explain' | 'explain-analyze';
  } | null>(null);
  const [bookmarkPrompt, setBookmarkPrompt] = useState(false);
  const [bookmarkName, setBookmarkName] = useState(tab.title);
  const [bookmarkFolder, setBookmarkFolder] = useState('General');
  const containerRef = useRef<HTMLDivElement>(null);

  const connId = tab.connectionId;
  const activeConn = connId ? activeConnections[connId] : undefined;
  const database = tab.database ?? activeConn?.database;
  const sessionId = tab.sessionId ?? tab.id;
  const dbs = connId ? databasesCache[connId] ?? [] : [];

  useEffect(() => {
    if (connId && database) {
      const cat = autocompleteCache[`${connId}::${database}`] ?? null;
      setActiveAutocompleteCatalog(cat);
    }
  }, [connId, database, autocompleteCache]);

  const getSelectedOrFullSql = (preferAll: boolean): string => {
    const editor = editorRef.current;
    if (!editor) return sql;
    if (!preferAll) {
      const sel = editor.getSelection();
      if (sel && !sel.isEmpty()) {
        const txt = editor.getModel()?.getValueInRange(sel) ?? '';
        if (txt.trim()) return txt;
      }
    }
    return editor.getValue();
  };

  const runSqlInternal = useCallback(
    async (textToRun: string) => {
      if (!connId || !activeConn) {
        pushToast('warning', 'Select an active connection first');
        return;
      }
      if (!textToRun.trim()) return;
      const qid = `q-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      setRunning(true);
      setActiveQueryId(qid);
      try {
        const res = await api.executeSql(connId, database, sessionId, qid, textToRun, 5000);
        setResult(res);
        setTxStatus((res.txStatus as 'idle' | 'in_tx' | 'failed') || 'idle');
        const firstGridIdx = res.statements.findIndex((s) => s.columns.length > 0 && !s.error);
        if (firstGridIdx >= 0) {
          setBottomTab(`stmt-${firstGridIdx}`);
        } else {
          setBottomTab('messages');
        }
        // Refresh schemas if DDL likely ran
        if (/\b(CREATE|ALTER|DROP)\b/i.test(textToRun)) {
          refreshSchemas(connId, database);
          refreshAutocomplete(connId, database);
        }
        refreshHistory();
      } catch (e) {
        pushToast('error', 'Query execution failed', extractErrorMessage(e));
      } finally {
        setRunning(false);
        setActiveQueryId(null);
      }
    },
    [connId, activeConn, database, sessionId, pushToast, refreshSchemas, refreshAutocomplete, refreshHistory],
  );

  const runExplainInternal = useCallback(
    async (textToRun: string, analyze: boolean) => {
      if (!connId || !activeConn) {
        pushToast('warning', 'Select an active connection first');
        return;
      }
      if (!textToRun.trim()) return;
      setRunning(true);
      try {
        const res = await api.explainQuery(connId, database, textToRun, analyze);
        setExplainResult(res);
        setBottomTab('explain');
      } catch (e) {
        pushToast('error', 'EXPLAIN failed', extractErrorMessage(e));
      } finally {
        setRunning(false);
      }
    },
    [connId, activeConn, database, pushToast],
  );

  const triggerAction = useCallback(
    (mode: 'run' | 'explain' | 'explain-analyze', preferAll: boolean) => {
      const target = getSelectedOrFullSql(preferAll);
      if (!target.trim()) return;
      const vars = extractSqlVariables(target);
      if (vars.length > 0) {
        setPendingVars({ vars, sqlText: target, mode });
        return;
      }
      if (mode === 'run') runSqlInternal(target);
      else runExplainInternal(target, mode === 'explain-analyze');
    },
    [runSqlInternal, runExplainInternal, sql],
  );

  const handleStop = async () => {
    if (!activeQueryId) return;
    try {
      await api.cancelQuery(activeQueryId);
      pushToast('info', 'Cancellation signal sent');
    } catch {
      // ignore
    }
  };

  const handleFormat = () => {
    const formatted = formatSql(editorRef.current?.getValue() ?? sql, activeConn?.driver);
    setSql(formatted);
    updateTab(tab.id, { sql: formatted });
  };

  const handleTx = async (cmd: 'BEGIN' | 'COMMIT' | 'ROLLBACK') => {
    await runSqlInternal(cmd);
  };

  const handleSaveBookmark = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!bookmarkName.trim()) return;
    try {
      await api.saveBookmark({
        id: '',
        name: bookmarkName.trim(),
        folder: bookmarkFolder.trim() || 'General',
        sql,
        connectionId: connId ?? null,
        database: database ?? null,
        createdAt: '',
      });
      await refreshBookmarks();
      setBookmarkPrompt(false);
      pushToast('success', 'Saved bookmark', bookmarkName.trim());
    } catch (err) {
      pushToast('error', 'Failed to save bookmark', extractErrorMessage(err));
    }
  };

  const handleEditorMount: OnMount = (editor, monaco) => {
    editorRef.current = editor;
    editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => {
      triggerAction('run', false);
    });
    editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyMod.Shift | monaco.KeyCode.Enter, () => {
      triggerAction('run', true);
    });
    editor.addCommand(monaco.KeyMod.Shift | monaco.KeyMod.Alt | monaco.KeyCode.KeyF, () => {
      const f = formatSql(editor.getValue());
      editor.setValue(f);
      setSql(f);
    });
    editor.onDidFocusEditorText(() => {
      if (connId && database) {
        setActiveAutocompleteCatalog(autocompleteCache[`${connId}::${database}`] ?? null);
      }
    });
  };

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startPct = splitPct;
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect) return;
    const onMove = (ev: MouseEvent) => {
      const delta = ((ev.clientY - startY) / rect.height) * 100;
      setSplitPct(Math.min(82, Math.max(18, startPct + delta)));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const activeStmt = bottomTab.startsWith('stmt-')
    ? result?.statements[Number(bottomTab.slice(5))]
    : result?.statements.find((s) => s.columns.length > 0 && !s.error);

  return (
    <div ref={containerRef} className="flex flex-col h-full bg-[var(--bg-app)] overflow-hidden">
      {/* Toolbar */}
      <div className="shrink-0 flex flex-wrap items-center gap-1.5 px-2.5 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)]">
        {/* Connection & DB pickers */}
        <select
          value={connId ?? ''}
          onChange={(e) => {
            const nextId = e.target.value || undefined;
            const nextDb = nextId ? activeConnections[nextId]?.database : undefined;
            updateTab(tab.id, { connectionId: nextId, database: nextDb });
          }}
          className="h-7 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 text-[11.5px] max-w-[180px]"
        >
          <option value="">No connection</option>
          {Object.values(activeConnections).map((ac) => {
            const c = connections.find((x) => x.id === ac.connectionId);
            return (
              <option key={ac.connectionId} value={ac.connectionId}>
                {c?.name || ac.profileName}
              </option>
            );
          })}
        </select>

        {connId && activeConn && (
          <select
            value={database ?? ''}
            onChange={(e) => updateTab(tab.id, { database: e.target.value })}
            className="h-7 rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 text-[11.5px] font-mono max-w-[150px]"
          >
            {dbs.length > 0 ? (
              dbs.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name}
                </option>
              ))
            ) : (
              <option value={database}>{database}</option>
            )}
          </select>
        )}

        <div className="h-5 w-px bg-[var(--border-subtle)] mx-0.5" />

        {/* Run / Stop */}
        <button
          disabled={running || !activeConn}
          onClick={() => triggerAction('run', false)}
          className="h-7 px-2.5 rounded bg-emerald-600 hover:bg-emerald-500 disabled:opacity-45 text-white text-[12px] font-medium flex items-center gap-1"
          title="Execute selection or script (Cmd+Enter)"
        >
          <Play className="w-3.5 h-3.5 fill-current" /> Run
        </button>

        <button
          disabled={running || !activeConn}
          onClick={() => triggerAction('run', true)}
          className="h-7 px-2 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] disabled:opacity-45 text-[11.5px] flex items-center gap-1"
          title="Execute entire script (Cmd+Shift+Enter)"
        >
          <PlayCircle className="w-3.5 h-3.5 text-emerald-400" /> All
        </button>

        {running && (
          <button
            onClick={handleStop}
            className="h-7 px-2.5 rounded bg-rose-600 hover:bg-rose-500 text-white text-[12px] font-medium flex items-center gap-1"
          >
            <Square className="w-3 h-3 fill-current" /> Stop
          </button>
        )}

        <div className="h-5 w-px bg-[var(--border-subtle)] mx-0.5" />

        {/* Explain */}
        <button
          disabled={running || !activeConn}
          onClick={() => triggerAction('explain', false)}
          className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] disabled:opacity-45 text-[11.5px] flex items-center gap-1 text-[var(--text-secondary)]"
          title="Visual EXPLAIN"
        >
          <GitBranch className="w-3.5 h-3.5 text-cyan-400" /> Explain
        </button>
        <button
          disabled={running || !activeConn}
          onClick={() => triggerAction('explain-analyze', false)}
          className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] disabled:opacity-45 text-[11.5px] flex items-center gap-1 text-[var(--text-secondary)]"
          title="Visual EXPLAIN ANALYZE BUFFERS"
        >
          Analyze
        </button>

        <div className="h-5 w-px bg-[var(--border-subtle)] mx-0.5" />

        {/* Format & Bookmark */}
        <button
          onClick={handleFormat}
          className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1 text-[var(--text-secondary)]"
          title="Format SQL (Shift+Alt+F)"
        >
          <AlignLeft className="w-3.5 h-3.5" /> Format
        </button>
        <button
          onClick={() => {
            setBookmarkName(tab.title);
            setBookmarkPrompt(true);
          }}
          className="h-7 px-2 rounded hover:bg-[var(--bg-hover)] text-[11.5px] flex items-center gap-1 text-[var(--text-secondary)]"
          title="Save as Bookmark"
        >
          <BookmarkPlus className="w-3.5 h-3.5 text-amber-400" /> Save
        </button>

        {/* Transaction controls */}
        <div className="ml-auto flex items-center gap-1">
          <span
            className={`text-[10.5px] font-medium px-2 py-0.5 rounded-full border ${
              txStatus === 'in_tx'
                ? 'bg-amber-500/15 text-amber-400 border-amber-500/40'
                : txStatus === 'failed'
                  ? 'bg-rose-500/15 text-rose-400 border-rose-500/40'
                  : 'bg-[var(--bg-elevated)] text-[var(--text-muted)] border-[var(--border-subtle)]'
            }`}
          >
            {txStatus === 'in_tx' ? 'IN TX' : txStatus === 'failed' ? 'TX ABORTED' : 'AUTO'}
          </span>
          <button
            disabled={running || !activeConn}
            onClick={() => handleTx('BEGIN')}
            className="h-6 px-1.5 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-40 text-[10.5px] font-mono"
          >
            BEGIN
          </button>
          <button
            disabled={running || !activeConn}
            onClick={() => handleTx('COMMIT')}
            className="h-6 px-1.5 rounded border border-emerald-500/40 text-emerald-400 hover:bg-emerald-500/15 disabled:opacity-40 text-[10.5px] font-mono"
          >
            COMMIT
          </button>
          <button
            disabled={running || !activeConn}
            onClick={() => handleTx('ROLLBACK')}
            className="h-6 px-1.5 rounded border border-rose-500/40 text-rose-400 hover:bg-rose-500/15 disabled:opacity-40 text-[10.5px] font-mono"
          >
            ROLLBACK
          </button>
        </div>
      </div>

      {/* Editor */}
      <div style={{ height: `${splitPct}%` }} className="min-h-[100px] shrink-0">
        <Editor
          language="sql"
          theme={theme === 'dark' ? 'vs-dark' : 'light'}
          value={sql}
          onChange={(val) => {
            const v = val ?? '';
            setSql(v);
            updateTab(tab.id, { sql: v });
          }}
          onMount={handleEditorMount}
          options={{
            minimap: { enabled: false },
            fontSize: 13,
            fontFamily: 'JetBrains Mono, SF Mono, Menlo, Monaco, monospace',
            automaticLayout: true,
            scrollBeyondLastLine: false,
            lineNumbersMinChars: 3,
            padding: { top: 10, bottom: 10 },
            tabSize: 2,
            wordWrap: 'on',
          }}
        />
      </div>

      {/* Vertical Resize Handle */}
      <div className="resize-handle-y border-t border-[var(--border-subtle)]" onMouseDown={startResize} />

      {/* Bottom Results Pane */}
      <div className="flex-1 min-h-0 flex flex-col">
        {/* Sub-tab bar */}
        <div className="h-8 shrink-0 flex items-center gap-0.5 px-2 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] overflow-x-auto text-[11.5px]">
          {result?.statements.map((st, idx) =>
            st.columns.length > 0 && !st.error ? (
              <button
                key={`stmt-${idx}`}
                onClick={() => setBottomTab(`stmt-${idx}`)}
                className={`h-full px-2.5 flex items-center gap-1.5 border-b-2 shrink-0 ${
                  bottomTab === `stmt-${idx}`
                    ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                    : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
                }`}
              >
                <Table2 className="w-3 h-3 text-sky-400" />
                Result {idx + 1} ({st.rows.length})
              </button>
            ) : null,
          )}
          <button
            onClick={() => setBottomTab('messages')}
            className={`h-full px-2.5 flex items-center gap-1.5 border-b-2 shrink-0 ${
              bottomTab === 'messages'
                ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
            }`}
          >
            <MessageSquareText className="w-3 h-3" /> Messages
            {result?.statements.some((s) => s.error) && (
              <span className="w-1.5 h-1.5 rounded-full bg-rose-400" />
            )}
          </button>
          {explainResult && (
            <button
              onClick={() => setBottomTab('explain')}
              className={`h-full px-2.5 flex items-center gap-1.5 border-b-2 shrink-0 ${
                bottomTab === 'explain'
                  ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                  : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
              }`}
            >
              <GitBranch className="w-3 h-3 text-cyan-400" /> Explain Plan
            </button>
          )}
          {activeStmt && activeStmt.columns.length > 0 && (
            <button
              onClick={() => setBottomTab('chart')}
              className={`h-full px-2.5 flex items-center gap-1.5 border-b-2 shrink-0 ${
                bottomTab === 'chart'
                  ? 'border-blue-500 text-[var(--text-primary)] font-medium'
                  : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
              }`}
            >
              <BarChart3 className="w-3 h-3 text-emerald-400" /> Chart
            </button>
          )}

          {result && (
            <span className="ml-auto text-[11px] text-[var(--text-muted)] tabular-nums pr-1">
              Total: {result.totalMs} ms
            </span>
          )}
        </div>

        {/* Bottom Content */}
        <div className="flex-1 min-h-0 overflow-hidden">
          {bottomTab.startsWith('stmt-') && (() => {
            const st = result?.statements[Number(bottomTab.slice(5))];
            if (!st) return null;
            return (
              <ResultGrid
                columns={st.columns}
                rows={st.rows}
                isTruncated={st.isTruncated}
                executionMs={st.executionMs}
                onExport={() =>
                  openExportModal({
                    connectionId: connId,
                    database,
                    sql: st.sql,
                    defaultFileName: 'query_result',
                  })
                }
              />
            );
          })()}

          {bottomTab === 'explain' && explainResult && (
            <ExplainPlanView
              planJson={explainResult.planJson}
              executionMs={explainResult.executionMs}
              analyzed={explainResult.analyzed}
            />
          )}

          {bottomTab === 'chart' && activeStmt && (
            <ChartView columns={activeStmt.columns} rows={activeStmt.rows} />
          )}

          {bottomTab === 'messages' && (
            <div className="h-full flex flex-col overflow-hidden">
              {result && result.statements.length > 0 && (
                <div className="h-8 shrink-0 flex items-center justify-between px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[11px]">
                  <span className="text-[var(--text-muted)]">
                    {result.statements.length} statement(s)
                    {result.statements.some((s) => s.error) && (
                      <span className="text-rose-400 ml-1.5">
                        · {result.statements.filter((s) => s.error).length} error(s)
                      </span>
                    )}
                  </span>
                  <div className="flex items-center gap-1.5">
                    {result.statements.some((s) => s.error) && (
                      <button
                        onClick={async () => {
                          const text = result.statements
                            .filter((s) => s.error)
                            .map(formatStatementMessage)
                            .join('\n\n---\n\n');
                          await copyToClipboard(text);
                          pushToast('success', 'Copied to clipboard');
                        }}
                        className="h-6 px-2 rounded border border-rose-500/40 text-rose-300 hover:bg-rose-500/15 flex items-center gap-1"
                      >
                        <Copy className="w-3 h-3" /> Copy Errors
                      </button>
                    )}
                    <button
                      onClick={async () => {
                        const text = result.statements
                          .map(formatStatementMessage)
                          .join('\n\n---\n\n');
                        await copyToClipboard(text);
                        pushToast('success', 'Copied to clipboard');
                      }}
                      className="h-6 px-2 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] flex items-center gap-1"
                    >
                      <Copy className="w-3 h-3" /> Copy All
                    </button>
                  </div>
                </div>
              )}

              <div className="flex-1 overflow-y-auto p-3 space-y-2 font-mono text-[12px] selectable select-text">
                {!result ? (
                  <div className="text-[var(--text-muted)]">
                    Ready. Press <kbd className="px-1.5 py-0.5 rounded bg-[var(--bg-elevated)] border border-[var(--border-subtle)]">Cmd+Enter</kbd> to execute selection or script.
                  </div>
                ) : (
                  result.statements.map((st) => (
                    <div
                      key={st.index}
                      className={`rounded-md border p-2.5 selectable select-text cursor-text ${
                        st.error
                          ? 'border-rose-500/40 bg-rose-500/10 text-rose-300'
                          : 'border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[var(--text-secondary)]'
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2 text-[11px] mb-1">
                        <span className="font-semibold text-[var(--text-primary)] selectable select-text">
                          Statement #{st.index + 1} (line {st.startLine}) — {st.commandTag}
                        </span>
                        <div className="flex items-center gap-2 shrink-0">
                          <span>{st.executionMs} ms</span>
                          <button
                            onClick={async () => {
                              await copyToClipboard(formatStatementMessage(st));
                              pushToast('success', 'Copied to clipboard');
                            }}
                            className="p-1 rounded hover:bg-white/10 text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                            title="Copy message"
                          >
                            <Copy className="w-3 h-3" />
                          </button>
                        </div>
                      </div>
                      {st.error ? (
                        <div className="text-[12px] space-y-0.5 selectable select-text cursor-text break-words">
                          <div className="selectable select-text">
                            {st.error.code && <span className="font-semibold mr-1.5">[{st.error.code}]</span>}
                            {st.error.message}
                          </div>
                          {st.error.detail && (
                            <div className="text-rose-200/80 text-[11px] selectable select-text">
                              Detail: {st.error.detail}
                            </div>
                          )}
                          {st.error.hint && (
                            <div className="text-amber-300/90 text-[11px] selectable select-text">
                              Hint: {st.error.hint}
                            </div>
                          )}
                          {st.error.position !== null && st.error.position !== undefined && (
                            <div className="text-[var(--text-muted)] text-[11px] selectable select-text">
                              Position: {st.error.position}
                            </div>
                          )}
                        </div>
                      ) : (
                        <div className="text-[11px] text-[var(--text-muted)] truncate selectable select-text">
                          {st.sql.slice(0, 180)}
                        </div>
                      )}
                    </div>
                  ))
                )}
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Variables Modal */}
      {pendingVars && (
        <VariablesModal
          open
          variables={pendingVars.vars}
          onCancel={() => setPendingVars(null)}
          onExecute={(values) => {
            const substituted = substituteSqlVariables(pendingVars.sqlText, values);
            const mode = pendingVars.mode;
            setPendingVars(null);
            if (mode === 'run') runSqlInternal(substituted);
            else runExplainInternal(substituted, mode === 'explain-analyze');
          }}
        />
      )}

      {/* Save Bookmark Modal */}
      {bookmarkPrompt && (
        <div className="fixed inset-0 z-[160] flex items-center justify-center bg-black/60">
          <form
            onSubmit={handleSaveBookmark}
            className="w-[400px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] p-5 shadow-2xl space-y-3"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-[14px] font-semibold">Save SQL Bookmark</h3>
              <button type="button" onClick={() => setBookmarkPrompt(false)} className="p-1 text-[var(--text-muted)]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Name</label>
              <input
                autoFocus
                value={bookmarkName}
                onChange={(e) => setBookmarkName(e.target.value)}
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[12.5px]"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Folder</label>
              <input
                value={bookmarkFolder}
                onChange={(e) => setBookmarkFolder(e.target.value)}
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[12.5px]"
              />
            </div>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setBookmarkPrompt(false)}
                className="px-3 py-1.5 rounded border border-[var(--border-strong)] text-[12px]"
              >
                Cancel
              </button>
              <button
                type="submit"
                className="px-4 py-1.5 rounded bg-blue-600 hover:bg-blue-500 text-white text-[12px] font-medium"
              >
                Save
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
