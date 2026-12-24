use crate::data_io::read_import_file;
use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, AutocompleteColumn, AutocompleteTable,
    BatchMutationResult, ColumnInfo, ConnectionProfile, ConstraintInfo, DatabaseInfo, ErdColumn,
    ErdEdge, ErdGraph, ErdNode, ExplainResult, ForeignKeyInfo, ImportConfig, ImportResult,
    IndexInfo, QueryExecutionResult, ResultColumn, RowMutation, SchemaInfo, SchemaObjects,
    SeedDemoResult, StatementResult, TableDataRequest, TableDataResponse, TableDesignerSpec,
    TableDetails, TableStats, TableSummary, TestConnectionResult, TriggerInfo, ViewInfo,
};
use crate::sql_splitter::{is_mutating_statement, split_sql_statements};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

fn q_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn q_lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn val_ref_to_json(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => {
            if i.abs() > 9_007_199_254_740_991 {
                Value::String(i.to_string())
            } else {
                json!(i)
            }
        }
        ValueRef::Real(f) => {
            if f.is_finite() {
                json!(f)
            } else {
                Value::String(f.to_string())
            }
        }
        ValueRef::Text(b) => Value::String(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Blob(b) => Value::String(format!("\\x{}", hex::encode(b))),
    }
}

fn json_to_sql_lit(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            if let Some(hex_str) = s.strip_prefix("\\x") {
                if !hex_str.is_empty() && hex_str.len() % 2 == 0 && hex_str.chars().all(|c| c.is_ascii_hexdigit()) {
                    return format!("X'{}'", hex_str);
                }
            }
            q_lit(s)
        }
        other => q_lit(&serde_json::to_string(other).unwrap_or_default()),
    }
}

fn open_sqlite_conn(profile: &ConnectionProfile) -> AppResult<Connection> {
    let path_str = if !profile.file_path.trim().is_empty() {
        profile.file_path.trim()
    } else if !profile.database.trim().is_empty() {
        profile.database.trim()
    } else {
        ":memory:"
    };

    let conn = if path_str == ":memory:" {
        Connection::open_in_memory()
    } else {
        let p = Path::new(path_str);
        if !profile.read_only {
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            Connection::open(p)
        } else {
            Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
        }
    }
    .map_err(|e| AppError::Message(format!("SQLite open error: {}", e)))?;

    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;");
    Ok(conn)
}

fn map_sqlite_err(e: rusqlite::Error) -> AppError {
    AppError::Message(format!("SQLite error: {}", e))
}

#[derive(Clone)]
pub struct SqliteConnectionHandle {
    pub profile: ConnectionProfile,
    conn: Arc<StdMutex<Connection>>,
    interrupt_handle: Arc<rusqlite::InterruptHandle>,
}

