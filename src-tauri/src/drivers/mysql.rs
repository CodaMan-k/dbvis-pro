use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, ActivitySession, AutocompleteCatalog, AutocompleteColumn,
    AutocompleteTable, BatchMutationResult, ColumnInfo, ConnectionProfile, ConstraintInfo,
    DatabaseInfo, DbStatSummary, ErdColumn, ErdEdge, ErdGraph, ErdNode, ExplainResult,
    ForeignKeyInfo, FunctionInfo, IndexInfo, QueryExecutionResult, ResultColumn, RowMutation,
    SchemaInfo, SchemaObjects, ServerMonitorSnapshot, SslMode, StatementResult, TableDataRequest,
    TableDataResponse, TableDesignerSpec, TableDetails, TableSizeEntry, TableStats, TableSummary,
    TestConnectionResult, TriggerInfo, ViewInfo,
};
use crate::sql_splitter::{is_mutating_statement, split_sql_statements};
use crate::ssh_tunnel::{open_ssh_tunnel, SshTunnelHandle};
use mysql_async::prelude::*;
use mysql_async::{OptsBuilder, Pool, SslOpts, Value as MyValue};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

fn q_ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

fn q_lit(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
}

fn my_val_to_json(v: MyValue) -> Value {
    match v {
        MyValue::NULL => Value::Null,
        MyValue::Bytes(b) => match String::from_utf8(b) {
            Ok(s) => Value::String(s),
            Err(e) => Value::String(format!("\\x{}", hex::encode(e.into_bytes()))),
        },
        MyValue::Int(i) => {
            if i.abs() > 9_007_199_254_740_991 {
                Value::String(i.to_string())
            } else {
                json!(i)
            }
        }
        MyValue::UInt(u) => {
            if u > 9_007_199_254_740_991 {
                Value::String(u.to_string())
            } else {
                json!(u)
            }
        }
        MyValue::Float(f) => {
            if f.is_finite() { json!(f) } else { Value::String(f.to_string()) }
        }
        MyValue::Double(d) => {
            if d.is_finite() { json!(d) } else { Value::String(d.to_string()) }
        }
        MyValue::Date(y, m, d, h, min, s, us) => {
            if h == 0 && min == 0 && s == 0 && us == 0 {
                Value::String(format!("{:04}-{:02}-{:02}", y, m, d))
            } else if us == 0 {
                Value::String(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, m, d, h, min, s))
            } else {
                Value::String(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}", y, m, d, h, min, s, us))
            }
        }
        MyValue::Time(neg, d, h, min, s, us) => {
            let sign = if neg { "-" } else { "" };
            let total_h = d * 24 + h as u32;
            if us == 0 {
                Value::String(format!("{}{:02}:{:02}:{:02}", sign, total_h, min, s))
            } else {
                Value::String(format!("{}{:02}:{:02}:{:02}.{:06}", sign, total_h, min, s, us))
            }
        }
    }
}

fn json_to_sql_lit(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q_lit(s),
        other => q_lit(&serde_json::to_string(other).unwrap_or_default()),
    }
}

fn build_opts(profile: &ConnectionProfile, host: &str, port: u16, db: &str) -> OptsBuilder {
    let mut opts = OptsBuilder::default()
        .ip_or_hostname(host)
        .tcp_port(if port == 0 { 3306 } else { port })
        .user(Some(&profile.username))
        .pass(if profile.password.is_empty() { None } else { Some(&profile.password) });
    if !db.is_empty() {
        opts = opts.db_name(Some(db));
    }
    match profile.ssl_mode {
        SslMode::Disable => {}
        _ => {
            let ssl_opts = SslOpts::default()
                .with_danger_accept_invalid_certs(profile.ssl_accept_invalid_certs || matches!(profile.ssl_mode, SslMode::Prefer | SslMode::Require));
            opts = opts.ssl_opts(Some(ssl_opts));
        }
    }
    opts
}

fn map_my_err(e: mysql_async::Error) -> AppError {
    AppError::Message(format!("MySQL error: {}", e))
}

pub struct MySqlConnectionHandle {
    pub profile: ConnectionProfile,
    pool: Pool,
    ssh_tunnel: Option<SshTunnelHandle>,
}

