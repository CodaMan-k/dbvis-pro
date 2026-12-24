pub mod catalog;
pub mod clickhouse;
pub mod jdbc;
pub mod mssql;
pub mod mysql;
pub mod sqlite;

use crate::data_io::{self, write_rows_to_file};
use crate::drivers::catalog::resolve_engine;
use crate::drivers::clickhouse::ClickHouseConnectionHandle;
use crate::drivers::jdbc::JdbcConnectionHandle;
use crate::drivers::mssql::MsSqlConnectionHandle;
use crate::drivers::mysql::MySqlConnectionHandle;
use crate::drivers::sqlite::SqliteConnectionHandle;
use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, BatchMutationResult, ConnectionProfile,
    DatabaseInfo, ErdGraph, ExplainResult, ExportConfig, ExportResult, ImportConfig, ImportResult,
    QueryExecutionResult, RowMutation, SchemaInfo, SchemaObjects, SeedDemoResult,
    ServerMonitorSnapshot, TableDataRequest, TableDataResponse, TableDesignerSpec, TableDetails,
    TableStats, TestConnectionResult,
};
use crate::pg_manager::{PgConnectionHandle, PgConnectionManager};
use crate::query_exec;
use crate::schema_introspect;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

pub enum ActiveDriverHandle {
    Postgres(Arc<PgConnectionHandle>),
    Sqlite(SqliteConnectionHandle),
    MySql(Arc<MySqlConnectionHandle>),
    MsSql(Arc<MsSqlConnectionHandle>),
    ClickHouse(Arc<ClickHouseConnectionHandle>),
    Jdbc(JdbcConnectionHandle),
}

impl ActiveDriverHandle {
    pub fn profile(&self) -> &ConnectionProfile {
        match self {
            Self::Postgres(h) => &h.profile,
            Self::Sqlite(h) => &h.profile,
            Self::MySql(h) => &h.profile,
            Self::MsSql(h) => &h.profile,
            Self::ClickHouse(h) => &h.profile,
            Self::Jdbc(h) => &h.profile,
        }
    }

    pub fn driver_id(&self) -> &str {
        &self.profile().driver
    }
}

pub struct UniversalConnectionManager {
    pub pg: Arc<PgConnectionManager>,
    active: RwLock<HashMap<String, ActiveDriverHandle>>,
    sqlite_interrupts: RwLock<HashMap<String, SqliteConnectionHandle>>,
}

impl Default for UniversalConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UniversalConnectionManager {
    pub fn new() -> Self {
        Self {
            pg: Arc::new(PgConnectionManager::new()),
            active: RwLock::new(HashMap::new()),
            sqlite_interrupts: RwLock::new(HashMap::new()),
        }
    }

    pub async fn test_connection(&self, profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        match resolve_engine(&profile.driver).as_str() {
            "postgres" => self.pg.test_connection(profile).await,
            "sqlite" => SqliteConnectionHandle::test_connection(profile).await,
            "mysql" => MySqlConnectionHandle::test_connection(profile).await,
            "mssql" => MsSqlConnectionHandle::test_connection(profile).await,
            "clickhouse" => ClickHouseConnectionHandle::test_connection(profile).await,
            "jdbc" => JdbcConnectionHandle::test_connection(profile).await,
            other => Err(AppError::Message(format!("Unsupported driver engine: {}", other))),
        }
    }

    pub async fn connect(&self, profile: ConnectionProfile) -> AppResult<ActiveConnectionInfo> {
        self.disconnect(&profile.id).await;
        let conn_id = profile.id.clone();
        let (handle, info) = match resolve_engine(&profile.driver).as_str() {
            "postgres" => {
                let info = self.pg.connect(profile).await?;
                let pg_h = self.pg.get(&conn_id).await?;
                (ActiveDriverHandle::Postgres(pg_h), info)
            }
            "sqlite" => {
                let (h, info) = SqliteConnectionHandle::connect(profile).await?;
                (ActiveDriverHandle::Sqlite(h), info)
            }
            "mysql" => {
                let (h, info) = MySqlConnectionHandle::connect(profile).await?;
                (ActiveDriverHandle::MySql(Arc::new(h)), info)
            }
            "mssql" => {
                let (h, info) = MsSqlConnectionHandle::connect(profile).await?;
                (ActiveDriverHandle::MsSql(Arc::new(h)), info)
            }
            "clickhouse" => {
                let (h, info) = ClickHouseConnectionHandle::connect(profile).await?;
                (ActiveDriverHandle::ClickHouse(h), info)
            }
            "jdbc" => {
                let (h, info) = JdbcConnectionHandle::connect(profile).await?;
                (ActiveDriverHandle::Jdbc(h), info)
            }
            other => return Err(AppError::Message(format!("Unsupported driver engine: {}", other))),
        };
        self.active.write().await.insert(conn_id, handle);
        Ok(info)
    }

