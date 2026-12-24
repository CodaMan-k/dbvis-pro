use clap::{Parser, Subcommand};
use dbvis_core::data_io::export_data;
use dbvis_core::models::ExportConfig;
use dbvis_core::pg_manager::connect_from_url;
use dbvis_core::query_exec::execute_sql;
use dbvis_core::schema_introspect::list_schema_objects;
use serde_json::Value;
use std::fs;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "dbvis-cli", version = "1.1.0", about = "DbVis Pro companion PostgreSQL CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Test connectivity to a PostgreSQL URL
    Test {
        #[arg(long)]
        url: String,
    },
    /// Execute SQL text or script file
    Query {
        #[arg(long)]
        url: String,
        #[arg(long, conflicts_with = "file")]
        sql: Option<String>,
        #[arg(long, conflicts_with = "sql")]
        file: Option<String>,
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        output: Option<String>,
        #[arg(long, default_value_t = 5000)]
        max_rows: usize,
    },
    /// List schema objects (tables, views, functions, sequences, enums)
    Objects {
        #[arg(long)]
        url: String,
        #[arg(long, default_value = "public")]
        schema: String,
    },
    /// Export a table or query to csv, json, sql, xml, xlsx, or markdown
    Export {
        #[arg(long)]
        url: String,
        #[arg(long, default_value = "public")]
        schema: String,
        #[arg(long)]
        table: Option<String>,
        #[arg(long)]
        sql: Option<String>,
        #[arg(long, default_value = "csv")]
        format: String,
        #[arg(long)]
        output: String,
    },
}

fn value_str(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn print_ascii_table(headers: &[String], rows: &[Vec<Value>]) {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for r in rows {
        for (i, cell) in r.iter().enumerate() {
            let l = value_str(cell).len().min(60);
            if let Some(w) = widths.get_mut(i) {
                if l > *w {
                    *w = l;
                }
            }
        }
    }
    let sep = format!(
        "+-{}-+",
        widths
            .iter()
            .map(|w| "-".repeat(*w))
            .collect::<Vec<_>>()
            .join("-+-")
    );
    println!("{}", sep);
    let hdr = headers
        .iter()
        .enumerate()
        .map(|(i, h)| format!("{:width$}", h, width = widths[i]))
        .collect::<Vec<_>>()
        .join(" | ");
    println!("| {} |", hdr);
    println!("{}", sep);
    for r in rows {
        let line = r
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut s = value_str(c);
                if s.len() > 60 {
                    s.truncate(57);
                    s.push_str("...");
                }
                format!("{:width$}", s, width = widths[i])
            })
            .collect::<Vec<_>>()
            .join(" | ");
        println!("| {} |", line);
    }
    println!("{}", sep);
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let res = run_cli(cli).await;
    if let Err(err) = res {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}

