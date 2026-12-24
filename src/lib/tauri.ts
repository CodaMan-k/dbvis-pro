import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import type {
  ActiveConnectionInfo,
  AutocompleteCatalog,
  BatchMutationResult,
  BookmarkItem,
  ConnectionProfile,
  DatabaseInfo,
  DriverDescriptor,
  DriverManagerStatus,
  ErdGraph,
  ExplainResult,
  ExportConfig,
  ExportResult,
  HistoryEntry,
  ImportConfig,
  ImportPreview,
  ImportResult,
  QueryExecutionResult,
  RowMutation,
  SchemaInfo,
  SchemaObjects,
  SeedDemoResult,
  SerializedError,
  ServerMonitorSnapshot,
  TableDataRequest,
  TableDataResponse,
  TableDesignerSpec,
  TableDetails,
  TableStats,
  TestConnectionResult,
  VaultStatus,
} from '@/types/database';

export function extractErrorMessage(err: unknown): string {
  if (!err) return 'Unknown error';
  if (typeof err === 'string') return err;
  if (typeof err === 'object' && err !== null) {
    const se = err as Partial<SerializedError>;
    if (se.message) {
      const extras: string[] = [];
      if (se.code) extras.push(`[${se.code}]`);
      let msg = `${extras.join(' ')} ${se.message}`.trim();
      if (se.detail) msg += ` — ${se.detail}`;
      if (se.hint) msg += ` (Hint: ${se.hint})`;
      return msg;
    }
    if ('toString' in err) return String(err);
  }
  return String(err);
}

export async function copyToClipboard(text: string): Promise<void> {
  try {
    await writeText(text);
  } catch {
    await navigator.clipboard.writeText(text);
  }
}

export async function pickSaveFile(defaultName: string, extensions: string[]): Promise<string | null> {
  const path = await save({
    defaultPath: defaultName,
    filters: [{ name: extensions[0]?.toUpperCase() || 'File', extensions }],
  });
  return path ?? null;
}

export async function pickOpenFile(extensions: string[]): Promise<string | null> {
  const path = await open({
    multiple: false,
    filters: [{ name: 'Data Files', extensions }],
  });
  return typeof path === 'string' ? path : null;
}

