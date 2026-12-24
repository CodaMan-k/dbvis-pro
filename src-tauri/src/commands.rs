use crate::data_io;
use crate::drivers::catalog;
use crate::drivers::sqlite::SqliteConnectionHandle;
use crate::drivers::UniversalConnectionManager;
use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, BatchMutationResult, BookmarkItem,
    ConnectionProfile, DatabaseInfo, DriverDescriptor, DriverManagerStatus, ErdGraph,
    ExplainResult, ExportConfig, ExportResult, HistoryEntry, ImportConfig, ImportPreview,
    ImportResult, QueryExecutionResult, RowMutation, SchemaInfo, SchemaObjects, SeedDemoResult,
    ServerMonitorSnapshot, SshAuthType, SslMode, TableDataRequest, TableDataResponse,
    TableDesignerSpec, TableDetails, TableStats, TestConnectionResult, VaultStatus,
};
use crate::query_exec;
use crate::vault::VaultService;
use std::sync::Arc;
use tauri::State;

pub struct AppState {
    pub vault: Arc<VaultService>,
    pub db: Arc<UniversalConnectionManager>,
}

// --- Drivers ---

#[tauri::command]
pub fn list_drivers() -> DriverManagerStatus {
    catalog::list_driver_status()
}

#[tauri::command]
pub async fn download_jdbc_driver(driver_id: String) -> AppResult<DriverDescriptor> {
    catalog::download_jdbc_driver(&driver_id).await
}

#[tauri::command]
pub fn register_custom_jdbc_jar(driver_id: String, jar_path: String) -> AppResult<DriverDescriptor> {
    catalog::register_custom_jdbc_jar(&driver_id, &jar_path)
}

#[tauri::command]
pub async fn create_demo_sqlite_db(
    state: State<'_, AppState>,
    file_path: Option<String>,
) -> AppResult<ConnectionProfile> {
    let target = file_path.unwrap_or_else(|| {
        dirs::config_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("dbvis-pro")
            .join("demo_store.sqlite")
            .display()
            .to_string()
    });
    let profile = ConnectionProfile {
        id: String::new(),
        name: "Demo SQLite Store".into(),
        driver: "sqlite".into(),
        folder: "Samples".into(),
        color: "#06b6d4".into(),
        env_tag: "LOCAL".into(),
        host: String::new(),
        port: 0,
        database: "main".into(),
        file_path: target,
        jdbc_url: String::new(),
        jdbc_driver_class: String::new(),
        jdbc_jar_path: String::new(),
        username: String::new(),
        password: String::new(),
        ssl_mode: SslMode::Disable,
        ssl_accept_invalid_certs: false,
        ssh_enabled: false,
        ssh_host: String::new(),
        ssh_port: 22,
        ssh_user: String::new(),
        ssh_auth_type: SshAuthType::Password,
        ssh_password: String::new(),
        ssh_private_key_path: String::new(),
        ssh_passphrase: String::new(),
        connect_timeout_secs: 10,
        read_only: false,
    };
    let (h, _) = SqliteConnectionHandle::connect(profile.clone()).await?;
    h.seed_demo_schema().await?;
    state.vault.upsert_connection(profile)
}

// --- Vault ---

#[tauri::command]
pub fn vault_status(state: State<'_, AppState>) -> VaultStatus {
    state.vault.status()
}

#[tauri::command]
pub fn vault_setup_master_password(
    state: State<'_, AppState>,
    password: String,
) -> AppResult<VaultStatus> {
    state.vault.setup_master_password(&password)
}

#[tauri::command]
pub fn vault_skip_master_password(state: State<'_, AppState>) -> AppResult<VaultStatus> {
    state.vault.skip_master_password()
}

#[tauri::command]
pub fn vault_unlock(state: State<'_, AppState>, password: String) -> AppResult<VaultStatus> {
    state.vault.unlock(&password)
}

#[tauri::command]
pub fn vault_lock(state: State<'_, AppState>) -> VaultStatus {
    state.vault.lock()
}

#[tauri::command]
pub fn vault_change_master_password(
    state: State<'_, AppState>,
    old_password: String,
    new_password: String,
) -> AppResult<VaultStatus> {
    state
        .vault
        .change_master_password(&old_password, &new_password)
}

#[tauri::command]
pub fn vault_disable_master_password(
    state: State<'_, AppState>,
    old_password: String,
) -> AppResult<VaultStatus> {
    state.vault.disable_master_password(&old_password)
}

// --- Connections ---

#[tauri::command]
pub fn list_connections(state: State<'_, AppState>) -> AppResult<Vec<ConnectionProfile>> {
    state.vault.list_connections()
}

#[tauri::command]
pub fn save_connection(
    state: State<'_, AppState>,
    profile: ConnectionProfile,
) -> AppResult<ConnectionProfile> {
    state.vault.upsert_connection(profile)
}