    pub async fn disconnect(&self, connection_id: &str) {
        if let Some(h) = self.active.write().await.remove(connection_id) {
            match h {
                ActiveDriverHandle::Postgres(_) => self.pg.disconnect(connection_id).await,
                ActiveDriverHandle::MySql(m) => m.shutdown().await,
                ActiveDriverHandle::MsSql(m) => m.shutdown().await,
                ActiveDriverHandle::ClickHouse(c) => c.shutdown().await,
                ActiveDriverHandle::Sqlite(_) | ActiveDriverHandle::Jdbc(_) => {}
            }
        }
    }

    pub async fn get(&self, connection_id: &str) -> AppResult<ActiveDriverHandle> {
        let guard = self.active.read().await;
        match guard.get(connection_id) {
            Some(ActiveDriverHandle::Postgres(h)) => Ok(ActiveDriverHandle::Postgres(h.clone())),
            Some(ActiveDriverHandle::Sqlite(h)) => Ok(ActiveDriverHandle::Sqlite(h.clone())),
            Some(ActiveDriverHandle::MySql(h)) => Ok(ActiveDriverHandle::MySql(h.clone())),
            Some(ActiveDriverHandle::MsSql(h)) => Ok(ActiveDriverHandle::MsSql(h.clone())),
            Some(ActiveDriverHandle::ClickHouse(h)) => Ok(ActiveDriverHandle::ClickHouse(h.clone())),
            Some(ActiveDriverHandle::Jdbc(h)) => Ok(ActiveDriverHandle::Jdbc(h.clone())),
            None => Err(AppError::NotConnected(connection_id.into())),
        }
    }

