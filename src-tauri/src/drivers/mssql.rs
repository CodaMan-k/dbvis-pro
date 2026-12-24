use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, ColumnInfo, ConnectionProfile, DatabaseInfo,
    ErdGraph, QueryExecutionResult, ResultColumn, SchemaInfo, SchemaObjects, SslMode,
    StatementResult, TableDataRequest, TableDataResponse, TableDetails, TableSummary,
    TestConnectionResult, ViewInfo,
};
use crate::sql_splitter::{is_mutating_statement, split_sql_statements};
use crate::ssh_tunnel::{open_ssh_tunnel, SshTunnelHandle};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;
use tiberius::{AuthMethod, Client, Config, EncryptionLevel, Row};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

fn q_ident(s: &str) -> String {
    format!("[{}]", s.replace(']', "]]"))
}

fn q_lit(s: &str) -> String {
    format!("N'{}'", s.replace('\'', "''"))
}

fn map_tds_err(e: tiberius::error::Error) -> AppError {
    AppError::Message(format!("SQL Server error: {}", e))
}

fn row_cell_to_json(row: &Row, idx: usize) -> Value {
    if let Ok(Some(v)) = row.try_get::<bool, _>(idx) { return Value::Bool(v); }
    if let Ok(Some(v)) = row.try_get::<u8, _>(idx) { return json!(v); }
    if let Ok(Some(v)) = row.try_get::<i16, _>(idx) { return json!(v); }
    if let Ok(Some(v)) = row.try_get::<i32, _>(idx) { return json!(v); }
    if let Ok(Some(v)) = row.try_get::<i64, _>(idx) {
        return if v.abs() > 9_007_199_254_740_991 { Value::String(v.to_string()) } else { json!(v) };
    }
    if let Ok(Some(v)) = row.try_get::<f32, _>(idx) { return json!(v); }
    if let Ok(Some(v)) = row.try_get::<f64, _>(idx) { return json!(v); }
    if let Ok(Some(v)) = row.try_get::<&str, _>(idx) { return Value::String(v.to_string()); }
    if let Ok(Some(v)) = row.try_get::<tiberius::numeric::Numeric, _>(idx) { return Value::String(v.to_string()); }
    if let Ok(Some(v)) = row.try_get::<uuid::Uuid, _>(idx) { return Value::String(v.to_string()); }
    if let Ok(Some(v)) = row.try_get::<chrono::NaiveDateTime, _>(idx) { return Value::String(v.format("%Y-%m-%d %H:%M:%S").to_string()); }
    if let Ok(Some(v)) = row.try_get::<chrono::NaiveDate, _>(idx) { return Value::String(v.format("%Y-%m-%d").to_string()); }
    if let Ok(Some(v)) = row.try_get::<&[u8], _>(idx) { return Value::String(format!("\\x{}", hex::encode(v))); }
    Value::Null
}

async fn open_tds_client(
    profile: &ConnectionProfile,
) -> AppResult<(Client<Compat<TcpStream>>, Option<SshTunnelHandle>)> {
    let ssh = if profile.ssh_enabled {
        Some(open_ssh_tunnel(profile).await?)
    } else {
        None
    };
    let (host, port) = if let Some(ref t) = ssh {
        ("127.0.0.1".to_string(), t.local_port())
    } else {
        (profile.host.trim().to_string(), if profile.port == 0 { 1433 } else { profile.port })
    };
    let mut cfg = Config::new();
    cfg.host(&host);
    cfg.port(port);
    if !profile.database.is_empty() {
        cfg.database(&profile.database);
    }
    cfg.authentication(AuthMethod::sql_server(&profile.username, &profile.password));
    match profile.ssl_mode {
        SslMode::Disable => cfg.encryption(EncryptionLevel::NotSupported),
        SslMode::Prefer => {
            cfg.encryption(EncryptionLevel::Required);
            cfg.trust_cert();
        }
        _ => {
            cfg.encryption(EncryptionLevel::Required);
            if profile.ssl_accept_invalid_certs || matches!(profile.ssl_mode, SslMode::Require) {
                cfg.trust_cert();
            }
        }
    }

    let tcp = TcpStream::connect(cfg.get_addr())
        .await
        .map_err(|e| AppError::Message(format!("SQL Server TCP connect failed: {}", e)))?;
    tcp.set_nodelay(true).ok();
    let client = Client::connect(cfg, tcp.compat_write())
        .await
        .map_err(map_tds_err)?;
    Ok((client, ssh))
}

pub struct MsSqlConnectionHandle {
    pub profile: ConnectionProfile,
    client: Arc<Mutex<Client<Compat<TcpStream>>>>,
    ssh_tunnel: Option<SshTunnelHandle>,
}

