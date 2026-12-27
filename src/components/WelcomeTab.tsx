import { useState } from 'react';
import {
  Activity,
  Database,
  FileCode2,
  GitFork,
  HardDrive,
  Lock,
  Plus,
  Sparkles,
  Table2,
  Workflow,
  Zap,
} from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

export function WelcomeTab() {
  const connections = useAppStore((s) => s.connections);
  const activeConnections = useAppStore((s) => s.activeConnections);
  const openNewConnectionModal = useAppStore((s) => s.openNewConnectionModal);
  const setDriverManagerOpen = useAppStore((s) => s.setDriverManagerOpen);
  const driverStatus = useAppStore((s) => s.driverStatus);
  const connect = useAppStore((s) => s.connect);
  const refreshVaultData = useAppStore((s) => s.refreshVaultData);
  const refreshSchemas = useAppStore((s) => s.refreshSchemas);
  const refreshSchemaObjects = useAppStore((s) => s.refreshSchemaObjects);
  const refreshAutocomplete = useAppStore((s) => s.refreshAutocomplete);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const openErdTab = useAppStore((s) => s.openErdTab);
  const openQueryBuilderTab = useAppStore((s) => s.openQueryBuilderTab);
  const openMonitorTab = useAppStore((s) => s.openMonitorTab);
  const pushToast = useAppStore((s) => s.pushToast);

  const [busy, setBusy] = useState(false);

  const quickConnectLocal = async () => {
    setBusy(true);
    try {
      let existing = connections.find(
        (c) => (c.host === '127.0.0.1' || c.host === 'localhost') && c.port === 5432,
      );
      if (!existing) {
        existing = await api.saveConnection({
          id: '',
          name: 'Localhost PG',
          driver: 'postgresql',
          folder: '',
          color: '#3b82f6',
          envTag: 'LOCAL',
          host: '127.0.0.1',
          port: 5432,
          database: 'postgres',
          filePath: '',
          jdbcUrl: '',
          jdbcDriverClass: '',
          jdbcJarPath: '',
          username: 'user',
          password: '',
          sslMode: 'prefer',
          sslAcceptInvalidCerts: false,
          sshEnabled: false,
          sshHost: '',
          sshPort: 22,
          sshUser: '',
          sshAuthType: 'password',
          sshPassword: '',
          sshPrivateKeyPath: '',
          sshPassphrase: '',
          connectTimeoutSecs: 10,
          readOnly: false,
        });
        await refreshVaultData();
      }
      await connect(existing.id);
    } catch (err) {
      pushToast('error', 'Quick connect failed', extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const seedDemo = async () => {
    const active = Object.values(activeConnections)[0];
    if (!active) {
      pushToast('warning', 'Connect to a database first');
      return;
    }
    setBusy(true);
    try {
      const res = await api.seedDemoSchema(active.connectionId, active.database, 'dbvis_demo');
      await Promise.all([
        refreshSchemas(active.connectionId, active.database),
        refreshSchemaObjects(active.connectionId, active.database, res.schema),
        refreshAutocomplete(active.connectionId, active.database),
      ]);
      pushToast(
        'success',
        `Seeded schema "${res.schema}"`,
        `${res.tablesCreated} tables, ${res.rowsInserted} rows, views, matview, trigger & enum (${res.durationMs}ms)`,
      );
      openErdTab(active.connectionId, active.database, res.schema);
    } catch (err) {
      pushToast('error', 'Failed to seed demo schema', extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const openDemoSqlite = async () => {
    setBusy(true);
    try {
      const profile = await api.createDemoSqliteDb();
      await refreshVaultData();
      const info = await connect(profile.id);
      if (info) {
        openErdTab(profile.id, info.database, 'main');
      }
    } catch (err) {
      pushToast('error', 'Failed to create demo SQLite DB', extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const firstActive = Object.values(activeConnections)[0];

  return (
    <div className="h-full overflow-y-auto bg-[var(--bg-app)] welcome-hero-glow p-8">
      <div className="max-w-4xl mx-auto space-y-8">
        <div className="flex items-start justify-between gap-6">
          <div className="space-y-2.5">
            <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full bg-blue-500/12 border border-blue-500/25 text-blue-400 text-[11px] font-medium">
              <Database className="w-3.5 h-3.5" />
              DbVis Pro — Universal SQL Studio ({driverStatus?.drivers.length ?? 35} Drivers)
            </div>
            <h1 className="text-3xl font-semibold tracking-tight text-[var(--text-primary)]">
              Fast, native multi-database IDE
            </h1>
            <p className="text-[13.5px] text-[var(--text-secondary)] max-w-xl leading-relaxed">
              Full DbVisualizer Pro feature set built on Tauri v2 & Rust: built-in native drivers for
              PostgreSQL, Redshift, CockroachDB, MySQL, MariaDB, TiDB, SQLite, SQL Server, Azure SQL & ClickHouse,
              plus a JDBC Driver Manager for Oracle, Db2, Snowflake, DuckDB, H2, Trino, SAP HANA & custom JARs.
            </p>
          </div>
        </div>

        {/* Primary Action Cards */}
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
          <button
            onClick={() => openNewConnectionModal()}
            className="text-left rounded-xl border border-[var(--border-subtle)] hover:border-blue-500/50 bg-[var(--bg-panel)] hover:bg-[var(--bg-elevated)] hover:-translate-y-0.5 hover:shadow-[var(--shadow-soft)] p-4 transition-all group"
          >
            <div className="w-9 h-9 rounded-lg bg-blue-500/15 border border-blue-500/20 flex items-center justify-center mb-3 group-hover:scale-105 transition-transform">
              <Plus className="w-4.5 h-4.5 text-blue-400" />
            </div>
            <div className="font-medium text-[13.5px]">New Connection</div>
            <div className="text-[12px] text-[var(--text-muted)] mt-1 leading-relaxed">
              Connect to any of 35 supported databases via native or JDBC drivers.
            </div>
          </button>

          <button
            disabled={busy}
            onClick={quickConnectLocal}
            className="text-left rounded-xl border border-[var(--border-subtle)] hover:border-emerald-500/50 bg-[var(--bg-panel)] hover:bg-[var(--bg-elevated)] hover:-translate-y-0.5 hover:shadow-[var(--shadow-soft)] p-4 transition-all group disabled:opacity-50"
          >
            <div className="w-9 h-9 rounded-lg bg-emerald-500/15 border border-emerald-500/20 flex items-center justify-center mb-3 group-hover:scale-105 transition-transform">
              <Zap className="w-4.5 h-4.5 text-emerald-400" />
            </div>
            <div className="font-medium text-[13.5px]">Quick Connect Localhost</div>
            <div className="text-[12px] text-[var(--text-muted)] mt-1 leading-relaxed">
              PostgreSQL at <span className="font-mono text-[var(--text-secondary)]">127.0.0.1:5432</span>.
            </div>
          </button>

          <button
            disabled={busy}
            onClick={openDemoSqlite}
            className="text-left rounded-xl border border-[var(--border-subtle)] hover:border-cyan-500/50 bg-[var(--bg-panel)] hover:bg-[var(--bg-elevated)] hover:-translate-y-0.5 hover:shadow-[var(--shadow-soft)] p-4 transition-all group disabled:opacity-50"
          >
            <div className="w-9 h-9 rounded-lg bg-cyan-500/15 border border-cyan-500/20 flex items-center justify-center mb-3 group-hover:scale-105 transition-transform">
              <Sparkles className="w-4.5 h-4.5 text-cyan-400" />
            </div>
            <div className="font-medium text-[13.5px]">Demo SQLite DB</div>
            <div className="text-[12px] text-[var(--text-muted)] mt-1 leading-relaxed">
              Zero-setup local store with 6 tables, FKs, view & ERD.
            </div>
          </button>

          <button
            onClick={() => setDriverManagerOpen(true)}
            className="text-left rounded-xl border border-[var(--border-subtle)] hover:border-violet-500/50 bg-[var(--bg-panel)] hover:bg-[var(--bg-elevated)] hover:-translate-y-0.5 hover:shadow-[var(--shadow-soft)] p-4 transition-all group"
          >
            <div className="w-9 h-9 rounded-lg bg-violet-500/15 border border-violet-500/20 flex items-center justify-center mb-3 group-hover:scale-105 transition-transform">
              <HardDrive className="w-4.5 h-4.5 text-violet-400" />
            </div>
            <div className="font-medium text-[13.5px]">Driver Manager</div>
            <div className="text-[12px] text-[var(--text-muted)] mt-1 leading-relaxed">
              Browse built-in drivers & download Oracle, Snowflake, DuckDB JARs.
            </div>
          </button>
        </div>

        {firstActive && (
          <div className="flex justify-end">
            <button
              disabled={busy}
              onClick={seedDemo}
              className="px-3 py-1.5 rounded-md border border-violet-500/40 bg-violet-500/10 hover:bg-violet-500/20 text-violet-300 text-[12px] flex items-center gap-1.5"
            >
              <Sparkles className="w-3.5 h-3.5" /> Seed Demo Schema on Active Connection
            </button>
          </div>
        )}

        {/* Workspace Shortcuts when connected */}
        {firstActive && (
          <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-4">
            <div className="text-[12px] font-medium text-[var(--text-secondary)] mb-3">
              Connected: <span className="text-[var(--text-primary)]">{firstActive.profileName}</span>{' '}
              <span className="font-mono text-blue-400">/{firstActive.database}</span>
            </div>
            <div className="flex flex-wrap gap-2">
              <button
                onClick={() => openSqlTab({ connectionId: firstActive.connectionId, database: firstActive.database })}
                className="px-3 py-1.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[12px] flex items-center gap-1.5"
              >
                <FileCode2 className="w-3.5 h-3.5 text-emerald-400" /> SQL Commander
              </button>
              <button
                onClick={() => openQueryBuilderTab(firstActive.connectionId, firstActive.database, 'public')}
                className="px-3 py-1.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[12px] flex items-center gap-1.5"
              >
                <Workflow className="w-3.5 h-3.5 text-violet-400" /> Query Builder
              </button>
              <button
                onClick={() => openErdTab(firstActive.connectionId, firstActive.database, 'public')}
                className="px-3 py-1.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[12px] flex items-center gap-1.5"
              >
                <GitFork className="w-3.5 h-3.5 text-cyan-400" /> ER Diagram
              </button>
              <button
                onClick={() => openMonitorTab(firstActive.connectionId, firstActive.database)}
                className="px-3 py-1.5 rounded-md bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] border border-[var(--border-subtle)] text-[12px] flex items-center gap-1.5"
              >
                <Activity className="w-3.5 h-3.5 text-amber-400" /> Server Monitor
              </button>
            </div>
          </div>
        )}

        {/* Feature Overview */}
        <div>
          <h2 className="text-[12px] font-semibold uppercase tracking-wider text-[var(--text-muted)] mb-3">
            Included Pro Modules
          </h2>
          <div className="grid grid-cols-3 gap-3 text-[12px]">
            {[
              { icon: FileCode2, color: 'text-emerald-400', title: 'SQL Commander', desc: 'Monaco editor, live schema completion, variables, formatting, TX control & query cancel.' },
              { icon: Table2, color: 'text-sky-400', title: 'Data Grid & Editor', desc: 'In-grid edits, JSONB/HEX cell editors, filters, sorting, PK & ctid batch commits.' },
              { icon: GitFork, color: 'text-cyan-400', title: 'ER Diagrams', desc: 'Auto-layout FK graphs with Dagre, search, minimap, PNG & SVG export.' },
              { icon: Workflow, color: 'text-violet-400', title: 'Visual Query Builder', desc: 'Drag tables, configure JOIN types, aggregates, WHERE, GROUP BY & live SQL.' },
              { icon: Activity, color: 'text-amber-400', title: 'Explain & Monitor', desc: 'Visual EXPLAIN ANALYZE plan tree, pg_stat_activity, locks & cache hit ratio.' },
              { icon: Lock, color: 'text-rose-400', title: 'Vault & SSH Tunnel', desc: 'Argon2id + AES-256-GCM encrypted vault and pure-Rust SSH port forwarding.' },
            ].map((f) => {
              const Icon = f.icon;
              return (
                <div key={f.title} className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-3">
                  <div className="flex items-center gap-2 font-medium text-[var(--text-primary)] mb-1">
                    <Icon className={`w-3.5 h-3.5 ${f.color}`} />
                    {f.title}
                  </div>
                  <p className="text-[11.5px] text-[var(--text-muted)] leading-relaxed">{f.desc}</p>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