impl SqliteConnectionHandle {
    pub async fn test_connection(profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        let p = profile.clone();
        let t0 = Instant::now();
        let (ver, db_label) = tokio::task::spawn_blocking(move || -> AppResult<(String, String)> {
            let conn = open_sqlite_conn(&p)?;
            let ver: String = conn
                .query_row("SELECT sqlite_version()", [], |r| r.get(0))
                .map_err(map_sqlite_err)?;
            let db_label = if p.file_path.trim().is_empty() {
                if p.database.trim().is_empty() { ":memory:".into() } else { p.database.clone() }
            } else {
                p.file_path.clone()
            };
            Ok((format!("SQLite {}", ver), db_label))
        })
        .await
        .map_err(|e| AppError::Message(e.to_string()))??;

        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: ver,
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used: false,
            ssh_used: false,
            database: db_label,
            current_user: "local".into(),
        })
    }

    pub async fn connect(profile: ConnectionProfile) -> AppResult<(Self, ActiveConnectionInfo)> {
        let p = profile.clone();
        let t0 = Instant::now();
        let (conn, ver) = tokio::task::spawn_blocking(move || -> AppResult<(Connection, String)> {
            let conn = open_sqlite_conn(&p)?;
            let ver: String = conn
                .query_row("SELECT sqlite_version()", [], |r| r.get(0))
                .map_err(map_sqlite_err)?;
            Ok((conn, format!("SQLite {}", ver)))
        })
        .await
        .map_err(|e| AppError::Message(e.to_string()))??;

        let interrupt_handle = Arc::new(conn.get_interrupt_handle());
        let info = ActiveConnectionInfo {
            connection_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            driver: profile.driver.clone(),
            database: "main".into(),
            server_version: ver,
            current_user: "local".into(),
            ssl_used: false,
            ssh_used: false,
            read_only: profile.read_only,
            latency_ms: t0.elapsed().as_millis() as u64,
        };
        Ok((
            Self {
                profile,
                conn: Arc::new(StdMutex::new(conn)),
                interrupt_handle,
            },
            info,
        ))
    }

    pub fn interrupt(&self) {
        self.interrupt_handle.interrupt();
    }

    fn with_conn<T, F>(&self, f: F) -> impl std::future::Future<Output = AppResult<T>> + Send + 'static
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> AppResult<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        async move {
            tokio::task::spawn_blocking(move || {
                let guard = conn
                    .lock()
                    .map_err(|_| AppError::Message("SQLite mutex poisoned".into()))?;
                f(&guard)
            })
            .await
            .map_err(|e| AppError::Message(e.to_string()))?
        }
    }

    pub async fn list_databases(&self) -> AppResult<Vec<DatabaseInfo>> {
        let file_path = self.profile.file_path.clone();
        self.with_conn(move |conn| {
            let mut stmt = conn
                .prepare("PRAGMA database_list")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([], |r| {
                    let name: String = r.get(1)?;
                    let path: String = r.get(2)?;
                    Ok((name, path))
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for item in rows {
                let (name, path) = item.map_err(map_sqlite_err)?;
                let sz = if !path.is_empty() {
                    fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0)
                } else if !file_path.is_empty() && file_path != ":memory:" {
                    fs::metadata(&file_path).map(|m| m.len() as i64).unwrap_or(0)
                } else {
                    0
                };
                out.push(DatabaseInfo {
                    name,
                    owner: "local".into(),
                    encoding: "UTF-8".into(),
                    size_bytes: sz,
                    size_pretty: fmt_bytes(sz),
                });
            }
            Ok(out)
        })
        .await
    }

    pub async fn list_schemas(&self) -> AppResult<Vec<SchemaInfo>> {
        self.with_conn(|conn| {
            let table_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let view_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='view'", [], |r| r.get(0))
                .unwrap_or(0);
            Ok(vec![SchemaInfo {
                name: "main".into(),
                owner: "local".into(),
                table_count,
                view_count,
            }])
        })
        .await
    }

    pub async fn list_schema_objects(&self, schema: &str) -> AppResult<SchemaObjects> {
        let sch = schema.to_string();
        self.with_conn(move |conn| {
            let mut tbl_stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
                .map_err(map_sqlite_err)?;
            let tbl_names: Vec<String> = tbl_stmt
                .query_map([], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .filter_map(|r| r.ok())
                .collect();
            let mut tables = Vec::with_capacity(tbl_names.len());
            for name in tbl_names {
                let est: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM {}", q_ident(&name)), [], |r| r.get(0))
                    .unwrap_or(0);
                tables.push(TableSummary {
                    schema: sch.clone(),
                    name,
                    estimated_rows: est,
                    total_size_pretty: format!("{} rows", est),
                    total_size_bytes: est,
                    comment: None,
                });
            }

            let mut vw_stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type='view' ORDER BY name")
                .map_err(map_sqlite_err)?;
            let views: Vec<ViewInfo> = vw_stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?
                .filter_map(|r| r.ok())
                .map(|name| ViewInfo {
                    schema: sch.clone(),
                    name,
                    is_materialized: false,
                    owner: "local".into(),
                    comment: None,
                })
                .collect();

            Ok(SchemaObjects {
                schema: sch,
                tables,
                views,
                materialized_views: vec![],
                functions: vec![],
                sequences: vec![],
                enums: vec![],
            })
        })
        .await
    }

    pub async fn get_table_details(&self, schema: &str, table: &str) -> AppResult<TableDetails> {
        let sch = schema.to_string();
        let tbl = table.to_string();
        self.with_conn(move |conn| table_details_sync(conn, &sch, &tbl)).await
    }

    pub async fn get_object_ddl(&self, _object_type: &str, _schema: &str, name: &str) -> AppResult<String> {
        let tbl = name.to_string();
        self.with_conn(move |conn| {
            let mut parts: Vec<String> = Vec::new();
            let mut stmt = conn
                .prepare("SELECT sql FROM sqlite_master WHERE tbl_name = ?1 AND sql IS NOT NULL ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 0 WHEN 'index' THEN 1 ELSE 2 END")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([&tbl], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?;
            for r in rows {
                if let Ok(sql) = r {
                    parts.push(format!("{};", sql.trim_end_matches(';')));
                }
            }
            if parts.is_empty() {
                Err(AppError::Message(format!("Object {} not found", tbl)))
            } else {
                Ok(parts.join("\n\n"))
            }
        })
        .await
    }

    pub async fn get_table_stats(&self, schema: &str, table: &str) -> AppResult<TableStats> {
        let sch = schema.to_string();
        let tbl = table.to_string();
        let file_path = self.profile.file_path.clone();
        self.with_conn(move |conn| {
            let row_count: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {}", q_ident(&tbl)), [], |r| r.get(0))
                .unwrap_or(0);
            let db_bytes = if !file_path.is_empty() && file_path != ":memory:" {
                fs::metadata(&file_path).map(|m| m.len() as i64).unwrap_or(0)
            } else {
                0
            };
            Ok(TableStats {
                schema: sch,
                name: tbl,
                total_size_bytes: db_bytes,
                total_size_pretty: fmt_bytes(db_bytes),
                table_size_bytes: db_bytes,
                table_size_pretty: fmt_bytes(db_bytes),
                indexes_size_bytes: 0,
                indexes_size_pretty: "—".into(),
                toast_size_bytes: 0,
                toast_size_pretty: "0 B".into(),
                live_tuples: row_count,
                dead_tuples: 0,
                seq_scan: 0,
                idx_scan: 0,
                n_tup_ins: row_count,
                n_tup_upd: 0,
                n_tup_del: 0,
                last_vacuum: None,
                last_autovacuum: None,
                last_analyze: None,
                last_autoanalyze: None,
            })
        })
        .await
    }

    pub async fn get_erd_graph(&self, schema: &str) -> AppResult<ErdGraph> {
        let sch = schema.to_string();
        self.with_conn(move |conn| {
            let mut stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
                .map_err(map_sqlite_err)?;
            let names: Vec<String> = stmt
                .query_map([], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .filter_map(|r| r.ok())
                .collect();
            let mut nodes = Vec::new();
            let mut edges = Vec::new();
            for name in &names {
                let det = table_details_sync(conn, &sch, name)?;
                let est: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM {}", q_ident(name)), [], |r| r.get(0))
                    .unwrap_or(0);
                nodes.push(ErdNode {
                    id: format!("{}.{}", sch, name),
                    schema: sch.clone(),
                    table: name.clone(),
                    estimated_rows: est,
                    columns: det
                        .columns
                        .into_iter()
                        .map(|c| ErdColumn {
                            name: c.name,
                            data_type: c.data_type,
                            nullable: c.nullable,
                            is_primary_key: c.is_primary_key,
                            is_foreign_key: c.is_foreign_key,
                        })
                        .collect(),
                });
                for (fi, fk) in det.foreign_keys.into_iter().enumerate() {
                    if let (Some(sc), Some(tc)) = (fk.source_columns.first(), fk.target_columns.first()) {
                        edges.push(ErdEdge {
                            id: format!("{}_{}_{}_{}", name, fk.target_table, sc, fi),
                            name: fk.name,
                            source: format!("{}.{}", sch, name),
                            target: format!("{}.{}", sch, fk.target_table),
                            source_column: sc.clone(),
                            target_column: tc.clone(),
                            on_delete: fk.on_delete,
                            on_update: fk.on_update,
                        });
                    }
                }
            }
            Ok(ErdGraph { schema: sch, nodes, edges })
        })
        .await
    }

    pub async fn get_autocomplete_catalog(&self) -> AppResult<AutocompleteCatalog> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT name, type FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name")
                .map_err(map_sqlite_err)?;
            let objs: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(map_sqlite_err)?
                .filter_map(|r| r.ok())
                .collect();
            let mut tables = Vec::new();
            for (name, kind) in objs {
                if let Ok(det) = table_details_sync(conn, "main", &name) {
                    tables.push(AutocompleteTable {
                        schema: "main".into(),
                        name,
                        kind,
                        columns: det
                            .columns
                            .into_iter()
                            .map(|c| AutocompleteColumn {
                                name: c.name,
                                data_type: c.data_type,
                                is_primary_key: c.is_primary_key,
                            })
                            .collect(),
                    });
                }
            }
            let functions = vec![
                "count", "sum", "avg", "min", "max", "coalesce", "ifnull", "nullif",
                "length", "lower", "upper", "substr", "trim", "replace", "round", "abs",
                "date", "time", "datetime", "strftime", "json_extract", "json_object",
                "group_concat", "typeof", "last_insert_rowid",
            ]
            .into_iter()
            .map(String::from)
            .collect();
            Ok(AutocompleteCatalog {
                schemas: vec!["main".into()],
                tables,
                functions,
            })
        })
        .await
    }

    pub async fn execute_sql(
        &self,
        sql: &str,
        query_id: &str,
        session_id: &str,
        max_rows: usize,
    ) -> AppResult<QueryExecutionResult> {
        let sql_owned = sql.to_string();
        let qid = query_id.to_string();
        let sid = session_id.to_string();
        let read_only = self.profile.read_only;

        self.with_conn(move |conn| {
            let t_all = Instant::now();
            let stmts = split_sql_statements(&sql_owned);
            let mut results = Vec::with_capacity(stmts.len());

            for (idx, st) in stmts.iter().enumerate() {
                let t0 = Instant::now();
                if read_only && is_mutating_statement(&st.sql) {
                    results.push(StatementResult {
                        index: idx,
                        sql: st.sql.clone(),
                        start_line: st.start_line,
                        columns: vec![],
                        rows: vec![],
                        affected_rows: None,
                        command_tag: "BLOCKED".into(),
                        execution_ms: 0,
                        is_truncated: false,
                        error: Some(AppError::ReadOnly.to_serialized()),
                    });
                    break;
                }

                let res = (|| -> AppResult<StatementResult> {
                    let mut prep = conn.prepare(&st.sql).map_err(map_sqlite_err)?;
                    let col_count = prep.column_count();
                    if col_count > 0 {
                        let columns: Vec<ResultColumn> = (0..col_count)
                            .map(|ci| {
                                let name = prep.column_name(ci).unwrap_or("col").to_string();
                                ResultColumn {
                                    name,
                                    type_name: "ANY".into(),
                                    type_oid: 0,
                                    table_oid: None,
                                }
                            })
                            .collect();
                        let mut rows_out = Vec::new();
                        let mut is_truncated = false;
                        let mut qrows = prep.query([]).map_err(map_sqlite_err)?;
                        while let Some(r) = qrows.next().map_err(map_sqlite_err)? {
                            if rows_out.len() < max_rows {
                                let mut vals = Vec::with_capacity(col_count);
                                for ci in 0..col_count {
                                    vals.push(val_ref_to_json(r.get_ref(ci).unwrap_or(ValueRef::Null)));
                                }
                                rows_out.push(vals);
                            } else {
                                is_truncated = true;
                                break;
                            }
                        }
                        Ok(StatementResult {
                            index: idx,
                            sql: st.sql.clone(),
                            start_line: st.start_line,
                            command_tag: format!("SELECT {}", rows_out.len()),
                            columns,
                            rows: rows_out,
                            affected_rows: None,
                            execution_ms: t0.elapsed().as_millis() as u64,
                            is_truncated,
                            error: None,
                        })
                    } else {
                        let affected = prep.execute([]).map_err(map_sqlite_err)? as u64;
                        Ok(StatementResult {
                            index: idx,
                            sql: st.sql.clone(),
                            start_line: st.start_line,
                            columns: vec![],
                            rows: vec![],
                            affected_rows: Some(affected),
                            command_tag: format!("OK ({} rows)", affected),
                            execution_ms: t0.elapsed().as_millis() as u64,
                            is_truncated: false,
                            error: None,
                        })
                    }
                })();

                match res {
                    Ok(sr) => results.push(sr),
                    Err(e) => {
                        results.push(StatementResult {
                            index: idx,
                            sql: st.sql.clone(),
                            start_line: st.start_line,
                            columns: vec![],
                            rows: vec![],
                            affected_rows: None,
                            command_tag: "ERROR".into(),
                            execution_ms: t0.elapsed().as_millis() as u64,
                            is_truncated: false,
                            error: Some(e.to_serialized()),
                        });
                        break;
                    }
                }
            }

            let in_tx = !conn.is_autocommit();
            Ok(QueryExecutionResult {
                query_id: qid,
                session_id: sid,
                statements: results,
                total_ms: t_all.elapsed().as_millis() as u64,
                in_transaction: in_tx,
                tx_status: if in_tx { "in_tx".into() } else { "idle".into() },
            })
        })
        .await
    }

    pub async fn explain_query(&self, sql: &str) -> AppResult<ExplainResult> {
        let trimmed = sql.trim().trim_end_matches(';').to_string();
        self.with_conn(move |conn| {
            let t0 = Instant::now();
            let explain_sql = format!("EXPLAIN QUERY PLAN {}", trimmed);
            let mut stmt = conn.prepare(&explain_sql).map_err(map_sqlite_err)?;
            let mut rows = stmt.query([]).map_err(map_sqlite_err)?;
            let mut children = Vec::new();
            while let Some(r) = rows.next().map_err(map_sqlite_err)? {
                let detail: String = r.get(3).unwrap_or_default();
                children.push(json!({
                    "Node Type": detail,
                    "Startup Cost": 0,
                    "Total Cost": 1,
                    "Plan Rows": 1
                }));
            }
            let plan = json!([{
                "Plan": {
                    "Node Type": "SQLite Query Plan",
                    "Startup Cost": 0,
                    "Total Cost": children.len(),
                    "Plan Rows": children.len(),
                    "Plans": children
                }
            }]);
            Ok(ExplainResult {
                plan_json: plan,
                execution_ms: t0.elapsed().as_millis() as u64,
                analyzed: false,
                raw_sql: explain_sql,
            })
        })
        .await
    }

    pub async fn fetch_table_data(&self, req: &TableDataRequest) -> AppResult<TableDataResponse> {
        let req = req.clone();
        self.with_conn(move |conn| {
            let t0 = Instant::now();
            let det = table_details_sync(conn, &req.schema, &req.table)?;
            let is_editable = !det.is_view;
            let col_set: HashSet<&str> = det.columns.iter().map(|c| c.name.as_str()).collect();

            let mut where_parts = Vec::new();
            let mut params: Vec<String> = Vec::new();
            for f in &req.filters {
                if !col_set.contains(f.column.as_str()) {
                    continue;
                }
                let cq = q_ident(&f.column);
                let op = f.operator.trim().to_ascii_uppercase();
                match op.as_str() {
                    "IS NULL" => where_parts.push(format!("{} IS NULL", cq)),
                    "IS NOT NULL" => where_parts.push(format!("{} IS NOT NULL", cq)),
                    "ILIKE" | "LIKE" => {
                        params.push(f.value.clone());
                        where_parts.push(format!("{} LIKE ?{}", cq, params.len()));
                    }
                    "NOT ILIKE" | "NOT LIKE" => {
                        params.push(f.value.clone());
                        where_parts.push(format!("{} NOT LIKE ?{}", cq, params.len()));
                    }
                    "=" | "!=" | "<>" | "<" | "<=" | ">" | ">=" => {
                        params.push(f.value.clone());
                        where_parts.push(format!("{} {} ?{}", cq, op, params.len()));
                    }
                    "IN" => {
                        let items: Vec<&str> = f.value.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                        if !items.is_empty() {
                            let mut ph = Vec::new();
                            for it in items {
                                params.push(it.to_string());
                                ph.push(format!("?{}", params.len()));
                            }
                            where_parts.push(format!("{} IN ({})", cq, ph.join(", ")));
                        }
                    }
                    _ => {}
                }
            }
            let logic = if req.filter_logic.eq_ignore_ascii_case("OR") { " OR " } else { " AND " };
            let where_sql = if where_parts.is_empty() { String::new() } else { format!(" WHERE {}", where_parts.join(logic)) };

            let mut order_parts = Vec::new();
            for s in &req.sort_by {
                if col_set.contains(s.column.as_str()) {
                    let dir = if s.direction.eq_ignore_ascii_case("DESC") { "DESC" } else { "ASC" };
                    order_parts.push(format!("{} {}", q_ident(&s.column), dir));
                }
            }
            let order_sql = if order_parts.is_empty() { String::new() } else { format!(" ORDER BY {}", order_parts.join(", ")) };
            let qt = q_ident(&req.table);

            let count_sql = format!("SELECT COUNT(*) FROM {}{}", qt, where_sql);
            let total_count: i64 = conn
                .query_row(&count_sql, rusqlite::params_from_iter(params.iter()), |r| r.get(0))
                .map_err(map_sqlite_err)?;

            let limit = req.limit.clamp(1, 5000);
            let offset = req.offset.max(0);
            let col_list = det.columns.iter().map(|c| q_ident(&c.name)).collect::<Vec<_>>().join(", ");
            let data_sql = if is_editable && det.primary_keys.is_empty() {
                format!("SELECT rowid AS __dbvis_rowid, {} FROM {}{}{} LIMIT {} OFFSET {}", col_list, qt, where_sql, order_sql, limit, offset)
            } else {
                format!("SELECT {} FROM {}{}{} LIMIT {} OFFSET {}", col_list, qt, where_sql, order_sql, limit, offset)
            };

            let has_rowid = is_editable && det.primary_keys.is_empty();
            let mut stmt = conn.prepare(&data_sql).map_err(map_sqlite_err)?;
            let mut qrows = stmt
                .query(rusqlite::params_from_iter(params.iter()))
                .map_err(map_sqlite_err)?;
            let mut rows = Vec::new();
            let mut ctids = Vec::new();
            while let Some(r) = qrows.next().map_err(map_sqlite_err)? {
                let off = if has_rowid {
                    let rid: Option<i64> = r.get(0).ok();
                    ctids.push(rid.map(|x| x.to_string()));
                    1
                } else {
                    ctids.push(None);
                    0
                };
                let mut vals = Vec::with_capacity(det.columns.len());
                for ci in 0..det.columns.len() {
                    vals.push(val_ref_to_json(r.get_ref(ci + off).unwrap_or(ValueRef::Null)));
                }
                rows.push(vals);
            }

            Ok(TableDataResponse {
                schema: req.schema,
                table: req.table,
                columns: det.columns,
                primary_keys: det.primary_keys,
                rows,
                ctids,
                total_count,
                limit,
                offset,
                execution_ms: t0.elapsed().as_millis() as u64,
                executed_sql: data_sql,
                is_editable,
            })
        })
        .await
    }

    pub async fn build_mutation_sql(
        &self,
        schema: &str,
        table: &str,
        mutations: Vec<RowMutation>,
    ) -> AppResult<Vec<(String, &'static str)>> {
        let sch = schema.to_string();
        let tbl = table.to_string();
        self.with_conn(move |conn| {
            let det = table_details_sync(conn, &sch, &tbl)?;
            let qt = q_ident(&tbl);
            let mut out = Vec::new();
            for m in &mutations {
                match m {
                    RowMutation::Insert { values } => {
                        if values.is_empty() {
                            out.push((format!("INSERT INTO {} DEFAULT VALUES", qt), "insert"));
                        } else {
                            let cols: Vec<String> = values.keys().map(|k| q_ident(k)).collect();
                            let vals: Vec<String> = values.values().map(json_to_sql_lit).collect();
                            out.push((
                                format!("INSERT INTO {} ({}) VALUES ({})", qt, cols.join(", "), vals.join(", ")),
                                "insert",
                            ));
                        }
                    }
                    RowMutation::Update { key_values, ctid, changes } => {
                        if changes.is_empty() {
                            continue;
                        }
                        let sets: Vec<String> = changes
                            .iter()
                            .map(|(k, v)| format!("{} = {}", q_ident(k), json_to_sql_lit(v)))
                            .collect();
                        let wh = sqlite_where(&det.primary_keys, key_values, ctid.as_deref())?;
                        out.push((format!("UPDATE {} SET {} WHERE {}", qt, sets.join(", "), wh), "update"));
                    }
                    RowMutation::Delete { key_values, ctid } => {
                        let wh = sqlite_where(&det.primary_keys, key_values, ctid.as_deref())?;
                        out.push((format!("DELETE FROM {} WHERE {}", qt, wh), "delete"));
                    }
                }
            }
            Ok(out)
        })
        .await
    }

    pub async fn apply_table_mutations(
        &self,
        schema: &str,
        table: &str,
        mutations: Vec<RowMutation>,
    ) -> AppResult<BatchMutationResult> {
        if self.profile.read_only {
            return Err(AppError::ReadOnly);
        }
        let stmts = self.build_mutation_sql(schema, table, mutations).await?;
        self.with_conn(move |conn| {
            let t0 = Instant::now();
            if stmts.is_empty() {
                return Ok(BatchMutationResult {
                    executed_sql: vec![],
                    affected_rows: 0,
                    inserted: 0,
                    updated: 0,
                    deleted: 0,
                    execution_ms: 0,
                });
            }
            conn.execute_batch("BEGIN").map_err(map_sqlite_err)?;
            let mut executed = Vec::new();
            let (mut affected, mut inserted, mut updated, mut deleted) = (0u64, 0u64, 0u64, 0u64);
            for (sql, kind) in stmts {
                match conn.execute(&sql, []) {
                    Ok(n) => {
                        let n = n as u64;
                        affected += n;
                        match kind {
                            "insert" => inserted += n,
                            "update" => updated += n,
                            "delete" => deleted += n,
                            _ => {}
                        }
                        executed.push(format!("{};", sql));
                    }
                    Err(e) => {
                        let _ = conn.execute_batch("ROLLBACK");
                        return Err(map_sqlite_err(e));
                    }
                }
            }
            conn.execute_batch("COMMIT").map_err(map_sqlite_err)?;
            Ok(BatchMutationResult {
                executed_sql: executed,
                affected_rows: affected,
                inserted,
                updated,
                deleted,
                execution_ms: t0.elapsed().as_millis() as u64,
            })
        })
        .await
    }

    pub fn generate_create_table_ddl(spec: &TableDesignerSpec) -> AppResult<String> {
        let mut lines = Vec::new();
        for c in &spec.columns {
            let mut s = format!("    {} {}", q_ident(&c.name), c.data_type);
            if c.is_primary_key && c.is_identity {
                s = format!("    {} INTEGER PRIMARY KEY AUTOINCREMENT", q_ident(&c.name));
            } else {
                if !c.nullable || c.is_primary_key {
                    s.push_str(" NOT NULL");
                }
                if c.is_unique && !c.is_primary_key {
                    s.push_str(" UNIQUE");
                }
                if let Some(ref d) = c.default_value {
                    if !d.trim().is_empty() {
                        s.push_str(&format!(" DEFAULT {}", d.trim()));
                    }
                }
            }
            lines.push(s);
        }
        let has_auto_pk = spec.columns.iter().any(|c| c.is_primary_key && c.is_identity);
        if !has_auto_pk {
            let pks: Vec<String> = spec.columns.iter().filter(|c| c.is_primary_key).map(|c| q_ident(&c.name)).collect();
            if !pks.is_empty() {
                lines.push(format!("    PRIMARY KEY ({})", pks.join(", ")));
            }
        }
        for fk in &spec.foreign_keys {
            if fk.source_columns.is_empty() || fk.target_columns.is_empty() { continue; }
            lines.push(format!(
                "    FOREIGN KEY ({}) REFERENCES {} ({}) ON DELETE {}",
                fk.source_columns.iter().map(|c| q_ident(c)).collect::<Vec<_>>().join(", "),
                q_ident(&fk.target_table),
                fk.target_columns.iter().map(|c| q_ident(c)).collect::<Vec<_>>().join(", "),
                fk.on_delete
            ));
        }
        for chk in &spec.checks {
            if !chk.expression.trim().is_empty() {
                lines.push(format!("    CHECK ({})", chk.expression.trim()));
            }
        }
        let mut ddl = format!("CREATE TABLE {} (\n{}\n);\n", q_ident(&spec.table), lines.join(",\n"));
        for idx in &spec.indexes {
            if idx.columns.is_empty() { continue; }
            let uq = if idx.is_unique { "UNIQUE " } else { "" };
            ddl.push_str(&format!(
                "CREATE {}INDEX {} ON {} ({});\n",
                uq,
                q_ident(&idx.name),
                q_ident(&spec.table),
                idx.columns.iter().map(|c| q_ident(c)).collect::<Vec<_>>().join(", ")
            ));
        }
        Ok(ddl)
    }

    pub async fn execute_ddl(&self, ddl: &str) -> AppResult<()> {
        if self.profile.read_only {
            return Err(AppError::ReadOnly);
        }
        let s = ddl.to_string();
        self.with_conn(move |conn| {
            conn.execute_batch(&s).map_err(map_sqlite_err)?;
            Ok(())
        })
        .await
    }

    pub async fn drop_object(&self, object_type: &str, name: &str) -> AppResult<()> {
        let sql = match object_type {
            "view" => format!("DROP VIEW IF EXISTS {}", q_ident(name)),
            _ => format!("DROP TABLE IF EXISTS {}", q_ident(name)),
        };
        self.execute_ddl(&sql).await
    }

    pub async fn truncate_table(&self, table: &str) -> AppResult<()> {
        self.execute_ddl(&format!("DELETE FROM {};", q_ident(table))).await
    }

    pub async fn vacuum_analyze(&self) -> AppResult<()> {
        self.execute_ddl("VACUUM; ANALYZE;").await
    }

    pub async fn fetch_rows_for_export(
        &self,
        sql: &str,
        max_rows: usize,
    ) -> AppResult<(Vec<String>, Vec<Vec<Value>>)> {
        let s = sql.to_string();
        self.with_conn(move |conn| {
            let mut stmt = conn.prepare(&s).map_err(map_sqlite_err)?;
            let cc = stmt.column_count();
            let cols: Vec<String> = (0..cc)
                .map(|i| stmt.column_name(i).unwrap_or("col").to_string())
                .collect();
            let mut qrows = stmt.query([]).map_err(map_sqlite_err)?;
            let mut rows = Vec::new();
            while let Some(r) = qrows.next().map_err(map_sqlite_err)? {
                if rows.len() >= max_rows { break; }
                let mut vals = Vec::with_capacity(cc);
                for i in 0..cc {
                    vals.push(val_ref_to_json(r.get_ref(i).unwrap_or(ValueRef::Null)));
                }
                rows.push(vals);
            }
            Ok((cols, rows))
        })
        .await
    }

    pub async fn execute_import(&self, cfg: &ImportConfig) -> AppResult<ImportResult> {
        if self.profile.read_only {
            return Err(AppError::ReadOnly);
        }
        let cfg = cfg.clone();
        self.with_conn(move |conn| {
            let t0 = Instant::now();
            let (_hdr, rows) = read_import_file(&cfg.file_path, &cfg.format, cfg.has_header, &cfg.csv_delimiter)?;
            let active: Vec<_> = cfg.mappings.iter().filter(|m| !m.skip).collect();
            if active.is_empty() {
                return Err(AppError::Message("No columns mapped for import.".into()));
            }
            conn.execute_batch("BEGIN").map_err(map_sqlite_err)?;
            let qt = q_ident(&cfg.table);
            let mut created = false;
            if cfg.create_table {
                let cols_def = active
                    .iter()
                    .map(|m| format!("{} {}", q_ident(&m.target_column), sqlite_type_affinity(&m.data_type)))
                    .collect::<Vec<_>>()
                    .join(", ");
                if let Err(e) = conn.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {} ({})", qt, cols_def)) {
                    let _ = conn.execute_batch("ROLLBACK");
                    return Err(map_sqlite_err(e));
                }
                created = true;
            }
            let col_list = active.iter().map(|m| q_ident(&m.target_column)).collect::<Vec<_>>().join(", ");
            let mut inserted = 0usize;
            for chunk in rows.chunks(cfg.batch_size.clamp(1, 200)) {
                let mut val_groups = Vec::new();
                for r in chunk {
                    let vs = active
                        .iter()
                        .map(|m| {
                            let raw = r.get(m.source_index).map(|s| s.as_str()).unwrap_or("");
                            if raw.is_empty() || raw.eq_ignore_ascii_case("null") {
                                "NULL".into()
                            } else {
                                q_lit(raw)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    val_groups.push(format!("({})", vs));
                }
                let sql = format!("INSERT INTO {} ({}) VALUES {}", qt, col_list, val_groups.join(", "));
                match conn.execute(&sql, []) {
                    Ok(n) => inserted += n,
                    Err(e) => {
                        let _ = conn.execute_batch("ROLLBACK");
                        return Ok(ImportResult {
                            rows_inserted: 0,
                            rows_failed: chunk.len(),
                            created_table: false,
                            errors: vec![e.to_string()],
                            duration_ms: t0.elapsed().as_millis() as u64,
                        });
                    }
                }
            }
            conn.execute_batch("COMMIT").map_err(map_sqlite_err)?;
            Ok(ImportResult {
                rows_inserted: inserted,
                rows_failed: 0,
                created_table: created,
                errors: vec![],
                duration_ms: t0.elapsed().as_millis() as u64,
            })
        })
        .await
    }

    pub async fn seed_demo_schema(&self) -> AppResult<SeedDemoResult> {
        if self.profile.read_only {
            return Err(AppError::ReadOnly);
        }
        self.with_conn(|conn| {
            let t0 = Instant::now();
            let ddl = r#"
                DROP VIEW IF EXISTS v_order_summary;
                DROP TABLE IF EXISTS reviews;
                DROP TABLE IF EXISTS order_items;
                DROP TABLE IF EXISTS orders;
                DROP TABLE IF EXISTS products;
                DROP TABLE IF EXISTS categories;
                DROP TABLE IF EXISTS customers;

                CREATE TABLE customers (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    email TEXT NOT NULL UNIQUE,
                    full_name TEXT NOT NULL,
                    country TEXT NOT NULL,
                    city TEXT,
                    is_vip INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL DEFAULT (datetime('now'))
                );
                CREATE TABLE categories (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    slug TEXT NOT NULL UNIQUE,
                    name TEXT NOT NULL
                );
                CREATE TABLE products (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    category_id INTEGER NOT NULL REFERENCES categories(id),
                    sku TEXT NOT NULL UNIQUE,
                    name TEXT NOT NULL,
                    price REAL NOT NULL CHECK (price >= 0),
                    stock_qty INTEGER NOT NULL DEFAULT 0,
                    metadata TEXT DEFAULT '{}'
                );
                CREATE TABLE orders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    customer_id INTEGER NOT NULL REFERENCES customers(id) ON DELETE CASCADE,
                    order_number TEXT NOT NULL UNIQUE,
                    status TEXT NOT NULL DEFAULT 'pending',
                    total_amount REAL NOT NULL DEFAULT 0,
                    ordered_at TEXT NOT NULL DEFAULT (datetime('now'))
                );
                CREATE TABLE order_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    order_id INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
                    product_id INTEGER NOT NULL REFERENCES products(id),
                    quantity INTEGER NOT NULL,
                    unit_price REAL NOT NULL
                );
                CREATE TABLE reviews (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    product_id INTEGER NOT NULL REFERENCES products(id) ON DELETE CASCADE,
                    customer_id INTEGER NOT NULL REFERENCES customers(id) ON DELETE CASCADE,
                    rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 5),
                    comment TEXT
                );
                CREATE INDEX idx_orders_customer ON orders(customer_id);
                CREATE INDEX idx_products_category ON products(category_id);
                CREATE VIEW v_order_summary AS
                    SELECT o.id, o.order_number, c.full_name, o.status, o.total_amount, COUNT(oi.id) AS items
                    FROM orders o
                    JOIN customers c ON c.id = o.customer_id
                    LEFT JOIN order_items oi ON oi.order_id = o.id
                    GROUP BY o.id;

                INSERT INTO categories (slug, name) VALUES
                    ('laptops', 'Laptops'), ('monitors', 'Displays'), ('keyboards', 'Keyboards'), ('audio', 'Audio');
                INSERT INTO products (category_id, sku, name, price, stock_qty, metadata) VALUES
                    (1, 'LAP-16', 'StudioBook Pro 16', 2499.00, 18, '{"ram_gb":36}'),
                    (1, 'LAP-14', 'CloudAir 14', 1299.00, 42, '{"ram_gb":16}'),
                    (2, 'MON-32', 'Reference 32" 4K', 899.99, 30, '{"hz":144}'),
                    (3, 'KEY-75', 'Krono 75 Aluminum', 229.00, 65, '{"wireless":true}'),
                    (4, 'AUD-01', 'Studio Headphones', 399.00, 28, '{"open_back":true}');
                INSERT INTO customers (email, full_name, country, city, is_vip) VALUES
                    ('ayse@example.com', 'Ayse Yilmaz', 'Turkey', 'Istanbul', 1),
                    ('mehmet@example.com', 'Mehmet Kaya', 'Turkey', 'Ankara', 0),
                    ('elif@example.com', 'Elif Demir', 'Germany', 'Berlin', 1),
                    ('can@example.com', 'Can Ozkan', 'Netherlands', 'Amsterdam', 0),
                    ('zeynep@example.com', 'Zeynep Celik', 'UK', 'London', 1);
                INSERT INTO orders (customer_id, order_number, status, total_amount) VALUES
                    (1, 'ORD-0001', 'delivered', 2728.00),
                    (2, 'ORD-0002', 'shipped', 899.99),
                    (3, 'ORD-0003', 'paid', 1698.00),
                    (4, 'ORD-0004', 'pending', 229.00),
                    (5, 'ORD-0005', 'delivered', 2499.00);
                INSERT INTO order_items (order_id, product_id, quantity, unit_price) VALUES
                    (1, 1, 1, 2499.00), (1, 4, 1, 229.00), (2, 3, 1, 899.99),
                    (3, 2, 1, 1299.00), (3, 5, 1, 399.00), (4, 4, 1, 229.00), (5, 1, 1, 2499.00);
                INSERT INTO reviews (product_id, customer_id, rating, comment) VALUES
                    (1, 1, 5, 'Blazing fast compile times!'), (3, 2, 4, 'Sharp 4K clarity.'), (4, 4, 5, 'Great tactile feel.');
            "#;
            conn.execute_batch(ddl).map_err(map_sqlite_err)?;
            let total: i64 = conn
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM customers)+(SELECT COUNT(*) FROM categories)+(SELECT COUNT(*) FROM products)+(SELECT COUNT(*) FROM orders)+(SELECT COUNT(*) FROM order_items)+(SELECT COUNT(*) FROM reviews)",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            Ok(SeedDemoResult {
                schema: "main".into(),
                tables_created: 6,
                rows_inserted: total as usize,
                duration_ms: t0.elapsed().as_millis() as u64,
            })
        })
        .await
    }
}