async fn run_cli(cli: Cli) -> Result<(), String> {
    match cli.command {
        Commands::Test { url } => {
            let t0 = Instant::now();
            let (client, db) = connect_from_url(&url).await.map_err(|e| e.to_string())?;
            let row = client
                .query_one("SELECT version(), current_user", &[])
                .await
                .map_err(|e| e.to_string())?;
            let ver: String = row.get(0);
            let user: String = row.get(1);
            println!(
                "OK ({} ms)\nDatabase: {}\nUser: {}\nVersion: {}",
                t0.elapsed().as_millis(),
                db,
                user,
                ver
            );
            Ok(())
        }
        Commands::Query {
            url,
            sql,
            file,
            format,
            output,
            max_rows,
        } => {
            let query_text = match (sql, file) {
                (Some(s), _) => s,
                (None, Some(path)) => fs::read_to_string(&path).map_err(|e| e.to_string())?,
                _ => return Err("Provide either --sql or --file.".into()),
            };
            let (client, _) = connect_from_url(&url).await.map_err(|e| e.to_string())?;
            if let Some(out_path) = output {
                let res = export_data(
                    &client,
                    &ExportConfig {
                        format,
                        file_path: out_path,
                        schema: None,
                        table: None,
                        sql: Some(query_text),
                        include_headers: true,
                        csv_delimiter: ",".into(),
                        sql_batch_size: 100,
                        max_rows: Some(max_rows as i64),
                    },
                )
                .await
                .map_err(|e| e.to_string())?;
                println!(
                    "Exported {} rows ({} bytes) to {} in {} ms",
                    res.rows_exported, res.bytes_written, res.file_path, res.duration_ms
                );
                return Ok(());
            }

            let exec = execute_sql(&client, &query_text, "cli", "cli", false, Some(max_rows)).await;
            for stmt in &exec.statements {
                if let Some(ref err) = stmt.error {
                    return Err(format!("Statement {} failed: {}", stmt.index + 1, err.message));
                }
                match format.to_ascii_lowercase().as_str() {
                    "json" => {
                        let objs: Vec<Value> = stmt
                            .rows
                            .iter()
                            .map(|row| {
                                let mut m = serde_json::Map::new();
                                for (c, v) in stmt.columns.iter().zip(row.iter()) {
                                    m.insert(c.name.clone(), v.clone());
                                }
                                Value::Object(m)
                            })
                            .collect();
                        println!("{}", serde_json::to_string_pretty(&objs).unwrap_or_default());
                    }
                    "csv" => {
                        let mut wtr = csv::Writer::from_writer(std::io::stdout());
                        if !stmt.columns.is_empty() {
                            let hdr: Vec<&str> = stmt.columns.iter().map(|c| c.name.as_str()).collect();
                            wtr.write_record(&hdr).map_err(|e| e.to_string())?;
                        }
                        for row in &stmt.rows {
                            let vals: Vec<String> = row.iter().map(value_str).collect();
                            wtr.write_record(&vals).map_err(|e| e.to_string())?;
                        }
                        wtr.flush().map_err(|e| e.to_string())?;
                    }
                    _ => {
                        if stmt.columns.is_empty() {
                            println!("{} ({} ms)", stmt.command_tag, stmt.execution_ms);
                        } else {
                            let headers: Vec<String> =
                                stmt.columns.iter().map(|c| c.name.clone()).collect();
                            print_ascii_table(&headers, &stmt.rows);
                            println!("({} rows, {} ms)", stmt.rows.len(), stmt.execution_ms);
                        }
                    }
                }
            }
            Ok(())
        }
        Commands::Objects { url, schema } => {
            let (client, _) = connect_from_url(&url).await.map_err(|e| e.to_string())?;
            let objs = list_schema_objects(&client, &schema)
                .await
                .map_err(|e| e.to_string())?;
            println!("Schema: {}", objs.schema);
            println!("  Tables ({}):", objs.tables.len());
            for t in &objs.tables {
                println!("    - {} (~{} rows, {})", t.name, t.estimated_rows, t.total_size_pretty);
            }
            println!("  Views ({}):", objs.views.len());
            for v in &objs.views {
                println!("    - {}", v.name);
            }
            println!("  Materialized Views ({}):", objs.materialized_views.len());
            for v in &objs.materialized_views {
                println!("    - {}", v.name);
            }
            println!("  Functions/Procedures ({}):", objs.functions.len());
            for f in &objs.functions {
                println!("    - {}({}) -> {} [{}]", f.name, f.identity_args, f.return_type, f.kind);
            }
            println!("  Sequences ({}):", objs.sequences.len());
            for s in &objs.sequences {
                println!("    - {} ({})", s.name, s.data_type);
            }
            println!("  Enums ({}):", objs.enums.len());
            for e in &objs.enums {
                println!("    - {} ({})", e.name, e.labels.join(", "));
            }
            Ok(())
        }
        Commands::Export {
            url,
            schema,
            table,
            sql,
            format,
            output,
        } => {
            let (client, _) = connect_from_url(&url).await.map_err(|e| e.to_string())?;
            let cfg = ExportConfig {
                format,
                file_path: output,
                schema: if sql.is_some() { None } else { Some(schema) },
                table,
                sql,
                include_headers: true,
                csv_delimiter: ",".into(),
                sql_batch_size: 100,
                max_rows: Some(1_000_000),
            };
            let res = export_data(&client, &cfg).await.map_err(|e| e.to_string())?;
            println!(
                "Exported {} rows ({} bytes) to {} in {} ms",
                res.rows_exported, res.bytes_written, res.file_path, res.duration_ms
            );
            Ok(())
        }
    }
}
