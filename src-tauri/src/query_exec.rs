use crate::error::{AppError, AppResult};
use crate::models::{
    BatchMutationResult, DesignerColumnSpec, ExplainResult, QueryExecutionResult,
    ResultColumn, RowMutation, SeedDemoResult, StatementResult, TableDataRequest,
    TableDataResponse, TableDesignerSpec,
};
use crate::pg_value::PgCellValue;
use crate::schema_introspect::{get_table_details, qualified_name, quote_ident, quote_literal};
use crate::sql_splitter::{is_mutating_statement, split_sql_statements};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::time::Instant;
use tokio_postgres::Client;

const DEFAULT_MAX_ROWS: usize = 5000;

/// Execute a multi-statement SQL script on the provided client session.
pub async fn execute_sql(
    client: &Client,
    sql: &str,
    query_id: &str,
    session_id: &str,
    read_only: bool,
    max_rows: Option<usize>,
) -> QueryExecutionResult {
    let limit = max_rows.unwrap_or(DEFAULT_MAX_ROWS).max(1);
    let started_all = Instant::now();
    let stmts = split_sql_statements(sql);
    let mut results = Vec::with_capacity(stmts.len());

    for (idx, stmt) in stmts.iter().enumerate() {
        let t0 = Instant::now();
        if read_only && is_mutating_statement(&stmt.sql) {
            results.push(StatementResult {
                index: idx,
                sql: stmt.sql.clone(),
                start_line: stmt.start_line,
                columns: Vec::new(),
                rows: Vec::new(),
                affected_rows: None,
                command_tag: "BLOCKED".into(),
                execution_ms: t0.elapsed().as_millis() as u64,
                is_truncated: false,
                error: Some(AppError::ReadOnly.to_serialized()),
            });
            break;
        }

        match client.query_raw(&stmt.sql, std::iter::empty::<String>()).await {
            Ok(stream) => {
                use futures_util::StreamExt;
                futures_util::pin_mut!(stream);
                let mut columns: Vec<ResultColumn> = Vec::new();
                let mut rows: Vec<Vec<Value>> = Vec::new();
                let mut is_truncated = false;
                let mut err_out = None;

                while let Some(item) = stream.next().await {
                    match item {
                        Ok(row) => {
                            if columns.is_empty() {
                                columns = row
                                    .columns()
                                    .iter()
                                    .map(|c| ResultColumn {
                                        name: c.name().to_string(),
                                        type_name: c.type_().name().to_string(),
                                        type_oid: c.type_().oid(),
                                        table_oid: c.table_oid(),
                                    })
                                    .collect();
                            }
                            if rows.len() < limit {
                                let mut vals = Vec::with_capacity(row.len());
                                for ci in 0..row.len() {
                                    let val = match row.try_get::<_, PgCellValue>(ci) {
                                        Ok(v) => v.0,
                                        Err(_) => Value::Null,
                                    };
                                    vals.push(val);
                                }
                                rows.push(vals);
                            } else {
                                is_truncated = true;
                            }
                        }
                        Err(e) => {
                            err_out = Some(AppError::from(e).to_serialized());
                            break;
                        }
                    }
                }

                let affected = stream.rows_affected();
                let has_cols = !columns.is_empty();
                let tag = if err_out.is_some() {
                    "ERROR".into()
                } else if has_cols {
                    format!("SELECT {}", rows.len())
                } else if let Some(n) = affected {
                    format!("OK ({} rows)", n)
                } else {
                    detect_command_tag(&stmt.sql)
                };

                let stop = err_out.is_some();
                results.push(StatementResult {
                    index: idx,
                    sql: stmt.sql.clone(),
                    start_line: stmt.start_line,
                    columns,
                    rows,
                    affected_rows: affected,
                    command_tag: tag,
                    execution_ms: t0.elapsed().as_millis() as u64,
                    is_truncated,
                    error: err_out,
                });
                if stop {
                    break;
                }
            }
            Err(e) => {
                // Fall back to simple_query if multi-command or utility stmt rejected extended protocol
                let app_err = AppError::from(e);
                results.push(StatementResult {
                    index: idx,
                    sql: stmt.sql.clone(),
                    start_line: stmt.start_line,
                    columns: Vec::new(),
                    rows: Vec::new(),
                    affected_rows: None,
                    command_tag: "ERROR".into(),
                    execution_ms: t0.elapsed().as_millis() as u64,
                    is_truncated: false,
                    error: Some(app_err.to_serialized()),
                });
                break;
            }
        }
    }

    let tx_status = query_tx_status(client).await;
    QueryExecutionResult {
        query_id: query_id.to_string(),
        session_id: session_id.to_string(),
        statements: results,
        total_ms: started_all.elapsed().as_millis() as u64,
        in_transaction: tx_status == "in_tx" || tx_status == "failed",
        tx_status,
    }
}

/// Checks whether the client session currently has an open transaction.
pub async fn query_tx_status(client: &Client) -> String {
    // Compare transaction id without assigning one if none active
    match client.simple_query("SELECT 1").await {
        Ok(_) => {
            // Best-effort check via pg_current_xact_id_if_assigned() on PG 13+
            match client
                .query_one("SELECT pg_current_xact_id_if_assigned() IS NOT NULL", &[])
                .await
            {
                Ok(r) => {
                    let active: bool = r.get(0);
                    if active {
                        "in_tx".into()
                    } else {
                        "idle".into()
                    }
                }
                Err(_) => "idle".into(),
            }
        }
        Err(e) => {
            if let Some(db) = e.as_db_error() {
                if db.code().code() == "25P02" {
                    return "failed".into();
                }
            }
            "idle".into()
        }
    }
}