    pub async fn list_databases(&self, connection_id: &str) -> AppResult<Vec<DatabaseInfo>> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(None).await?;
                schema_introspect::list_databases(&c).await
            }
            ActiveDriverHandle::Sqlite(h) => h.list_databases().await,
            ActiveDriverHandle::MySql(h) => h.list_databases().await,
            ActiveDriverHandle::MsSql(h) => h.list_databases().await,
            ActiveDriverHandle::ClickHouse(h) => h.list_databases().await,
            ActiveDriverHandle::Jdbc(h) => h.list_databases().await,
        }
    }

    pub async fn list_schemas(
        &self,
        connection_id: &str,
        database: Option<&str>,
        include_system: bool,
    ) -> AppResult<Vec<SchemaInfo>> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::list_schemas(&c, include_system).await
            }
            ActiveDriverHandle::Sqlite(h) => h.list_schemas().await,
            ActiveDriverHandle::MySql(h) => h.list_schemas(database).await,
            ActiveDriverHandle::MsSql(h) => h.list_schemas().await,
            ActiveDriverHandle::ClickHouse(h) => h.list_schemas(database).await,
            ActiveDriverHandle::Jdbc(h) => h.list_schemas().await,
        }
    }

    pub async fn list_schema_objects(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
    ) -> AppResult<SchemaObjects> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::list_schema_objects(&c, schema).await
            }
            ActiveDriverHandle::Sqlite(h) => h.list_schema_objects(schema).await,
            ActiveDriverHandle::MySql(h) => h.list_schema_objects(schema).await,
            ActiveDriverHandle::MsSql(h) => h.list_schema_objects(schema).await,
            ActiveDriverHandle::ClickHouse(h) => h.list_schema_objects(schema).await,
            ActiveDriverHandle::Jdbc(h) => h.list_schema_objects(schema).await,
        }
    }

    pub async fn get_table_details(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
    ) -> AppResult<TableDetails> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_table_details(&c, schema, table).await
            }
            ActiveDriverHandle::Sqlite(h) => h.get_table_details(schema, table).await,
            ActiveDriverHandle::MySql(h) => h.get_table_details(schema, table).await,
            ActiveDriverHandle::MsSql(h) => h.get_table_details(schema, table).await,
            ActiveDriverHandle::ClickHouse(h) => h.get_table_details(schema, table).await,
            ActiveDriverHandle::Jdbc(h) => {
                let cols = h.get_table_columns(schema, table).await?;
                let pks = cols.iter().filter(|c| c.is_primary_key).map(|c| c.name.clone()).collect();
                Ok(TableDetails {
                    schema: schema.into(),
                    name: table.into(),
                    is_view: false,
                    is_materialized: false,
                    comment: None,
                    columns: cols,
                    primary_keys: pks,
                    indexes: vec![],
                    foreign_keys: vec![],
                    constraints: vec![],
                    triggers: vec![],
                })
            }
        }
    }

    pub async fn get_object_ddl(
        &self,
        connection_id: &str,
        database: Option<&str>,
        object_type: &str,
        schema: &str,
        name: &str,
        oid: Option<u32>,
    ) -> AppResult<String> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_object_ddl(&c, object_type, schema, name, oid).await
            }
            ActiveDriverHandle::Sqlite(h) => h.get_object_ddl(object_type, schema, name).await,
            ActiveDriverHandle::MySql(h) => h.get_object_ddl(object_type, schema, name).await,
            ActiveDriverHandle::ClickHouse(h) => h.get_object_ddl(schema, name).await,
            ActiveDriverHandle::MsSql(_) | ActiveDriverHandle::Jdbc(_) => {
                Ok(format!("-- DDL export is not yet supported for this engine ({}.{}).", schema, name))
            }
        }
    }

    pub async fn get_table_stats(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
    ) -> AppResult<TableStats> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_table_stats(&c, schema, table).await
            }
            ActiveDriverHandle::Sqlite(h) => h.get_table_stats(schema, table).await,
            ActiveDriverHandle::MySql(h) => h.get_table_stats(schema, table).await,
            ActiveDriverHandle::ClickHouse(h) => h.get_table_stats(schema, table).await,
            _ => Err(AppError::Message("Table statistics are not available for this driver.".into())),
        }
    }

    pub async fn get_erd_graph(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
    ) -> AppResult<ErdGraph> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_erd_graph(&c, schema).await
            }
            ActiveDriverHandle::Sqlite(h) => h.get_erd_graph(schema).await,
            ActiveDriverHandle::MySql(h) => h.get_erd_graph(schema).await,
            ActiveDriverHandle::MsSql(h) => h.get_erd_graph(schema).await,
            ActiveDriverHandle::ClickHouse(h) => h.get_erd_graph(schema).await,
            ActiveDriverHandle::Jdbc(h) => h.get_erd_graph(schema).await,
        }
    }

    pub async fn get_autocomplete_catalog(
        &self,
        connection_id: &str,
        database: Option<&str>,
    ) -> AppResult<AutocompleteCatalog> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_autocomplete_catalog(&c).await
            }
            ActiveDriverHandle::Sqlite(h) => h.get_autocomplete_catalog().await,
            ActiveDriverHandle::MySql(h) => h.get_autocomplete_catalog(database).await,
            ActiveDriverHandle::MsSql(h) => h.get_autocomplete_catalog().await,
            ActiveDriverHandle::ClickHouse(h) => h.get_autocomplete_catalog(database).await,
            ActiveDriverHandle::Jdbc(h) => h.get_autocomplete_catalog().await,
        }
    }

    pub async fn execute_sql(
        &self,
        connection_id: &str,
        database: Option<&str>,
        session_id: &str,
        query_id: &str,
        sql: &str,
        max_rows: Option<usize>,
    ) -> AppResult<(QueryExecutionResult, String, String)> {
        let limit = max_rows.unwrap_or(5000).max(1);
        let handle = self.get(connection_id).await?;
        let profile_name = handle.profile().name.clone();
        let db_name = database.unwrap_or(&handle.profile().database).to_string();

        let res = match handle {
            ActiveDriverHandle::Postgres(h) => {
                let sess = h.get_or_open_session(session_id, database).await?;
                let _guard = sess.exec_lock.lock().await;
                let cancel_token = sess.client.cancel_token();
                self.pg.register_cancel_token(query_id.to_string(), cancel_token).await;
                let r = query_exec::execute_sql(
                    &sess.client,
                    sql,
                    query_id,
                    session_id,
                    h.profile.read_only,
                    Some(limit),
                )
                .await;
                self.pg.unregister_cancel_token(query_id).await;
                r
            }
            ActiveDriverHandle::Sqlite(h) => {
                self.sqlite_interrupts.write().await.insert(query_id.to_string(), h.clone());
                let r = h.execute_sql(sql, query_id, session_id, limit).await;
                self.sqlite_interrupts.write().await.remove(query_id);
                r?
            }
            ActiveDriverHandle::MySql(h) => h.execute_sql(sql, database, query_id, session_id, limit).await?,
            ActiveDriverHandle::MsSql(h) => h.execute_sql(sql, query_id, session_id, limit).await?,
            ActiveDriverHandle::ClickHouse(h) => h.execute_sql(sql, database, query_id, session_id, limit).await,
            ActiveDriverHandle::Jdbc(h) => h.execute_sql(sql, query_id, session_id, limit).await?,
        };
        Ok((res, profile_name, db_name))
    }

    pub async fn cancel_query(&self, query_id: &str) -> AppResult<bool> {
        if let Some(sqlite_h) = self.sqlite_interrupts.read().await.get(query_id).cloned() {
            sqlite_h.interrupt();
            return Ok(true);
        }
        self.pg.cancel_query(query_id).await
    }

    pub async fn close_session(&self, connection_id: &str, session_id: &str) {
        if let Ok(ActiveDriverHandle::Postgres(h)) = self.get(connection_id).await {
            h.close_session(session_id).await;
        }
    }

    pub async fn explain_query(
        &self,
        connection_id: &str,
        database: Option<&str>,
        sql: &str,
        analyze: bool,
    ) -> AppResult<ExplainResult> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::explain_query(&c, sql, analyze, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.explain_query(sql).await,
            ActiveDriverHandle::MySql(h) => h.explain_query(sql).await,
            ActiveDriverHandle::ClickHouse(h) => h.explain_query(sql, database).await,
            _ => Err(AppError::Message("Visual EXPLAIN is not available for this driver.".into())),
        }
    }

    pub async fn fetch_table_data(
        &self,
        connection_id: &str,
        database: Option<&str>,
        req: &TableDataRequest,
    ) -> AppResult<TableDataResponse> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::fetch_table_data(&c, req).await
            }
            ActiveDriverHandle::Sqlite(h) => h.fetch_table_data(req).await,
            ActiveDriverHandle::MySql(h) => h.fetch_table_data(req).await,
            ActiveDriverHandle::MsSql(h) => h.fetch_table_data(req).await,
            ActiveDriverHandle::ClickHouse(h) => h.fetch_table_data(req).await,
            ActiveDriverHandle::Jdbc(h) => h.fetch_table_data(req).await,
        }
    }

    pub async fn preview_table_mutations(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
        mutations: Vec<RowMutation>,
    ) -> AppResult<Vec<String>> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::preview_table_mutations(&c, schema, table, &mutations).await
            }
            ActiveDriverHandle::Sqlite(h) => Ok(h.build_mutation_sql(schema, table, mutations).await?.into_iter().map(|(s, _)| format!("{};", s)).collect()),
            ActiveDriverHandle::MySql(h) => Ok(h.build_mutation_sql(schema, table, &mutations).await?.into_iter().map(|(s, _)| format!("{};", s)).collect()),
            _ => Err(AppError::Message("Direct row editing is not supported for this driver.".into())),
        }
    }

    pub async fn apply_table_mutations(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
        mutations: Vec<RowMutation>,
    ) -> AppResult<BatchMutationResult> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::apply_table_mutations(&c, schema, table, &mutations, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.apply_table_mutations(schema, table, mutations).await,
            ActiveDriverHandle::MySql(h) => h.apply_table_mutations(schema, table, &mutations).await,
            _ => Err(AppError::Message("Direct row editing is not supported for this driver.".into())),
        }
    }

    pub async fn preview_table_ddl(
        &self,
        connection_id: &str,
        database: Option<&str>,
        spec: &TableDesignerSpec,
        is_new: bool,
    ) -> AppResult<String> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                if is_new {
                    query_exec::generate_create_table_ddl(spec)
                } else {
                    let c = h.get_client_for_db(database).await?;
                    query_exec::generate_alter_table_ddl(&c, spec).await
                }
            }
            ActiveDriverHandle::Sqlite(_) => SqliteConnectionHandle::generate_create_table_ddl(spec),
            ActiveDriverHandle::MySql(_) => Ok(MySqlConnectionHandle::generate_create_table_ddl(spec)),
            _ => Err(AppError::Message("Visual Table Designer is supported for PostgreSQL, MySQL, and SQLite.".into())),
        }
    }

    pub async fn execute_ddl(
        &self,
        connection_id: &str,
        database: Option<&str>,
        ddl: &str,
    ) -> AppResult<()> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::execute_ddl(&c, ddl, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.execute_ddl(ddl).await,
            ActiveDriverHandle::MySql(h) => h.execute_ddl(ddl).await,
            ActiveDriverHandle::ClickHouse(h) => h.execute_ddl(ddl).await,
            ActiveDriverHandle::MsSql(h) => {
                let r = h.execute_sql(ddl, "ddl", "ddl", 10).await?;
                if let Some(err) = r.statements.iter().find_map(|s| s.error.as_ref()) {
                    return Err(AppError::Message(err.message.clone()));
                }
                Ok(())
            }
            ActiveDriverHandle::Jdbc(h) => {
                let r = h.execute_sql(ddl, "ddl", "ddl", 10).await?;
                if let Some(err) = r.statements.iter().find_map(|s| s.error.as_ref()) {
                    return Err(AppError::Message(err.message.clone()));
                }
                Ok(())
            }
        }
    }

    pub async fn drop_object(
        &self,
        connection_id: &str,
        database: Option<&str>,
        object_type: &str,
        schema: &str,
        name: &str,
        cascade: bool,
    ) -> AppResult<()> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::drop_object(&c, object_type, schema, name, cascade, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.drop_object(object_type, name).await,
            ActiveDriverHandle::MySql(h) => {
                let kw = if object_type == "view" { "VIEW" } else { "TABLE" };
                h.execute_ddl(&format!("DROP {} `{}`.`{}`", kw, schema, name)).await
            }
            ActiveDriverHandle::ClickHouse(h) => {
                let kw = if object_type == "view" { "VIEW" } else { "TABLE" };
                h.execute_ddl(&format!("DROP {} `{}`.`{}`", kw, schema, name)).await
            }
            _ => Err(AppError::Message("DROP operation not implemented for this driver.".into())),
        }
    }

    pub async fn truncate_table(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
        cascade: bool,
    ) -> AppResult<()> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::truncate_table(&c, schema, table, cascade, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.truncate_table(table).await,
            ActiveDriverHandle::MySql(h) => h.execute_ddl(&format!("TRUNCATE TABLE `{}`.`{}`", schema, table)).await,
            ActiveDriverHandle::ClickHouse(h) => h.execute_ddl(&format!("TRUNCATE TABLE `{}`.`{}`", schema, table)).await,
            _ => Err(AppError::Message("TRUNCATE not supported for this driver.".into())),
        }
    }

    pub async fn vacuum_analyze_table(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: &str,
        table: &str,
    ) -> AppResult<()> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::vacuum_analyze_table(&c, schema, table, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.vacuum_analyze().await,
            ActiveDriverHandle::MySql(h) => h.execute_ddl(&format!("ANALYZE TABLE `{}`.`{}`", schema, table)).await,
            _ => Err(AppError::Message("VACUUM/ANALYZE not supported for this driver.".into())),
        }
    }

    pub async fn seed_demo_schema(
        &self,
        connection_id: &str,
        database: Option<&str>,
        schema: Option<&str>,
    ) -> AppResult<SeedDemoResult> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                query_exec::seed_demo_schema(&c, schema, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.seed_demo_schema().await,
            _ => Err(AppError::Message("Demo schema seeding is available for PostgreSQL and SQLite.".into())),
        }
    }

    pub async fn get_server_monitor(
        &self,
        connection_id: &str,
        database: Option<&str>,
    ) -> AppResult<ServerMonitorSnapshot> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                schema_introspect::get_server_monitor(&c).await
            }
            ActiveDriverHandle::MySql(h) => h.get_server_monitor().await,
            ActiveDriverHandle::ClickHouse(h) => h.get_server_monitor().await,
            _ => Err(AppError::Message("Server Monitor is supported for PostgreSQL, MySQL/MariaDB, and ClickHouse.".into())),
        }
    }

    pub async fn cancel_backend(&self, connection_id: &str, pid: i32) -> AppResult<bool> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(None).await?;
                schema_introspect::cancel_backend(&c, pid).await
            }
            ActiveDriverHandle::MySql(h) => h.cancel_or_kill(pid, false).await,
            _ => Err(AppError::Message("Not supported for this driver.".into())),
        }
    }

    pub async fn terminate_backend(&self, connection_id: &str, pid: i32) -> AppResult<bool> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(None).await?;
                schema_introspect::terminate_backend(&c, pid).await
            }
            ActiveDriverHandle::MySql(h) => h.cancel_or_kill(pid, true).await,
            _ => Err(AppError::Message("Not supported for this driver.".into())),
        }
    }

    pub async fn export_data(
        &self,
        connection_id: &str,
        database: Option<&str>,
        cfg: &ExportConfig,
    ) -> AppResult<ExportResult> {
        let t0 = Instant::now();
        let max_rows = cfg.max_rows.unwrap_or(100_000).max(1) as usize;
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                data_io::export_data(&c, cfg).await
            }
            other => {
                let (query, tbl_label) = if let (Some(sch), Some(tbl)) = (&cfg.schema, &cfg.table) {
                    let q = match other {
                        ActiveDriverHandle::Sqlite(_) => format!("SELECT * FROM \"{}\" LIMIT {}", tbl, max_rows),
                        ActiveDriverHandle::MsSql(_) => format!("SELECT TOP ({}) * FROM [{}].[{}]", max_rows, sch, tbl),
                        _ => format!("SELECT * FROM `{}`.`{}` LIMIT {}", sch, tbl, max_rows),
                    };
                    (q, tbl.clone())
                } else if let Some(sql) = &cfg.sql {
                    (sql.trim().trim_end_matches(';').to_string(), "exported_table".into())
                } else {
                    return Err(AppError::Message("Provide schema/table or sql for export.".into()));
                };
                let (cols, rows) = match other {
                    ActiveDriverHandle::Sqlite(h) => h.fetch_rows_for_export(&query, max_rows).await?,
                    ActiveDriverHandle::MySql(h) => h.fetch_rows_for_export(&query, max_rows).await?,
                    ActiveDriverHandle::MsSql(h) => h.fetch_rows_for_export(&query, max_rows).await?,
                    ActiveDriverHandle::ClickHouse(h) => h.fetch_rows_for_export(&query, max_rows).await?,
                    ActiveDriverHandle::Jdbc(h) => h.fetch_rows_for_export(&query, max_rows).await?,
                    ActiveDriverHandle::Postgres(_) => unreachable!(),
                };
                write_rows_to_file(&cols, &rows, &tbl_label, cfg, t0)
            }
        }
    }

    pub async fn execute_import(
        &self,
        connection_id: &str,
        database: Option<&str>,
        cfg: &ImportConfig,
    ) -> AppResult<ImportResult> {
        match self.get(connection_id).await? {
            ActiveDriverHandle::Postgres(h) => {
                let c = h.get_client_for_db(database).await?;
                data_io::execute_import(&c, cfg, h.profile.read_only).await
            }
            ActiveDriverHandle::Sqlite(h) => h.execute_import(cfg).await,
            _ => Err(AppError::Message("Transactional import is currently supported for PostgreSQL and SQLite.".into())),
        }
    }
}
