import { useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  Code2,
  Database,
  Download,
  Edit3,
  Eye,
  FileCode2,
  Folder,
  FolderOpen,
  GitFork,
  Hash,
  Layers,
  List,
  Lock,
  Play,
  Plug,
  PlugZap,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Table2,
  Trash2,
  Upload,
  Activity,
} from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { ENV_TAG_COLORS } from '@/lib/sqlHelpers';
import { useAppStore } from '@/store/useAppStore';
import type { ConnectionProfile } from '@/types/database';

interface ContextMenuState {
  x: number;
  y: number;
  items: {
    label: string;
    icon?: React.ComponentType<{ className?: string }>;
    danger?: boolean;
    divider?: boolean;
    onClick: () => void;
  }[];
}

export function ObjectTree() {
  const connections = useAppStore((s) => s.connections);
  const driverStatus = useAppStore((s) => s.driverStatus);
  const activeConnections = useAppStore((s) => s.activeConnections);
  const connectingId = useAppStore((s) => s.connectingId);
  const databasesCache = useAppStore((s) => s.databasesCache);
  const schemasCache = useAppStore((s) => s.schemasCache);
  const objectsCache = useAppStore((s) => s.objectsCache);
  const showSystemSchemas = useAppStore((s) => s.showSystemSchemas);
  const setShowSystemSchemas = useAppStore((s) => s.setShowSystemSchemas);

  const connect = useAppStore((s) => s.connect);
  const disconnect = useAppStore((s) => s.disconnect);
  const switchDb = useAppStore((s) => s.switchDb);
  const refreshDatabases = useAppStore((s) => s.refreshDatabases);
  const refreshSchemas = useAppStore((s) => s.refreshSchemas);
  const refreshSchemaObjects = useAppStore((s) => s.refreshSchemaObjects);
  const refreshAutocomplete = useAppStore((s) => s.refreshAutocomplete);
  const refreshVaultData = useAppStore((s) => s.refreshVaultData);

  const openEditConnectionModal = useAppStore((s) => s.openEditConnectionModal);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const openTableTab = useAppStore((s) => s.openTableTab);
  const openErdTab = useAppStore((s) => s.openErdTab);
  const openQueryBuilderTab = useAppStore((s) => s.openQueryBuilderTab);
  const openMonitorTab = useAppStore((s) => s.openMonitorTab);
  const openExportModal = useAppStore((s) => s.openExportModal);
  const openImportModal = useAppStore((s) => s.openImportModal);
  const pushToast = useAppStore((s) => s.pushToast);

  const [filter, setFilter] = useState('');
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);

  const toggle = (key: string) => {
    setExpanded((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const openContextMenu = (e: React.MouseEvent, items: ContextMenuState['items']) => {
    e.preventDefault();
    e.stopPropagation();
    const x = Math.min(e.clientX, window.innerWidth - 220);
    const y = Math.min(e.clientY, window.innerHeight - Math.max(items.length * 32 + 16, 120));
    setCtxMenu({ x, y, items });
  };

  const handleToggleConnection = async (conn: ConnectionProfile) => {
    const isConnected = !!activeConnections[conn.id];
    const key = `conn::${conn.id}`;
    if (!isConnected) {
      const info = await connect(conn.id);
      if (info) {
        setExpanded((p) => ({
          ...p,
          [key]: true,
          [`db::${conn.id}::${info.database}`]: true,
        }));
      }
    } else {
      toggle(key);
    }
  };

  const handleToggleSchema = async (connId: string, db: string, schema: string) => {
    const key = `sch::${connId}::${db}::${schema}`;
    const willOpen = !expanded[key];
    toggle(key);
    if (willOpen) {
      await refreshSchemaObjects(connId, db, schema);
      setExpanded((p) => ({
        ...p,
        [key]: true,
        [`grp::${connId}::${db}::${schema}::tables`]: true,
      }));
    }
  };

  const handleDropObject = async (
    connId: string,
    db: string,
    objectType: string,
    schema: string,
    name: string,
  ) => {
    if (!window.confirm(`Drop ${objectType} "${schema}"."${name}"? This cannot be undone.`)) return;
    try {
      await api.dropObject(connId, db, objectType, schema, name, false);
      pushToast('success', `Dropped ${schema}.${name}`);
      await Promise.all([
        refreshSchemaObjects(connId, db, schema),
        refreshAutocomplete(connId, db),
      ]);
    } catch (e) {
      pushToast('error', `Failed to drop ${name}`, extractErrorMessage(e));
    }
  };

  const handleTruncate = async (connId: string, db: string, schema: string, table: string) => {
    if (!window.confirm(`TRUNCATE all rows from "${schema}"."${table}"?`)) return;
    try {
      await api.truncateTable(connId, db, schema, table, false);
      pushToast('success', `Truncated ${schema}.${table}`);
      await refreshSchemaObjects(connId, db, schema);
    } catch (e) {
      pushToast('error', `Truncate failed`, extractErrorMessage(e));
    }
  };

  const handleSeedDemo = async (connId: string, db: string) => {
    try {
      const res = await api.seedDemoSchema(connId, db, 'dbvis_demo');
      pushToast(
        'success',
        `Seeded "${res.schema}"`,
        `${res.tablesCreated} tables, ${res.rowsInserted} rows (${res.durationMs}ms)`,
      );
      await Promise.all([
        refreshSchemas(connId, db),
        refreshSchemaObjects(connId, db, res.schema),
        refreshAutocomplete(connId, db),
      ]);
      setExpanded((p) => ({
        ...p,
        [`sch::${connId}::${db}::${res.schema}`]: true,
        [`grp::${connId}::${db}::${res.schema}::tables`]: true,
      }));
    } catch (e) {
      pushToast('error', 'Failed to seed demo schema', extractErrorMessage(e));
    }
  };

  const lc = filter.trim().toLowerCase();

  return (
    <div
      className="flex flex-col h-full relative"
      onClick={() => ctxMenu && setCtxMenu(null)}
    >
      {/* Search & options */}
      <div className="p-2 border-b border-[var(--border-subtle)] space-y-1.5">
        <div className="relative">
          <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
          <input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter objects..."
            className="w-full pl-8 pr-2 py-1 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-input)] text-[12px] focus:outline-none focus:border-blue-500"
          />
        </div>
        <label className="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] px-1 cursor-pointer">
          <input
            type="checkbox"
            checked={showSystemSchemas}
            onChange={(e) => setShowSystemSchemas(e.target.checked)}
            className="accent-blue-500"
          />
          Show system schemas
        </label>
      </div>

      {/* Tree */}
      <div className="flex-1 overflow-y-auto py-1.5 px-1 text-[12px]">
        {connections.length === 0 ? (
          <div className="p-4 text-center text-[12px] text-[var(--text-muted)]">
            No saved connections yet. Click <strong>+ Connection</strong> in the top bar to add PostgreSQL.
          </div>
        ) : (
          connections.map((conn) => {
            const active = activeConnections[conn.id];
            const isConnecting = connectingId === conn.id;
            const connKey = `conn::${conn.id}`;
            const isExpanded = !!expanded[connKey] && !!active;
            const dbs = databasesCache[conn.id] ?? [];
            const activeDb = active?.database ?? conn.database;
            const schemas = schemasCache[`${conn.id}::${activeDb}`] ?? [];

            return (
              <div key={conn.id} className="mb-0.5">
                {/* Connection Row */}
                <div
                  onClick={() => handleToggleConnection(conn)}
                  onContextMenu={(e) =>
                    openContextMenu(e, [
                      active
                        ? {
                            label: 'Disconnect',
                            icon: PlugZap,
                            onClick: () => disconnect(conn.id),
                          }
                        : {
                            label: 'Connect',
                            icon: Plug,
                            onClick: () => connect(conn.id),
                          },
                      {
                        label: 'New SQL Tab',
                        icon: FileCode2,
                        onClick: async () => {
                          if (!active) await connect(conn.id);
                          openSqlTab({ connectionId: conn.id, database: active?.database ?? conn.database });
                        },
                      },
                      ...(active
                        ? [
                            {
                              label: 'Seed Demo Schema (dbvis_demo)',
                              icon: Sparkles,
                              onClick: () => handleSeedDemo(conn.id, activeDb),
                            },
                            {
                              label: 'Server Monitor',
                              icon: Activity,
                              onClick: () => openMonitorTab(conn.id, activeDb),
                            },
                            {
                              label: 'Refresh',
                              icon: RefreshCw,
                              onClick: () => {
                                refreshDatabases(conn.id);
                                refreshSchemas(conn.id, activeDb);
                                refreshAutocomplete(conn.id, activeDb);
                              },
                            },
                          ]
                        : []),
                      {
                        label: 'Edit Connection',
                        icon: Edit3,
                        divider: true,
                        onClick: () => openEditConnectionModal(conn),
                      },
                      {
                        label: 'Delete Connection',
                        icon: Trash2,
                        danger: true,
                        onClick: async () => {
                          if (!window.confirm(`Delete connection "${conn.name}"?`)) return;
                          await api.deleteConnection(conn.id);
                          await refreshVaultData();
                        },
                      },
                    ])
                  }
                  className="flex items-center gap-1.5 px-1.5 py-1.5 rounded-md cursor-pointer hover:bg-[var(--bg-hover)] group"
                >
                  {active ? (
                    isExpanded ? (
                      <ChevronDown className="w-3.5 h-3.5 text-[var(--text-muted)] shrink-0" />
                    ) : (
                      <ChevronRight className="w-3.5 h-3.5 text-[var(--text-muted)] shrink-0" />
                    )
                  ) : (
                    <span className="w-3.5 shrink-0" />
                  )}
                  <span
                    className={`w-2 h-2 rounded-full shrink-0 ${isConnecting ? 'animate-pulse' : ''}`}
                    style={{ backgroundColor: active ? '#10b981' : conn.color }}
                  />
                  {(() => {
                    const desc = driverStatus?.drivers.find((d) => d.id === conn.driver);
                    return (
                      <span
                        className="text-[8.5px] font-bold px-1 py-0.5 rounded text-white shrink-0 leading-none"
                        style={{ backgroundColor: desc?.color || '#3b82f6' }}
                        title={desc?.name || conn.driver}
                      >
                        {desc?.shortBadge || 'PG'}
                      </span>
                    );
                  })()}
                  <span className="truncate font-medium flex-1 text-[var(--text-primary)]">
                    {conn.name}
                  </span>
                  {conn.readOnly && <Lock className="w-3 h-3 text-amber-400 shrink-0" />}
                  {conn.envTag && (
                    <span
                      className={`text-[9px] font-semibold px-1 py-0.2 rounded border shrink-0 ${
                        ENV_TAG_COLORS[conn.envTag] || 'bg-slate-500/20 text-slate-300 border-slate-500/30'
                      }`}
                    >
                      {conn.envTag}
                    </span>
                  )}
                </div>

                {/* Database Switcher & Schemas */}
                {isExpanded && active && (
                  <div className="pl-4 border-l border-[var(--border-subtle)] ml-3 space-y-0.5 mt-0.5">
                    {/* Active DB selector */}
                    <div className="flex items-center gap-1.5 px-1.5 py-1">
                      <Database className="w-3 h-3 text-blue-400 shrink-0" />
                      <select
                        value={activeDb}
                        onChange={async (e) => {
                          const target = e.target.value;
                          await switchDb(conn.id, target);
                        }}
                        className="flex-1 min-w-0 bg-[var(--bg-input)] border border-[var(--border-subtle)] rounded px-1.5 py-0.5 text-[11.5px] font-mono text-[var(--text-primary)] focus:outline-none focus:border-blue-500"
                      >
                        {dbs.length > 0 ? (
                          dbs.map((d) => (
                            <option key={d.name} value={d.name}>
                              {d.name} ({d.sizePretty})
                            </option>
                          ))
                        ) : (
                          <option value={activeDb}>{activeDb}</option>
                        )}
                      </select>
                      <button
                        onClick={() => {
                          refreshDatabases(conn.id);
                          refreshSchemas(conn.id, activeDb);
                        }}
                        className="p-0.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
                        title="Refresh schemas"
                      >
                        <RefreshCw className="w-3 h-3" />
                      </button>
                    </div>

                    {/* Schemas */}
                    {schemas.map((sch) => {
                      const schKey = `sch::${conn.id}::${activeDb}::${sch.name}`;
                      const schOpen = !!expanded[schKey];
                      const objs = objectsCache[`${conn.id}::${activeDb}::${sch.name}`];
                      const matchName = (n: string) => !lc || n.toLowerCase().includes(lc);

                      return (
                        <div key={sch.name}>
                          <div
                            onClick={() => handleToggleSchema(conn.id, activeDb, sch.name)}
                            onContextMenu={(e) =>
                              openContextMenu(e, [
                                {
                                  label: 'New Table (Designer)',
                                  icon: Plus,
                                  onClick: () =>
                                    openTableTab({
                                      connectionId: conn.id,
                                      database: activeDb,
                                      schema: sch.name,
                                      table: 'new_table',
                                      subTab: 'designer',
                                      isNewTable: true,
                                    }),
                                },
                                {
                                  label: 'ER Diagram',
                                  icon: GitFork,
                                  onClick: () => openErdTab(conn.id, activeDb, sch.name),
                                },
                                {
                                  label: 'Visual Query Builder',
                                  icon: Play,
                                  onClick: () => openQueryBuilderTab(conn.id, activeDb, sch.name),
                                },
                                {
                                  label: 'Import CSV / JSON',
                                  icon: Upload,
                                  onClick: () =>
                                    openImportModal({
                                      connectionId: conn.id,
                                      database: activeDb,
                                      schema: sch.name,
                                    }),
                                },
                                {
                                  label: 'Refresh Schema',
                                  icon: RefreshCw,
                                  onClick: () => refreshSchemaObjects(conn.id, activeDb, sch.name),
                                },
                                {
                                  label: 'Drop Schema',
                                  icon: Trash2,
                                  danger: true,
                                  divider: true,
                                  onClick: () =>
                                    handleDropObject(conn.id, activeDb, 'schema', sch.name, sch.name),
                                },
                              ])
                            }
                            className="flex items-center gap-1.5 px-1.5 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)]"
                          >
                            {schOpen ? (
                              <ChevronDown className="w-3 h-3 text-[var(--text-muted)] shrink-0" />
                            ) : (
                              <ChevronRight className="w-3 h-3 text-[var(--text-muted)] shrink-0" />
                            )}
                            {schOpen ? (
                              <FolderOpen className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                            ) : (
                              <Folder className="w-3.5 h-3.5 text-amber-400/80 shrink-0" />
                            )}
                            <span className="truncate flex-1">{sch.name}</span>
                            <span className="text-[10px] text-[var(--text-muted)] tabular-nums">
                              {sch.tableCount}
                            </span>
                          </div>

                          {schOpen && objs && (
                            <div className="pl-4 space-y-0.5 mt-0.5">
                              {/* Tables */}
                              <GroupSection
                                label="Tables"
                                count={objs.tables.filter((t) => matchName(t.name)).length}
                                icon={Table2}
                                iconColor="text-sky-400"
                                open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::tables`]}
                                onToggle={() =>
                                  toggle(`grp::${conn.id}::${activeDb}::${sch.name}::tables`)
                                }
                              >
                                {objs.tables
                                  .filter((t) => matchName(t.name))
                                  .map((t) => (
                                    <div
                                      key={t.name}
                                      onClick={() =>
                                        openTableTab({
                                          connectionId: conn.id,
                                          database: activeDb,
                                          schema: sch.name,
                                          table: t.name,
                                          objectType: 'table',
                                          subTab: 'data',
                                        })
                                      }
                                      onContextMenu={(e) =>
                                        openContextMenu(e, [
                                          {
                                            label: 'View / Edit Data',
                                            icon: Table2,
                                            onClick: () =>
                                              openTableTab({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                schema: sch.name,
                                                table: t.name,
                                                subTab: 'data',
                                              }),
                                          },
                                          {
                                            label: 'Design Table',
                                            icon: Edit3,
                                            onClick: () =>
                                              openTableTab({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                schema: sch.name,
                                                table: t.name,
                                                subTab: 'designer',
                                              }),
                                          },
                                          {
                                            label: 'View DDL',
                                            icon: Code2,
                                            onClick: () =>
                                              openTableTab({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                schema: sch.name,
                                                table: t.name,
                                                subTab: 'ddl',
                                              }),
                                          },
                                          {
                                            label: 'SELECT * in SQL Tab',
                                            icon: FileCode2,
                                            onClick: () =>
                                              openSqlTab({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                sql: `SELECT * FROM "${sch.name}"."${t.name}" LIMIT 100;`,
                                              }),
                                          },
                                          {
                                            label: 'Export Data...',
                                            icon: Download,
                                            divider: true,
                                            onClick: () =>
                                              openExportModal({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                schema: sch.name,
                                                table: t.name,
                                                defaultFileName: t.name,
                                              }),
                                          },
                                          {
                                            label: 'Import Data...',
                                            icon: Upload,
                                            onClick: () =>
                                              openImportModal({
                                                connectionId: conn.id,
                                                database: activeDb,
                                                schema: sch.name,
                                                table: t.name,
                                              }),
                                          },
                                          {
                                            label: 'VACUUM ANALYZE',
                                            icon: RefreshCw,
                                            onClick: async () => {
                                              try {
                                                await api.vacuumAnalyzeTable(conn.id, activeDb, sch.name, t.name);
                                                pushToast('success', `VACUUM ANALYZE completed for ${t.name}`);
                                              } catch (err) {
                                                pushToast('error', 'VACUUM failed', extractErrorMessage(err));
                                              }
                                            },
                                          },
                                          {
                                            label: 'Truncate Table',
                                            icon: Trash2,
                                            danger: true,
                                            divider: true,
                                            onClick: () => handleTruncate(conn.id, activeDb, sch.name, t.name),
                                          },
                                          {
                                            label: 'Drop Table',
                                            icon: Trash2,
                                            danger: true,
                                            onClick: () =>
                                              handleDropObject(conn.id, activeDb, 'table', sch.name, t.name),
                                          },
                                        ])
                                      }
                                      className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                                    >
                                      <Table2 className="w-3 h-3 text-sky-400 shrink-0" />
                                      <span className="truncate flex-1">{t.name}</span>
                                      <span className="text-[10px] text-[var(--text-muted)] tabular-nums">
                                        {t.totalSizePretty}
                                      </span>
                                    </div>
                                  ))}
                              </GroupSection>

                              {/* Views */}
                              {objs.views.length > 0 && (
                                <GroupSection
                                  label="Views"
                                  count={objs.views.filter((v) => matchName(v.name)).length}
                                  icon={Eye}
                                  iconColor="text-emerald-400"
                                  open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::views`]}
                                  onToggle={() =>
                                    toggle(`grp::${conn.id}::${activeDb}::${sch.name}::views`)
                                  }
                                >
                                  {objs.views
                                    .filter((v) => matchName(v.name))
                                    .map((v) => (
                                      <div
                                        key={v.name}
                                        onClick={() =>
                                          openTableTab({
                                            connectionId: conn.id,
                                            database: activeDb,
                                            schema: sch.name,
                                            table: v.name,
                                            objectType: 'view',
                                            subTab: 'data',
                                          })
                                        }
                                        className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                                      >
                                        <Eye className="w-3 h-3 text-emerald-400 shrink-0" />
                                        <span className="truncate">{v.name}</span>
                                      </div>
                                    ))}
                                </GroupSection>
                              )}

                              {/* Materialized Views */}
                              {objs.materializedViews.length > 0 && (
                                <GroupSection
                                  label="Mat Views"
                                  count={objs.materializedViews.filter((v) => matchName(v.name)).length}
                                  icon={Layers}
                                  iconColor="text-teal-400"
                                  open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::matviews`]}
                                  onToggle={() =>
                                    toggle(`grp::${conn.id}::${activeDb}::${sch.name}::matviews`)
                                  }
                                >
                                  {objs.materializedViews
                                    .filter((v) => matchName(v.name))
                                    .map((v) => (
                                      <div
                                        key={v.name}
                                        onClick={() =>
                                          openTableTab({
                                            connectionId: conn.id,
                                            database: activeDb,
                                            schema: sch.name,
                                            table: v.name,
                                            objectType: 'materialized_view',
                                            subTab: 'data',
                                          })
                                        }
                                        onContextMenu={(e) =>
                                          openContextMenu(e, [
                                            {
                                              label: 'Refresh Materialized View',
                                              icon: RefreshCw,
                                              onClick: async () => {
                                                try {
                                                  await api.refreshMaterializedView(conn.id, activeDb, sch.name, v.name);
                                                  pushToast('success', `Refreshed ${v.name}`);
                                                } catch (err) {
                                                  pushToast('error', 'Refresh failed', extractErrorMessage(err));
                                                }
                                              },
                                            },
                                          ])
                                        }
                                        className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                                      >
                                        <Layers className="w-3 h-3 text-teal-400 shrink-0" />
                                        <span className="truncate">{v.name}</span>
                                      </div>
                                    ))}
                                </GroupSection>
                              )}

                              {/* Functions */}
                              {objs.functions.length > 0 && (
                                <GroupSection
                                  label="Functions"
                                  count={objs.functions.filter((f) => matchName(f.name)).length}
                                  icon={Code2}
                                  iconColor="text-violet-400"
                                  open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::funcs`]}
                                  onToggle={() =>
                                    toggle(`grp::${conn.id}::${activeDb}::${sch.name}::funcs`)
                                  }
                                >
                                  {objs.functions
                                    .filter((f) => matchName(f.name))
                                    .map((f) => (
                                      <div
                                        key={f.oid}
                                        onClick={async () => {
                                          try {
                                            const ddl = await api.getObjectDdl(
                                              conn.id,
                                              activeDb,
                                              f.kind === 'procedure' ? 'procedure' : 'function',
                                              sch.name,
                                              f.name,
                                              f.oid,
                                            );
                                            openSqlTab({
                                              connectionId: conn.id,
                                              database: activeDb,
                                              sql: ddl,
                                              title: `${f.name}()`,
                                            });
                                          } catch (err) {
                                            pushToast('error', 'Failed to load definition', extractErrorMessage(err));
                                          }
                                        }}
                                        className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                                      >
                                        <Code2 className="w-3 h-3 text-violet-400 shrink-0" />
                                        <span className="truncate">{f.name}({f.identityArgs})</span>
                                      </div>
                                    ))}
                                </GroupSection>
                              )}

                              {/* Sequences */}
                              {objs.sequences.length > 0 && (
                                <GroupSection
                                  label="Sequences"
                                  count={objs.sequences.filter((q) => matchName(q.name)).length}
                                  icon={Hash}
                                  iconColor="text-orange-400"
                                  open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::seqs`]}
                                  onToggle={() =>
                                    toggle(`grp::${conn.id}::${activeDb}::${sch.name}::seqs`)
                                  }
                                >
                                  {objs.sequences
                                    .filter((q) => matchName(q.name))
                                    .map((q) => (
                                      <div
                                        key={q.name}
                                        onClick={async () => {
                                          const ddl = await api.getObjectDdl(conn.id, activeDb, 'sequence', sch.name, q.name);
                                          openSqlTab({ connectionId: conn.id, database: activeDb, sql: ddl, title: q.name });
                                        }}
                                        className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                                      >
                                        <Hash className="w-3 h-3 text-orange-400 shrink-0" />
                                        <span className="truncate">{q.name}</span>
                                      </div>
                                    ))}
                                </GroupSection>
                              )}

                              {/* Enums */}
                              {objs.enums.length > 0 && (
                                <GroupSection
                                  label="Enums / Types"
                                  count={objs.enums.filter((en) => matchName(en.name)).length}
                                  icon={List}
                                  iconColor="text-pink-400"
                                  open={!!expanded[`grp::${conn.id}::${activeDb}::${sch.name}::enums`]}
                                  onToggle={() =>
                                    toggle(`grp::${conn.id}::${activeDb}::${sch.name}::enums`)
                                  }
                                >
                                  {objs.enums
                                    .filter((en) => matchName(en.name))
                                    .map((en) => (
                                      <div
                                        key={en.name}
                                        onClick={async () => {
                                          const ddl = await api.getObjectDdl(conn.id, activeDb, 'enum', sch.name, en.name);
                                          openSqlTab({ connectionId: conn.id, database: activeDb, sql: ddl, title: en.name });
                                        }}
                                        className="flex items-center gap-1.5 px-2 py-1 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                                      >
                                        <List className="w-3 h-3 text-pink-400 shrink-0" />
                                        <span className="truncate flex-1">{en.name}</span>
                                        <span className="text-[10px] text-[var(--text-muted)]">{en.labels.length}</span>
                                      </div>
                                    ))}
                                </GroupSection>
                              )}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Context Menu */}
      {ctxMenu && (
        <div
          className="fixed z-[180] w-56 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] py-1 shadow-2xl"
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onClick={(e) => e.stopPropagation()}
        >
          {ctxMenu.items.map((item, i) => {
            const Icon = item.icon;
            return (
              <div key={i}>
                {item.divider && <div className="my-1 border-t border-[var(--border-subtle)]" />}
                <button
                  onClick={() => {
                    setCtxMenu(null);
                    item.onClick();
                  }}
                  className={`w-full flex items-center gap-2 px-3 py-1.5 text-[12px] text-left hover:bg-[var(--bg-hover)] ${
                    item.danger ? 'text-rose-400' : 'text-[var(--text-primary)]'
                  }`}
                >
                  {Icon && <Icon className="w-3.5 h-3.5 shrink-0 opacity-80" />}
                  <span className="truncate">{item.label}</span>
                </button>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function GroupSection({
  label,
  count,
  icon: Icon,
  iconColor,
  open,
  onToggle,
  children,
}: {
  label: string;
  count: number;
  icon: React.ComponentType<{ className?: string }>;
  iconColor: string;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div
        onClick={onToggle}
        className="flex items-center gap-1.5 px-1.5 py-0.5 rounded cursor-pointer hover:bg-[var(--bg-hover)] text-[11.5px] text-[var(--text-secondary)]"
      >
        {open ? (
          <ChevronDown className="w-3 h-3 text-[var(--text-muted)] shrink-0" />
        ) : (
          <ChevronRight className="w-3 h-3 text-[var(--text-muted)] shrink-0" />
        )}
        <Icon className={`w-3 h-3 ${iconColor} shrink-0`} />
        <span className="flex-1">{label}</span>
        <span className="text-[10px] text-[var(--text-muted)] tabular-nums">{count}</span>
      </div>
      {open && <div className="pl-3 mt-0.5 space-y-0.5">{children}</div>}
    </div>
  );
}
