use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl Default for SslMode {
    fn default() -> Self {
        Self::Prefer
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SshAuthType {
    Password,
    Key,
}

impl Default for SshAuthType {
    fn default() -> Self {
        Self::Password
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    #[serde(default = "default_driver")]
    pub driver: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub env_tag: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_db")]
    pub database: String,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub jdbc_url: String,
    #[serde(default)]
    pub jdbc_driver_class: String,
    #[serde(default)]
    pub jdbc_jar_path: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub ssl_mode: SslMode,
    #[serde(default)]
    pub ssl_accept_invalid_certs: bool,
    #[serde(default)]
    pub ssh_enabled: bool,
    #[serde(default)]
    pub ssh_host: String,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    #[serde(default)]
    pub ssh_user: String,
    #[serde(default)]
    pub ssh_auth_type: SshAuthType,
    #[serde(default)]
    pub ssh_password: String,
    #[serde(default)]
    pub ssh_private_key_path: String,
    #[serde(default)]
    pub ssh_passphrase: String,
    #[serde(default = "default_timeout")]
    pub connect_timeout_secs: u64,
    #[serde(default)]
    pub read_only: bool,
}

fn default_driver() -> String {
    "postgresql".into()
}

fn default_color() -> String {
    "#3b82f6".into()
}
fn default_port() -> u16 {
    5432
}
fn default_db() -> String {
    "postgres".into()
}
fn default_ssh_port() -> u16 {
    22
}
fn default_timeout() -> u64 {
    15
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub initialized: bool,
    pub protected: bool,
    pub unlocked: bool,
    pub vault_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub sql: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub sql: String,
    pub connection_id: String,
    pub connection_name: String,
    pub database: String,
    pub executed_at: String,
    pub duration_ms: u64,
    pub status: String,
    pub rows: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestConnectionResult {
    pub ok: bool,
    #[serde(default = "default_driver")]
    pub driver: String,
    pub server_version: String,
    pub latency_ms: u64,
    pub ssl_used: bool,
    pub ssh_used: bool,
    pub database: String,
    pub current_user: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveConnectionInfo {
    pub connection_id: String,
    pub profile_name: String,
    #[serde(default = "default_driver")]
    pub driver: String,
    pub database: String,
    pub server_version: String,
    pub current_user: String,
    pub ssl_used: bool,
    pub ssh_used: bool,
    pub read_only: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverDescriptor {
    pub id: String,
    pub name: String,
    pub short_badge: String,
    pub category: String,
    pub engine: String, // "postgres" | "mysql" | "sqlite" | "mssql" | "clickhouse" | "jdbc"
    pub default_port: u16,
    pub default_database: String,
    pub is_file_based: bool,
    pub supports_ssl: bool,
    pub supports_ssh: bool,
    pub supports_schemas: bool,
    pub supports_monitor: bool,
    pub supports_explain: bool,
    pub color: String,
    pub description: String,
    pub jdbc_maven_coord: Option<String>,
    pub jdbc_driver_class: Option<String>,
    pub jdbc_url_template: Option<String>,
    pub installed: bool,
    pub jar_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverManagerStatus {
    pub drivers: Vec<DriverDescriptor>,
    pub drivers_dir: String,
    pub java_available: bool,
    pub java_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseInfo {
    pub name: String,
    pub owner: String,
    pub encoding: String,
    pub size_bytes: i64,
    pub size_pretty: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaInfo {
    pub name: String,
    pub owner: String,
    pub table_count: i64,
    pub view_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSummary {
    pub schema: String,
    pub name: String,
    pub estimated_rows: i64,
    pub total_size_pretty: String,
    pub total_size_bytes: i64,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewInfo {
    pub schema: String,
    pub name: String,
    pub is_materialized: bool,
    pub owner: String,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionInfo {
    pub oid: u32,
    pub schema: String,
    pub name: String,
    pub identity_args: String,
    pub return_type: String,
    pub language: String,
    pub kind: String, // "function" | "procedure" | "aggregate" | "window"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceInfo {
    pub schema: String,
    pub name: String,
    pub data_type: String,
    pub start_value: i64,
    pub increment_by: i64,
    pub last_value: Option<i64>,
    pub cycle: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnumTypeInfo {
    pub schema: String,
    pub name: String,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaObjects {
    pub schema: String,
    pub tables: Vec<TableSummary>,
    pub views: Vec<ViewInfo>,
    pub materialized_views: Vec<ViewInfo>,
    pub functions: Vec<FunctionInfo>,
    pub sequences: Vec<SequenceInfo>,
    pub enums: Vec<EnumTypeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub ordinal_position: i32,
    pub data_type: String,
    pub udt_name: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub is_primary_key: bool,
    pub is_foreign_key: bool,
    pub is_unique: bool,
    pub is_identity: bool,
    pub identity_generation: Option<String>,
    pub comment: Option<String>,
    pub fk_target_schema: Option<String>,
    pub fk_target_table: Option<String>,
    pub fk_target_column: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub name: String,
    pub method: String,
    pub is_unique: bool,
    pub is_primary: bool,
    pub columns: Vec<String>,
    pub size_pretty: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyInfo {
    pub name: String,
    pub source_schema: String,
    pub source_table: String,
    pub source_columns: Vec<String>,
    pub target_schema: String,
    pub target_table: String,
    pub target_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConstraintInfo {
    pub name: String,
    pub constraint_type: String, // PRIMARY KEY | UNIQUE | CHECK | FOREIGN KEY | EXCLUSION
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerInfo {
    pub name: String,
    pub event: String,
    pub timing: String,
    pub enabled: bool,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDetails {
    pub schema: String,
    pub name: String,
    pub is_view: bool,
    pub is_materialized: bool,
    pub comment: Option<String>,
    pub columns: Vec<ColumnInfo>,
    pub primary_keys: Vec<String>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    pub constraints: Vec<ConstraintInfo>,
    pub triggers: Vec<TriggerInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableStats {
    pub schema: String,
    pub name: String,
    pub total_size_bytes: i64,
    pub total_size_pretty: String,
    pub table_size_bytes: i64,
    pub table_size_pretty: String,
    pub indexes_size_bytes: i64,
    pub indexes_size_pretty: String,
    pub toast_size_bytes: i64,
    pub toast_size_pretty: String,
    pub live_tuples: i64,
    pub dead_tuples: i64,
    pub seq_scan: i64,
    pub idx_scan: i64,
    pub n_tup_ins: i64,
    pub n_tup_upd: i64,
    pub n_tup_del: i64,
    pub last_vacuum: Option<String>,
    pub last_autovacuum: Option<String>,
    pub last_analyze: Option<String>,
    pub last_autoanalyze: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErdColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
    pub is_foreign_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErdNode {
    pub id: String,
    pub schema: String,
    pub table: String,
    pub estimated_rows: i64,
    pub columns: Vec<ErdColumn>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErdEdge {
    pub id: String,
    pub name: String,
    pub source: String,
    pub target: String,
    pub source_column: String,
    pub target_column: String,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErdGraph {
    pub schema: String,
    pub nodes: Vec<ErdNode>,
    pub edges: Vec<ErdEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteColumn {
    pub name: String,
    pub data_type: String,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteTable {
    pub schema: String,
    pub name: String,
    pub kind: String,
    pub columns: Vec<AutocompleteColumn>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteCatalog {
    pub schemas: Vec<String>,
    pub tables: Vec<AutocompleteTable>,
    pub functions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultColumn {
    pub name: String,
    pub type_name: String,
    pub type_oid: u32,
    pub table_oid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResult {
    pub index: usize,
    pub sql: String,
    pub start_line: usize,
    pub columns: Vec<ResultColumn>,
    pub rows: Vec<Vec<Value>>,
    pub affected_rows: Option<u64>,
    pub command_tag: String,
    pub execution_ms: u64,
    pub is_truncated: bool,
    pub error: Option<crate::error::SerializedError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryExecutionResult {
    pub query_id: String,
    pub session_id: String,
    pub statements: Vec<StatementResult>,
    pub total_ms: u64,
    pub in_transaction: bool,
    pub tx_status: String, // "idle" | "in_tx" | "failed"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainResult {
    pub plan_json: Value,
    pub execution_ms: u64,
    pub analyzed: bool,
    pub raw_sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCondition {
    pub column: String,
    pub operator: String, // = | != | < | <= | > | >= | ILIKE | NOT ILIKE | LIKE | IS NULL | IS NOT NULL | IN
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortSpec {
    pub column: String,
    pub direction: String, // ASC | DESC
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDataRequest {
    pub schema: String,
    pub table: String,
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
    #[serde(default)]
    pub sort_by: Vec<SortSpec>,
    #[serde(default)]
    pub filters: Vec<FilterCondition>,
    #[serde(default = "default_filter_logic")]
    pub filter_logic: String, // AND | OR
}

fn default_limit() -> i64 {
    100
}
fn default_filter_logic() -> String {
    "AND".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDataResponse {
    pub schema: String,
    pub table: String,
    pub columns: Vec<ColumnInfo>,
    pub primary_keys: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub ctids: Vec<Option<String>>,
    pub total_count: i64,
    pub limit: i64,
    pub offset: i64,
    pub execution_ms: u64,
    pub executed_sql: String,
    pub is_editable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RowMutation {
    Insert {
        values: serde_json::Map<String, Value>,
    },
    Update {
        key_values: serde_json::Map<String, Value>,
        ctid: Option<String>,
        changes: serde_json::Map<String, Value>,
    },
    Delete {
        key_values: serde_json::Map<String, Value>,
        ctid: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchMutationResult {
    pub executed_sql: Vec<String>,
    pub affected_rows: u64,
    pub inserted: u64,
    pub updated: u64,
    pub deleted: u64,
    pub execution_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignerColumnSpec {
    pub original_name: Option<String>,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub is_primary_key: bool,
    pub is_unique: bool,
    pub is_identity: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignerForeignKeySpec {
    pub name: String,
    pub source_columns: Vec<String>,
    pub target_schema: String,
    pub target_table: String,
    pub target_columns: Vec<String>,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignerIndexSpec {
    pub name: String,
    pub columns: Vec<String>,
    pub method: String,
    pub is_unique: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignerCheckSpec {
    pub name: String,
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDesignerSpec {
    pub schema: String,
    pub table: String,
    pub comment: Option<String>,
    pub columns: Vec<DesignerColumnSpec>,
    pub foreign_keys: Vec<DesignerForeignKeySpec>,
    pub indexes: Vec<DesignerIndexSpec>,
    pub checks: Vec<DesignerCheckSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySession {
    pub pid: i32,
    pub user: String,
    pub database: String,
    pub application_name: String,
    pub client_addr: String,
    pub state: String,
    pub wait_event_type: Option<String>,
    pub wait_event: Option<String>,
    pub duration_ms: i64,
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockInfo {
    pub pid: i32,
    pub lock_type: String,
    pub relation: Option<String>,
    pub mode: String,
    pub granted: bool,
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbStatSummary {
    pub database: String,
    pub num_backends: i32,
    pub xact_commit: i64,
    pub xact_rollback: i64,
    pub blks_read: i64,
    pub blks_hit: i64,
    pub cache_hit_ratio: f64,
    pub size_bytes: i64,
    pub size_pretty: String,
    pub tup_inserted: i64,
    pub tup_updated: i64,
    pub tup_deleted: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSizeEntry {
    pub schema: String,
    pub name: String,
    pub total_size_bytes: i64,
    pub total_size_pretty: String,
    pub estimated_rows: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMonitorSnapshot {
    pub captured_at: String,
    pub server_version: String,
    pub uptime_seconds: i64,
    pub max_connections: i32,
    pub active_sessions: Vec<ActivitySession>,
    pub locks: Vec<LockInfo>,
    pub db_stats: DbStatSummary,
    pub top_tables: Vec<TableSizeEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportConfig {
    pub format: String, // csv | json | sql | xml | xlsx | markdown
    pub file_path: String,
    pub schema: Option<String>,
    pub table: Option<String>,
    pub sql: Option<String>,
    #[serde(default = "default_true")]
    pub include_headers: bool,
    #[serde(default = "default_comma")]
    pub csv_delimiter: String,
    #[serde(default = "default_batch")]
    pub sql_batch_size: usize,
    #[serde(default = "default_max_export")]
    pub max_rows: Option<i64>,
}

fn default_true() -> bool {
    true
}
fn default_comma() -> String {
    ",".into()
}
fn default_batch() -> usize {
    100
}
fn default_max_export() -> Option<i64> {
    Some(100_000)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub file_path: String,
    pub rows_exported: usize,
    pub bytes_written: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportColumnGuess {
    pub source_name: String,
    pub inferred_type: String,
    pub nullable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub file_path: String,
    pub format: String,
    pub headers: Vec<String>,
    pub guessed_columns: Vec<ImportColumnGuess>,
    pub sample_rows: Vec<Vec<String>>,
    pub total_rows_estimate: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportColumnMapping {
    pub source_index: usize,
    pub target_column: String,
    pub data_type: String,
    pub skip: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportConfig {
    pub file_path: String,
    pub format: String, // csv | json
    pub schema: String,
    pub table: String,
    pub create_table: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    #[serde(default = "default_comma")]
    pub csv_delimiter: String,
    #[serde(default = "default_batch")]
    pub batch_size: usize,
    pub mappings: Vec<ImportColumnMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub rows_inserted: usize,
    pub rows_failed: usize,
    pub created_table: bool,
    pub errors: Vec<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedDemoResult {
    pub schema: String,
    pub tables_created: usize,
    pub rows_inserted: usize,
    pub duration_ms: u64,
}