fn detect_command_tag(sql: &str) -> String {
    sql.trim_start()
        .split_whitespace()
        .next()
        .unwrap_or("OK")
        .to_ascii_uppercase()
}

pub async fn explain_query(
    client: &Client,
    sql: &str,
    analyze: bool,
    read_only: bool,
) -> AppResult<ExplainResult> {
    let trimmed = sql.trim().trim_end_matches(';');
    if trimmed.is_empty() {
        return Err(AppError::Message("No SQL statement to explain.".into()));
    }
    if analyze && read_only && is_mutating_statement(trimmed) {
        return Err(AppError::ReadOnly);
    }
    let explain_sql = if analyze {
        format!("EXPLAIN (ANALYZE, BUFFERS, VERBOSE, FORMAT JSON) {}", trimmed)
    } else {
        format!("EXPLAIN (VERBOSE, FORMAT JSON) {}", trimmed)
    };
    let t0 = Instant::now();
    let row = client.query_one(&explain_sql, &[]).await?;
    let plan_val: Value = row.get(0);
    Ok(ExplainResult {
        plan_json: plan_val,
        execution_ms: t0.elapsed().as_millis() as u64,
        analyzed: analyze,
        raw_sql: explain_sql,
    })
}

pub async fn fetch_table_data(
    client: &Client,
    req: &TableDataRequest,
) -> AppResult<TableDataResponse> {
    let t0 = Instant::now();
    let details = get_table_details(client, &req.schema, &req.table).await?;
    let is_editable = !details.is_view;

    let col_types: HashMap<String, String> = details
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.data_type.clone()))
        .collect();

    // Build safe WHERE clause using parameters
    let mut where_parts: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();

    for f in &req.filters {
        if !col_types.contains_key(&f.column) {
            return Err(AppError::Message(format!(
                "Unknown filter column: {}",
                f.column
            )));
        }
        let col_q = quote_ident(&f.column);
        let op = f.operator.trim().to_ascii_uppercase();
        match op.as_str() {
            "IS NULL" => where_parts.push(format!("{} IS NULL", col_q)),
            "IS NOT NULL" => where_parts.push(format!("{} IS NOT NULL", col_q)),
            "IN" => {
                let items: Vec<&str> = f.value.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                if !items.is_empty() {
                    let mut placeholders = Vec::new();
                    for item in items {
                        params.push(item.to_string());
                        placeholders.push(format!("${}", params.len()));
                    }
                    where_parts.push(format!("{}::text IN ({})", col_q, placeholders.join(", ")));
                }
            }
            "=" | "!=" | "<>" | "<" | "<=" | ">" | ">=" | "ILIKE" | "NOT ILIKE" | "LIKE"
            | "NOT LIKE" => {
                params.push(f.value.clone());
                let idx = params.len();
                if matches!(op.as_str(), "ILIKE" | "NOT ILIKE" | "LIKE" | "NOT LIKE") {
                    where_parts.push(format!("{}::text {} ${}", col_q, op, idx));
                } else {
                    where_parts.push(format!("{}::text {} ${}", col_q, op, idx));
                }
            }
            _ => {
                return Err(AppError::Message(format!("Unsupported operator: {}", f.operator)));
            }
        }
    }

    let logic = if req.filter_logic.eq_ignore_ascii_case("OR") {
        " OR "
    } else {
        " AND "
    };
    let where_clause = if where_parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", where_parts.join(logic))
    };

    // Build safe ORDER BY
    let mut order_parts: Vec<String> = Vec::new();
    for s in &req.sort_by {
        if !col_types.contains_key(&s.column) {
            continue;
        }
        let dir = if s.direction.eq_ignore_ascii_case("DESC") {
            "DESC"
        } else {
            "ASC"
        };
        order_parts.push(format!("{} {}", quote_ident(&s.column), dir));
    }
    let order_clause = if order_parts.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", order_parts.join(", "))
    };

    let qname = qualified_name(&req.schema, &req.table);

    // Count query
    let count_sql = format!("SELECT COUNT(*)::bigint FROM {}{}", qname, where_clause);
    let param_refs: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = params
        .iter()
        .map(|s| s as &(dyn tokio_postgres::types::ToSql + Sync))
        .collect();
    let count_row = client.query_one(&count_sql, &param_refs).await?;
    let total_count: i64 = count_row.get(0);

    let limit = req.limit.clamp(1, 5000);
    let offset = req.offset.max(0);

    let select_list = details
        .columns
        .iter()
        .map(|c| quote_ident(&c.name))
        .collect::<Vec<_>>()
        .join(", ");

    let data_sql = if is_editable {
        format!(
            "SELECT ctid::text AS __dbvis_ctid, {} FROM {}{}{} LIMIT {} OFFSET {}",
            select_list, qname, where_clause, order_clause, limit, offset
        )
    } else {
        format!(
            "SELECT {} FROM {}{}{} LIMIT {} OFFSET {}",
            select_list, qname, where_clause, order_clause, limit, offset
        )
    };

    let raw_rows = client.query(&data_sql, &param_refs).await?;
    let mut rows = Vec::with_capacity(raw_rows.len());
    let mut ctids = Vec::with_capacity(raw_rows.len());

    let col_offset = if is_editable { 1 } else { 0 };
    for r in raw_rows {
        if is_editable {
            let ctid: Option<String> = r.try_get(0).ok();
            ctids.push(ctid);
        } else {
            ctids.push(None);
        }
        let mut vals = Vec::with_capacity(details.columns.len());
        for ci in 0..details.columns.len() {
            let val = match r.try_get::<_, PgCellValue>(ci + col_offset) {
                Ok(v) => v.0,
                Err(_) => Value::Null,
            };
            vals.push(val);
        }
        rows.push(vals);
    }

    Ok(TableDataResponse {
        schema: req.schema.clone(),
        table: req.table.clone(),
        columns: details.columns,
        primary_keys: details.primary_keys,
        rows,
        ctids,
        total_count,
        limit,
        offset,
        execution_ms: t0.elapsed().as_millis() as u64,
        executed_sql: data_sql,
        is_editable,
    })
}

