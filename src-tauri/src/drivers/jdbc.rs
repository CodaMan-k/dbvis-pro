use crate::drivers::catalog::{detect_java, drivers_dir, get_driver_descriptor};
use crate::error::{AppError, AppResult};
use crate::models::{
    ActiveConnectionInfo, AutocompleteCatalog, ColumnInfo, ConnectionProfile, DatabaseInfo,
    ErdGraph, QueryExecutionResult, ResultColumn, SchemaInfo, SchemaObjects, StatementResult,
    TableDataRequest, TableDataResponse, TableSummary, TestConnectionResult,
};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

/// Minimal zero-dependency Java 11+ JDBC bridge executed via `java -cp <jar> JdbcBridge.java`.
/// Reads a single-line JSON request from stdin (or env) and writes a JSON response to stdout.
const JDBC_BRIDGE_JAVA: &str = r#"
import java.sql.*;
import java.util.*;
import java.io.*;

public class JdbcBridge {
    static String esc(String s) {
        if (s == null) return "null";
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': sb.append("\\\""); break;
                case '\\': sb.append("\\\\"); break;
                case '\b': sb.append("\\b"); break;
                case '\f': sb.append("\\f"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                default:
                    if (c < 0x20) sb.append(String.format("\\u%04x", (int)c));
                    else sb.append(c);
            }
        }
        sb.append("\"");
        return sb.toString();
    }

    static String valToJson(Object v) {
        if (v == null) return "null";
        if (v instanceof Boolean) return v.toString();
        if (v instanceof Number) return v.toString();
        if (v instanceof byte[]) {
            byte[] b = (byte[]) v;
            StringBuilder hx = new StringBuilder("\"\\\\x");
            for (byte x : b) hx.append(String.format("%02x", x));
            hx.append("\"");
            return hx.toString();
        }
        return esc(v.toString());
    }

    public static void main(String[] args) throws Exception {
        String action = System.getenv("DBVIS_ACTION");
        String url = System.getenv("DBVIS_URL");
        String user = System.getenv("DBVIS_USER");
        String pass = System.getenv("DBVIS_PASS");
        String driverClass = System.getenv("DBVIS_DRIVER_CLASS");
        String sql = System.getenv("DBVIS_SQL");
        String schema = System.getenv("DBVIS_SCHEMA");
        String table = System.getenv("DBVIS_TABLE");
        int maxRows = 5000;
        try { if (System.getenv("DBVIS_MAX_ROWS") != null) maxRows = Integer.parseInt(System.getenv("DBVIS_MAX_ROWS")); } catch (Exception ignored) {}

        try {
            if (driverClass != null && !driverClass.isEmpty()) {
                Class.forName(driverClass);
            }
            Properties props = new Properties();
            if (user != null && !user.isEmpty()) props.setProperty("user", user);
            if (pass != null && !pass.isEmpty()) props.setProperty("password", pass);

            try (Connection conn = DriverManager.getConnection(url, props)) {
                DatabaseMetaData md = conn.getMetaData();
                if ("test".equals(action)) {
                    System.out.println("{\"ok\":true,\"version\":" + esc(md.getDatabaseProductName() + " " + md.getDatabaseProductVersion()) + ",\"user\":" + esc(md.getUserName()) + ",\"catalog\":" + esc(conn.getCatalog()) + "}");
                } else if ("databases".equals(action)) {
                    List<String> out = new ArrayList<>();
                    try (ResultSet rs = md.getCatalogs()) {
                        while (rs.next()) out.add("{\"name\":" + esc(rs.getString(1)) + "}");
                    }
                    System.out.println("{\"databases\":[" + String.join(",", out) + "]}");
                } else if ("schemas".equals(action)) {
                    List<String> out = new ArrayList<>();
                    try (ResultSet rs = md.getSchemas()) {
                        while (rs.next()) out.add("{\"name\":" + esc(rs.getString(1)) + "}");
                    }
                    System.out.println("{\"schemas\":[" + String.join(",", out) + "]}");
                } else if ("objects".equals(action)) {
                    List<String> tables = new ArrayList<>();
                    List<String> views = new ArrayList<>();
                    try (ResultSet rs = md.getTables(conn.getCatalog(), schema, "%", new String[]{"TABLE", "VIEW"})) {
                        while (rs.next()) {
                            String name = rs.getString("TABLE_NAME");
                            String type = rs.getString("TABLE_TYPE");
                            if ("VIEW".equalsIgnoreCase(type)) views.add(esc(name));
                            else tables.add(esc(name));
                        }
                    }
                    System.out.println("{\"tables\":[" + String.join(",", tables) + "],\"views\":[" + String.join(",", views) + "]}");
                } else if ("columns".equals(action)) {
                    List<String> cols = new ArrayList<>();
                    Set<String> pks = new HashSet<>();
                    try (ResultSet rs = md.getPrimaryKeys(conn.getCatalog(), schema, table)) {
                        while (rs.next()) pks.add(rs.getString("COLUMN_NAME"));
                    }
                    try (ResultSet rs = md.getColumns(conn.getCatalog(), schema, table, "%")) {
                        int pos = 1;
                        while (rs.next()) {
                            String cn = rs.getString("COLUMN_NAME");
                            String dt = rs.getString("TYPE_NAME");
                            boolean nu = rs.getInt("NULLABLE") != DatabaseMetaData.columnNoNulls;
                            boolean pk = pks.contains(cn);
                            cols.add("{\"name\":" + esc(cn) + ",\"type\":" + esc(dt) + ",\"nullable\":" + nu + ",\"pk\":" + pk + ",\"pos\":" + (pos++) + "}");
                        }
                    }
                    System.out.println("{\"columns\":[" + String.join(",", cols) + "]}");
                } else if ("query".equals(action)) {
                    try (Statement st = conn.createStatement()) {
                        st.setMaxRows(maxRows);
                        boolean hasRs = st.execute(sql);
                        if (hasRs) {
                            try (ResultSet rs = st.getResultSet()) {
                                ResultSetMetaData rmd = rs.getMetaData();
                                int cc = rmd.getColumnCount();
                                List<String> colJson = new ArrayList<>();
                                for (int i = 1; i <= cc; i++) {
                                    colJson.add("{\"name\":" + esc(rmd.getColumnLabel(i)) + ",\"type\":" + esc(rmd.getColumnTypeName(i)) + "}");
                                }
                                List<String> rowJson = new ArrayList<>();
                                int count = 0;
                                while (rs.next() && count < maxRows) {
                                    List<String> vals = new ArrayList<>();
                                    for (int i = 1; i <= cc; i++) vals.add(valToJson(rs.getObject(i)));
                                    rowJson.add("[" + String.join(",", vals) + "]");
                                    count++;
                                }
                                System.out.println("{\"columns\":[" + String.join(",", colJson) + "],\"rows\":[" + String.join(",", rowJson) + "],\"affected\":null}");
                            }
                        } else {
                            System.out.println("{\"columns\":[],\"rows\":[],\"affected\":" + st.getUpdateCount() + "}");
                        }
                    }
                }
            }
        } catch (Throwable t) {
            String msg = t.getClass().getSimpleName() + ": " + (t.getMessage() != null ? t.getMessage() : "");
            System.out.println("{\"error\":" + esc(msg) + "}");
        }
    }
}
"#;