impl MySqlConnectionHandle {
    pub async fn test_connection(profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        crate::pg_manager::init_tls_provider();
        let t0 = Instant::now();
        let ssh = if profile.ssh_enabled {
            Some(open_ssh_tunnel(profile).await?)
        } else {
            None
        };
        let (host, port) = if let Some(ref t) = ssh {
            ("127.0.0.1", t.local_port())
        } else {
            (profile.host.trim(), profile.port)
        };
        let pool = Pool::new(build_opts(profile, host, port, &profile.database));
        let res = async {
            let mut conn = pool.get_conn().await.map_err(map_my_err)?;
            let row: Option<(String, Option<String>, String)> = conn
                .query_first("SELECT VERSION(), DATABASE(), CURRENT_USER()")
                .await
                .map_err(map_my_err)?;
            let (ver, db, user) = row.unwrap_or(("MySQL".into(), Some(profile.database.clone()), profile.username.clone()));
            Ok::<_, AppError>((ver, db.unwrap_or_else(|| profile.database.clone()), user))
        }
        .await;
        let _ = pool.disconnect().await;
        let ssh_used = ssh.is_some();
        if let Some(t) = ssh { t.shutdown().await; }
        let (ver, db, user) = res?;
        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: format!("MySQL {}", ver),
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used: !matches!(profile.ssl_mode, SslMode::Disable),
            ssh_used,
            database: db,
            current_user: user,
        })
    }

    pub async fn connect(profile: ConnectionProfile) -> AppResult<(Self, ActiveConnectionInfo)> {
        crate::pg_manager::init_tls_provider();
        let t0 = Instant::now();
        let ssh = if profile.ssh_enabled {
            Some(open_ssh_tunnel(&profile).await?)
        } else {
            None
        };
        let (host, port) = if let Some(ref t) = ssh {
            ("127.0.0.1".to_string(), t.local_port())
        } else {
            (profile.host.trim().to_string(), profile.port)
        };
        let pool = Pool::new(build_opts(&profile, &host, port, &profile.database));
        let row = {
            let mut conn = pool.get_conn().await.map_err(map_my_err)?;
            conn.query_first::<(String, Option<String>, String), _>("SELECT VERSION(), DATABASE(), CURRENT_USER()")
                .await
                .map_err(map_my_err)?
        };
        let (ver, db, user) = row.unwrap_or(("MySQL".into(), Some(profile.database.clone()), profile.username.clone()));
        let info = ActiveConnectionInfo {
            connection_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            driver: profile.driver.clone(),
            database: db.unwrap_or_else(|| profile.database.clone()),
            server_version: format!("MySQL {}", ver),
            current_user: user,
            ssl_used: !matches!(profile.ssl_mode, SslMode::Disable),
            ssh_used: ssh.is_some(),
            read_only: profile.read_only,
            latency_ms: t0.elapsed().as_millis() as u64,
        };
        Ok((Self { profile, pool, ssh_tunnel: ssh }, info))
    }

    pub async fn shutdown(&self) {
        let _ = self.pool.clone().disconnect().await;
        if let Some(ref t) = self.ssh_tunnel {
            t.shutdown().await;
        }
    }

    pub async fn list_databases(&self) -> AppResult<Vec<DatabaseInfo>> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let rows: Vec<(String, String, i64)> = conn
            .query(
                "SELECT s.SCHEMA_NAME, s.DEFAULT_CHARACTER_SET_NAME, COALESCE(SUM(t.DATA_LENGTH + t.INDEX_LENGTH), 0) AS sz \
                 FROM information_schema.SCHEMATA s \
                 LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = s.SCHEMA_NAME \
                 GROUP BY s.SCHEMA_NAME, s.DEFAULT_CHARACTER_SET_NAME ORDER BY s.SCHEMA_NAME",
            )
            .await
            .map_err(map_my_err)?;
        Ok(rows
            .into_iter()
            .map(|(name, encoding, sz)| DatabaseInfo {
                name,
                owner: String::new(),
                encoding,
                size_bytes: sz,
                size_pretty: fmt_bytes(sz),
            })
            .collect())
    }

    pub async fn list_schemas(&self, db: Option<&str>) -> AppResult<Vec<SchemaInfo>> {
        let target = db.unwrap_or(&self.profile.database);
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let row: Option<(i64, i64)> = conn
            .query_first(&format!(
                "SELECT SUM(TABLE_TYPE='BASE TABLE'), SUM(TABLE_TYPE='VIEW') FROM information_schema.TABLES WHERE TABLE_SCHEMA = {}",
                q_lit(target)
            ))
            .await
            .map_err(map_my_err)?;
        let (tc, vc) = row.unwrap_or((0, 0));
        Ok(vec![SchemaInfo {
            name: target.into(),
            owner: String::new(),
            table_count: tc,
            view_count: vc,
        }])
    }

    pub async fn list_schema_objects(&self, schema: &str) -> AppResult<SchemaObjects> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let rows: Vec<(String, String, Option<i64>, Option<i64>, Option<String>)> = conn
            .query(&format!(
                "SELECT TABLE_NAME, TABLE_TYPE, TABLE_ROWS, (DATA_LENGTH + INDEX_LENGTH), TABLE_COMMENT \
                 FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} ORDER BY TABLE_NAME",
                q_lit(schema)
            ))
            .await
            .map_err(map_my_err)?;
        let mut tables = Vec::new();
        let mut views = Vec::new();
        for (name, tt, est, sz, comment) in rows {
            if tt == "VIEW" {
                views.push(ViewInfo { schema: schema.into(), name, is_materialized: false, owner: String::new(), comment });
            } else {
                let bytes = sz.unwrap_or(0);
                tables.push(TableSummary {
                    schema: schema.into(),
                    name,
                    estimated_rows: est.unwrap_or(0),
                    total_size_pretty: fmt_bytes(bytes),
                    total_size_bytes: bytes,
                    comment: comment.filter(|c| !c.is_empty()),
                });
            }
        }
        let fn_rows: Vec<(String, String, Option<String>)> = conn
            .query(&format!(
                "SELECT ROUTINE_NAME, ROUTINE_TYPE, DTD_IDENTIFIER FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = {} ORDER BY ROUTINE_NAME",
                q_lit(schema)
            ))
            .await
            .unwrap_or_default();
        let functions = fn_rows
            .into_iter()
            .enumerate()
            .map(|(i, (name, rt, ret))| FunctionInfo {
                oid: i as u32,
                schema: schema.into(),
                name,
                identity_args: String::new(),
                return_type: ret.unwrap_or_default(),
                language: "SQL".into(),
                kind: if rt == "PROCEDURE" { "procedure".into() } else { "function".into() },
            })
            .collect();
        Ok(SchemaObjects {
            schema: schema.into(),
            tables,
            views,
            materialized_views: vec![],
            functions,
            sequences: vec![],
            enums: vec![],
        })
    }

    pub async fn get_table_details(&self, schema: &str, table: &str) -> AppResult<TableDetails> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let tt: Option<String> = conn
            .query_first(&format!(
                "SELECT TABLE_TYPE FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {}",
                q_lit(schema), q_lit(table)
            ))
            .await
            .map_err(map_my_err)?;
        let is_view = tt.as_deref() == Some("VIEW");

        let fk_rows: Vec<(String, String, String, String, String)> = conn
            .query(&format!(
                "SELECT CONSTRAINT_NAME, COLUMN_NAME, REFERENCED_TABLE_SCHEMA, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME \
                 FROM information_schema.KEY_COLUMN_USAGE \
                 WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} AND REFERENCED_TABLE_NAME IS NOT NULL",
                q_lit(schema), q_lit(table)
            ))
            .await
            .unwrap_or_default();
        let mut fk_map: HashMap<String, (String, String, String)> = HashMap::new();
        let mut foreign_keys = Vec::new();
        for (name, col, rs, rt, rc) in fk_rows {
            fk_map.insert(col.clone(), (rs.clone(), rt.clone(), rc.clone()));
            foreign_keys.push(ForeignKeyInfo {
                name,
                source_schema: schema.into(),
                source_table: table.into(),
                source_columns: vec![col],
                target_schema: rs,
                target_table: rt,
                target_columns: vec![rc],
                on_update: "NO ACTION".into(),
                on_delete: "NO ACTION".into(),
                definition: String::new(),
            });
        }

        let col_rows: Vec<(String, i32, String, String, Option<String>, String, String, Option<String>)> = conn
            .query(&format!(
                "SELECT COLUMN_NAME, ORDINAL_POSITION, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, COLUMN_KEY, EXTRA, COLUMN_COMMENT \
                 FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} ORDER BY ORDINAL_POSITION",
                q_lit(schema), q_lit(table)
            ))
            .await
            .map_err(map_my_err)?;
        let mut primary_keys = Vec::new();
        let columns: Vec<ColumnInfo> = col_rows
            .into_iter()
            .map(|(name, pos, dt, nullable, def, key, extra, comment)| {
                let is_pk = key == "PRI";
                if is_pk { primary_keys.push(name.clone()); }
                let fk = fk_map.get(&name);
                ColumnInfo {
                    name,
                    ordinal_position: pos,
                    udt_name: dt.clone(),
                    data_type: dt,
                    nullable: nullable == "YES",
                    default_value: def,
                    is_primary_key: is_pk,
                    is_foreign_key: fk.is_some(),
                    is_unique: key == "UNI" || is_pk,
                    is_identity: extra.contains("auto_increment"),
                    identity_generation: if extra.contains("auto_increment") { Some("AUTO_INCREMENT".into()) } else { None },
                    comment: comment.filter(|c| !c.is_empty()),
                    fk_target_schema: fk.map(|x| x.0.clone()),
                    fk_target_table: fk.map(|x| x.1.clone()),
                    fk_target_column: fk.map(|x| x.2.clone()),
                }
            })
            .collect();

        let idx_rows: Vec<(String, i32, String, String)> = conn
            .query(&format!(
                "SELECT INDEX_NAME, NON_UNIQUE, INDEX_TYPE, COLUMN_NAME FROM information_schema.STATISTICS \
                 WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} ORDER BY INDEX_NAME, SEQ_IN_INDEX",
                q_lit(schema), q_lit(table)
            ))
            .await
            .unwrap_or_default();
        let mut idx_map: BTreeMap<String, (bool, String, Vec<String>)> = BTreeMap::new();
        for (iname, non_uq, method, col) in idx_rows {
            idx_map
                .entry(iname)
                .or_insert_with(|| (non_uq == 0, method, Vec::new()))
                .2
                .push(col);
        }
        let indexes = idx_map
            .into_iter()
            .map(|(name, (is_unique, method, cols))| IndexInfo {
                is_primary: name == "PRIMARY",
                definition: format!("{}INDEX {} USING {} ({})", if is_unique { "UNIQUE " } else { "" }, name, method, cols.join(", ")),
                name,
                method,
                is_unique,
                columns: cols,
                size_pretty: "—".into(),
            })
            .collect();

        let tr_rows: Vec<(String, String, String, String)> = conn
            .query(&format!(
                "SELECT TRIGGER_NAME, EVENT_MANIPULATION, ACTION_TIMING, ACTION_STATEMENT FROM information_schema.TRIGGERS WHERE EVENT_OBJECT_SCHEMA = {} AND EVENT_OBJECT_TABLE = {}",
                q_lit(schema), q_lit(table)
            ))
            .await
            .unwrap_or_default();
        let triggers = tr_rows
            .into_iter()
            .map(|(name, ev, timing, stmt)| TriggerInfo { name, event: ev, timing, enabled: true, definition: stmt })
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

    pub async fn get_object_ddl(&self, object_type: &str, schema: &str, name: &str) -> AppResult<String> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let q = if object_type == "view" {
            format!("SHOW CREATE VIEW {}.{}", q_ident(schema), q_ident(name))
        } else {
            format!("SHOW CREATE TABLE {}.{}", q_ident(schema), q_ident(name))
        };
        let row: Option<mysql_async::Row> = conn.query_first(q).await.map_err(map_my_err)?;
        if let Some(r) = row {
            let ddl: Option<String> = r.get(1);
            Ok(format!("{};", ddl.unwrap_or_default()))
        } else {
            Err(AppError::Message(format!("DDL not found for {}.{}", schema, name)))
        }
    }

    pub async fn get_table_stats(&self, schema: &str, table: &str) -> AppResult<TableStats> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let row: Option<(Option<i64>, Option<i64>, Option<i64>)> = conn
            .query_first(&format!(
                "SELECT TABLE_ROWS, DATA_LENGTH, INDEX_LENGTH FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {}",
                q_lit(schema), q_lit(table)
            ))
            .await
            .map_err(map_my_err)?;
        let (rows, data, idx) = row.unwrap_or((Some(0), Some(0), Some(0)));
        let (d, i) = (data.unwrap_or(0), idx.unwrap_or(0));
        Ok(TableStats {
            schema: schema.into(),
            name: table.into(),
            total_size_bytes: d + i,
            total_size_pretty: fmt_bytes(d + i),
            table_size_bytes: d,
            table_size_pretty: fmt_bytes(d),
            indexes_size_bytes: i,
            indexes_size_pretty: fmt_bytes(i),
            toast_size_bytes: 0,
            toast_size_pretty: "0 B".into(),
            live_tuples: rows.unwrap_or(0),
            dead_tuples: 0,
            seq_scan: 0,
            idx_scan: 0,
            n_tup_ins: 0,
            n_tup_upd: 0,
            n_tup_del: 0,
            last_vacuum: None,
            last_autovacuum: None,
            last_analyze: None,
            last_autoanalyze: None,
        })
    }

    pub async fn get_erd_graph(&self, schema: &str) -> AppResult<ErdGraph> {
        let objs = self.list_schema_objects(schema).await?;
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for t in objs.tables {
            let det = self.get_table_details(schema, &t.name).await?;
            nodes.push(ErdNode {
                id: format!("{}.{}", schema, t.name),
                schema: schema.into(),
                table: t.name.clone(),
                estimated_rows: t.estimated_rows,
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
                if fk.target_schema == schema {
                    if let (Some(sc), Some(tc)) = (fk.source_columns.first(), fk.target_columns.first()) {
                        edges.push(ErdEdge {
                            id: format!("{}_{}_{}", fk.name, sc, fi),
                            name: fk.name,
                            source: format!("{}.{}", schema, t.name),
                            target: format!("{}.{}", schema, fk.target_table),
                            source_column: sc.clone(),
                            target_column: tc.clone(),
                            on_delete: fk.on_delete,
                            on_update: fk.on_update,
                        });
                    }
                }
            }
        }
        Ok(ErdGraph { schema: schema.into(), nodes, edges })
    }

    pub async fn get_autocomplete_catalog(&self, db: Option<&str>) -> AppResult<AutocompleteCatalog> {
        let target = db.unwrap_or(&self.profile.database);
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let rows: Vec<(String, String, String, String)> = conn
            .query(&format!(
                "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, COLUMN_KEY FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {} ORDER BY TABLE_NAME, ORDINAL_POSITION",
                q_lit(target)
            ))
            .await
            .unwrap_or_default();
        let mut map: BTreeMap<String, Vec<AutocompleteColumn>> = BTreeMap::new();
        for (tbl, col, dt, key) in rows {
            map.entry(tbl).or_default().push(AutocompleteColumn { name: col, data_type: dt, is_primary_key: key == "PRI" });
        }
        let tables = map
            .into_iter()
            .map(|(name, columns)| AutocompleteTable { schema: target.into(), name, kind: "table".into(), columns })
            .collect();
        Ok(AutocompleteCatalog {
            schemas: vec![target.into()],
            tables,
            functions: vec!["COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "IFNULL", "NOW", "CONCAT", "DATE_FORMAT", "JSON_EXTRACT"]
                .into_iter()
                .map(String::from)
                .collect(),
        })
    }

    pub async fn execute_sql(
        &self,
        sql: &str,
        database: Option<&str>,
        query_id: &str,
        session_id: &str,
        max_rows: usize,
    ) -> AppResult<QueryExecutionResult> {
        let t_all = Instant::now();
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        if let Some(db) = database {
            if !db.is_empty() {
                let _ = conn.query_drop(format!("USE {}", q_ident(db))).await;
            }
        }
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
            match conn.query_iter(&st.sql).await {
                Ok(mut qr) => {
                    let cols: Vec<ResultColumn> = qr
                        .columns()
                        .map(|slice| {
                            slice
                                .iter()
                                .map(|c| ResultColumn {
                                    name: c.name_str().to_string(),
                                    type_name: format!("{:?}", c.column_type()),
                                    type_oid: 0,
                                    table_oid: None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut rows = Vec::new();
                    let mut is_truncated = false;
                    let mut err = None;
                    loop {
                        match qr.next().await {
                            Ok(Some(row)) => {
                                if rows.len() < max_rows {
                                    let vals: Vec<Value> = (0..row.len())
                                        .map(|i| my_val_to_json(row.get::<MyValue, _>(i).unwrap_or(MyValue::NULL)))
                                        .collect();
                                    rows.push(vals);
                                } else {
                                    is_truncated = true;
                                }
                            }
                            Ok(None) => break,
                            Err(e) => {
                                err = Some(map_my_err(e).to_serialized());
                                break;
                            }
                        }
                    }
                    let affected = qr.affected_rows();
                    let has_cols = !cols.is_empty();
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        command_tag: if err.is_some() { "ERROR".into() } else if has_cols { format!("SELECT {}", rows.len()) } else { format!("OK ({} rows)", affected) },
                        columns: cols, rows,
                        affected_rows: if has_cols { None } else { Some(affected) },
                        execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated, error: err,
                    });
                }
                Err(e) => {
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        columns: vec![], rows: vec![], affected_rows: None,
                        command_tag: "ERROR".into(), execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated: false, error: Some(map_my_err(e).to_serialized()),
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

    pub async fn explain_query(&self, sql: &str) -> AppResult<ExplainResult> {
        let t0 = Instant::now();
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let exp_sql = format!("EXPLAIN FORMAT=JSON {}", sql.trim().trim_end_matches(';'));
        let txt: Option<String> = conn.query_first(&exp_sql).await.map_err(map_my_err)?;
        let plan_json: Value = txt
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!([{"Plan": {"Node Type": "MySQL Explain", "Raw": txt}}]));
        Ok(ExplainResult {
            plan_json,
            execution_ms: t0.elapsed().as_millis() as u64,
            analyzed: false,
            raw_sql: exp_sql,
        })
    }

    pub async fn fetch_table_data(&self, req: &TableDataRequest) -> AppResult<TableDataResponse> {
        let t0 = Instant::now();
        let det = self.get_table_details(&req.schema, &req.table).await?;
        let qt = format!("{}.{}", q_ident(&req.schema), q_ident(&req.table));
        let col_set: HashSet<&str> = det.columns.iter().map(|c| c.name.as_str()).collect();
        let mut where_parts = Vec::new();
        for f in &req.filters {
            if !col_set.contains(f.column.as_str()) { continue; }
            let cq = q_ident(&f.column);
            let op = f.operator.trim().to_ascii_uppercase();
            match op.as_str() {
                "IS NULL" => where_parts.push(format!("{} IS NULL", cq)),
                "IS NOT NULL" => where_parts.push(format!("{} IS NOT NULL", cq)),
                "ILIKE" | "LIKE" => where_parts.push(format!("{} LIKE {}", cq, q_lit(&f.value))),
                "NOT ILIKE" | "NOT LIKE" => where_parts.push(format!("{} NOT LIKE {}", cq, q_lit(&f.value))),
                "=" | "!=" | "<>" | "<" | "<=" | ">" | ">=" => where_parts.push(format!("{} {} {}", cq, op, q_lit(&f.value))),
                _ => {}
            }
        }
        let logic = if req.filter_logic.eq_ignore_ascii_case("OR") { " OR " } else { " AND " };
        let wh = if where_parts.is_empty() { String::new() } else { format!(" WHERE {}", where_parts.join(logic)) };
        let ord_parts: Vec<String> = req
            .sort_by
            .iter()
            .filter(|s| col_set.contains(s.column.as_str()))
            .map(|s| format!("{} {}", q_ident(&s.column), if s.direction.eq_ignore_ascii_case("DESC") { "DESC" } else { "ASC" }))
            .collect();
        let ord = if ord_parts.is_empty() { String::new() } else { format!(" ORDER BY {}", ord_parts.join(", ")) };
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let total: i64 = conn
            .query_first(format!("SELECT COUNT(*) FROM {}{}", qt, wh))
            .await
            .map_err(map_my_err)?
            .unwrap_or(0);
        let limit = req.limit.clamp(1, 5000);
        let offset = req.offset.max(0);
        let sql = format!("SELECT * FROM {}{}{} LIMIT {} OFFSET {}", qt, wh, ord, limit, offset);
        let raw_rows: Vec<mysql_async::Row> = conn.query(&sql).await.map_err(map_my_err)?;
        let rows: Vec<Vec<Value>> = raw_rows
            .into_iter()
            .map(|r| (0..r.len()).map(|i| my_val_to_json(r.get::<MyValue, _>(i).unwrap_or(MyValue::NULL))).collect())
            .collect();
        let ctids = vec![None; rows.len()];
        let editable = !det.is_view && !det.primary_keys.is_empty();
        Ok(TableDataResponse {
            schema: req.schema.clone(),
            table: req.table.clone(),
            columns: det.columns,
            primary_keys: det.primary_keys,
            rows,
            ctids,
            total_count: total,
            limit,
            offset,
            execution_ms: t0.elapsed().as_millis() as u64,
            executed_sql: sql,
            is_editable: editable,
        })
    }

    pub async fn build_mutation_sql(&self, schema: &str, table: &str, mutations: &[RowMutation]) -> AppResult<Vec<(String, &'static str)>> {
        let det = self.get_table_details(schema, table).await?;
        let qt = format!("{}.{}", q_ident(schema), q_ident(table));
        let mut out = Vec::new();
        for m in mutations {
            match m {
                RowMutation::Insert { values } => {
                    let cols: Vec<String> = values.keys().map(|k| q_ident(k)).collect();
                    let vals: Vec<String> = values.values().map(json_to_sql_lit).collect();
                    out.push((format!("INSERT INTO {} ({}) VALUES ({})", qt, cols.join(", "), vals.join(", ")), "insert"));
                }
                RowMutation::Update { key_values, changes, .. } => {
                    if changes.is_empty() { continue; }
                    let sets: Vec<String> = changes.iter().map(|(k, v)| format!("{} = {}", q_ident(k), json_to_sql_lit(v))).collect();
                    let wh = my_where(&det.primary_keys, key_values)?;
                    out.push((format!("UPDATE {} SET {} WHERE {}", qt, sets.join(", "), wh), "update"));
                }
                RowMutation::Delete { key_values, .. } => {
                    let wh = my_where(&det.primary_keys, key_values)?;
                    out.push((format!("DELETE FROM {} WHERE {}", qt, wh), "delete"));
                }
            }
        }
        Ok(out)
    }

    pub async fn apply_table_mutations(&self, schema: &str, table: &str, mutations: &[RowMutation]) -> AppResult<BatchMutationResult> {
        if self.profile.read_only { return Err(AppError::ReadOnly); }
        let t0 = Instant::now();
        let stmts = self.build_mutation_sql(schema, table, mutations).await?;
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        conn.query_drop("START TRANSACTION").await.map_err(map_my_err)?;
        let (mut executed, mut affected, mut inserted, mut updated, mut deleted) = (Vec::new(), 0u64, 0u64, 0u64, 0u64);
        for (sql, kind) in stmts {
            match conn.query_drop(&sql).await {
                Ok(_) => {
                    let n = conn.affected_rows();
                    affected += n;
                    match kind { "insert" => inserted += n, "update" => updated += n, "delete" => deleted += n, _ => {} }
                    executed.push(format!("{};", sql));
                }
                Err(e) => {
                    let _ = conn.query_drop("ROLLBACK").await;
                    return Err(map_my_err(e));
                }
            }
        }
        conn.query_drop("COMMIT").await.map_err(map_my_err)?;
        Ok(BatchMutationResult { executed_sql: executed, affected_rows: affected, inserted, updated, deleted, execution_ms: t0.elapsed().as_millis() as u64 })
    }

    pub fn generate_create_table_ddl(spec: &TableDesignerSpec) -> String {
        let mut lines = Vec::new();
        for c in &spec.columns {
            let mut s = format!("    {} {}", q_ident(&c.name), c.data_type);
            if !c.nullable || c.is_primary_key { s.push_str(" NOT NULL"); }
            if c.is_identity { s.push_str(" AUTO_INCREMENT"); }
            else if let Some(ref d) = c.default_value { if !d.trim().is_empty() { s.push_str(&format!(" DEFAULT {}", d.trim())); } }
            lines.push(s);
        }
        let pks: Vec<String> = spec.columns.iter().filter(|c| c.is_primary_key).map(|c| q_ident(&c.name)).collect();
        if !pks.is_empty() { lines.push(format!("    PRIMARY KEY ({})", pks.join(", "))); }
        format!("CREATE TABLE {}.{} (\n{}\n) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;", q_ident(&spec.schema), q_ident(&spec.table), lines.join(",\n"))
    }

    pub async fn execute_ddl(&self, ddl: &str) -> AppResult<()> {
        if self.profile.read_only { return Err(AppError::ReadOnly); }
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        for st in split_sql_statements(ddl) {
            conn.query_drop(&st.sql).await.map_err(map_my_err)?;
        }
        Ok(())
    }

    pub async fn get_server_monitor(&self) -> AppResult<ServerMonitorSnapshot> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let ver: String = conn.query_first("SELECT VERSION()").await.map_err(map_my_err)?.unwrap_or_default();
        let proc_rows: Vec<(u64, String, Option<String>, Option<String>, String, i64, Option<String>)> = conn
            .query("SELECT ID, USER, HOST, DB, COMMAND, TIME, INFO FROM information_schema.PROCESSLIST ORDER BY TIME DESC LIMIT 100")
            .await
            .unwrap_or_default();
        let active_sessions = proc_rows
            .into_iter()
            .map(|(id, user, host, db, cmd, time, info)| ActivitySession {
                pid: id as i32,
                user,
                database: db.unwrap_or_default(),
                application_name: "MySQL".into(),
                client_addr: host.unwrap_or_default(),
                state: cmd,
                wait_event_type: None,
                wait_event: None,
                duration_ms: time * 1000,
                query: info.unwrap_or_default(),
            })
            .collect();
        let top_rows: Vec<(String, String, Option<i64>, Option<i64>)> = conn
            .query("SELECT TABLE_SCHEMA, TABLE_NAME, (DATA_LENGTH+INDEX_LENGTH), TABLE_ROWS FROM information_schema.TABLES WHERE TABLE_SCHEMA NOT IN ('information_schema','mysql','performance_schema','sys') ORDER BY (DATA_LENGTH+INDEX_LENGTH) DESC LIMIT 20")
            .await
            .unwrap_or_default();
        let top_tables = top_rows
            .into_iter()
            .map(|(sch, name, sz, rows)| {
                let b = sz.unwrap_or(0);
                TableSizeEntry { schema: sch, name, total_size_bytes: b, total_size_pretty: fmt_bytes(b), estimated_rows: rows.unwrap_or(0) }
            })
            .collect();
        Ok(ServerMonitorSnapshot {
            captured_at: chrono::Utc::now().to_rfc3339(),
            server_version: format!("MySQL {}", ver),
            uptime_seconds: 0,
            max_connections: 151,
            active_sessions,
            locks: vec![],
            db_stats: DbStatSummary {
                database: self.profile.database.clone(),
                num_backends: 0, xact_commit: 0, xact_rollback: 0, blks_read: 0, blks_hit: 0,
                cache_hit_ratio: 100.0, size_bytes: 0, size_pretty: "—".into(),
                tup_inserted: 0, tup_updated: 0, tup_deleted: 0,
            },
            top_tables,
        })
    }

    pub async fn cancel_or_kill(&self, pid: i32, terminate: bool) -> AppResult<bool> {
        let mut conn = self.pool.get_conn().await.map_err(map_my_err)?;
        let q = if terminate { format!("KILL {}", pid) } else { format!("KILL QUERY {}", pid) };
        conn.query_drop(q).await.map_err(map_my_err)?;
        Ok(true)
    }

    pub async fn fetch_rows_for_export(&self, sql: &str, max_rows: usize) -> AppResult<(Vec<String>, Vec<Vec<Value>>)> {
        let res = self.execute_sql(sql, None, "exp", "exp", max_rows).await?;
        let st = &res.statements[0];
        if let Some(ref e) = st.error { return Err(AppError::Message(e.message.clone())); }
        Ok((st.columns.iter().map(|c| c.name.clone()).collect(), st.rows.clone()))
    }
}

fn my_where(pks: &[String], keys: &Map<String, Value>) -> AppResult<String> {
    if pks.is_empty() {
        return Err(AppError::Message("MySQL row editing requires a primary key.".into()));
    }
    Ok(pks
        .iter()
        .map(|pk| {
            let v = keys.get(pk).unwrap_or(&Value::Null);
            if v.is_null() { format!("{} IS NULL", q_ident(pk)) } else { format!("{} = {}", q_ident(pk), json_to_sql_lit(v)) }
        })
        .collect::<Vec<_>>()
        .join(" AND "))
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