fn json_to_sql_literal(val: &Value, pg_type: Option<&str>) -> String {
    match val {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            if let Some(t) = pg_type {
                let tl = t.to_ascii_lowercase();
                if tl == "bytea" && s.starts_with("\\x") {
                    return format!("'{}'::bytea", s.replace('\'', "''"));
                }
                if tl.starts_with("json") {
                    return format!("{}::{}", quote_literal(s), t);
                }
                if tl == "uuid" || tl.starts_with("timestamp") || tl == "date" || tl.starts_with("time") || tl == "interval" || tl.ends_with("[]") {
                    return format!("{}::{}", quote_literal(s), t);
                }
            }
            quote_literal(s)
        }
        Value::Array(_) | Value::Object(_) => {
            let json_str = serde_json::to_string(val).unwrap_or_else(|_| "{}".into());
            if let Some(t) = pg_type {
                let tl = t.to_ascii_lowercase();
                if tl.starts_with("json") {
                    return format!("{}::{}", quote_literal(&json_str), t);
                }
                if tl.ends_with("[]") {
                    if let Value::Array(arr) = val {
                        let elems: Vec<String> = arr
                            .iter()
                            .map(|el| json_to_sql_literal(el, None))
                            .collect();
                        return format!("ARRAY[{}]::{}", elems.join(", "), t);
                    }
                }
            }
            quote_literal(&json_str)
        }
    }
}

fn build_where_from_key(
    primary_keys: &[String],
    key_values: &Map<String, Value>,
    ctid: Option<&str>,
    col_types: &HashMap<String, String>,
) -> AppResult<String> {
    if !primary_keys.is_empty() && primary_keys.iter().all(|pk| key_values.contains_key(pk)) {
        let conds: Vec<String> = primary_keys
            .iter()
            .map(|pk| {
                let v = &key_values[pk];
                let t = col_types.get(pk).map(|s| s.as_str());
                if v.is_null() {
                    format!("{} IS NULL", quote_ident(pk))
                } else {
                    format!("{} = {}", quote_ident(pk), json_to_sql_literal(v, t))
                }
            })
            .collect();
        Ok(conds.join(" AND "))
    } else if let Some(tid) = ctid {
        Ok(format!("ctid = {}::tid", quote_literal(tid)))
    } else {
        Err(AppError::Message(
            "Cannot uniquely identify row: missing primary key values and ctid.".into(),
        ))
    }
}

pub async fn build_mutation_sql(
    client: &Client,
    schema: &str,
    table: &str,
    mutations: &[RowMutation],
) -> AppResult<Vec<(String, &'static str)>> {
    let details = get_table_details(client, schema, table).await?;
    if details.is_view {
        return Err(AppError::Message(
            "Direct row editing is not supported on views.".into(),
        ));
    }
    let col_types: HashMap<String, String> = details
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.data_type.clone()))
        .collect();
    let qname = qualified_name(schema, table);
    let mut statements = Vec::with_capacity(mutations.len());

    for m in mutations {
        match m {
            RowMutation::Insert { values } => {
                if values.is_empty() {
                    statements.push((format!("INSERT INTO {} DEFAULT VALUES", qname), "insert"));
                } else {
                    let mut cols = Vec::new();
                    let mut vals = Vec::new();
                    for (k, v) in values {
                        let t = col_types.get(k).map(|s| s.as_str());
                        cols.push(quote_ident(k));
                        vals.push(json_to_sql_literal(v, t));
                    }
                    statements.push((
                        format!(
                            "INSERT INTO {} ({}) VALUES ({})",
                            qname,
                            cols.join(", "),
                            vals.join(", ")
                        ),
                        "insert",
                    ));
                }
            }
            RowMutation::Update {
                key_values,
                ctid,
                changes,
            } => {
                if changes.is_empty() {
                    continue;
                }
                let mut sets = Vec::new();
                for (k, v) in changes {
                    let t = col_types.get(k).map(|s| s.as_str());
                    sets.push(format!("{} = {}", quote_ident(k), json_to_sql_literal(v, t)));
                }
                let where_sql =
                    build_where_from_key(&details.primary_keys, key_values, ctid.as_deref(), &col_types)?;
                statements.push((
                    format!("UPDATE {} SET {} WHERE {}", qname, sets.join(", "), where_sql),
                    "update",
                ));
            }
            RowMutation::Delete { key_values, ctid } => {
                let where_sql =
                    build_where_from_key(&details.primary_keys, key_values, ctid.as_deref(), &col_types)?;
                statements.push((format!("DELETE FROM {} WHERE {}", qname, where_sql), "delete"));
            }
        }
    }

    Ok(statements)
}