#[tauri::command]
pub async fn delete_connection(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<()> {
    state.db.disconnect(&connection_id).await;
    state.vault.delete_connection(&connection_id)
}

#[tauri::command]
pub async fn test_connection(
    state: State<'_, AppState>,
    profile: ConnectionProfile,
) -> AppResult<TestConnectionResult> {
    state.db.test_connection(&profile).await
}

#[tauri::command]
pub async fn connect_database(
    state: State<'_, AppState>,
    connection_id: String,
    database_override: Option<String>,
) -> AppResult<ActiveConnectionInfo> {
    let mut profile = state.vault.get_connection(&connection_id)?;
    if let Some(db) = database_override {
        if !db.trim().is_empty() {
            profile.database = db;
        }
    }
    state.db.connect(profile).await
}

#[tauri::command]
pub async fn disconnect_database(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<()> {
    state.db.disconnect(&connection_id).await;
    Ok(())
}

#[tauri::command]
pub async fn switch_database(
    state: State<'_, AppState>,
    connection_id: String,
    database: String,
) -> AppResult<ActiveConnectionInfo> {
    let mut profile = state.vault.get_connection(&connection_id)?;
    profile.database = database;
    state.db.connect(profile).await
}

// --- Schema Introspection ---

#[tauri::command]
pub async fn list_databases(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<Vec<DatabaseInfo>> {
    state.db.list_databases(&connection_id).await
}

#[tauri::command]
pub async fn list_schemas(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    include_system: bool,
) -> AppResult<Vec<SchemaInfo>> {
    state
        .db
        .list_schemas(&connection_id, database.as_deref(), include_system)
        .await
}

#[tauri::command]
pub async fn list_schema_objects(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
) -> AppResult<SchemaObjects> {
    state
        .db
        .list_schema_objects(&connection_id, database.as_deref(), &schema)
        .await
}

#[tauri::command]
pub async fn get_table_details(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<TableDetails> {
    state
        .db
        .get_table_details(&connection_id, database.as_deref(), &schema, &table)
        .await
}

#[tauri::command]
pub async fn get_object_ddl(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    object_type: String,
    schema: String,
    name: String,
    oid: Option<u32>,
) -> AppResult<String> {
    state
        .db
        .get_object_ddl(
            &connection_id,
            database.as_deref(),
            &object_type,
            &schema,
            &name,
            oid,
        )
        .await
}

#[tauri::command]
pub async fn get_table_stats(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<TableStats> {
    state
        .db
        .get_table_stats(&connection_id, database.as_deref(), &schema, &table)
        .await
}

#[tauri::command]
pub async fn get_erd_graph(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
) -> AppResult<ErdGraph> {
    state
        .db
        .get_erd_graph(&connection_id, database.as_deref(), &schema)
        .await
}

#[tauri::command]
pub async fn get_autocomplete_catalog(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
) -> AppResult<AutocompleteCatalog> {
    state
        .db
        .get_autocomplete_catalog(&connection_id, database.as_deref())
        .await
}

// --- Query Execution & Transactions ---

#[tauri::command]
pub async fn execute_sql(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    session_id: String,
    query_id: String,
    sql: String,
    max_rows: Option<usize>,
) -> AppResult<QueryExecutionResult> {
    let (result, profile_name, db_name) = state
        .db
        .execute_sql(
            &connection_id,
            database.as_deref(),
            &session_id,
            &query_id,
            &sql,
            max_rows,
        )
        .await?;

    let has_err = result.statements.iter().any(|s| s.error.is_some());
    let first_err = result
        .statements
        .iter()
        .find_map(|s| s.error.as_ref().map(|e| e.message.clone()));
    let total_rows: u64 = result
        .statements
        .iter()
        .map(|s| s.affected_rows.unwrap_or(s.rows.len() as u64))
        .sum();
    let _ = state.vault.append_history(HistoryEntry {
        id: uuid::Uuid::new_v4().to_string(),
        sql: sql.chars().take(4000).collect(),
        connection_id,
        connection_name: profile_name,
        database: db_name,
        executed_at: chrono::Utc::now().to_rfc3339(),
        duration_ms: result.total_ms,
        status: if has_err { "error".into() } else { "ok".into() },
        rows: Some(total_rows),
        error: first_err,
    });

    Ok(result)
}

#[tauri::command]
pub async fn cancel_query(state: State<'_, AppState>, query_id: String) -> AppResult<bool> {
    state.db.cancel_query(&query_id).await
}

#[tauri::command]
pub async fn close_query_session(
    state: State<'_, AppState>,
    connection_id: String,
    session_id: String,
) -> AppResult<()> {
    state.db.close_session(&connection_id, &session_id).await;
    Ok(())
}

#[tauri::command]
pub async fn explain_query(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    sql: String,
    analyze: bool,
) -> AppResult<ExplainResult> {
    state
        .db
        .explain_query(&connection_id, database.as_deref(), &sql, analyze)
        .await
}

// --- Table Data Editing ---

#[tauri::command]
pub async fn fetch_table_data(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    request: TableDataRequest,
) -> AppResult<TableDataResponse> {
    state
        .db
        .fetch_table_data(&connection_id, database.as_deref(), &request)
        .await
}

#[tauri::command]
pub async fn preview_table_mutations(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
    mutations: Vec<RowMutation>,
) -> AppResult<Vec<String>> {
    state
        .db
        .preview_table_mutations(&connection_id, database.as_deref(), &schema, &table, mutations)
        .await
}

#[tauri::command]
pub async fn apply_table_mutations(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
    mutations: Vec<RowMutation>,
) -> AppResult<BatchMutationResult> {
    state
        .db
        .apply_table_mutations(&connection_id, database.as_deref(), &schema, &table, mutations)
        .await
}

// --- Visual Table Designer & Object Ops ---

#[tauri::command]
pub async fn preview_table_ddl(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    spec: TableDesignerSpec,
    is_new: bool,
) -> AppResult<String> {
    state
        .db
        .preview_table_ddl(&connection_id, database.as_deref(), &spec, is_new)
        .await
}

#[tauri::command]
pub async fn execute_ddl(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    ddl: String,
) -> AppResult<()> {
    state
        .db
        .execute_ddl(&connection_id, database.as_deref(), &ddl)
        .await
}

#[tauri::command]
pub async fn drop_object(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    object_type: String,
    schema: String,
    name: String,
    cascade: bool,
) -> AppResult<()> {
    state
        .db
        .drop_object(&connection_id, database.as_deref(), &object_type, &schema, &name, cascade)
        .await
}

#[tauri::command]
pub async fn truncate_table(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
    cascade: bool,
) -> AppResult<()> {
    state
        .db
        .truncate_table(&connection_id, database.as_deref(), &schema, &table, cascade)
        .await
}

#[tauri::command]
pub async fn refresh_materialized_view(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    name: String,
) -> AppResult<()> {
    let handle = state.db.get(&connection_id).await?;
    match handle {
        crate::drivers::ActiveDriverHandle::Postgres(h) => {
            let client = h.get_client_for_db(database.as_deref()).await?;
            query_exec::refresh_materialized_view(&client, &schema, &name, h.profile.read_only).await
        }
        _ => Err(AppError::Message("Materialized view refresh is only supported on PostgreSQL.".into())),
    }
}

#[tauri::command]
pub async fn vacuum_analyze_table(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<()> {
    state
        .db
        .vacuum_analyze_table(&connection_id, database.as_deref(), &schema, &table)
        .await
}

#[tauri::command]
pub async fn seed_demo_schema(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: Option<String>,
) -> AppResult<SeedDemoResult> {
    state
        .db
        .seed_demo_schema(&connection_id, database.as_deref(), schema.as_deref())
        .await
}

// --- Server Monitor ---

#[tauri::command]
pub async fn get_server_monitor(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
) -> AppResult<ServerMonitorSnapshot> {
    state
        .db
        .get_server_monitor(&connection_id, database.as_deref())
        .await
}

#[tauri::command]
pub async fn cancel_backend(
    state: State<'_, AppState>,
    connection_id: String,
    pid: i32,
) -> AppResult<bool> {
    let handle = state.db.get(&connection_id).await?;
    if handle.profile().read_only {
        return Err(AppError::ReadOnly);
    }
    state.db.cancel_backend(&connection_id, pid).await
}

#[tauri::command]
pub async fn terminate_backend(
    state: State<'_, AppState>,
    connection_id: String,
    pid: i32,
) -> AppResult<bool> {
    let handle = state.db.get(&connection_id).await?;
    if handle.profile().read_only {
        return Err(AppError::ReadOnly);
    }
    state.db.terminate_backend(&connection_id, pid).await
}

// --- Export / Import ---

#[tauri::command]
pub async fn export_data(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    config: ExportConfig,
) -> AppResult<ExportResult> {
    state
        .db
        .export_data(&connection_id, database.as_deref(), &config)
        .await
}

#[tauri::command]
pub fn preview_import(
    file_path: String,
    format: String,
    has_header: bool,
    csv_delimiter: String,
) -> AppResult<ImportPreview> {
    data_io::preview_import(&file_path, &format, has_header, &csv_delimiter)
}

#[tauri::command]
pub async fn execute_import(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    config: ImportConfig,
) -> AppResult<ImportResult> {
    state
        .db
        .execute_import(&connection_id, database.as_deref(), &config)
        .await
}

// --- Bookmarks & History ---

#[tauri::command]
pub fn list_bookmarks(state: State<'_, AppState>) -> AppResult<Vec<BookmarkItem>> {
    state.vault.list_bookmarks()
}

#[tauri::command]
pub fn save_bookmark(
    state: State<'_, AppState>,
    item: BookmarkItem,
) -> AppResult<BookmarkItem> {
    state.vault.upsert_bookmark(item)
}

#[tauri::command]
pub fn delete_bookmark(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.vault.delete_bookmark(&id)
}

#[tauri::command]
pub fn list_history(state: State<'_, AppState>) -> AppResult<Vec<HistoryEntry>> {
    state.vault.list_history()
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> AppResult<()> {
    state.vault.clear_history()
}
