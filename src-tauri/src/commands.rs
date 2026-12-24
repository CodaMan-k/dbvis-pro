use crate::data_io;
use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, BatchMutationResult, BookmarkItem,
    ConnectionProfile, DatabaseInfo, ErdGraph, ExplainResult, ExportConfig, ExportResult,
    HistoryEntry, ImportConfig, ImportPreview, ImportResult, QueryExecutionResult, RowMutation,
    SchemaInfo, SchemaObjects, SeedDemoResult, ServerMonitorSnapshot, TableDataRequest,
    TableDataResponse, TableDesignerSpec, TableDetails, TableStats, TestConnectionResult,
    VaultStatus,
};
use crate::pg_manager::PgConnectionManager;
use crate::query_exec;
use crate::schema_introspect;
use crate::vault::VaultService;
use std::sync::Arc;
use tauri::State;

pub struct AppState {
    pub vault: Arc<VaultService>,
    pub pg: Arc<PgConnectionManager>,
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
    state.pg.disconnect(&connection_id).await;
    state.vault.delete_connection(&connection_id)
}

#[tauri::command]
pub async fn test_connection(
    state: State<'_, AppState>,
    profile: ConnectionProfile,
) -> AppResult<TestConnectionResult> {
    state.pg.test_connection(&profile).await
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
    state.pg.connect(profile).await
}

#[tauri::command]
pub async fn disconnect_database(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<()> {
    state.pg.disconnect(&connection_id).await;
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
    state.pg.connect(profile).await
}

// --- Schema Introspection ---

#[tauri::command]
pub async fn list_databases(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<Vec<DatabaseInfo>> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(None).await?;
    schema_introspect::list_databases(&client).await
}

#[tauri::command]
pub async fn list_schemas(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    include_system: bool,
) -> AppResult<Vec<SchemaInfo>> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::list_schemas(&client, include_system).await
}

#[tauri::command]
pub async fn list_schema_objects(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
) -> AppResult<SchemaObjects> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::list_schema_objects(&client, &schema).await
}

#[tauri::command]
pub async fn get_table_details(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<TableDetails> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_table_details(&client, &schema, &table).await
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_object_ddl(&client, &object_type, &schema, &name, oid).await
}

#[tauri::command]
pub async fn get_table_stats(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<TableStats> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_table_stats(&client, &schema, &table).await
}

#[tauri::command]
pub async fn get_erd_graph(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
) -> AppResult<ErdGraph> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_erd_graph(&client, &schema).await
}

#[tauri::command]
pub async fn get_autocomplete_catalog(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
) -> AppResult<AutocompleteCatalog> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_autocomplete_catalog(&client).await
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
    let handle = state.pg.get(&connection_id).await?;
    let sess = handle
        .get_or_open_session(&session_id, database.as_deref())
        .await?;
    let _guard = sess.exec_lock.lock().await;

    let cancel_token = sess.client.cancel_token();
    state
        .pg
        .register_cancel_token(query_id.clone(), cancel_token)
        .await;

    let result = query_exec::execute_sql(
        &sess.client,
        &sql,
        &query_id,
        &session_id,
        handle.profile.read_only,
        max_rows,
    )
    .await;

    state.pg.unregister_cancel_token(&query_id).await;

    // Record history entry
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
        connection_id: connection_id.clone(),
        connection_name: handle.profile.name.clone(),
        database: sess.database.clone(),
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
    state.pg.cancel_query(&query_id).await
}

#[tauri::command]
pub async fn close_query_session(
    state: State<'_, AppState>,
    connection_id: String,
    session_id: String,
) -> AppResult<()> {
    if let Ok(handle) = state.pg.get(&connection_id).await {
        handle.close_session(&session_id).await;
    }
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::explain_query(&client, &sql, analyze, handle.profile.read_only).await
}

// --- Table Data Editing ---

#[tauri::command]
pub async fn fetch_table_data(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    request: TableDataRequest,
) -> AppResult<TableDataResponse> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::fetch_table_data(&client, &request).await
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::preview_table_mutations(&client, &schema, &table, &mutations).await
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::apply_table_mutations(
        &client,
        &schema,
        &table,
        &mutations,
        handle.profile.read_only,
    )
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
    if is_new {
        query_exec::generate_create_table_ddl(&spec)
    } else {
        let handle = state.pg.get(&connection_id).await?;
        let client = handle.get_client_for_db(database.as_deref()).await?;
        query_exec::generate_alter_table_ddl(&client, &spec).await
    }
}

#[tauri::command]
pub async fn execute_ddl(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    ddl: String,
) -> AppResult<()> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::execute_ddl(&client, &ddl, handle.profile.read_only).await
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::drop_object(
        &client,
        &object_type,
        &schema,
        &name,
        cascade,
        handle.profile.read_only,
    )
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::truncate_table(&client, &schema, &table, cascade, handle.profile.read_only).await
}

#[tauri::command]
pub async fn refresh_materialized_view(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    name: String,
) -> AppResult<()> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::refresh_materialized_view(&client, &schema, &name, handle.profile.read_only).await
}

#[tauri::command]
pub async fn vacuum_analyze_table(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: String,
    table: String,
) -> AppResult<()> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::vacuum_analyze_table(&client, &schema, &table, handle.profile.read_only).await
}

#[tauri::command]
pub async fn seed_demo_schema(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    schema: Option<String>,
) -> AppResult<SeedDemoResult> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    query_exec::seed_demo_schema(&client, schema.as_deref(), handle.profile.read_only).await
}

// --- Server Monitor ---

#[tauri::command]
pub async fn get_server_monitor(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
) -> AppResult<ServerMonitorSnapshot> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    schema_introspect::get_server_monitor(&client).await
}

#[tauri::command]
pub async fn cancel_backend(
    state: State<'_, AppState>,
    connection_id: String,
    pid: i32,
) -> AppResult<bool> {
    let handle = state.pg.get(&connection_id).await?;
    if handle.profile.read_only {
        return Err(AppError::ReadOnly);
    }
    let client = handle.get_client_for_db(None).await?;
    schema_introspect::cancel_backend(&client, pid).await
}

#[tauri::command]
pub async fn terminate_backend(
    state: State<'_, AppState>,
    connection_id: String,
    pid: i32,
) -> AppResult<bool> {
    let handle = state.pg.get(&connection_id).await?;
    if handle.profile.read_only {
        return Err(AppError::ReadOnly);
    }
    let client = handle.get_client_for_db(None).await?;
    schema_introspect::terminate_backend(&client, pid).await
}

// --- Export / Import ---

#[tauri::command]
pub async fn export_data(
    state: State<'_, AppState>,
    connection_id: String,
    database: Option<String>,
    config: ExportConfig,
) -> AppResult<ExportResult> {
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    data_io::export_data(&client, &config).await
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
    let handle = state.pg.get(&connection_id).await?;
    let client = handle.get_client_for_db(database.as_deref()).await?;
    data_io::execute_import(&client, &config, handle.profile.read_only).await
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