pub async fn preview_table_mutations(
    client: &Client,
    schema: &str,
    table: &str,
    mutations: &[RowMutation],
) -> AppResult<Vec<String>> {
    let stmts = build_mutation_sql(client, schema, table, mutations).await?;
    Ok(stmts.into_iter().map(|(s, _)| format!("{};", s)).collect())
}

pub async fn apply_table_mutations(
    client: &Client,
    schema: &str,
    table: &str,
    mutations: &[RowMutation],
    read_only: bool,
) -> AppResult<BatchMutationResult> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let t0 = Instant::now();
    let stmts = build_mutation_sql(client, schema, table, mutations).await?;
    if stmts.is_empty() {
        return Ok(BatchMutationResult {
            executed_sql: Vec::new(),
            affected_rows: 0,
            inserted: 0,
            updated: 0,
            deleted: 0,
            execution_ms: 0,
        });
    }

    client.batch_execute("BEGIN").await?;
    let mut executed_sql = Vec::with_capacity(stmts.len());
    let mut affected_rows = 0u64;
    let mut inserted = 0u64;
    let mut updated = 0u64;
    let mut deleted = 0u64;

    for (sql, kind) in stmts {
        match client.execute(&sql, &[]).await {
            Ok(n) => {
                affected_rows += n;
                match kind {
                    "insert" => inserted += n,
                    "update" => updated += n,
                    "delete" => deleted += n,
                    _ => {}
                }
                executed_sql.push(format!("{};", sql));
            }
            Err(e) => {
                let _ = client.batch_execute("ROLLBACK").await;
                return Err(AppError::from(e));
            }
        }
    }

    client.batch_execute("COMMIT").await?;
    Ok(BatchMutationResult {
        executed_sql,
        affected_rows,
        inserted,
        updated,
        deleted,
        execution_ms: t0.elapsed().as_millis() as u64,
    })
}

fn format_column_def(col: &DesignerColumnSpec) -> String {
    let mut s = format!("{} {}", quote_ident(&col.name), col.data_type.trim());
    if col.is_identity {
        s.push_str(" GENERATED BY DEFAULT AS IDENTITY");
    } else if let Some(ref def) = col.default_value {
        let d = def.trim();
        if !d.is_empty() {
            s.push_str(&format!(" DEFAULT {}", d));
        }
    }
    if !col.nullable || col.is_primary_key {
        s.push_str(" NOT NULL");
    }
    if col.is_unique && !col.is_primary_key {
        s.push_str(" UNIQUE");
    }
    s
}

pub fn generate_create_table_ddl(spec: &TableDesignerSpec) -> AppResult<String> {
    if spec.table.trim().is_empty() {
        return Err(AppError::Message("Table name is required.".into()));
    }
    if spec.columns.is_empty() {
        return Err(AppError::Message("At least one column is required.".into()));
    }
    let qname = qualified_name(&spec.schema, &spec.table);
    let mut lines: Vec<String> = Vec::new();
    for col in &spec.columns {
        lines.push(format!("    {}", format_column_def(col)));
    }
    let pks: Vec<String> = spec
        .columns
        .iter()
        .filter(|c| c.is_primary_key)
        .map(|c| quote_ident(&c.name))
        .collect();
    if !pks.is_empty() {
        lines.push(format!(
            "    CONSTRAINT {} PRIMARY KEY ({})",
            quote_ident(&format!("{}_pkey", spec.table)),
            pks.join(", ")
        ));
    }
    for fk in &spec.foreign_keys {
        if fk.source_columns.is_empty() || fk.target_columns.is_empty() {
            continue;
        }
        let name = if fk.name.trim().is_empty() {
            format!("fk_{}_{}", spec.table, fk.source_columns.join("_"))
        } else {
            fk.name.clone()
        };
        let src_cols = fk.source_columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
        let tgt_cols = fk.target_columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
        lines.push(format!(
            "    CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}) ON UPDATE {} ON DELETE {}",
            quote_ident(&name),
            src_cols,
            qualified_name(&fk.target_schema, &fk.target_table),
            tgt_cols,
            fk.on_update,
            fk.on_delete
        ));
    }
    for chk in &spec.checks {
        if chk.expression.trim().is_empty() {
            continue;
        }
        let name = if chk.name.trim().is_empty() {
            format!("chk_{}", spec.table)
        } else {
            chk.name.clone()
        };
        lines.push(format!(
            "    CONSTRAINT {} CHECK ({})",
            quote_ident(&name),
            chk.expression.trim()
        ));
    }

    let mut ddl = format!("CREATE TABLE {} (\n{}\n);\n", qname, lines.join(",\n"));
    if let Some(ref c) = spec.comment {
        if !c.trim().is_empty() {
            ddl.push_str(&format!("\nCOMMENT ON TABLE {} IS {};\n", qname, quote_literal(c)));
        }
    }
    for col in &spec.columns {
        if let Some(ref c) = col.comment {
            if !c.trim().is_empty() {
                ddl.push_str(&format!(
                    "COMMENT ON COLUMN {}.{} IS {};\n",
                    qname,
                    quote_ident(&col.name),
                    quote_literal(c)
                ));
            }
        }
    }
    for idx in &spec.indexes {
        if idx.columns.is_empty() {
            continue;
        }
        let name = if idx.name.trim().is_empty() {
            format!("idx_{}_{}", spec.table, idx.columns.join("_"))
        } else {
            idx.name.clone()
        };
        let unique = if idx.is_unique { "UNIQUE " } else { "" };
        let method = if idx.method.trim().is_empty() {
            "btree"
        } else {
            idx.method.trim()
        };
        let cols = idx.columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
        ddl.push_str(&format!(
            "CREATE {}INDEX {} ON {} USING {} ({});\n",
            unique,
            quote_ident(&name),
            qname,
            method,
            cols
        ));
    }

    Ok(ddl)
}