impl MsSqlConnectionHandle {
    pub async fn test_connection(profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        let t0 = Instant::now();
        let (mut client, ssh) = open_tds_client(profile).await?;
        let row = client
            .query("SELECT @@VERSION, DB_NAME(), SUSER_SNAME()", &[])
            .await
            .map_err(map_tds_err)?
            .into_row()
            .await
            .map_err(map_tds_err)?;
        let ssh_used = ssh.is_some();
        if let Some(t) = ssh { t.shutdown().await; }
        let ver = row.as_ref().and_then(|r| r.try_get::<&str, _>(0).ok().flatten()).unwrap_or("SQL Server").lines().next().unwrap_or("SQL Server").to_string();
        let db = row.as_ref().and_then(|r| r.try_get::<&str, _>(1).ok().flatten()).unwrap_or(&profile.database).to_string();
        let usr = row.as_ref().and_then(|r| r.try_get::<&str, _>(2).ok().flatten()).unwrap_or(&profile.username).to_string();
        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: ver,
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used: !matches!(profile.ssl_mode, SslMode::Disable),
            ssh_used,
            database: db,
            current_user: usr,
        })
    }

    pub async fn connect(profile: ConnectionProfile) -> AppResult<(Self, ActiveConnectionInfo)> {
        let t0 = Instant::now();
        let (mut client, ssh) = open_tds_client(&profile).await?;
        let row = client
            .query("SELECT @@VERSION, DB_NAME(), SUSER_SNAME()", &[])
            .await
            .map_err(map_tds_err)?
            .into_row()
            .await
            .map_err(map_tds_err)?;
        let ver = row.as_ref().and_then(|r| r.try_get::<&str, _>(0).ok().flatten()).unwrap_or("SQL Server").lines().next().unwrap_or("SQL Server").to_string();
        let db = row.as_ref().and_then(|r| r.try_get::<&str, _>(1).ok().flatten()).unwrap_or(&profile.database).to_string();
        let usr = row.as_ref().and_then(|r| r.try_get::<&str, _>(2).ok().flatten()).unwrap_or(&profile.username).to_string();
        let info = ActiveConnectionInfo {
            connection_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            driver: profile.driver.clone(),
            database: db,
            server_version: ver,
            current_user: usr,
            ssl_used: !matches!(profile.ssl_mode, SslMode::Disable),
            ssh_used: ssh.is_some(),
            read_only: profile.read_only,
            latency_ms: t0.elapsed().as_millis() as u64,
        };
        Ok((Self { profile, client: Arc::new(Mutex::new(client)), ssh_tunnel: ssh }, info))
    }

    pub async fn shutdown(&self) {
        if let Some(ref t) = self.ssh_tunnel {
            t.shutdown().await;
        }
    }

    pub async fn list_databases(&self) -> AppResult<Vec<DatabaseInfo>> {
        let mut c = self.client.lock().await;
        let rows = c.query("SELECT name FROM sys.databases WHERE state_desc = 'ONLINE' ORDER BY name", &[])
            .await.map_err(map_tds_err)?
            .into_first_result().await.map_err(map_tds_err)?;
        Ok(rows
            .into_iter()
            .map(|r| DatabaseInfo {
                name: r.try_get::<&str, _>(0).ok().flatten().unwrap_or("").into(),
                owner: String::new(),
                encoding: "UTF-8".into(),
                size_bytes: 0,
                size_pretty: "—".into(),
            })
            .collect())
    }

    pub async fn list_schemas(&self) -> AppResult<Vec<SchemaInfo>> {
        let mut c = self.client.lock().await;
        let rows = c
            .query(
                "SELECT s.name, COUNT(DISTINCT t.object_id) AS tc, COUNT(DISTINCT v.object_id) AS vc \
                 FROM sys.schemas s \
                 LEFT JOIN sys.tables t ON t.schema_id = s.schema_id \
                 LEFT JOIN sys.views v ON v.schema_id = s.schema_id \
                 WHERE s.name NOT IN ('guest','INFORMATION_SCHEMA','sys') \
                 GROUP BY s.name ORDER BY s.name",
                &[],
            )
            .await.map_err(map_tds_err)?
            .into_first_result().await.map_err(map_tds_err)?;
        Ok(rows
            .into_iter()
            .map(|r| SchemaInfo {
                name: r.try_get::<&str, _>(0).ok().flatten().unwrap_or("").into(),
                owner: String::new(),
                table_count: r.try_get::<i32, _>(1).ok().flatten().unwrap_or(0) as i64,
                view_count: r.try_get::<i32, _>(2).ok().flatten().unwrap_or(0) as i64,
            })
            .collect())
    }

    pub async fn list_schema_objects(&self, schema: &str) -> AppResult<SchemaObjects> {
        let mut c = self.client.lock().await;
        let tbl_rows = c
            .query(
                format!("SELECT t.name, SUM(p.rows) AS est FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id LEFT JOIN sys.partitions p ON p.object_id = t.object_id AND p.index_id IN (0,1) WHERE s.name = {} GROUP BY t.name ORDER BY t.name", q_lit(schema)),
                &[],
            )
            .await.map_err(map_tds_err)?
            .into_first_result().await.map_err(map_tds_err)?;
        let tables = tbl_rows
            .into_iter()
            .map(|r| {
                let est = r.try_get::<i64, _>(1).ok().flatten().unwrap_or(0);
                TableSummary {
                    schema: schema.into(),
                    name: r.try_get::<&str, _>(0).ok().flatten().unwrap_or("").into(),
                    estimated_rows: est,
                    total_size_pretty: format!("{} rows", est),
                    total_size_bytes: est,
                    comment: None,
                }
            })
            .collect();
        let vw_rows = c
            .query(format!("SELECT v.name FROM sys.views v JOIN sys.schemas s ON s.schema_id = v.schema_id WHERE s.name = {} ORDER BY v.name", q_lit(schema)), &[])
            .await.map_err(map_tds_err)?
            .into_first_result().await.map_err(map_tds_err)?;
        let views = vw_rows
            .into_iter()
            .map(|r| ViewInfo {
                schema: schema.into(),
                name: r.try_get::<&str, _>(0).ok().flatten().unwrap_or("").into(),
                is_materialized: false,
                owner: String::new(),
                comment: None,
            })
            .collect();
        Ok(SchemaObjects { schema: schema.into(), tables, views, materialized_views: vec![], functions: vec![], sequences: vec![], enums: vec![] })
    }

    pub async fn get_table_details(&self, schema: &str, table: &str) -> AppResult<TableDetails> {
        let mut c = self.client.lock().await;
        let rows = c
            .query(
                format!("SELECT c.COLUMN_NAME, c.ORDINAL_POSITION, c.DATA_TYPE, c.IS_NULLABLE, c.COLUMN_DEFAULT FROM INFORMATION_SCHEMA.COLUMNS c WHERE c.TABLE_SCHEMA = {} AND c.TABLE_NAME = {} ORDER BY c.ORDINAL_POSITION", q_lit(schema), q_lit(table)),
                &[],
            )
            .await.map_err(map_tds_err)?
            .into_first_result().await.map_err(map_tds_err)?;
        let columns = rows
            .into_iter()
            .map(|r| {
                let dt = r.try_get::<&str, _>(2).ok().flatten().unwrap_or("").to_string();
                ColumnInfo {
                    name: r.try_get::<&str, _>(0).ok().flatten().unwrap_or("").into(),
                    ordinal_position: r.try_get::<i32, _>(1).ok().flatten().unwrap_or(0),
                    udt_name: dt.clone(),
                    data_type: dt,
                    nullable: r.try_get::<&str, _>(3).ok().flatten() == Some("YES"),
                    default_value: r.try_get::<&str, _>(4).ok().flatten().map(String::from),
                    is_primary_key: false,
                    is_foreign_key: false,
                    is_unique: false,
                    is_identity: false,
                    identity_generation: None,
                    comment: None,
                    fk_target_schema: None,
                    fk_target_table: None,
                    fk_target_column: None,
                }
            })
            .collect();
        Ok(TableDetails {
            schema: schema.into(),
            name: table.into(),
            is_view: false,
            is_materialized: false,
            comment: None,
            columns,
            primary_keys: vec![],
            indexes: vec![],
            foreign_keys: vec![],
            constraints: vec![],
            triggers: vec![],
        })
    }

    pub async fn execute_sql(&self, sql: &str, query_id: &str, session_id: &str, max_rows: usize) -> AppResult<QueryExecutionResult> {
        let t_all = Instant::now();
        let mut c = self.client.lock().await;
        let stmts = split_sql_statements(sql);
        let mut results = Vec::new();
        for (idx, st) in stmts.iter().enumerate() {
            let t0 = Instant::now();
            if self.profile.read_only && is_mutating_statement(&st.sql) {
                results.push(StatementResult {
                    index: idx, sql: st.sql.clone(), start_line: st.start_line,
                    columns: vec![], rows: vec![], affected_rows: None,
                    command_tag: "BLOCKED".into(), execution_ms: 0, is_truncated: false,
                    error: Some(AppError::ReadOnly.to_serialized()),
                });
                break;
            }
            match c.query(&st.sql, &[]).await {
                Ok(stream) => match stream.into_first_result().await {
                    Ok(tds_rows) => {
                        let cols: Vec<ResultColumn> = tds_rows
                            .first()
                            .map(|r| {
                                r.columns()
                                    .iter()
                                    .map(|col| ResultColumn {
                                        name: col.name().to_string(),
                                        type_name: format!("{:?}", col.column_type()),
                                        type_oid: 0,
                                        table_oid: None,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let is_truncated = tds_rows.len() > max_rows;
                        let rows: Vec<Vec<Value>> = tds_rows
                            .into_iter()
                            .take(max_rows)
                            .map(|r| (0..r.len()).map(|i| row_cell_to_json(&r, i)).collect())
                            .collect();
                        results.push(StatementResult {
                            index: idx, sql: st.sql.clone(), start_line: st.start_line,
                            command_tag: if cols.is_empty() { "OK".into() } else { format!("SELECT {}", rows.len()) },
                            columns: cols, rows, affected_rows: None,
                            execution_ms: t0.elapsed().as_millis() as u64,
                            is_truncated, error: None,
                        });
                    }
                    Err(e) => {
                        results.push(StatementResult {
                            index: idx, sql: st.sql.clone(), start_line: st.start_line,
                            columns: vec![], rows: vec![], affected_rows: None,
                            command_tag: "ERROR".into(), execution_ms: t0.elapsed().as_millis() as u64,
                            is_truncated: false, error: Some(map_tds_err(e).to_serialized()),
                        });
                        break;
                    }
                },
                Err(e) => {
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        columns: vec![], rows: vec![], affected_rows: None,
                        command_tag: "ERROR".into(), execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated: false, error: Some(map_tds_err(e).to_serialized()),
                    });
                    break;
                }
            }
        }
        Ok(QueryExecutionResult {
            query_id: query_id.into(),
            session_id: session_id.into(),
            statements: results,
            total_ms: t_all.elapsed().as_millis() as u64,
            in_transaction: false,
            tx_status: "idle".into(),
        })
    }

    pub async fn fetch_table_data(&self, req: &TableDataRequest) -> AppResult<TableDataResponse> {
        let t0 = Instant::now();
        let det = self.get_table_details(&req.schema, &req.table).await?;
        let qt = format!("{}.{}", q_ident(&req.schema), q_ident(&req.table));
        let limit = req.limit.clamp(1, 5000);
        let offset = req.offset.max(0);
        let sql = format!("SELECT * FROM {} ORDER BY (SELECT NULL) OFFSET {} ROWS FETCH NEXT {} ROWS ONLY", qt, offset, limit);
        let res = self.execute_sql(&sql, "tbl", "tbl", limit as usize).await?;
        let st = &res.statements[0];
        if let Some(ref e) = st.error { return Err(AppError::Message(e.message.clone())); }
        let ctids = vec![None; st.rows.len()];
        Ok(TableDataResponse {
            schema: req.schema.clone(),
            table: req.table.clone(),
            columns: det.columns,
            primary_keys: det.primary_keys,
            rows: st.rows.clone(),
            ctids,
            total_count: st.rows.len() as i64,
            limit,
            offset,
            execution_ms: t0.elapsed().as_millis() as u64,
            executed_sql: sql,
            is_editable: false,
        })
    }

    pub async fn get_erd_graph(&self, schema: &str) -> AppResult<ErdGraph> {
        let objs = self.list_schema_objects(schema).await?;
        Ok(ErdGraph {
            schema: schema.into(),
            nodes: objs
                .tables
                .into_iter()
                .map(|t| crate::models::ErdNode {
                    id: format!("{}.{}", schema, t.name),
                    schema: schema.into(),
                    table: t.name,
                    estimated_rows: t.estimated_rows,
                    columns: vec![],
                })
                .collect(),
            edges: vec![],
        })
    }

    pub async fn get_autocomplete_catalog(&self) -> AppResult<AutocompleteCatalog> {
        let schemas = self.list_schemas().await?;
        Ok(AutocompleteCatalog {
            schemas: schemas.into_iter().map(|s| s.name).collect(),
            tables: vec![],
            functions: vec!["COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "ISNULL", "GETDATE", "CAST", "CONVERT"]
                .into_iter()
                .map(String::from)
                .collect(),
        })
    }

    pub async fn fetch_rows_for_export(&self, sql: &str, max_rows: usize) -> AppResult<(Vec<String>, Vec<Vec<Value>>)> {
        let res = self.execute_sql(sql, "exp", "exp", max_rows).await?;
        let st = &res.statements[0];
        if let Some(ref e) = st.error { return Err(AppError::Message(e.message.clone())); }
        Ok((st.columns.iter().map(|c| c.name.clone()).collect(), st.rows.clone()))
    }
}
