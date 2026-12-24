export type SslMode = 'disable' | 'prefer' | 'require' | 'verify-ca' | 'verify-full';
export type SshAuthType = 'password' | 'key';

export interface ConnectionProfile {
  id: string;
  name: string;
  driver: string;
  folder: string;
  color: string;
  envTag: string;
  host: string;
  port: number;
  database: string;
  filePath: string;
  jdbcUrl: string;
  jdbcDriverClass: string;
  jdbcJarPath: string;
  username: string;
  password: string;
  sslMode: SslMode;
  sslAcceptInvalidCerts: boolean;
  sshEnabled: boolean;
  sshHost: string;
  sshPort: number;
  sshUser: string;
  sshAuthType: SshAuthType;
  sshPassword: string;
  sshPrivateKeyPath: string;
  sshPassphrase: string;
  connectTimeoutSecs: number;
  readOnly: boolean;
}

export interface DriverDescriptor {
  id: string;
  name: string;
  shortBadge: string;
  category: string;
  engine: 'postgres' | 'mysql' | 'sqlite' | 'mssql' | 'clickhouse' | 'jdbc' | string;
  defaultPort: number;
  defaultDatabase: string;
  isFileBased: boolean;
  supportsSsl: boolean;
  supportsSsh: boolean;
  supportsSchemas: boolean;
  supportsMonitor: boolean;
  supportsExplain: boolean;
  color: string;
  description: string;
  jdbcMavenCoord: string | null;
  jdbcDriverClass: string | null;
  jdbcUrlTemplate: string | null;
  installed: boolean;
  jarPath: string | null;
}

export interface DriverManagerStatus {
  drivers: DriverDescriptor[];
  driversDir: string;
  javaAvailable: boolean;
  javaVersion: string | null;
}

export interface VaultStatus {
  initialized: boolean;
  protected: boolean;
  unlocked: boolean;
  vaultPath: string;
}

export interface BookmarkItem {
  id: string;
  name: string;
  folder: string;
  sql: string;
  connectionId: string | null;
  database: string | null;
  createdAt: string;
}

export interface HistoryEntry {
  id: string;
  sql: string;
  connectionId: string;
  connectionName: string;
  database: string;
  executedAt: string;
  durationMs: number;
  status: 'ok' | 'error' | string;
  rows: number | null;
  error: string | null;
}

export interface TestConnectionResult {
  ok: boolean;
  driver: string;
  serverVersion: string;
  latencyMs: number;
  sslUsed: boolean;
  sshUsed: boolean;
  database: string;
  currentUser: string;
}

export interface ActiveConnectionInfo {
  connectionId: string;
  profileName: string;
  driver: string;
  database: string;
  serverVersion: string;
  currentUser: string;
  sslUsed: boolean;
  sshUsed: boolean;
  readOnly: boolean;
  latencyMs: number;
}

export interface DatabaseInfo {
  name: string;
  owner: string;
  encoding: string;
  sizeBytes: number;
  sizePretty: string;
}

export interface SchemaInfo {
  name: string;
  owner: string;
  tableCount: number;
  viewCount: number;
}

export interface TableSummary {
  schema: string;
  name: string;
  estimatedRows: number;
  totalSizePretty: string;
  totalSizeBytes: number;
  comment: string | null;
}

export interface ViewInfo {
  schema: string;
  name: string;
  isMaterialized: boolean;
  owner: string;
  comment: string | null;
}

export interface FunctionInfo {
  oid: number;
  schema: string;
  name: string;
  identityArgs: string;
  returnType: string;
  language: string;
  kind: 'function' | 'procedure' | 'aggregate' | 'window' | string;
}

export interface SequenceInfo {
  schema: string;
  name: string;
  dataType: string;
  startValue: number;
  incrementBy: number;
  lastValue: number | null;
  cycle: boolean;
}

export interface EnumTypeInfo {
  schema: string;
  name: string;
  labels: string[];
}

export interface SchemaObjects {
  schema: string;
  tables: TableSummary[];
  views: ViewInfo[];
  materializedViews: ViewInfo[];
  functions: FunctionInfo[];
  sequences: SequenceInfo[];
  enums: EnumTypeInfo[];
}