pub async fn generate_alter_table_ddl(
    client: &Client,
    spec: &TableDesignerSpec,
) -> AppResult<String> {
    let existing = get_table_details(client, &spec.schema, &spec.table).await?;
    let qname = qualified_name(&spec.schema, &spec.table);
    let mut stmts: Vec<String> = Vec::new();

    let existing_by_name: HashMap<String, _> = existing
        .columns
        .iter()
        .map(|c| (c.name.clone(), c))
        .collect();
    let mut kept_originals = std::collections::HashSet::new();

    for col in &spec.columns {
        if let Some(ref orig_name) = col.original_name {
            kept_originals.insert(orig_name.clone());
            if let Some(old) = existing_by_name.get(orig_name) {
                if orig_name != &col.name {
                    stmts.push(format!(
                        "ALTER TABLE {} RENAME COLUMN {} TO {};",
                        qname,
                        quote_ident(orig_name),
                        quote_ident(&col.name)
                    ));
                }
                if !old.data_type.eq_ignore_ascii_case(col.data_type.trim()) {
                    stmts.push(format!(
                        "ALTER TABLE {} ALTER COLUMN {} TYPE {};",
                        qname,
                        quote_ident(&col.name),
                        col.data_type.trim()
                    ));
                }
                if old.nullable != col.nullable {
                    if col.nullable {
                        stmts.push(format!(
                            "ALTER TABLE {} ALTER COLUMN {} DROP NOT NULL;",
                            qname,
                            quote_ident(&col.name)
                        ));
                    } else {
                        stmts.push(format!(
                            "ALTER TABLE {} ALTER COLUMN {} SET NOT NULL;",
                            qname,
                            quote_ident(&col.name)
                        ));
                    }
                }
                let old_def = old.default_value.as_deref().unwrap_or("").trim();
                let new_def = col.default_value.as_deref().unwrap_or("").trim();
                if old_def != new_def && !col.is_identity {
                    if new_def.is_empty() {
                        stmts.push(format!(
                            "ALTER TABLE {} ALTER COLUMN {} DROP DEFAULT;",
                            qname,
                            quote_ident(&col.name)
                        ));
                    } else {
                        stmts.push(format!(
                            "ALTER TABLE {} ALTER COLUMN {} SET DEFAULT {};",
                            qname,
                            quote_ident(&col.name),
                            new_def
                        ));
                    }
                }
                let old_comment = old.comment.as_deref().unwrap_or("");
                let new_comment = col.comment.as_deref().unwrap_or("");
                if old_comment != new_comment {
                    if new_comment.is_empty() {
                        stmts.push(format!(
                            "COMMENT ON COLUMN {}.{} IS NULL;",
                            qname,
                            quote_ident(&col.name)
                        ));
                    } else {
                        stmts.push(format!(
                            "COMMENT ON COLUMN {}.{} IS {};",
                            qname,
                            quote_ident(&col.name),
                            quote_literal(new_comment)
                        ));
                    }
                }
            }
        } else {
            stmts.push(format!(
                "ALTER TABLE {} ADD COLUMN {};",
                qname,
                format_column_def(col)
            ));
            if let Some(ref c) = col.comment {
                if !c.trim().is_empty() {
                    stmts.push(format!(
                        "COMMENT ON COLUMN {}.{} IS {};",
                        qname,
                        quote_ident(&col.name),
                        quote_literal(c)
                    ));
                }
            }
        }
    }

    // Dropped columns
    for old in &existing.columns {
        if !kept_originals.contains(&old.name) {
            stmts.push(format!(
                "ALTER TABLE {} DROP COLUMN {};",
                qname,
                quote_ident(&old.name)
            ));
        }
    }

    // Table comment
    let old_tc = existing.comment.as_deref().unwrap_or("");
    let new_tc = spec.comment.as_deref().unwrap_or("");
    if old_tc != new_tc {
        if new_tc.is_empty() {
            stmts.push(format!("COMMENT ON TABLE {} IS NULL;", qname));
        } else {
            stmts.push(format!(
                "COMMENT ON TABLE {} IS {};",
                qname,
                quote_literal(new_tc)
            ));
        }
    }

    // New indexes
    let existing_idx_names: std::collections::HashSet<&str> =
        existing.indexes.iter().map(|i| i.name.as_str()).collect();
    for idx in &spec.indexes {
        if !idx.name.is_empty() && !existing_idx_names.contains(idx.name.as_str()) && !idx.columns.is_empty() {
            let unique = if idx.is_unique { "UNIQUE " } else { "" };
            let method = if idx.method.trim().is_empty() { "btree" } else { idx.method.trim() };
            let cols = idx.columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
            stmts.push(format!(
                "CREATE {}INDEX {} ON {} USING {} ({});",
                unique,
                quote_ident(&idx.name),
                qname,
                method,
                cols
            ));
        }
    }

    // New foreign keys
    let existing_fk_names: std::collections::HashSet<&str> =
        existing.foreign_keys.iter().map(|f| f.name.as_str()).collect();
    for fk in &spec.foreign_keys {
        if !fk.name.is_empty() && !existing_fk_names.contains(fk.name.as_str()) && !fk.source_columns.is_empty() && !fk.target_columns.is_empty() {
            let src_cols = fk.source_columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
            let tgt_cols = fk.target_columns.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
            stmts.push(format!(
                "ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}) ON UPDATE {} ON DELETE {};",
                qname,
                quote_ident(&fk.name),
                src_cols,
                qualified_name(&fk.target_schema, &fk.target_table),
                tgt_cols,
                fk.on_update,
                fk.on_delete
            ));
        }
    }

    Ok(if stmts.is_empty() {
        "-- No schema changes detected.".into()
    } else {
        stmts.join("\n")
    })
}