fn ensure_bridge_file() -> AppResult<PathBuf> {
    let dir = drivers_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join("JdbcBridge.java");
    if !path.exists() {
        let mut f = fs::File::create(&path)?;
        f.write_all(JDBC_BRIDGE_JAVA.as_bytes())?;
    }
    Ok(path)
}

fn resolve_jdbc_params(profile: &ConnectionProfile) -> AppResult<(String, String, String)> {
    let desc = get_driver_descriptor(&profile.driver);
    let jar_path = if !profile.jdbc_jar_path.trim().is_empty() {
        profile.jdbc_jar_path.trim().to_string()
    } else if let Some(ref d) = desc {
        d.jar_path.clone().unwrap_or_default()
    } else {
        String::new()
    };

    if jar_path.is_empty() || !PathBuf::from(&jar_path).exists() {
        let name = desc.as_ref().map(|d| d.name.as_str()).unwrap_or(&profile.driver);
        return Err(AppError::Message(format!(
            "JDBC driver JAR for {} is not installed yet. Open 'Drivers' in the top bar to download it from Maven Central or pick a local .jar file.",
            name
        )));
    }

    let (java_ok, _) = detect_java();
    if !java_ok {
        return Err(AppError::Message(
            "Java Runtime (Java 11+) is required for JDBC bridge drivers. Install JDK/JRE (e.g. `brew install openjdk`) or use a built-in native driver (PostgreSQL, MySQL, SQLite, SQL Server, ClickHouse).".into()
        ));
    }

    let driver_class = if !profile.jdbc_driver_class.trim().is_empty() {
        profile.jdbc_driver_class.trim().to_string()
    } else {
        desc.as_ref()
            .and_then(|d| d.jdbc_driver_class.clone())
            .unwrap_or_default()
    };

    let url = if !profile.jdbc_url.trim().is_empty() {
        profile.jdbc_url.trim().to_string()
    } else if let Some(tpl) = desc.as_ref().and_then(|d| d.jdbc_url_template.clone()) {
        tpl.replace("{host}", profile.host.trim())
            .replace("{port}", &profile.port.to_string())
            .replace("{database}", profile.database.trim())
            .replace("{file_path}", profile.file_path.trim())
    } else {
        return Err(AppError::Message("JDBC URL is required.".into()));
    };

    Ok((jar_path, driver_class, url))
}

