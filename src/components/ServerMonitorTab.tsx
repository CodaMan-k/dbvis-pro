import { useCallback, useEffect, useState } from 'react';
import { Activity, OctagonX, RefreshCw, Square } from 'lucide-react';
import { formatDuration } from '@/lib/sqlHelpers';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ServerMonitorSnapshot } from '@/types/database';
import type { WorkspaceTab } from '@/types/workspace';

export function ServerMonitorTab({ tab }: { tab: WorkspaceTab }) {
  const pushToast = useAppStore((s) => s.pushToast);
  const connId = tab.connectionId ?? '';
  const db = tab.database;

  const [snapshot, setSnapshot] = useState<ServerMonitorSnapshot | null>(null);
  const [refreshSec, setRefreshSec] = useState(0);
  const [subTab, setSubTab] = useState<'sessions' | 'locks' | 'tables'>('sessions');
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    if (!connId) return;
    setLoading(true);
    try {
      const s = await api.getServerMonitor(connId, db);
      setSnapshot(s);
    } catch (e) {
      pushToast('error', 'Failed to fetch server stats', extractErrorMessage(e));
    } finally {
      setLoading(false);
    }
  }, [connId, db, pushToast]);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (refreshSec <= 0) return;
    const id = setInterval(load, refreshSec * 1000);
    return () => clearInterval(id);
  }, [refreshSec, load]);

  const handleCancel = async (pid: number) => {
    try {
      await api.cancelBackend(connId, pid);
      pushToast('success', `Sent cancel signal to PID ${pid}`);
      setTimeout(load, 300);
    } catch (e) {
      pushToast('error', 'Cancel failed', extractErrorMessage(e));
    }
  };

  const handleTerminate = async (pid: number) => {
    if (!window.confirm(`Terminate PostgreSQL backend PID ${pid}?`)) return;
    try {
      await api.terminateBackend(connId, pid);
      pushToast('success', `Terminated PID ${pid}`);
      setTimeout(load, 300);
    } catch (e) {
      pushToast('error', 'Terminate failed', extractErrorMessage(e));
    }
  };

  return (
    <div className="flex flex-col h-full bg-[var(--bg-app)] overflow-hidden">
      <div className="h-10 shrink-0 flex items-center justify-between px-4 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[12px]">
        <div className="flex items-center gap-2 font-semibold">
          <Activity className="w-4 h-4 text-amber-400" />
          PostgreSQL Activity Monitor
          {snapshot && (
            <span className="text-[11px] font-normal text-[var(--text-muted)] ml-2">
              Uptime: {formatDuration(snapshot.uptimeSeconds)}
            </span>
          )}
        </div>
        <div className="flex items-center gap-2">
          <select
            value={refreshSec}
            onChange={(e) => setRefreshSec(Number(e.target.value))}
            className="rounded border border-[var(--border-strong)] bg-[var(--bg-input)] px-2 py-1 text-[11.5px]"
          >
            <option value={0}>Auto-refresh: Off</option>
            <option value={2}>Every 2s</option>
            <option value={5}>Every 5s</option>
            <option value={10}>Every 10s</option>
          </select>
          <button
            onClick={load}
            className="p-1.5 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)]"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {snapshot && (
        <div className="flex-1 min-h-0 flex flex-col p-4 gap-4 overflow-hidden">
          {/* KPI Cards */}
          <div className="grid grid-cols-5 gap-3 shrink-0">
            <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
              <div className="text-[11px] text-[var(--text-muted)]">Connections</div>
              <div className="text-xl font-semibold tabular-nums mt-0.5">
                {snapshot.dbStats.numBackends} <span className="text-[12px] text-[var(--text-muted)]">/ {snapshot.maxConnections}</span>
              </div>
            </div>
            <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
              <div className="text-[11px] text-[var(--text-muted)]">Cache Hit Ratio</div>
              <div className="text-xl font-semibold tabular-nums text-emerald-400 mt-0.5">
                {snapshot.dbStats.cacheHitRatio.toFixed(1)}%
              </div>
            </div>
            <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
              <div className="text-[11px] text-[var(--text-muted)]">Database Size</div>
              <div className="text-xl font-semibold tabular-nums mt-0.5">{snapshot.dbStats.sizePretty}</div>
            </div>
            <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
              <div className="text-[11px] text-[var(--text-muted)]">Commits / Rollbacks</div>
              <div className="text-lg font-semibold tabular-nums mt-0.5">
                {snapshot.dbStats.xactCommit.toLocaleString()}
                <span className="text-[12px] text-rose-400 ml-1.5">/ {snapshot.dbStats.xactRollback.toLocaleString()}</span>
              </div>
            </div>
            <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
              <div className="text-[11px] text-[var(--text-muted)]">Waiting Locks</div>
              <div className={`text-xl font-semibold tabular-nums mt-0.5 ${snapshot.locks.some((l) => !l.granted) ? 'text-rose-400' : 'text-[var(--text-primary)]'}`}>
                {snapshot.locks.filter((l) => !l.granted).length}
              </div>
            </div>
          </div>

          {/* Sub tabs */}
          <div className="flex border-b border-[var(--border-subtle)] text-[12px] shrink-0">
            {[
              { id: 'sessions' as const, label: `Active Sessions (${snapshot.activeSessions.length})` },
              { id: 'locks' as const, label: `Locks (${snapshot.locks.length})` },
              { id: 'tables' as const, label: `Top Tables (${snapshot.topTables.length})` },
            ].map((t) => (
              <button
                key={t.id}
                onClick={() => setSubTab(t.id)}
                className={`px-3 py-1.5 border-b-2 ${
                  subTab === t.id
                    ? 'border-amber-500 text-[var(--text-primary)] font-medium'
                    : 'border-transparent text-[var(--text-muted)]'
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>

          <div className="flex-1 min-h-0 overflow-auto rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)]">
            {subTab === 'sessions' && (
              <table className="w-full border-collapse text-[11.5px] font-mono">
                <thead className="sticky top-0 bg-[var(--bg-elevated)] font-sans text-[11px] text-[var(--text-muted)]">
                  <tr className="border-b border-[var(--border-strong)]">
                    <th className="p-2 text-left">PID</th>
                    <th className="p-2 text-left">User</th>
                    <th className="p-2 text-left">DB</th>
                    <th className="p-2 text-left">State</th>
                    <th className="p-2 text-right">Duration</th>
                    <th className="p-2 text-left">Query</th>
                    <th className="p-2 text-center w-24">Action</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.activeSessions.map((s) => (
                    <tr key={s.pid} className="border-b border-[var(--border-subtle)]/70 hover:bg-[var(--bg-hover)]">
                      <td className="p-2">{s.pid}</td>
                      <td className="p-2">{s.user}</td>
                      <td className="p-2 text-sky-400">{s.database}</td>
                      <td className="p-2">
                        <span
                          className={`text-[10px] px-1.5 py-0.5 rounded font-sans ${
                            s.state === 'active'
                              ? 'bg-emerald-500/20 text-emerald-400'
                              : s.state.includes('transaction')
                                ? 'bg-amber-500/20 text-amber-400'
                                : 'bg-slate-500/15 text-slate-400'
                          }`}
                        >
                          {s.state}
                        </span>
                      </td>
                      <td className="p-2 text-right tabular-nums">{s.durationMs}ms</td>
                      <td className="p-2 max-w-[380px] truncate selectable" title={s.query}>
                        {s.query}
                      </td>
                      <td className="p-2">
                        <div className="flex items-center justify-center gap-1">
                          <button
                            onClick={() => handleCancel(s.pid)}
                            className="p-1 rounded hover:bg-amber-500/20 text-amber-400"
                            title="Cancel query (pg_cancel_backend)"
                          >
                            <Square className="w-3 h-3" />
                          </button>
                          <button
                            onClick={() => handleTerminate(s.pid)}
                            className="p-1 rounded hover:bg-rose-500/20 text-rose-400"
                            title="Terminate backend (pg_terminate_backend)"
                          >
                            <OctagonX className="w-3 h-3" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}

            {subTab === 'locks' && (
              <table className="w-full border-collapse text-[11.5px] font-mono">
                <thead className="sticky top-0 bg-[var(--bg-elevated)] font-sans text-[11px] text-[var(--text-muted)]">
                  <tr className="border-b border-[var(--border-strong)]">
                    <th className="p-2 text-left">PID</th>
                    <th className="p-2 text-left">Type</th>
                    <th className="p-2 text-left">Relation</th>
                    <th className="p-2 text-left">Mode</th>
                    <th className="p-2 text-center">Granted</th>
                    <th className="p-2 text-left">Query</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.locks.map((l, i) => (
                    <tr key={i} className="border-b border-[var(--border-subtle)]/70">
                      <td className="p-2">{l.pid}</td>
                      <td className="p-2">{l.lockType}</td>
                      <td className="p-2 text-sky-400">{l.relation ?? '—'}</td>
                      <td className="p-2">{l.mode}</td>
                      <td className="p-2 text-center">
                        <span className={l.granted ? 'text-emerald-400' : 'text-rose-400 font-bold'}>
                          {l.granted ? 'YES' : 'WAITING'}
                        </span>
                      </td>
                      <td className="p-2 max-w-[340px] truncate selectable">{l.query}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}

            {subTab === 'tables' && (
              <table className="w-full border-collapse text-[12px] font-mono">
                <thead className="sticky top-0 bg-[var(--bg-elevated)] font-sans text-[11px] text-[var(--text-muted)]">
                  <tr className="border-b border-[var(--border-strong)]">
                    <th className="p-2 text-left">Schema</th>
                    <th className="p-2 text-left">Table</th>
                    <th className="p-2 text-right">Est. Rows</th>
                    <th className="p-2 text-right">Total Size</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.topTables.map((t) => (
                    <tr key={`${t.schema}.${t.name}`} className="border-b border-[var(--border-subtle)]/70">
                      <td className="p-2 text-amber-400">{t.schema}</td>
                      <td className="p-2 text-[var(--text-primary)]">{t.name}</td>
                      <td className="p-2 text-right tabular-nums">{t.estimatedRows.toLocaleString()}</td>
                      <td className="p-2 text-right tabular-nums text-sky-400">{t.totalSizePretty}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