pub async fn execute_ddl(client: &Client, ddl: &str, read_only: bool) -> AppResult<()> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    client.batch_execute(ddl).await?;
    Ok(())
}

pub async fn drop_object(
    client: &Client,
    object_type: &str,
    schema: &str,
    name: &str,
    cascade: bool,
    read_only: bool,
) -> AppResult<()> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let qn = qualified_name(schema, name);
    let casc = if cascade { " CASCADE" } else { "" };
    let sql = match object_type {
        "table" => format!("DROP TABLE {}{}", qn, casc),
        "view" => format!("DROP VIEW {}{}", qn, casc),
        "materialized_view" => format!("DROP MATERIALIZED VIEW {}{}", qn, casc),
        "sequence" => format!("DROP SEQUENCE {}{}", qn, casc),
        "enum" => format!("DROP TYPE {}{}", qn, casc),
        "schema" => format!("DROP SCHEMA {}{}", quote_ident(schema), casc),
        "function" => format!("DROP FUNCTION {}{}", qn, casc),
        "procedure" => format!("DROP PROCEDURE {}{}", qn, casc),
        _ => return Err(AppError::Message(format!("Cannot drop type: {}", object_type))),
    };
    client.batch_execute(&sql).await?;
    Ok(())
}

pub async fn truncate_table(
    client: &Client,
    schema: &str,
    table: &str,
    cascade: bool,
    read_only: bool,
) -> AppResult<()> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let sql = format!(
        "TRUNCATE TABLE {}{}",
        qualified_name(schema, table),
        if cascade { " CASCADE" } else { "" }
    );
    client.batch_execute(&sql).await?;
    Ok(())
}

pub async fn refresh_materialized_view(
    client: &Client,
    schema: &str,
    name: &str,
    read_only: bool,
) -> AppResult<()> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let sql = format!("REFRESH MATERIALIZED VIEW {}", qualified_name(schema, name));
    client.batch_execute(&sql).await?;
    Ok(())
}

pub async fn vacuum_analyze_table(
    client: &Client,
    schema: &str,
    table: &str,
    read_only: bool,
) -> AppResult<()> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let sql = format!("VACUUM ANALYZE {}", qualified_name(schema, table));
    client.batch_execute(&sql).await?;
    Ok(())
}

