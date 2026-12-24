use crate::error::{AppError, AppResult};
use crate::models::{
    ExportConfig, ExportResult, ImportColumnGuess, ImportConfig, ImportPreview, ImportResult,
};
use crate::pg_value::PgCellValue;
use crate::schema_introspect::{qualified_name, quote_ident, quote_literal};
use rust_xlsxwriter::{Format, Workbook};
use serde_json::Value;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;
use tokio_postgres::Client;

fn value_to_plain_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn value_to_sql_literal(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quote_literal(s),
        other => quote_literal(&serde_json::to_string(other).unwrap_or_default()),
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub async fn export_data(client: &Client, cfg: &ExportConfig) -> AppResult<ExportResult> {
    let t0 = Instant::now();
    let max_rows = cfg.max_rows.unwrap_or(100_000).max(1) as usize;

    let (query, target_table_name) = if let (Some(sch), Some(tbl)) = (&cfg.schema, &cfg.table) {
        let qn = qualified_name(sch, tbl);
        (format!("SELECT * FROM {} LIMIT {}", qn, max_rows), qn)
    } else if let Some(sql) = &cfg.sql {
        let trimmed = sql.trim().trim_end_matches(';');
        if trimmed.is_empty() {
            return Err(AppError::Message("No SQL provided for export.".into()));
        }
        (trimmed.to_string(), "\"exported_table\"".to_string())
    } else {
        return Err(AppError::Message(
            "Provide either schema/table or sql for export.".into(),
        ));
    };

    let rows_raw = client.query(&query, &[]).await?;
    let col_names: Vec<String> = if let Some(first) = rows_raw.first() {
        first.columns().iter().map(|c| c.name().to_string()).collect()
    } else {
        let stmt = client.prepare(&query).await?;
        stmt.columns().iter().map(|c| c.name().to_string()).collect()
    };

    let mut rows: Vec<Vec<Value>> = Vec::with_capacity(rows_raw.len().min(max_rows));
    for r in rows_raw.into_iter().take(max_rows) {
        let mut vals = Vec::with_capacity(col_names.len());
        for i in 0..col_names.len() {
            vals.push(r.try_get::<_, PgCellValue>(i).map(|v| v.0).unwrap_or(Value::Null));
        }
        rows.push(vals);
    }

    write_rows_to_file(&col_names, &rows, &target_table_name, cfg, t0)
}

/// Engine-agnostic export writer shared by all database drivers.
pub fn write_rows_to_file(
    col_names: &[String],
    rows: &[Vec<Value>],
    target_table_name: &str,
    cfg: &ExportConfig,
    t0: Instant,
) -> AppResult<ExportResult> {
    let format = cfg.format.to_ascii_lowercase();
    let rows_exported = rows.len();

    match format.as_str() {
        "csv" | "tsv" => {
            let delim = if format == "tsv" {
                b'\t'
            } else {
                cfg.csv_delimiter
                    .replace("\\t", "\t")
                    .bytes()
                    .next()
                    .unwrap_or(b',')
            };
            let file = File::create(&cfg.file_path)?;
            let mut wtr = csv::WriterBuilder::new()
                .delimiter(delim)
                .from_writer(BufWriter::new(file));
            if cfg.include_headers {
                wtr.write_record(col_names)?;
            }
            for row in rows {
                let recs: Vec<String> = row.iter().map(value_to_plain_string).collect();
                wtr.write_record(&recs)?;
            }
            wtr.flush()?;
        }
        "json" => {
            let objects: Vec<Value> = rows
                .iter()
                .map(|row| {
                    let mut map = serde_json::Map::with_capacity(col_names.len());
                    for (name, val) in col_names.iter().zip(row.iter()) {
                        map.insert(name.clone(), val.clone());
                    }
                    Value::Object(map)
                })
                .collect();
            let file = File::create(&cfg.file_path)?;
            let mut wtr = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut wtr, &objects)?;
            wtr.flush()?;
        }
        "sql" => {
            let file = File::create(&cfg.file_path)?;
            let mut wtr = BufWriter::new(file);
            let cols_q = col_names
                .iter()
                .map(|c| quote_ident(c))
                .collect::<Vec<_>>()
                .join(", ");
            let batch_size = cfg.sql_batch_size.max(1);
            writeln!(wtr, "-- Exported by DbVis Pro ({} rows)", rows_exported)?;
            writeln!(wtr, "BEGIN;")?;
            for chunk in rows.chunks(batch_size) {
                if chunk.len() == 1 {
                    let vals = chunk[0]
                        .iter()
                        .map(value_to_sql_literal)
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(
                        wtr,
                        "INSERT INTO {} ({}) VALUES ({});",
                        target_table_name, cols_q, vals
                    )?;
                } else {
                    writeln!(wtr, "INSERT INTO {} ({}) VALUES", target_table_name, cols_q)?;
                    for (i, row) in chunk.iter().enumerate() {
                        let vals = row
                            .iter()
                            .map(value_to_sql_literal)
                            .collect::<Vec<_>>()
                            .join(", ");
                        let sep = if i + 1 == chunk.len() { ";" } else { "," };
                        writeln!(wtr, "    ({}){}", vals, sep)?;
                    }
                }
            }
            writeln!(wtr, "COMMIT;")?;
            wtr.flush()?;
        }
        "xml" => {
            let file = File::create(&cfg.file_path)?;
            let mut wtr = BufWriter::new(file);
            writeln!(wtr, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
            writeln!(wtr, "<rows count=\"{}\">", rows_exported)?;
            for row in rows {
                writeln!(wtr, "  <row>")?;
                for (name, val) in col_names.iter().zip(row.iter()) {
                    let safe_tag: String = name
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                        .collect();
                    if val.is_null() {
                        writeln!(wtr, "    <{} nil=\"true\"/>", safe_tag)?;
                    } else {
                        writeln!(
                            wtr,
                            "    <{}>{}</{}>",
                            safe_tag,
                            escape_xml(&value_to_plain_string(val)),
                            safe_tag
                        )?;
                    }
                }
                writeln!(wtr, "  </row>")?;
            }
            writeln!(wtr, "</rows>")?;
            wtr.flush()?;
        }
        "markdown" | "md" => {
            let file = File::create(&cfg.file_path)?;
            let mut wtr = BufWriter::new(file);
            writeln!(wtr, "| {} |", col_names.join(" | "))?;
            writeln!(
                wtr,
                "| {} |",
                col_names.iter().map(|_| "---").collect::<Vec<_>>().join(" | ")
            )?;
            for row in rows {
                let cells: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v.is_null() {
                            "*NULL*".into()
                        } else {
                            value_to_plain_string(v)
                                .replace('|', "\\|")
                                .replace('\n', " ")
                        }
                    })
                    .collect();
                writeln!(wtr, "| {} |", cells.join(" | "))?;
            }
            wtr.flush()?;
        }
        "xlsx" => {
            let mut workbook = Workbook::new();
            let sheet = workbook.add_worksheet();
            let header_fmt = Format::new().set_bold();
            let mut r_idx: u32 = 0;
            if cfg.include_headers {
                for (c_idx, name) in col_names.iter().enumerate() {
                    sheet.write_string_with_format(0, c_idx as u16, name, &header_fmt)?;
                }
                r_idx = 1;
            }
            for row in rows {
                for (c_idx, val) in row.iter().enumerate() {
                    match val {
                        Value::Null => {}
                        Value::Bool(b) => {
                            sheet.write_boolean(r_idx, c_idx as u16, *b)?;
                        }
                        Value::Number(n) => {
                            if let Some(f) = n.as_f64() {
                                sheet.write_number(r_idx, c_idx as u16, f)?;
                            } else {
                                sheet.write_string(r_idx, c_idx as u16, n.to_string())?;
                            }
                        }
                        Value::String(s) => {
                            sheet.write_string(r_idx, c_idx as u16, s)?;
                        }
                        other => {
                            sheet.write_string(
                                r_idx,
                                c_idx as u16,
                                serde_json::to_string(other).unwrap_or_default(),
                            )?;
                        }
                    }
                }
                r_idx += 1;
            }
            sheet.autofit();
            workbook.save(&cfg.file_path)?;
        }
        other => {
            return Err(AppError::Message(format!(
                "Unsupported export format: {}",
                other
            )));
        }
    }

    let bytes_written = std::fs::metadata(&cfg.file_path)?.len();
    Ok(ExportResult {
        file_path: cfg.file_path.clone(),
        rows_exported,
        bytes_written,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}

fn infer_pg_type(samples: &[&str]) -> String {
    let non_empty: Vec<&str> = samples
        .iter()
        .copied()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .collect();
    if non_empty.is_empty() {
        return "TEXT".into();
    }
    if non_empty
        .iter()
        .all(|s| matches!(s.to_ascii_lowercase().as_str(), "true" | "false"))
    {
        return "BOOLEAN".into();
    }
    if non_empty.iter().all(|s| s.parse::<i64>().is_ok()) {
        if non_empty.iter().all(|s| s.parse::<i32>().is_ok()) {
            return "INTEGER".into();
        }
        return "BIGINT".into();
    }
    if non_empty.iter().all(|s| s.parse::<f64>().is_ok()) {
        return "NUMERIC".into();
    }
    if non_empty.iter().all(|s| uuid::Uuid::parse_str(s).is_ok()) {
        return "UUID".into();
    }
    if non_empty
        .iter()
        .all(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
    {
        return "DATE".into();
    }
    if non_empty
        .iter()
        .all(|s| (s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']')))
    {
        if non_empty.iter().all(|s| serde_json::from_str::<Value>(s).is_ok()) {
            return "JSONB".into();
        }
    }
    "TEXT".into()
}

pub fn preview_import(
    file_path: &str,
    format: &str,
    has_header: bool,
    csv_delimiter: &str,
) -> AppResult<ImportPreview> {
    let fmt = format.to_ascii_lowercase();
    let (headers, all_rows) = read_import_file(file_path, &fmt, has_header, csv_delimiter)?;
    let total_rows_estimate = all_rows.len();
    let sample_rows: Vec<Vec<String>> = all_rows.iter().take(20).cloned().collect();

    let guessed_columns = headers
        .iter()
        .enumerate()
        .map(|(idx, h)| {
            let col_samples: Vec<&str> = sample_rows
                .iter()
                .filter_map(|r| r.get(idx).map(|s| s.as_str()))
                .collect();
            let nullable = col_samples
                .iter()
                .any(|s| s.trim().is_empty() || s.eq_ignore_ascii_case("null"));
            ImportColumnGuess {
                source_name: h.clone(),
                inferred_type: infer_pg_type(&col_samples),
                nullable,
            }
        })
        .collect();

    Ok(ImportPreview {
        file_path: file_path.to_string(),
        format: fmt,
        headers,
        guessed_columns,
        sample_rows,
        total_rows_estimate,
    })
}

pub fn read_import_file(
    file_path: &str,
    fmt: &str,
    has_header: bool,
    csv_delimiter: &str,
) -> AppResult<(Vec<String>, Vec<Vec<String>>)> {
    match fmt {
        "csv" | "tsv" => {
            let delim = if fmt == "tsv" {
                b'\t'
            } else {
                csv_delimiter
                    .replace("\\t", "\t")
                    .bytes()
                    .next()
                    .unwrap_or(b',')
            };
            let mut rdr = csv::ReaderBuilder::new()
                .delimiter(delim)
                .has_headers(has_header)
                .flexible(true)
                .from_path(file_path)?;

            let mut headers = Vec::new();
            let mut rows = Vec::new();

            if has_header {
                let hdr = rdr.headers()?;
                headers = hdr.iter().map(|s| s.to_string()).collect();
            }
            for result in rdr.records() {
                let record = result?;
                let row: Vec<String> = record.iter().map(|s| s.to_string()).collect();
                if headers.is_empty() {
                    headers = (1..=row.len()).map(|i| format!("col_{}", i)).collect();
                }
                rows.push(row);
            }
            Ok((headers, rows))
        }
        "json" => {
            let raw = std::fs::read_to_string(file_path)?;
            let parsed: Value = serde_json::from_str(&raw)?;
            let arr = parsed
                .as_array()
                .ok_or_else(|| AppError::Message("JSON import expects a top-level array of objects.".into()))?;
            let mut headers: Vec<String> = Vec::new();
            for item in arr.iter().take(50) {
                if let Some(obj) = item.as_object() {
                    for k in obj.keys() {
                        if !headers.contains(k) {
                            headers.push(k.clone());
                        }
                    }
                }
            }
            let mut rows = Vec::with_capacity(arr.len());
            for item in arr {
                if let Some(obj) = item.as_object() {
                    let row = headers
                        .iter()
                        .map(|h| obj.get(h).map(value_to_plain_string).unwrap_or_default())
                        .collect();
                    rows.push(row);
                }
            }
            Ok((headers, rows))
        }
        other => Err(AppError::Message(format!(
            "Unsupported import format: {}",
            other
        ))),
    }
}

pub async fn execute_import(
    client: &Client,
    cfg: &ImportConfig,
    read_only: bool,
) -> AppResult<ImportResult> {
    if read_only {
        return Err(AppError::ReadOnly);
    }
    let t0 = Instant::now();
    let fmt = cfg.format.to_ascii_lowercase();
    let (_headers, rows) = read_import_file(&cfg.file_path, &fmt, cfg.has_header, &cfg.csv_delimiter)?;
    let active_mappings: Vec<_> = cfg.mappings.iter().filter(|m| !m.skip).collect();
    if active_mappings.is_empty() {
        return Err(AppError::Message("No columns mapped for import.".into()));
    }

    let qname = qualified_name(&cfg.schema, &cfg.table);
    client.batch_execute("BEGIN").await?;

    let mut created_table = false;
    if cfg.create_table {
        let cols_def = active_mappings
            .iter()
            .map(|m| format!("{} {}", quote_ident(&m.target_column), m.data_type))
            .collect::<Vec<_>>()
            .join(",\n    ");
        let create_sql = format!("CREATE TABLE IF NOT EXISTS {} (\n    {}\n)", qname, cols_def);
        if let Err(e) = client.batch_execute(&create_sql).await {
            let _ = client.batch_execute("ROLLBACK").await;
            return Err(AppError::from(e));
        }
        created_table = true;
    }

    let col_list = active_mappings
        .iter()
        .map(|m| quote_ident(&m.target_column))
        .collect::<Vec<_>>()
        .join(", ");
    let batch_size = cfg.batch_size.clamp(1, 500);
    let mut rows_inserted = 0usize;
    let mut rows_failed = 0usize;
    let mut errors = Vec::new();

    for chunk in rows.chunks(batch_size) {
        let mut values_sql = Vec::with_capacity(chunk.len());
        for row in chunk {
            let vals = active_mappings
                .iter()
                .map(|m| {
                    let raw = row.get(m.source_index).map(|s| s.as_str()).unwrap_or("");
                    if raw.is_empty() || raw.eq_ignore_ascii_case("null") {
                        "NULL".to_string()
                    } else {
                        let dt = m.data_type.to_ascii_lowercase();
                        if dt.starts_with("int") || dt == "bigint" || dt == "smallint" || dt.starts_with("numeric") || dt.starts_with("decimal") || dt.starts_with("float") || dt == "double precision" || dt == "real" {
                            format!("{}::{}", quote_literal(raw), m.data_type)
                        } else if dt == "boolean" || dt == "bool" {
                            if raw.eq_ignore_ascii_case("true") || raw == "1" {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        } else if dt.starts_with("json") || dt == "uuid" || dt == "date" || dt.starts_with("timestamp") {
                            format!("{}::{}", quote_literal(raw), m.data_type)
                        } else {
                            quote_literal(raw)
                        }
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            values_sql.push(format!("({})", vals));
        }
        let insert_sql = format!(
            "INSERT INTO {} ({}) VALUES {}",
            qname,
            col_list,
            values_sql.join(", ")
        );
        match client.execute(&insert_sql, &[]).await {
            Ok(n) => rows_inserted += n as usize,
            Err(e) => {
                let _ = client.batch_execute("ROLLBACK").await;
                rows_failed += chunk.len();
                errors.push(e.to_string());
                return Ok(ImportResult {
                    rows_inserted: 0,
                    rows_failed,
                    created_table: false,
                    errors,
                    duration_ms: t0.elapsed().as_millis() as u64,
                });
            }
        }
    }

    client.batch_execute("COMMIT").await?;
    Ok(ImportResult {
        rows_inserted,
        rows_failed,
        created_table,
        errors,
        duration_ms: t0.elapsed().as_millis() as u64,
    })
}