export interface ColumnInfo {
  name: string;
  ordinalPosition: number;
  dataType: string;
  udtName: string;
  nullable: boolean;
  defaultValue: string | null;
  isPrimaryKey: boolean;
  isForeignKey: boolean;
  isUnique: boolean;
  isIdentity: boolean;
  identityGeneration: string | null;
  comment: string | null;
  fkTargetSchema: string | null;
  fkTargetTable: string | null;
  fkTargetColumn: string | null;
}

export interface IndexInfo {
  name: string;
  method: string;
  isUnique: boolean;
  isPrimary: boolean;
  columns: string[];
  sizePretty: string;
  definition: string;
}

export interface ForeignKeyInfo {
  name: string;
  sourceSchema: string;
  sourceTable: string;
  sourceColumns: string[];
  targetSchema: string;
  targetTable: string;
  targetColumns: string[];
  onUpdate: string;
  onDelete: string;
  definition: string;
}

export interface ConstraintInfo {
  name: string;
  constraintType: string;
  definition: string;
}

export interface TriggerInfo {
  name: string;
  event: string;
  timing: string;
  enabled: boolean;
  definition: string;
}

export interface TableDetails {
  schema: string;
  name: string;
  isView: boolean;
  isMaterialized: boolean;
  comment: string | null;
  columns: ColumnInfo[];
  primaryKeys: string[];
  indexes: IndexInfo[];
  foreignKeys: ForeignKeyInfo[];
  constraints: ConstraintInfo[];
  triggers: TriggerInfo[];
}

export interface TableStats {
  schema: string;
  name: string;
  totalSizeBytes: number;
  totalSizePretty: string;
  tableSizeBytes: number;
  tableSizePretty: string;
  indexesSizeBytes: number;
  indexesSizePretty: string;
  toastSizeBytes: number;
  toastSizePretty: string;
  liveTuples: number;
  deadTuples: number;
  seqScan: number;
  idxScan: number;
  nTupIns: number;
  nTupUpd: number;
  nTupDel: number;
  lastVacuum: string | null;
  lastAutovacuum: string | null;
  lastAnalyze: string | null;
  lastAutoanalyze: string | null;
}

export interface ErdColumn {
  name: string;
  dataType: string;
  nullable: boolean;
  isPrimaryKey: boolean;
  isForeignKey: boolean;
}

export interface ErdNode {
  id: string;
  schema: string;
  table: string;
  estimatedRows: number;
  columns: ErdColumn[];
}

export interface ErdEdge {
  id: string;
  name: string;
  source: string;
  target: string;
  sourceColumn: string;
  targetColumn: string;
  onDelete: string;
  onUpdate: string;
}

export interface ErdGraph {
  schema: string;
  nodes: ErdNode[];
  edges: ErdEdge[];
}

export interface AutocompleteColumn {
  name: string;
  dataType: string;
  isPrimaryKey: boolean;
}

export interface AutocompleteTable {
  schema: string;
  name: string;
  kind: string;
  columns: AutocompleteColumn[];
}

export interface AutocompleteCatalog {
  schemas: string[];
  tables: AutocompleteTable[];
  functions: string[];
}

export interface SerializedError {
  message: string;
  code: string | null;
  detail: string | null;
  hint: string | null;
  position: number | null;
  schema: string | null;
  table: string | null;
  constraint: string | null;
}

export interface ResultColumn {
  name: string;
  typeName: string;
  typeOid: number;
  tableOid: number | null;
}

export interface StatementResult {
  index: number;
  sql: string;
  startLine: number;
  columns: ResultColumn[];
  rows: unknown[][];
  affectedRows: number | null;
  commandTag: string;
  executionMs: number;
  isTruncated: boolean;
  error: SerializedError | null;
}

export interface QueryExecutionResult {
  queryId: string;
  sessionId: string;
  statements: StatementResult[];
  totalMs: number;
  inTransaction: boolean;
  txStatus: 'idle' | 'in_tx' | 'failed' | string;
}

export interface ExplainResult {
  planJson: unknown;
  executionMs: number;
  analyzed: boolean;
  rawSql: string;
}

export interface FilterCondition {
  column: string;
  operator: string;
  value: string;
}

export interface SortSpec {
  column: string;
  direction: 'ASC' | 'DESC';
}

export interface TableDataRequest {
  schema: string;
  table: string;
  limit: number;
  offset: number;
  sortBy: SortSpec[];
  filters: FilterCondition[];
  filterLogic: 'AND' | 'OR';
}