/// Seeds a rich `dbvis_demo` schema showcasing ENUM, JSONB, arrays, BYTEA, NUMERIC,
/// foreign keys, indexes, view, materialized view, function & trigger for instant exploration.
pub async fn seed_demo_schema(
    client: &Client,
    target_schema: Option<&str>,
    read_only: bool,
) -> AppResult<SeedDemoResult> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let t0 = Instant::now();
    let schema = target_schema.unwrap_or("dbvis_demo");
    let qs = quote_ident(schema);

    let ddl = format!(
        r#"
        DROP SCHEMA IF EXISTS {qs} CASCADE;
        CREATE SCHEMA {qs};

        CREATE TYPE {qs}.order_status AS ENUM ('pending', 'paid', 'shipped', 'delivered', 'cancelled');

        CREATE TABLE {qs}.customers (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            full_name TEXT NOT NULL,
            country TEXT NOT NULL,
            city TEXT,
            tags TEXT[] DEFAULT '{{}}'::text[],
            profile JSONB DEFAULT '{{}}'::jsonb,
            is_vip BOOLEAN NOT NULL DEFAULT FALSE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        COMMENT ON TABLE {qs}.customers IS 'Demo customer accounts with JSONB profile and tags array';

        CREATE TABLE {qs}.categories (
            id INT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            slug TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            description TEXT
        );

        CREATE TABLE {qs}.products (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            category_id INT NOT NULL REFERENCES {qs}.categories(id) ON DELETE RESTRICT,
            sku TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            price NUMERIC(12,2) NOT NULL CHECK (price >= 0),
            stock_qty INT NOT NULL DEFAULT 0 CHECK (stock_qty >= 0),
            metadata JSONB DEFAULT '{{}}'::jsonb,
            thumbnail BYTEA,
            active BOOLEAN NOT NULL DEFAULT TRUE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE INDEX idx_products_category ON {qs}.products (category_id);

        CREATE TABLE {qs}.orders (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            customer_id BIGINT NOT NULL REFERENCES {qs}.customers(id) ON DELETE CASCADE,
            order_number TEXT NOT NULL UNIQUE,
            status {qs}.order_status NOT NULL DEFAULT 'pending',
            total_amount NUMERIC(12,2) NOT NULL DEFAULT 0.00,
            shipping_address JSONB NOT NULL DEFAULT '{{}}'::jsonb,
            ordered_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE INDEX idx_orders_customer ON {qs}.orders (customer_id);
        CREATE INDEX idx_orders_status ON {qs}.orders (status);
        CREATE INDEX idx_orders_ordered_at ON {qs}.orders (ordered_at DESC);

        CREATE TABLE {qs}.order_items (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            order_id BIGINT NOT NULL REFERENCES {qs}.orders(id) ON DELETE CASCADE,
            product_id BIGINT NOT NULL REFERENCES {qs}.products(id) ON DELETE RESTRICT,
            quantity INT NOT NULL CHECK (quantity > 0),
            unit_price NUMERIC(12,2) NOT NULL CHECK (unit_price >= 0)
        );
        CREATE INDEX idx_order_items_order ON {qs}.order_items (order_id);
        CREATE INDEX idx_order_items_product ON {qs}.order_items (product_id);

        CREATE TABLE {qs}.reviews (
            id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
            product_id BIGINT NOT NULL REFERENCES {qs}.products(id) ON DELETE CASCADE,
            customer_id BIGINT NOT NULL REFERENCES {qs}.customers(id) ON DELETE CASCADE,
            rating SMALLINT NOT NULL CHECK (rating BETWEEN 1 AND 5),
            comment TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );

        CREATE OR REPLACE FUNCTION {qs}.touch_updated_at()
        RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            NEW.updated_at := NOW();
            RETURN NEW;
        END;
        $$;

        CREATE TRIGGER trg_customers_updated_at
            BEFORE UPDATE ON {qs}.customers
            FOR EACH ROW EXECUTE FUNCTION {qs}.touch_updated_at();

        CREATE TRIGGER trg_orders_updated_at
            BEFORE UPDATE ON {qs}.orders
            FOR EACH ROW EXECUTE FUNCTION {qs}.touch_updated_at();

        CREATE VIEW {qs}.v_order_summary AS
        SELECT
            o.id AS order_id,
            o.order_number,
            c.full_name AS customer_name,
            c.country,
            o.status,
            o.total_amount,
            COUNT(oi.id) AS item_count,
            o.ordered_at
        FROM {qs}.orders o
        JOIN {qs}.customers c ON c.id = o.customer_id
        LEFT JOIN {qs}.order_items oi ON oi.order_id = o.id
        GROUP BY o.id, o.order_number, c.full_name, c.country, o.status, o.total_amount, o.ordered_at;

        -- Seed categories
        INSERT INTO {qs}.categories (slug, name, description) VALUES
            ('laptops', 'Laptops & Workstations', 'Portable developer and creative machines'),
            ('monitors', 'Displays & Monitors', '4K and ultrawide studio displays'),
            ('keyboards', 'Mechanical Keyboards', 'Custom tactile and linear keyboards'),
            ('audio', 'Studio Audio', 'Headphones, DACs, and microphones'),
            ('storage', 'NVMe & Storage', 'High-speed external and internal drives');

        -- Seed products
        INSERT INTO {qs}.products (category_id, sku, name, price, stock_qty, metadata, thumbnail, active) VALUES
            (1, 'LAP-PRO-16', 'StudioBook Pro 16', 2499.00, 18, '{{"cpu":"M4 Max","ram_gb":36,"weight_kg":2.1}}', E'\\x89504e470d0a1a0a0000000d49484452', TRUE),
            (1, 'LAP-AIR-14', 'CloudAir 14', 1299.00, 42, '{{"cpu":"M4","ram_gb":16,"weight_kg":1.2}}', E'\\x89504e470d0a1a0a', TRUE),
            (1, 'LAP-DEV-15', 'LinuxBook Dev 15', 1699.50, 25, '{{"cpu":"Ryzen 9","ram_gb":32,"os":"Ubuntu"}}', NULL, TRUE),
            (2, 'MON-4K-32', 'Reference 32" 4K IPS', 899.99, 30, '{{"hz":144,"hdr":"600","panel":"IPS"}}', NULL, TRUE),
            (2, 'MON-UW-38', 'UltraWide 38" Curved', 1199.00, 14, '{{"hz":120,"ratio":"21:9"}}', NULL, TRUE),
            (2, 'MON-5K-27', 'RetinaView 27" 5K', 1499.00, 9, '{{"ppi":218,"glossy":true}}', NULL, TRUE),
            (3, 'KEY-75-AL', 'Krono 75 Aluminum', 229.00, 65, '{{"layout":"75%","switches":"Tactile","wireless":true}}', NULL, TRUE),
            (3, 'KEY-65-BR', 'Minimal 65 Brass', 289.50, 20, '{{"layout":"65%","switches":"Linear","gasket":true}}', NULL, TRUE),
            (3, 'KEY-SPLIT', 'ErgoSplit Ortho', 349.00, 12, '{{"split":true,"tenting":true}}', NULL, TRUE),
            (4, 'AUD-REF-1', 'Studio Open-Back Headphones', 399.00, 28, '{{"impedance":250,"open_back":true}}', NULL, TRUE),
            (4, 'AUD-MIC-X', 'Broadcast Dynamic Mic', 249.00, 50, '{{"xlr":true,"usb_c":true}}', NULL, TRUE),
            (4, 'AUD-DAC-2', 'Balanced USB DAC/Amp', 189.00, 34, '{{"snr_db":122}}', NULL, TRUE),
            (5, 'STR-NVME-2', 'HyperNVMe 2TB Gen5', 219.99, 90, '{{"read_mbs":12400,"write_mbs":11800}}', NULL, TRUE),
            (5, 'STR-NVME-4', 'HyperNVMe 4TB Gen5', 399.99, 44, '{{"read_mbs":12400,"write_mbs":11800}}', NULL, TRUE),
            (5, 'STR-TB4-2', 'PocketSSD 2TB TB4', 279.00, 38, '{{"ip67":true,"interface":"Thunderbolt 4"}}', NULL, TRUE);

        -- Seed 30 customers
        INSERT INTO {qs}.customers (email, full_name, country, city, tags, profile, is_vip, created_at)
        SELECT
            'user' || g || '@example.com',
            (ARRAY['Ayse Yilmaz','Mehmet Kaya','Elif Demir','Can Ozkan','Zeynep Celik','Emre Sahin','Selin Aydin','Burak Yildiz','Deniz Arslan','Murat Dogan'])[1 + (g % 10)] || ' #' || g,
            (ARRAY['Turkey','Germany','Netherlands','United Kingdom','United States'])[1 + (g % 5)],
            (ARRAY['Istanbul','Berlin','Amsterdam','London','New York','Ankara','Munich','Izmir'])[1 + (g % 8)],
            CASE WHEN g % 3 = 0 THEN ARRAY['enterprise','postgres'] ELSE ARRAY['developer'] END,
            jsonb_build_object('tier', CASE WHEN g % 4 = 0 THEN 'gold' ELSE 'standard' END, 'newsletter', (g % 2 = 0)),
            (g % 4 = 0),
            NOW() - ((g * 7) || ' days')::interval
        FROM generate_series(1, 30) AS g;

        -- Seed 90 orders
        INSERT INTO {qs}.orders (customer_id, order_number, status, shipping_address, ordered_at)
        SELECT
            1 + ((g * 7) % 30),
            'ORD-' || LPAD(g::text, 5, '0'),
            (ARRAY['pending','paid','shipped','delivered','cancelled'])[1 + (g % 5)]::{qs}.order_status,
            jsonb_build_object('city', (ARRAY['Istanbul','Berlin','Amsterdam','London','Austin'])[1 + (g % 5)], 'zip', '3400' || (g % 9)),
            NOW() - (((g * 3) % 180) || ' days')::interval - ((g % 12) || ' hours')::interval
        FROM generate_series(1, 90) AS g;

        -- Seed ~180 order items
        INSERT INTO {qs}.order_items (order_id, product_id, quantity, unit_price)
        SELECT
            o.id,
            p.id,
            1 + ((o.id + p.id) % 3)::int,
            p.price
        FROM {qs}.orders o
        JOIN {qs}.products p ON p.id = 1 + ((o.id * 3) % 15)
        UNION ALL
        SELECT
            o.id,
            p.id,
            1 + (o.id % 2)::int,
            p.price
        FROM {qs}.orders o
        JOIN {qs}.products p ON p.id = 1 + ((o.id * 5 + 2) % 15)
        WHERE o.id % 2 = 0;

        -- Update order totals
        UPDATE {qs}.orders o
        SET total_amount = sub.total
        FROM (
            SELECT order_id, SUM(quantity * unit_price) AS total
            FROM {qs}.order_items
            GROUP BY order_id
        ) sub
        WHERE o.id = sub.order_id;

        -- Seed 45 reviews
        INSERT INTO {qs}.reviews (product_id, customer_id, rating, comment, created_at)
        SELECT
            1 + ((g * 2) % 15),
            1 + ((g * 5) % 30),
            (3 + (g % 3))::smallint,
            (ARRAY['Excellent build quality!','Works flawlessly with PostgreSQL workloads.','Great value for money.','Fast shipping and solid packaging.','Minor quirk on first setup, love it now.'])[1 + (g % 5)],
            NOW() - ((g * 2) || ' days')::interval
        FROM generate_series(1, 45) AS g;

        CREATE MATERIALIZED VIEW {qs}.mv_monthly_revenue AS
        SELECT
            DATE_TRUNC('month', ordered_at)::date AS month,
            status::text AS status,
            COUNT(*)::bigint AS order_count,
            COALESCE(SUM(total_amount), 0)::numeric(14,2) AS revenue
        FROM {qs}.orders
        GROUP BY DATE_TRUNC('month', ordered_at)::date, status::text
        ORDER BY month DESC, status;

        ANALYZE {qs}.customers, {qs}.categories, {qs}.products, {qs}.orders, {qs}.order_items, {qs}.reviews;
        "#
    );

    client.batch_execute(&ddl).await?;

    let count_row = client
        .query_one(
            &format!(
                "SELECT ((SELECT COUNT(*) FROM {qs}.customers) + (SELECT COUNT(*) FROM {qs}.categories) + (SELECT COUNT(*) FROM {qs}.products) + (SELECT COUNT(*) FROM {qs}.orders) + (SELECT COUNT(*) FROM {qs}.order_items) + (SELECT COUNT(*) FROM {qs}.reviews))::bigint"
            ),
            &[],
        )
        .await?;
    let rows_inserted: i64 = count_row.get(0);

    Ok(SeedDemoResult {
        schema: schema.to_string(),
        tables_created: 6,
        rows_inserted: rows_inserted as usize,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}
