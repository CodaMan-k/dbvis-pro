use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, ActivitySession, AutocompleteCatalog, AutocompleteColumn,
    AutocompleteTable, ColumnInfo, ConnectionProfile, DatabaseInfo, DbStatSummary, ErdColumn,
    ErdGraph, ErdNode, ExplainResult, QueryExecutionResult, ResultColumn, SchemaInfo,
    SchemaObjects, ServerMonitorSnapshot, SslMode, StatementResult, TableDataRequest,
    TableDataResponse, TableDetails, TableSizeEntry, TableStats, TableSummary,
    TestConnectionResult, ViewInfo,
};
use crate::sql_splitter::{is_mutating_statement, split_sql_statements};
use crate::ssh_tunnel::{open_ssh_tunnel, SshTunnelHandle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn q_ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

fn q_lit(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
}

pub struct ClickHouseConnectionHandle {
    pub profile: ConnectionProfile,
    http: reqwest::Client,
    base_url: String,
    ssh_tunnel: Option<SshTunnelHandle>,
}

impl ClickHouseConnectionHandle {
    async fn build_client(profile: &ConnectionProfile) -> AppResult<(reqwest::Client, String, Option<SshTunnelHandle>)> {
        crate::pg_manager::init_tls_provider();
        let ssh_tunnel = if profile.ssh_enabled {
            Some(open_ssh_tunnel(profile).await?)
        } else {
            None
        };
        let (host, port) = if let Some(ref t) = ssh_tunnel {
            ("127.0.0.1".to_string(), t.local_port())
        } else {
            (profile.host.trim().to_string(), if profile.port == 0 { 8123 } else { profile.port })
        };
        let scheme = if matches!(profile.ssl_mode, SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull) || port == 8443 {
            "https"
        } else {
            "http"
        };
        let base_url = format!("{}://{}:{}", scheme, host, port);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(profile.connect_timeout_secs.max(10)))
            .danger_accept_invalid_certs(profile.ssl_accept_invalid_certs)
            .build()
            .map_err(|e| AppError::Message(format!("ClickHouse HTTP client error: {}", e)))?;
        Ok((http, base_url, ssh_tunnel))
    }

    async fn run_raw(&self, sql: &str, database: Option<&str>, format_json: bool) -> AppResult<(Option<Value>, String)> {
        let trimmed = sql.trim().trim_end_matches(';');
        let body = if format_json && !trimmed.to_ascii_uppercase().contains(" FORMAT ") {
            format!("{} FORMAT JSONCompact", trimmed)
        } else {
            trimmed.to_string()
        };
        let db = database.unwrap_or(&self.profile.database);
        let mut req = self.http.post(&self.base_url).body(body);
        if !db.is_empty() {
            req = req.header("X-ClickHouse-Database", db);
        }
        if !self.profile.username.is_empty() {
            req = req.header("X-ClickHouse-User", &self.profile.username);
        }
        if !self.profile.password.is_empty() {
            req = req.header("X-ClickHouse-Key", &self.profile.password);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AppError::Message(format!("ClickHouse request failed: {}", e)))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| AppError::Message(e.to_string()))?;
        if !status.is_success() {
            return Err(AppError::Message(format!("ClickHouse HTTP {}: {}", status, text.trim())));
        }
        if format_json && !text.trim().is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                return Ok((Some(v), text));
            }
        }
        Ok((None, text))
    }

    pub async fn test_connection(profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        let t0 = Instant::now();
        let (http, base_url, ssh) = Self::build_client(profile).await?;
        let ssh_used = ssh.is_some();
        let handle = Self {
            profile: profile.clone(),
            http,
            base_url,
            ssh_tunnel: ssh,
        };
        let res = handle.run_raw("SELECT version(), currentDatabase()", None, true).await;
        if let Some(t) = handle.ssh_tunnel {
            t.shutdown().await;
        }
        let (val, _) = res?;
        let row = val
            .as_ref()
            .and_then(|v| v.get("data"))
            .and_then(|d| d.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.as_array());
        let ver = row.and_then(|r| r.first()).and_then(|x| x.as_str()).unwrap_or("ClickHouse");
        let db = row.and_then(|r| r.get(1)).and_then(|x| x.as_str()).unwrap_or(&profile.database);
        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: format!("ClickHouse {}", ver),
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used: handle.base_url.starts_with("https"),
            ssh_used,
            database: db.to_string(),
            current_user: profile.username.clone(),
        })
    }

    pub async fn connect(profile: ConnectionProfile) -> AppResult<(Arc<Self>, ActiveConnectionInfo)> {
        let t0 = Instant::now();
        let (http, base_url, ssh_tunnel) = Self::build_client(&profile).await?;
        let ssl_used = base_url.starts_with("https");
        let ssh_used = ssh_tunnel.is_some();
        let handle = Arc::new(Self {
            profile: profile.clone(),
            http,
            base_url,
            ssh_tunnel,
        });
        let (val, _) = handle.run_raw("SELECT version(), currentDatabase()", None, true).await?;
        let row = val
            .as_ref()
            .and_then(|v| v.get("data"))
            .and_then(|d| d.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.as_array());
        let ver = row.and_then(|r| r.first()).and_then(|x| x.as_str()).unwrap_or("ClickHouse");
        let db = row.and_then(|r| r.get(1)).and_then(|x| x.as_str()).unwrap_or(&profile.database);
        let info = ActiveConnectionInfo {
            connection_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            driver: profile.driver.clone(),
            database: db.to_string(),
            server_version: format!("ClickHouse {}", ver),
            current_user: profile.username.clone(),
            ssl_used,
            ssh_used,
            read_only: profile.read_only,
            latency_ms: t0.elapsed().as_millis() as u64,
        };
        Ok((handle, info))
    }

    pub async fn shutdown(&self) {
        if let Some(ref t) = self.ssh_tunnel {
            t.shutdown().await;
        }
    }

    pub async fn list_databases(&self) -> AppResult<Vec<DatabaseInfo>> {
        let (val, _) = self.run_raw("SELECT name, engine FROM system.databases ORDER BY name", None, true).await?;
        let rows = extract_rows(&val);
        Ok(rows
            .into_iter()
            .map(|r| DatabaseInfo {
                name: r.first().and_then(|x| x.as_str()).unwrap_or("").into(),
                owner: r.get(1).and_then(|x| x.as_str()).unwrap_or("").into(),
                encoding: "UTF-8".into(),
                size_bytes: 0,
                size_pretty: "—".into(),
            })
            .collect())
    }

    pub async fn list_schemas(&self, db: Option<&str>) -> AppResult<Vec<SchemaInfo>> {
        let target = db.unwrap_or(&self.profile.database);
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT countIf(engine NOT LIKE '%View%'), countIf(engine LIKE '%View%') FROM system.tables WHERE database = {}",
                    q_lit(target)
                ),
                Some(target),
                true,
            )
            .await?;
        let rows = extract_rows(&val);
        let tc = rows.first().and_then(|r| r.first()).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
        let vc = rows.first().and_then(|r| r.get(1)).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
        Ok(vec![SchemaInfo {
            name: target.into(),
            owner: String::new(),
            table_count: tc,
            view_count: vc,
        }])
    }

    pub async fn list_schema_objects(&self, schema: &str) -> AppResult<SchemaObjects> {
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT name, engine, coalesce(total_rows, 0), coalesce(total_bytes, 0), formatReadableSize(coalesce(total_bytes, 0)) FROM system.tables WHERE database = {} ORDER BY name",
                    q_lit(schema)
                ),
                Some(schema),
                true,
            )
            .await?;
        let mut tables = Vec::new();
        let mut views = Vec::new();
        for r in extract_rows(&val) {
            let name = r.first().and_then(|x| x.as_str()).unwrap_or("").to_string();
            let engine = r.get(1).and_then(|x| x.as_str()).unwrap_or("");
            let rows_est = r.get(2).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
            let bytes = r.get(3).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
            let pretty = r.get(4).and_then(|x| x.as_str()).unwrap_or("—").to_string();
            if engine.contains("View") {
                views.push(ViewInfo {
                    schema: schema.into(),
                    name,
                    is_materialized: engine.contains("Materialized"),
                    owner: engine.into(),
                    comment: None,
                });
            } else {
                tables.push(TableSummary {
                    schema: schema.into(),
                    name,
                    estimated_rows: rows_est,
                    total_size_pretty: pretty,
                    total_size_bytes: bytes,
                    comment: None,
                });
            }
        }
        Ok(SchemaObjects {
            schema: schema.into(),
            tables,
            views,
            materialized_views: vec![],
            functions: vec![],
            sequences: vec![],
            enums: vec![],
        })
    }

    pub async fn get_table_details(&self, schema: &str, table: &str) -> AppResult<TableDetails> {
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT name, position, type, default_expression, is_in_primary_key, comment FROM system.columns WHERE database = {} AND table = {} ORDER BY position",
                    q_lit(schema),
                    q_lit(table)
                ),
                Some(schema),
                true,
            )
            .await?;
        let mut columns = Vec::new();
        let mut pks = Vec::new();
        for r in extract_rows(&val) {
            let name = r.first().and_then(|x| x.as_str()).unwrap_or("").to_string();
            let pos = r.get(1).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0) as i32;
            let dt = r.get(2).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let def = r.get(3).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from);
            let is_pk = r.get(4).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0) != 0;
            let comment = r.get(5).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from);
            if is_pk { pks.push(name.clone()); }
            columns.push(ColumnInfo {
                name,
                ordinal_position: pos,
                nullable: dt.starts_with("Nullable("),
                udt_name: dt.clone(),
                data_type: dt,
                default_value: def,
                is_primary_key: is_pk,
                is_foreign_key: false,
                is_unique: false,
                is_identity: false,
                identity_generation: None,
                comment,
                fk_target_schema: None,
                fk_target_table: None,
                fk_target_column: None,
            });
        }
        Ok(TableDetails {
            schema: schema.into(),
            name: table.into(),
            is_view: false,
            is_materialized: false,
            comment: None,
            columns,
            primary_keys: pks,
            indexes: vec![],
            foreign_keys: vec![],
            constraints: vec![],
            triggers: vec![],
        })
    }

    pub async fn get_object_ddl(&self, schema: &str, name: &str) -> AppResult<String> {
        let (_, text) = self
            .run_raw(&format!("SHOW CREATE TABLE {}.{}", q_ident(schema), q_ident(name)), Some(schema), false)
            .await?;
        Ok(text.replace("\\n", "\n"))
    }

    pub async fn get_table_stats(&self, schema: &str, table: &str) -> AppResult<TableStats> {
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT coalesce(total_rows, 0), coalesce(total_bytes, 0), formatReadableSize(coalesce(total_bytes, 0)) FROM system.tables WHERE database = {} AND name = {}",
                    q_lit(schema), q_lit(table)
                ),
                Some(schema),
                true,
            )
            .await?;
        let r = extract_rows(&val).into_iter().next().unwrap_or_default();
        let rows_est = r.first().and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
        let bytes = r.get(1).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);
        let pretty = r.get(2).and_then(|x| x.as_str()).unwrap_or("0 B").to_string();
        Ok(TableStats {
            schema: schema.into(),
            name: table.into(),
            total_size_bytes: bytes,
            total_size_pretty: pretty.clone(),
            table_size_bytes: bytes,
            table_size_pretty: pretty,
            indexes_size_bytes: 0,
            indexes_size_pretty: "0 B".into(),
            toast_size_bytes: 0,
            toast_size_pretty: "0 B".into(),
            live_tuples: rows_est,
            dead_tuples: 0,
            seq_scan: 0,
            idx_scan: 0,
            n_tup_ins: rows_est,
            n_tup_upd: 0,
            n_tup_del: 0,
            last_vacuum: None,
            last_autovacuum: None,
            last_analyze: None,
            last_autoanalyze: None,
        })
    }

    pub async fn get_erd_graph(&self, schema: &str) -> AppResult<ErdGraph> {
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT table, name, type, is_in_primary_key FROM system.columns WHERE database = {} ORDER BY table, position",
                    q_lit(schema)
                ),
                Some(schema),
                true,
            )
            .await?;
        let mut by_table: BTreeMap<String, Vec<ErdColumn>> = BTreeMap::new();
        for r in extract_rows(&val) {
            let tbl = r.first().and_then(|x| x.as_str()).unwrap_or("").to_string();
            let col = r.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let dt = r.get(2).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let pk = r.get(3).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0) != 0;
            by_table.entry(tbl).or_default().push(ErdColumn {
                name: col,
                nullable: dt.starts_with("Nullable("),
                data_type: dt,
                is_primary_key: pk,
                is_foreign_key: false,
            });
        }
        let nodes = by_table
            .into_iter()
            .map(|(table, columns)| ErdNode {
                id: format!("{}.{}", schema, table),
                schema: schema.into(),
                table,
                estimated_rows: 0,
                columns,
            })
            .collect();
        Ok(ErdGraph { schema: schema.into(), nodes, edges: vec![] })
    }

    pub async fn get_autocomplete_catalog(&self, db: Option<&str>) -> AppResult<AutocompleteCatalog> {
        let target = db.unwrap_or(&self.profile.database);
        let (val, _) = self
            .run_raw(
                &format!(
                    "SELECT table, name, type, is_in_primary_key FROM system.columns WHERE database = {} ORDER BY table, position LIMIT 3000",
                    q_lit(target)
                ),
                Some(target),
                true,
            )
            .await?;
        let mut by_table: BTreeMap<String, Vec<AutocompleteColumn>> = BTreeMap::new();
        for r in extract_rows(&val) {
            let tbl = r.first().and_then(|x| x.as_str()).unwrap_or("").to_string();
            let col = r.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let dt = r.get(2).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let pk = r.get(3).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0) != 0;
            by_table.entry(tbl).or_default().push(AutocompleteColumn { name: col, data_type: dt, is_primary_key: pk });
        }
        let tables = by_table
            .into_iter()
            .map(|(name, columns)| AutocompleteTable {
                schema: target.into(),
                name,
                kind: "table".into(),
                columns,
            })
            .collect();
        Ok(AutocompleteCatalog {
            schemas: vec![target.into()],
            tables,
            functions: vec!["count", "sum", "avg", "min", "max", "uniq", "quantile", "toDate", "toDateTime", "groupArray", "if"]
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
    ) -> QueryExecutionResult {
        let t_all = Instant::now();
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
            let wants_json = {
                let u = st.sql.trim_start().to_ascii_uppercase();
                u.starts_with("SELECT") || u.starts_with("WITH") || u.starts_with("SHOW") || u.starts_with("DESCRIBE") || u.starts_with("DESC ") || u.starts_with("EXPLAIN")
            };
            match self.run_raw(&st.sql, database, wants_json).await {
                Ok((Some(v), _)) => {
                    let v_opt = Some(v);
                    let columns = extract_cols(&v_opt);
                    let mut rows = extract_rows(&v_opt);
                    let is_truncated = rows.len() > max_rows;
                    if is_truncated { rows.truncate(max_rows); }
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        command_tag: format!("SELECT {}", rows.len()),
                        columns, rows, affected_rows: None,
                        execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated, error: None,
                    });
                }
                Ok((None, _)) => {
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        columns: vec![], rows: vec![], affected_rows: None,
                        command_tag: "OK".into(),
                        execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated: false, error: None,
                    });
                }
                Err(e) => {
                    results.push(StatementResult {
                        index: idx, sql: st.sql.clone(), start_line: st.start_line,
                        columns: vec![], rows: vec![], affected_rows: None,
                        command_tag: "ERROR".into(),
                        execution_ms: t0.elapsed().as_millis() as u64,
                        is_truncated: false, error: Some(e.to_serialized()),
                    });
                    break;
                }
            }
        }
        QueryExecutionResult {
            query_id: query_id.into(),
            session_id: session_id.into(),
            statements: results,
            total_ms: t_all.elapsed().as_millis() as u64,
            in_transaction: false,
            tx_status: "idle".into(),
        }
    }

    pub async fn explain_query(&self, sql: &str, database: Option<&str>) -> AppResult<ExplainResult> {
        let t0 = Instant::now();
        let exp_sql = format!("EXPLAIN {}", sql.trim().trim_end_matches(';'));
        let (_, text) = self.run_raw(&exp_sql, database, false).await?;
        let children: Vec<Value> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::json!({ "Node Type": l.trim(), "Startup Cost": 0, "Total Cost": 1, "Plan Rows": 1 }))
            .collect();
        Ok(ExplainResult {
            plan_json: serde_json::json!([{ "Plan": { "Node Type": "ClickHouse Plan", "Plans": children } }]),
            execution_ms: t0.elapsed().as_millis() as u64,
            analyzed: false,
            raw_sql: exp_sql,
        })
    }

    pub async fn fetch_table_data(&self, req: &TableDataRequest) -> AppResult<TableDataResponse> {
        let t0 = Instant::now();
        let det = self.get_table_details(&req.schema, &req.table).await?;
        let qt = format!("{}.{}", q_ident(&req.schema), q_ident(&req.table));
        let (cnt_val, _) = self.run_raw(&format!("SELECT count() FROM {}", qt), Some(&req.schema), true).await?;
        let total = extract_rows(&cnt_val)
            .first()
            .and_then(|r| r.first())
            .and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok()))
            .unwrap_or(0);
        let limit = req.limit.clamp(1, 5000);
        let offset = req.offset.max(0);
        let sql = format!("SELECT * FROM {} LIMIT {} OFFSET {}", qt, limit, offset);
        let (val, _) = self.run_raw(&sql, Some(&req.schema), true).await?;
        let rows = extract_rows(&val);
        let ctids = vec![None; rows.len()];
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
            is_editable: false,
        })
    }

    pub async fn get_server_monitor(&self) -> AppResult<ServerMonitorSnapshot> {
        let (ver_val, _) = self.run_raw("SELECT version(), uptime()", None, true).await?;
        let vr = extract_rows(&ver_val).into_iter().next().unwrap_or_default();
        let version = vr.first().and_then(|x| x.as_str()).unwrap_or("ClickHouse").to_string();
        let uptime = vr.get(1).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0);

        let (proc_val, _) = self.run_raw("SELECT user, current_database, elapsed, query FROM system.processes LIMIT 100", None, true).await?;
        let active_sessions = extract_rows(&proc_val)
            .into_iter()
            .enumerate()
            .map(|(i, r)| ActivitySession {
                pid: (i + 1) as i32,
                user: r.first().and_then(|x| x.as_str()).unwrap_or("").into(),
                database: r.get(1).and_then(|x| x.as_str()).unwrap_or("").into(),
                application_name: "ClickHouse".into(),
                client_addr: "".into(),
                state: "active".into(),
                wait_event_type: None,
                wait_event: None,
                duration_ms: (r.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0) * 1000.0) as i64,
                query: r.get(3).and_then(|x| x.as_str()).unwrap_or("").into(),
            })
            .collect();

        let (sz_val, _) = self
            .run_raw("SELECT database, name, coalesce(total_bytes, 0), formatReadableSize(coalesce(total_bytes, 0)), coalesce(total_rows, 0) FROM system.tables WHERE database NOT IN ('system','information_schema') ORDER BY total_bytes DESC LIMIT 20", None, true)
            .await?;
        let top_tables = extract_rows(&sz_val)
            .into_iter()
            .map(|r| TableSizeEntry {
                schema: r.first().and_then(|x| x.as_str()).unwrap_or("").into(),
                name: r.get(1).and_then(|x| x.as_str()).unwrap_or("").into(),
                total_size_bytes: r.get(2).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0),
                total_size_pretty: r.get(3).and_then(|x| x.as_str()).unwrap_or("0 B").into(),
                estimated_rows: r.get(4).and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0),
            })
            .collect();

        Ok(ServerMonitorSnapshot {
            captured_at: chrono::Utc::now().to_rfc3339(),
            server_version: format!("ClickHouse {}", version),
            uptime_seconds: uptime,
            max_connections: 1000,
            active_sessions,
            locks: vec![],
            db_stats: DbStatSummary {
                database: self.profile.database.clone(),
                num_backends: 0,
                xact_commit: 0,
                xact_rollback: 0,
                blks_read: 0,
                blks_hit: 0,
                cache_hit_ratio: 100.0,
                size_bytes: 0,
                size_pretty: "—".into(),
                tup_inserted: 0,
                tup_updated: 0,
                tup_deleted: 0,
            },
            top_tables,
        })
    }

    pub async fn execute_ddl(&self, ddl: &str) -> AppResult<()> {
        if self.profile.read_only { return Err(AppError::ReadOnly); }
        self.run_raw(ddl, None, false).await?;
        Ok(())
    }

    pub async fn fetch_rows_for_export(&self, sql: &str, max_rows: usize) -> AppResult<(Vec<String>, Vec<Vec<Value>>)> {
        let (val, _) = self.run_raw(sql, None, true).await?;
        let cols: Vec<String> = extract_cols(&val).into_iter().map(|c| c.name).collect();
        let mut rows = extract_rows(&val);
        rows.truncate(max_rows);
        Ok((cols, rows))
    }
}

fn extract_cols(val: &Option<Value>) -> Vec<ResultColumn> {
    val.as_ref()
        .and_then(|v| v.get("meta"))
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .map(|c| ResultColumn {
                    name: c.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                    type_name: c.get("type").and_then(|x| x.as_str()).unwrap_or("").into(),
                    type_oid: 0,
                    table_oid: None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_rows(val: &Option<Value>) -> Vec<Vec<Value>> {
    val.as_ref()
        .and_then(|v| v.get("data"))
        .and_then(|d| d.as_array())
        .map(|arr| arr.iter().filter_map(|r| r.as_array().cloned()).collect())
        .unwrap_or_default()
}