fn run_bridge(
    profile: &ConnectionProfile,
    action: &str,
    sql: Option<&str>,
    schema: Option<&str>,
    table: Option<&str>,
    max_rows: usize,
) -> AppResult<Value> {
    let (jar_path, driver_class, url) = resolve_jdbc_params(profile)?;
    let bridge_path = ensure_bridge_file()?;

    let mut cmd = Command::new("java");
    cmd.arg("-cp")
        .arg(&jar_path)
        .arg(&bridge_path)
        .env("DBVIS_ACTION", action)
        .env("DBVIS_URL", &url)
        .env("DBVIS_USER", &profile.username)
        .env("DBVIS_PASS", &profile.password)
        .env("DBVIS_DRIVER_CLASS", &driver_class)
        .env("DBVIS_MAX_ROWS", max_rows.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(s) = sql {
        cmd.env("DBVIS_SQL", s);
    }
    if let Some(sch) = schema {
        cmd.env("DBVIS_SCHEMA", sch);
    }
    if let Some(tbl) = table {
        cmd.env("DBVIS_TABLE", tbl);
    }

    let output = cmd
        .output()
        .map_err(|e| AppError::Message(format!("Failed to launch Java JDBC bridge: {}", e)))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if stdout.is_empty() {
        return Err(AppError::Message(if stderr.is_empty() {
            "JDBC bridge returned empty output.".into()
        } else {
            format!("JDBC bridge error: {}", stderr)
        }));
    }

    let json_line = stdout.lines().last().unwrap_or(&stdout);
    let parsed: Value = serde_json::from_str(json_line)
        .map_err(|e| AppError::Message(format!("Invalid JDBC JSON response: {} ({})", e, json_line)))?;
    if let Some(err) = parsed.get("error").and_then(|v| v.as_str()) {
        return Err(AppError::Message(err.to_string()));
    }
    Ok(parsed)
}

#[derive(Clone)]
pub struct JdbcConnectionHandle {
    pub profile: ConnectionProfile,
}

impl JdbcConnectionHandle {
    pub async fn test_connection(profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        let p = profile.clone();
        let t0 = Instant::now();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "test", None, None, None, 1))
            .await
            .map_err(|e| AppError::Message(e.to_string()))??;
        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: val.get("version").and_then(|v| v.as_str()).unwrap_or("JDBC").into(),
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used: false,
            ssh_used: false,
            database: val.get("catalog").and_then(|v| v.as_str()).unwrap_or(&profile.database).into(),
            current_user: val.get("user").and_then(|v| v.as_str()).unwrap_or(&profile.username).into(),
        })
    }

    pub async fn connect(profile: ConnectionProfile) -> AppResult<(Self, ActiveConnectionInfo)> {
        let test = Self::test_connection(&profile).await?;
        let info = ActiveConnectionInfo {
            connection_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            driver: profile.driver.clone(),
            database: test.database,
            server_version: test.server_version,
            current_user: test.current_user,
            ssl_used: false,
            ssh_used: false,
            read_only: profile.read_only,
            latency_ms: test.latency_ms,
        };
        Ok((Self { profile }, info))
    }

    pub async fn list_databases(&self) -> AppResult<Vec<DatabaseInfo>> {
        let p = self.profile.clone();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "databases", None, None, None, 1000))
            .await
            .map_err(|e| AppError::Message(e.to_string()))??;
        let arr = val.get("databases").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
            .map(|name| DatabaseInfo {
                name,
                owner: String::new(),
                encoding: String::new(),
                size_bytes: 0,
                size_pretty: "—".into(),
            })
            .collect())
    }

    pub async fn list_schemas(&self) -> AppResult<Vec<SchemaInfo>> {
        let p = self.profile.clone();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "schemas", None, None, None, 1000))
            .await
            .map_err(|e| AppError::Message(e.to_string()))??;
        let arr = val.get("schemas").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let schemas: Vec<SchemaInfo> = arr
            .into_iter()
            .filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
            .map(|name| SchemaInfo {
                name,
                owner: String::new(),
                table_count: 0,
                view_count: 0,
            })
            .collect();
        Ok(if schemas.is_empty() {
            vec![SchemaInfo {
                name: "default".into(),
                owner: String::new(),
                table_count: 0,
                view_count: 0,
            }]
        } else {
            schemas
        })
    }

    pub async fn list_schema_objects(&self, schema: &str) -> AppResult<SchemaObjects> {
        let p = self.profile.clone();
        let sch = schema.to_string();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "objects", None, Some(&sch), None, 1000))
            .await
            .map_err(|e| AppError::Message(e.to_string()))??;
        let tables = val
            .get("tables")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(String::from))
            .map(|name| TableSummary {
                schema: schema.into(),
                name,
                estimated_rows: 0,
                total_size_pretty: "—".into(),
                total_size_bytes: 0,
                comment: None,
            })
            .collect();
        let views = val
            .get("views")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(String::from))
            .map(|name| crate::models::ViewInfo {
                schema: schema.into(),
                name,
                is_materialized: false,
                owner: String::new(),
                comment: None,
            })
            .collect();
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

    pub async fn get_table_columns(&self, schema: &str, table: &str) -> AppResult<Vec<ColumnInfo>> {
        let p = self.profile.clone();
        let s = schema.to_string();
        let t = table.to_string();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "columns", None, Some(&s), Some(&t), 1000))
            .await
            .map_err(|e| AppError::Message(e.to_string()))??;
        let arr = val.get("columns").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|c| ColumnInfo {
                name: c.get("name").and_then(|v| v.as_str()).unwrap_or("").into(),
                ordinal_position: c.get("pos").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                data_type: c.get("type").and_then(|v| v.as_str()).unwrap_or("").into(),
                udt_name: c.get("type").and_then(|v| v.as_str()).unwrap_or("").into(),
                nullable: c.get("nullable").and_then(|v| v.as_bool()).unwrap_or(true),
                default_value: None,
                is_primary_key: c.get("pk").and_then(|v| v.as_bool()).unwrap_or(false),
                is_foreign_key: false,
                is_unique: false,
                is_identity: false,
                identity_generation: None,
                comment: None,
                fk_target_schema: None,
                fk_target_table: None,
                fk_target_column: None,
            })
            .collect())
    }

    pub async fn execute_sql(
        &self,
        sql: &str,
        query_id: &str,
        session_id: &str,
        max_rows: usize,
    ) -> AppResult<QueryExecutionResult> {
        let t0 = Instant::now();
        let p = self.profile.clone();
        let s = sql.to_string();
        let val = tokio::task::spawn_blocking(move || run_bridge(&p, "query", Some(&s), None, None, max_rows))
            .await
            .map_err(|e| AppError::Message(e.to_string()))?;
        let elapsed = t0.elapsed().as_millis() as u64;

        let stmt = match val {
            Ok(v) => {
                let cols: Vec<ResultColumn> = v
                    .get("columns")
                    .and_then(|c| c.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| ResultColumn {
                        name: c.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                        type_name: c.get("type").and_then(|x| x.as_str()).unwrap_or("").into(),
                        type_oid: 0,
                        table_oid: None,
                    })
                    .collect();
                let rows: Vec<Vec<Value>> = v
                    .get("rows")
                    .and_then(|r| r.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|r| r.as_array().cloned())
                    .collect();
                let affected = v.get("affected").and_then(|a| a.as_u64());
                let tag = if !cols.is_empty() {
                    format!("SELECT {}", rows.len())
                } else if let Some(n) = affected {
                    format!("OK ({} rows)", n)
                } else {
                    "OK".into()
                };
                StatementResult {
                    index: 0,
                    sql: sql.to_string(),
                    start_line: 1,
                    columns: cols,
                    rows,
                    affected_rows: affected,
                    command_tag: tag,
                    execution_ms: elapsed,
                    is_truncated: false,
                    error: None,
                }
            }
            Err(e) => StatementResult {
                index: 0,
                sql: sql.to_string(),
                start_line: 1,
                columns: vec![],
                rows: vec![],
                affected_rows: None,
                command_tag: "ERROR".into(),
                execution_ms: elapsed,
                is_truncated: false,
                error: Some(e.to_serialized()),
            },
        };

        Ok(QueryExecutionResult {
            query_id: query_id.into(),
            session_id: session_id.into(),
            statements: vec![stmt],
            total_ms: elapsed,
            in_transaction: false,
            tx_status: "idle".into(),
        })
    }

    pub async fn fetch_table_data(&self, req: &TableDataRequest) -> AppResult<TableDataResponse> {
        let cols = self.get_table_columns(&req.schema, &req.table).await?;
        let pks: Vec<String> = cols.iter().filter(|c| c.is_primary_key).map(|c| c.name.clone()).collect();
        let target = if req.schema.is_empty() || req.schema == "default" {
            req.table.clone()
        } else {
            format!("{}.{}", req.schema, req.table)
        };
        let sql = format!("SELECT * FROM {}", target);
        let res = self.execute_sql(&sql, "tbl", "tbl", req.limit.clamp(1, 5000) as usize).await?;
        let st = &res.statements[0];
        if let Some(ref e) = st.error {
            return Err(AppError::Message(e.message.clone()));
        }
        let ctids = vec![None; st.rows.len()];
        let total = st.rows.len() as i64;
        Ok(TableDataResponse {
            schema: req.schema.clone(),
            table: req.table.clone(),
            columns: cols,
            primary_keys: pks,
            rows: st.rows.clone(),
            ctids,
            total_count: total,
            limit: req.limit,
            offset: 0,
            execution_ms: res.total_ms,
            executed_sql: sql,
            is_editable: false,
        })
    }

    pub async fn get_erd_graph(&self, schema: &str) -> AppResult<ErdGraph> {
        let objs = self.list_schema_objects(schema).await?;
        let nodes = objs
            .tables
            .into_iter()
            .map(|t| crate::models::ErdNode {
                id: format!("{}.{}", schema, t.name),
                schema: schema.into(),
                table: t.name,
                estimated_rows: 0,
                columns: vec![],
            })
            .collect();
        Ok(ErdGraph {
            schema: schema.into(),
            nodes,
            edges: vec![],
        })
    }

    pub async fn get_autocomplete_catalog(&self) -> AppResult<AutocompleteCatalog> {
        let schemas = self.list_schemas().await?;
        Ok(AutocompleteCatalog {
            schemas: schemas.into_iter().map(|s| s.name).collect(),
            tables: vec![],
            functions: vec![],
        })
    }

    pub async fn fetch_rows_for_export(
        &self,
        sql: &str,
        max_rows: usize,
    ) -> AppResult<(Vec<String>, Vec<Vec<Value>>)> {
        let res = self.execute_sql(sql, "exp", "exp", max_rows).await?;
        let st = &res.statements[0];
        if let Some(ref e) = st.error {
            return Err(AppError::Message(e.message.clone()));
        }
        Ok((st.columns.iter().map(|c| c.name.clone()).collect(), st.rows.clone()))
    }
}

pub fn _unused_json_marker() -> Value {
    json!(null)
}