fn sqlite_type_affinity(t: &str) -> &'static str {
    let tl = t.to_ascii_lowercase();
    if tl.contains("int") || tl.contains("bool") { "INTEGER" }
    else if tl.contains("num") || tl.contains("dec") || tl.contains("float") || tl.contains("double") || tl.contains("real") { "REAL" }
    else if tl.contains("blob") || tl.contains("bytea") { "BLOB" }
    else { "TEXT" }
}

fn sqlite_where(pks: &[String], keys: &Map<String, Value>, rowid: Option<&str>) -> AppResult<String> {
    if !pks.is_empty() && pks.iter().all(|pk| keys.contains_key(pk)) {
        Ok(pks
            .iter()
            .map(|pk| {
                let v = &keys[pk];
                if v.is_null() {
                    format!("{} IS NULL", q_ident(pk))
                } else {
                    format!("{} = {}", q_ident(pk), json_to_sql_lit(v))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND "))
    } else if let Some(rid) = rowid {
        Ok(format!("rowid = {}", rid))
    } else {
        Err(AppError::Message("Cannot uniquely identify SQLite row: missing PK and rowid.".into()))
    }
}

fn table_details_sync(conn: &Connection, schema: &str, table: &str) -> AppResult<TableDetails> {
    let obj_type: String = conn
        .query_row(
            "SELECT type FROM sqlite_master WHERE name = ?1 AND type IN ('table','view')",
            [table],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "table".into());
    let is_view = obj_type == "view";

    // Foreign keys
    let mut fk_stmt = conn
        .prepare(&format!("PRAGMA foreign_key_list({})", q_ident(table)))
        .map_err(map_sqlite_err)?;
    let mut fk_map: HashMap<String, (String, String)> = HashMap::new();
    let mut foreign_keys = Vec::new();
    let fk_rows = fk_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })
        .map_err(map_sqlite_err)?;
    for row in fk_rows {
        let (id, tgt_tbl, from_col, to_col, on_upd, on_del) = row.map_err(map_sqlite_err)?;
        fk_map.insert(from_col.clone(), (tgt_tbl.clone(), to_col.clone()));
        foreign_keys.push(ForeignKeyInfo {
            name: format!("fk_{}_{}_{}", table, id, from_col),
            source_schema: schema.into(),
            source_table: table.into(),
            source_columns: vec![from_col.clone()],
            target_schema: schema.into(),
            target_table: tgt_tbl.clone(),
            target_columns: vec![to_col.clone()],
            on_update: on_upd,
            on_delete: on_del.clone(),
            definition: format!("FOREIGN KEY ({}) REFERENCES {} ({}) ON DELETE {}", q_ident(&from_col), q_ident(&tgt_tbl), q_ident(&to_col), on_del),
        });
    }

    // Columns
    let mut col_stmt = conn
        .prepare(&format!("PRAGMA table_info({})", q_ident(table)))
        .map_err(map_sqlite_err)?;
    let mut columns = Vec::new();
    let mut primary_keys = Vec::new();
    let col_rows = col_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i32>(3)? != 0,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i32>(5)?,
            ))
        })
        .map_err(map_sqlite_err)?;
    let mut pk_ordered: Vec<(i32, String)> = Vec::new();
    for r in col_rows {
        let (cid, name, data_type, notnull, dflt, pk_pos) = r.map_err(map_sqlite_err)?;
        let is_pk = pk_pos > 0;
        if is_pk {
            pk_ordered.push((pk_pos, name.clone()));
        }
        let fk = fk_map.get(&name);
        columns.push(ColumnInfo {
            name,
            ordinal_position: cid + 1,
            udt_name: data_type.clone(),
            data_type: if data_type.is_empty() { "TEXT".into() } else { data_type },
            nullable: !notnull && !is_pk,
            default_value: dflt,
            is_primary_key: is_pk,
            is_foreign_key: fk.is_some(),
            is_unique: is_pk,
            is_identity: false,
            identity_generation: None,
            comment: None,
            fk_target_schema: fk.map(|_| schema.to_string()),
            fk_target_table: fk.map(|x| x.0.clone()),
            fk_target_column: fk.map(|x| x.1.clone()),
        });
    }
    pk_ordered.sort_by_key(|x| x.0);
    primary_keys.extend(pk_ordered.into_iter().map(|x| x.1));

    // Indexes
    let mut indexes = Vec::new();
    let mut idx_stmt = conn
        .prepare(&format!("PRAGMA index_list({})", q_ident(table)))
        .map_err(map_sqlite_err)?;
    let idx_list: Vec<(String, bool, String)> = idx_stmt
        .query_map([], |r| Ok((r.get(1)?, r.get::<_, i32>(2)? != 0, r.get(3)?)))
        .map_err(map_sqlite_err)?
        .filter_map(|r| r.ok())
        .collect();
    for (iname, is_unique, origin) in idx_list {
        let mut info_stmt = conn
            .prepare(&format!("PRAGMA index_info({})", q_ident(&iname)))
            .map_err(map_sqlite_err)?;
        let cols: Vec<String> = info_stmt
            .query_map([], |r| r.get::<_, String>(2))
            .map_err(map_sqlite_err)?
            .filter_map(|r| r.ok())
            .collect();
        indexes.push(IndexInfo {
            name: iname.clone(),
            method: "btree".into(),
            is_unique,
            is_primary: origin == "pk",
            columns: cols.clone(),
            size_pretty: "—".into(),
            definition: format!("CREATE {}INDEX {} ON {} ({})", if is_unique { "UNIQUE " } else { "" }, q_ident(&iname), q_ident(table), cols.join(", ")),
        });
    }

    // Triggers
    let mut tr_stmt = conn
        .prepare("SELECT name, sql FROM sqlite_master WHERE type='trigger' AND tbl_name = ?1")
        .map_err(map_sqlite_err)?;
    let triggers: Vec<TriggerInfo> = tr_stmt
        .query_map([table], |r| {
            let name: String = r.get(0)?;
            let sql: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            Ok(TriggerInfo {
                name,
                event: "TRIGGER".into(),
                timing: "".into(),
                enabled: true,
                definition: sql,
            })
        })
        .map_err(map_sqlite_err)?
        .filter_map(|r| r.ok())
        .collect();

    Ok(TableDetails {
        schema: schema.into(),
        name: table.into(),
        is_view,
        is_materialized: false,
        comment: None,
        columns,
        primary_keys,
        indexes,
        foreign_keys,
        constraints: Vec::<ConstraintInfo>::new(),
        triggers,
    })
}

fn fmt_bytes(b: i64) -> String {
    if b <= 0 { return "0 B".into(); }
    if b < 1024 { return format!("{} B", b); }
    let kb = b as f64 / 1024.0;
    if kb < 1024.0 { return format!("{:.1} KB", kb); }
    let mb = kb / 1024.0;
    if mb < 1024.0 { return format!("{:.1} MB", mb); }
    format!("{:.2} GB", mb / 1024.0)
}