export interface TableDataResponse {
  schema: string;
  table: string;
  columns: ColumnInfo[];
  primaryKeys: string[];
  rows: unknown[][];
  ctids: (string | null)[];
  totalCount: number;
  limit: number;
  offset: number;
  executionMs: number;
  executedSql: string;
  isEditable: boolean;
}

export type RowMutation =
  | { kind: 'insert'; values: Record<string, unknown> }
  | { kind: 'update'; keyValues: Record<string, unknown>; ctid: string | null; changes: Record<string, unknown> }
  | { kind: 'delete'; keyValues: Record<string, unknown>; ctid: string | null };

export interface BatchMutationResult {
  executedSql: string[];
  affectedRows: number;
  inserted: number;
  updated: number;
  deleted: number;
  executionMs: number;
}

export interface DesignerColumnSpec {
  originalName: string | null;
  name: string;
  dataType: string;
  nullable: boolean;
  defaultValue: string | null;
  isPrimaryKey: boolean;
  isUnique: boolean;
  isIdentity: boolean;
  comment: string | null;
}

export interface DesignerForeignKeySpec {
  name: string;
  sourceColumns: string[];
  targetSchema: string;
  targetTable: string;
  targetColumns: string[];
  onDelete: string;
  onUpdate: string;
}

export interface DesignerIndexSpec {
  name: string;
  columns: string[];
  method: string;
  isUnique: boolean;
}

export interface DesignerCheckSpec {
  name: string;
  expression: string;
}

export interface TableDesignerSpec {
  schema: string;
  table: string;
  comment: string | null;
  columns: DesignerColumnSpec[];
  foreignKeys: DesignerForeignKeySpec[];
  indexes: DesignerIndexSpec[];
  checks: DesignerCheckSpec[];
}

export interface ActivitySession {
  pid: number;
  user: string;
  database: string;
  applicationName: string;
  clientAddr: string;
  state: string;
  waitEventType: string | null;
  waitEvent: string | null;
  durationMs: number;
  query: string;
}

export interface LockInfo {
  pid: number;
  lockType: string;
  relation: string | null;
  mode: string;
  granted: boolean;
  query: string;
}

export interface DbStatSummary {
  database: string;
  numBackends: number;
  xactCommit: number;
  xactRollback: number;
  blksRead: number;
  blksHit: number;
  cacheHitRatio: number;
  sizeBytes: number;
  sizePretty: string;
  tupInserted: number;
  tupUpdated: number;
  tupDeleted: number;
}

export interface TableSizeEntry {
  schema: string;
  name: string;
  totalSizeBytes: number;
  totalSizePretty: string;
  estimatedRows: number;
}

export interface ServerMonitorSnapshot {
  capturedAt: string;
  serverVersion: string;
  uptimeSeconds: number;
  maxConnections: number;
  activeSessions: ActivitySession[];
  locks: LockInfo[];
  dbStats: DbStatSummary;
  topTables: TableSizeEntry[];
}

export interface ExportConfig {
  format: 'csv' | 'tsv' | 'json' | 'sql' | 'xml' | 'xlsx' | 'markdown';
  filePath: string;
  schema: string | null;
  table: string | null;
  sql: string | null;
  includeHeaders: boolean;
  csvDelimiter: string;
  sqlBatchSize: number;
  maxRows: number | null;
}

export interface ExportResult {
  filePath: string;
  rowsExported: number;
  bytesWritten: number;
  durationMs: number;
}

export interface ImportColumnGuess {
  sourceName: string;
  inferredType: string;
  nullable: boolean;
}

export interface ImportPreview {
  filePath: string;
  format: string;
  headers: string[];
  guessedColumns: ImportColumnGuess[];
  sampleRows: string[][];
  totalRowsEstimate: number;
}

export interface ImportColumnMapping {
  sourceIndex: number;
  targetColumn: string;
  dataType: string;
  skip: boolean;
}

export interface ImportConfig {
  filePath: string;
  format: 'csv' | 'json';
  schema: string;
  table: string;
  createTable: boolean;
  hasHeader: boolean;
  csvDelimiter: string;
  batchSize: number;
  mappings: ImportColumnMapping[];
}

export interface ImportResult {
  rowsInserted: number;
  rowsFailed: number;
  createdTable: boolean;
  errors: string[];
  durationMs: number;
}

export interface SeedDemoResult {
  schema: string;
  tablesCreated: number;
  rowsInserted: number;
  durationMs: number;
}