export const api = {
  // Drivers
  listDrivers: () => invoke<DriverManagerStatus>('list_drivers'),
  downloadJdbcDriver: (driverId: string) =>
    invoke<DriverDescriptor>('download_jdbc_driver', { driverId }),
  registerCustomJdbcJar: (driverId: string, jarPath: string) =>
    invoke<DriverDescriptor>('register_custom_jdbc_jar', { driverId, jarPath }),
  createDemoSqliteDb: (filePath?: string) =>
    invoke<ConnectionProfile>('create_demo_sqlite_db', { filePath }),

  // Vault
  vaultStatus: () => invoke<VaultStatus>('vault_status'),
  vaultSetupMasterPassword: (password: string) =>
    invoke<VaultStatus>('vault_setup_master_password', { password }),
  vaultSkipMasterPassword: () => invoke<VaultStatus>('vault_skip_master_password'),
  vaultUnlock: (password: string) => invoke<VaultStatus>('vault_unlock', { password }),
  vaultLock: () => invoke<VaultStatus>('vault_lock'),
  vaultChangeMasterPassword: (oldPassword: string, newPassword: string) =>
    invoke<VaultStatus>('vault_change_master_password', { oldPassword, newPassword }),
  vaultDisableMasterPassword: (oldPassword: string) =>
    invoke<VaultStatus>('vault_disable_master_password', { oldPassword }),

  // Connections
  listConnections: () => invoke<ConnectionProfile[]>('list_connections'),
  saveConnection: (profile: ConnectionProfile) =>
    invoke<ConnectionProfile>('save_connection', { profile }),
  deleteConnection: (connectionId: string) =>
    invoke<void>('delete_connection', { connectionId }),
  testConnection: (profile: ConnectionProfile) =>
    invoke<TestConnectionResult>('test_connection', { profile }),
  connectDatabase: (connectionId: string, databaseOverride?: string) =>
    invoke<ActiveConnectionInfo>('connect_database', { connectionId, databaseOverride }),
  disconnectDatabase: (connectionId: string) =>
    invoke<void>('disconnect_database', { connectionId }),
  switchDatabase: (connectionId: string, database: string) =>
    invoke<ActiveConnectionInfo>('switch_database', { connectionId, database }),

  // Schema
  listDatabases: (connectionId: string) =>
    invoke<DatabaseInfo[]>('list_databases', { connectionId }),
  listSchemas: (connectionId: string, database: string | undefined, includeSystem: boolean) =>
    invoke<SchemaInfo[]>('list_schemas', { connectionId, database, includeSystem }),
  listSchemaObjects: (connectionId: string, database: string | undefined, schema: string) =>
    invoke<SchemaObjects>('list_schema_objects', { connectionId, database, schema }),
  getTableDetails: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
  ) => invoke<TableDetails>('get_table_details', { connectionId, database, schema, table }),
  getObjectDdl: (
    connectionId: string,
    database: string | undefined,
    objectType: string,
    schema: string,
    name: string,
    oid?: number,
  ) => invoke<string>('get_object_ddl', { connectionId, database, objectType, schema, name, oid }),
  getTableStats: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
  ) => invoke<TableStats>('get_table_stats', { connectionId, database, schema, table }),
  getErdGraph: (connectionId: string, database: string | undefined, schema: string) =>
    invoke<ErdGraph>('get_erd_graph', { connectionId, database, schema }),
  getAutocompleteCatalog: (connectionId: string, database: string | undefined) =>
    invoke<AutocompleteCatalog>('get_autocomplete_catalog', { connectionId, database }),

  // Query Execution
  executeSql: (
    connectionId: string,
    database: string | undefined,
    sessionId: string,
    queryId: string,
    sql: string,
    maxRows?: number,
  ) =>
    invoke<QueryExecutionResult>('execute_sql', {
      connectionId,
      database,
      sessionId,
      queryId,
      sql,
      maxRows,
    }),
  cancelQuery: (queryId: string) => invoke<boolean>('cancel_query', { queryId }),
  closeQuerySession: (connectionId: string, sessionId: string) =>
    invoke<void>('close_query_session', { connectionId, sessionId }),
  explainQuery: (
    connectionId: string,
    database: string | undefined,
    sql: string,
    analyze: boolean,
  ) => invoke<ExplainResult>('explain_query', { connectionId, database, sql, analyze }),

  // Table Editing
  fetchTableData: (
    connectionId: string,
    database: string | undefined,
    request: TableDataRequest,
  ) => invoke<TableDataResponse>('fetch_table_data', { connectionId, database, request }),
  previewTableMutations: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
    mutations: RowMutation[],
  ) =>
    invoke<string[]>('preview_table_mutations', {
      connectionId,
      database,
      schema,
      table,
      mutations,
    }),
  applyTableMutations: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
    mutations: RowMutation[],
  ) =>
    invoke<BatchMutationResult>('apply_table_mutations', {
      connectionId,
      database,
      schema,
      table,
      mutations,
    }),

  // Designer & Object ops
  previewTableDdl: (
    connectionId: string,
    database: string | undefined,
    spec: TableDesignerSpec,
    isNew: boolean,
  ) => invoke<string>('preview_table_ddl', { connectionId, database, spec, isNew }),
  executeDdl: (connectionId: string, database: string | undefined, ddl: string) =>
    invoke<void>('execute_ddl', { connectionId, database, ddl }),
  dropObject: (
    connectionId: string,
    database: string | undefined,
    objectType: string,
    schema: string,
    name: string,
    cascade: boolean,
  ) =>
    invoke<void>('drop_object', {
      connectionId,
      database,
      objectType,
      schema,
      name,
      cascade,
    }),
  truncateTable: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
    cascade: boolean,
  ) => invoke<void>('truncate_table', { connectionId, database, schema, table, cascade }),
  refreshMaterializedView: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    name: string,
  ) => invoke<void>('refresh_materialized_view', { connectionId, database, schema, name }),
  vacuumAnalyzeTable: (
    connectionId: string,
    database: string | undefined,
    schema: string,
    table: string,
  ) => invoke<void>('vacuum_analyze_table', { connectionId, database, schema, table }),
  seedDemoSchema: (connectionId: string, database: string | undefined, schema?: string) =>
    invoke<SeedDemoResult>('seed_demo_schema', { connectionId, database, schema }),

  // Server Monitor
  getServerMonitor: (connectionId: string, database?: string) =>
    invoke<ServerMonitorSnapshot>('get_server_monitor', { connectionId, database }),
  cancelBackend: (connectionId: string, pid: number) =>
    invoke<boolean>('cancel_backend', { connectionId, pid }),
  terminateBackend: (connectionId: string, pid: number) =>
    invoke<boolean>('terminate_backend', { connectionId, pid }),

  // Export / Import
  exportData: (connectionId: string, database: string | undefined, config: ExportConfig) =>
    invoke<ExportResult>('export_data', { connectionId, database, config }),
  previewImport: (
    filePath: string,
    format: string,
    hasHeader: boolean,
    csvDelimiter: string,
  ) => invoke<ImportPreview>('preview_import', { filePath, format, hasHeader, csvDelimiter }),
  executeImport: (connectionId: string, database: string | undefined, config: ImportConfig) =>
    invoke<ImportResult>('execute_import', { connectionId, database, config }),

  // Bookmarks & History
  listBookmarks: () => invoke<BookmarkItem[]>('list_bookmarks'),
  saveBookmark: (item: BookmarkItem) => invoke<BookmarkItem>('save_bookmark', { item }),
  deleteBookmark: (id: string) => invoke<void>('delete_bookmark', { id }),
  listHistory: () => invoke<HistoryEntry[]>('list_history'),
  clearHistory: () => invoke<void>('clear_history'),
};
