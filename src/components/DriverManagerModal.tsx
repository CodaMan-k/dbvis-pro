import { useState } from 'react';
import {
  CheckCircle2,
  Download,
  FolderOpen,
  HardDrive,
  Loader2,
  Plus,
  Search,
  Sparkles,
  X,
} from 'lucide-react';
import { api, extractErrorMessage, pickOpenFile } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { DriverDescriptor } from '@/types/database';

const CATEGORIES = ['All', 'Built-in Native', 'JDBC', 'Relational', 'Analytics', 'Cloud', 'Embedded', 'Time Series'];

export function DriverManagerModal() {
  const open = useAppStore((s) => s.driverManagerOpen);
  const setOpen = useAppStore((s) => s.setDriverManagerOpen);
  const driverStatus = useAppStore((s) => s.driverStatus);
  const refreshDrivers = useAppStore((s) => s.refreshDrivers);
  const openNewConnectionModal = useAppStore((s) => s.openNewConnectionModal);
  const pushToast = useAppStore((s) => s.pushToast);

  const [search, setSearch] = useState('');
  const [category, setCategory] = useState('All');
  const [downloadingId, setDownloadingId] = useState<string | null>(null);

  if (!open || !driverStatus) return null;

  const q = search.trim().toLowerCase();
  const filtered = driverStatus.drivers.filter((d) => {
    const matchText =
      !q ||
      d.name.toLowerCase().includes(q) ||
      d.shortBadge.toLowerCase().includes(q) ||
      d.id.toLowerCase().includes(q) ||
      d.description.toLowerCase().includes(q);
    if (!matchText) return false;
    if (category === 'All') return true;
    if (category === 'Built-in Native') return d.engine !== 'jdbc';
    if (category === 'JDBC') return d.engine === 'jdbc';
    return d.category === category;
  });

  const nativeCount = driverStatus.drivers.filter((d) => d.engine !== 'jdbc').length;
  const jdbcInstalled = driverStatus.drivers.filter((d) => d.engine === 'jdbc' && d.installed).length;

  const handleDownload = async (d: DriverDescriptor) => {
    setDownloadingId(d.id);
    try {
      const updated = await api.downloadJdbcDriver(d.id);
      await refreshDrivers();
      pushToast('success', `Downloaded ${updated.name} JDBC driver`, updated.jarPath ?? '');
    } catch (e) {
      pushToast('error', `Failed to download ${d.name}`, extractErrorMessage(e));
    } finally {
      setDownloadingId(null);
    }
  };

  const handlePickJar = async (d: DriverDescriptor) => {
    const path = await pickOpenFile(['jar']);
    if (!path) return;
    try {
      await api.registerCustomJdbcJar(d.id, path);
      await refreshDrivers();
      pushToast('success', `Registered local JAR for ${d.name}`, path);
    } catch (e) {
      pushToast('error', 'Failed to register JAR', extractErrorMessage(e));
    }
  };

  return (
    <div className="fixed inset-0 z-[140] flex items-center justify-center bg-black/65 backdrop-blur-xs">
      <div className="w-[880px] max-w-[95vw] max-h-[88vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <div>
            <h2 className="text-[15px] font-semibold flex items-center gap-2">
              <HardDrive className="w-4.5 h-4.5 text-blue-400" />
              Database Driver Manager
            </h2>
            <p className="text-[11.5px] text-[var(--text-muted)] mt-0.5">
              {driverStatus.drivers.length} DbVisualizer drivers · {nativeCount} built-in native (zero setup) · {jdbcInstalled} JDBC JARs installed
            </p>
          </div>
          <button
            onClick={() => setOpen(false)}
            className="p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Status Bar */}
        <div className="px-5 py-2.5 border-b border-[var(--border-subtle)] bg-[var(--bg-panel)] flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
          <div className="flex items-center gap-2">
            <span
              className={`px-2 py-0.5 rounded-full border text-[10.5px] font-medium ${
                driverStatus.javaAvailable
                  ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-400'
                  : 'border-amber-500/40 bg-amber-500/15 text-amber-400'
              }`}
            >
              {driverStatus.javaAvailable
                ? `Java Bridge Ready (${driverStatus.javaVersion ?? 'JDK'})`
                : 'Java 11+ not found (needed only for JDBC drivers)'}
            </span>
          </div>
          <span className="text-[11px] font-mono text-[var(--text-muted)] truncate max-w-[380px] selectable">
            {driverStatus.driversDir}
          </span>
        </div>

        {/* Filters */}
        <div className="px-5 py-3 border-b border-[var(--border-subtle)] flex flex-wrap items-center gap-2">
          <div className="relative flex-1 min-w-[200px] max-w-xs">
            <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search Oracle, MySQL, Snowflake..."
              className="w-full pl-8 pr-2.5 py-1.5 rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] text-[12px] focus:outline-none focus:border-blue-500"
            />
          </div>
          <div className="flex flex-wrap gap-1">
            {CATEGORIES.map((cat) => (
              <button
                key={cat}
                onClick={() => setCategory(cat)}
                className={`px-2.5 py-1 rounded-md text-[11px] font-medium border transition-colors ${
                  category === cat
                    ? 'border-blue-500 bg-blue-500/20 text-blue-300'
                    : 'border-[var(--border-subtle)] text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
                }`}
              >
                {cat}
              </button>
            ))}
          </div>
        </div>

        {/* Driver Grid */}
        <div className="flex-1 overflow-y-auto p-5 grid grid-cols-2 gap-3">
          {filtered.map((d) => {
            const isNative = d.engine !== 'jdbc';
            const isBusy = downloadingId === d.id;
            return (
              <div
                key={d.id}
                className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)] p-3.5 flex flex-col gap-2"
              >
                <div className="flex items-start gap-3">
                  <div
                    className="w-9 h-9 rounded-lg flex items-center justify-center text-[11px] font-bold text-white shrink-0 shadow-sm"
                    style={{ backgroundColor: d.color }}
                  >
                    {d.shortBadge}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="font-semibold text-[13px] truncate">{d.name}</span>
                      {isNative ? (
                        <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-400 border border-emerald-500/30 font-medium flex items-center gap-0.5">
                          <Sparkles className="w-2.5 h-2.5" /> Built-in
                        </span>
                      ) : d.installed ? (
                        <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-400 border border-emerald-500/30 font-medium flex items-center gap-0.5">
                          <CheckCircle2 className="w-2.5 h-2.5" /> JAR Ready
                        </span>
                      ) : (
                        <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-slate-500/20 text-[var(--text-muted)] border border-[var(--border-subtle)] font-medium">
                          JDBC
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] mt-0.5">
                      {d.category}
                      {d.defaultPort > 0 ? ` · Port ${d.defaultPort}` : d.isFileBased ? ' · Local file / :memory:' : ''}
                      {` · ${d.engine.toUpperCase()}`}
                    </div>
                  </div>
                </div>

                <p className="text-[11.5px] text-[var(--text-secondary)] leading-snug flex-1">
                  {d.description}
                </p>

                {d.jarPath && (
                  <div className="text-[10px] font-mono text-[var(--text-muted)] truncate selectable" title={d.jarPath}>
                    {d.jarPath}
                  </div>
                )}

                <div className="flex items-center gap-1.5 pt-1">
                  {!isNative && d.jdbcMavenCoord && (
                    <button
                      disabled={isBusy}
                      onClick={() => handleDownload(d)}
                      className="px-2.5 py-1 rounded border border-blue-500/40 bg-blue-500/10 hover:bg-blue-500/20 disabled:opacity-50 text-blue-300 text-[11px] font-medium flex items-center gap-1"
                    >
                      {isBusy ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <Download className="w-3 h-3" />
                      )}
                      {d.installed ? 'Re-download JAR' : 'Download JAR'}
                    </button>
                  )}
                  {!isNative && (
                    <button
                      onClick={() => handlePickJar(d)}
                      className="px-2.5 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] text-[11px] flex items-center gap-1"
                    >
                      <FolderOpen className="w-3 h-3" /> Local JAR
                    </button>
                  )}
                  <button
                    onClick={() => {
                      setOpen(false);
                      openNewConnectionModal(d.id);
                    }}
                    className="ml-auto px-2.5 py-1 rounded bg-blue-600 hover:bg-blue-500 text-white text-[11px] font-medium flex items-center gap-1"
                  >
                    <Plus className="w-3 h-3" /> Connect
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
