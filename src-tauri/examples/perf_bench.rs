use dbvis_core::data_io::{execute_import, export_data, preview_import};
use dbvis_core::models::{
    ConnectionProfile, ExportConfig, FilterCondition, ImportColumnMapping, ImportConfig,
    RowMutation, SortSpec, SshAuthType, SslMode, TableDataRequest,
};
use dbvis_core::pg_manager::PgConnectionManager;
use dbvis_core::query_exec::{apply_table_mutations, execute_sql, explain_query, fetch_table_data};
use dbvis_core::schema_introspect::{
    get_autocomplete_catalog, get_erd_graph, get_object_ddl, get_server_monitor, get_table_details,
    list_schema_objects,
};
use dbvis_core::sql_splitter::split_sql_statements;
use dbvis_core::vault::VaultService;
use serde_json::{json, Map};
use std::fs;
use std::time::{Duration, Instant};

const BENCH_SCHEMA: &str = "dbvis_perf_bench";

fn local_profile() -> ConnectionProfile {
    let username = std::env::var("USER").unwrap_or_else(|_| "user".into());
    ConnectionProfile {
        id: "bench-local".into(),
        name: "Bench Local PG".into(),
        driver: "postgresql".into(),
        folder: "".into(),
        color: "#3b82f6".into(),
        env_tag: "BENCH".into(),
        host: "127.0.0.1".into(),
        port: 5432,
        database: "postgres".into(),
        file_path: "".into(),
        jdbc_url: "".into(),
        jdbc_driver_class: "".into(),
        jdbc_jar_path: "".into(),
        username,
        password: "".into(),
        ssl_mode: SslMode::Prefer,
        ssl_accept_invalid_certs: true,
        ssh_enabled: false,
        ssh_host: "".into(),
        ssh_port: 22,
        ssh_user: "".into(),
        ssh_auth_type: SshAuthType::Password,
        ssh_password: "".into(),
        ssh_private_key_path: "".into(),
        ssh_passphrase: "".into(),
        connect_timeout_secs: 15,
        read_only: false,
    }
}

fn fmt_ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1000.0)
}

fn fmt_rate(count: usize, d: Duration) -> String {
    let secs = d.as_secs_f64();
    if secs <= 0.0 {
        return "∞ rows/s".into();
    }
    format!("{:.0} rows/s", count as f64 / secs)
}

fn fmt_mb_s(bytes: usize, d: Duration) -> String {
    let secs = d.as_secs_f64();
    if secs <= 0.0 {
        return "∞ MB/s".into();
    }
    format!("{:.2} MB/s", (bytes as f64 / 1_048_576.0) / secs)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn bench_vault() {
    println!("\n=== 1. Vault Crypto (Argon2id + AES-256-GCM, 50 profiles) ===");
    let path = std::env::temp_dir().join(format!("dbvis_bench_vault_{}.json", uuid::Uuid::new_v4()));
    let vault = VaultService::open(path.clone()).expect("open vault");

    let t0 = Instant::now();
    vault.setup_master_password("BenchMaster#2026!").expect("setup vault");
    println!("  setup_master_password : {}", fmt_ms(t0.elapsed()));

    let t1 = Instant::now();
    for i in 0..50 {
        let mut p = local_profile();
        p.id = format!("conn-{i}");
        p.name = format!("PostgreSQL Cluster {i}");
        p.password = format!("super-secret-password-{i}");
        p.ssh_password = format!("ssh-secret-{i}");
        vault.upsert_connection(p).expect("upsert");
    }
    let d_upsert = t1.elapsed();
    let vault_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    println!(
        "  50x encrypted upsert  : {} ({:.2} ms/write, file {:.1} KB)",
        fmt_ms(d_upsert),
        d_upsert.as_secs_f64() * 1000.0 / 50.0,
        vault_bytes as f64 / 1024.0
    );

    vault.lock();
    let t2 = Instant::now();
    vault.unlock("BenchMaster#2026!").expect("unlock");
    println!("  unlock (Argon2id+GCM) : {}", fmt_ms(t2.elapsed()));

    let t3 = Instant::now();
    let loaded = vault.list_connections().expect("list");
    println!("  list_connections (50) : {} (count={})", fmt_ms(t3.elapsed()), loaded.len());

    let _ = fs::remove_file(&path);
}

fn bench_sql_splitter() {
    println!("\n=== 2. SQL Splitter (10,000 statements, ~1 MB script) ===");
    let mut script = String::with_capacity(1_200_000);
    for i in 0..10_000 {
        if i % 10 == 0 {
            script.push_str(&format!(
                "-- comment line {i}\nCREATE OR REPLACE FUNCTION f_{i}() RETURNS text AS $$ BEGIN RETURN 'a;b''c'; END; $$ LANGUAGE plpgsql;\n"
            ));
        } else if i % 5 == 0 {
            script.push_str(&format!(
                "/* nested /* comment {i} ; */ */ INSERT INTO t_{i} (col) VALUES ('val;with;semicolons');\n"
            ));
        } else {
            script.push_str(&format!(
                "SELECT id, name, amount FROM \"orders_{i}\" WHERE status = 'paid' AND note <> 'x;y';\n"
            ));
        }
    }
    let bytes = script.len();
    let t0 = Instant::now();
    let stmts = split_sql_statements(&script);
    let d = t0.elapsed();
    println!(
        "  split_sql_statements  : {} | {} stmts | {:.2} MB | {}",
        fmt_ms(d),
        stmts.len(),
        bytes as f64 / 1_048_576.0,
        fmt_mb_s(bytes, d)
    );
}

async fn seed_bench_schema(client: &tokio_postgres::Client) -> Result<(), Box<dyn std::error::Error>> {
    println!("\n=== Seeding isolated schema `{BENCH_SCHEMA}` (25 tables + 100,000 rows) ===");
    let t0 = Instant::now();

    let mut ddl = format!(
        "DROP SCHEMA IF EXISTS {BENCH_SCHEMA} CASCADE;\nCREATE SCHEMA {BENCH_SCHEMA};\n"
    );

    // 24 relational tables forming a realistic FK graph (for introspection / ERD / autocomplete)
    ddl.push_str(&format!(
        "CREATE TABLE {BENCH_SCHEMA}.tbl_00 (id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, name TEXT NOT NULL, code TEXT UNIQUE, created_at TIMESTAMPTZ DEFAULT NOW());\n"
    ));
    for i in 1..24 {
        let parent = (i - 1) / 2;
        ddl.push_str(&format!(
            "CREATE TABLE {BENCH_SCHEMA}.tbl_{i:02} (\
                id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, \
                parent_id BIGINT REFERENCES {BENCH_SCHEMA}.tbl_{parent:02}(id) ON DELETE CASCADE, \
                label TEXT NOT NULL, \
                amount NUMERIC(12,2) NOT NULL DEFAULT 0, \
                meta JSONB DEFAULT '{{}}'::jsonb, \
                active BOOLEAN NOT NULL DEFAULT TRUE, \
                created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()\
            );\n\
            CREATE INDEX idx_tbl_{i:02}_parent ON {BENCH_SCHEMA}.tbl_{i:02}(parent_id);\n"
        ));
    }

    // Main 100,000-row table with diverse PG types
    ddl.push_str(&format!(
        "CREATE TABLE {BENCH_SCHEMA}.bench_events (\
            id BIGINT PRIMARY KEY, \
            event_uid UUID NOT NULL, \
            category TEXT NOT NULL, \
            message TEXT NOT NULL, \
            amount NUMERIC(14,4) NOT NULL, \
            payload JSONB NOT NULL, \
            tags TEXT[] NOT NULL, \
            raw_sig BYTEA NOT NULL, \
            is_valid BOOLEAN NOT NULL, \
            created_at TIMESTAMPTZ NOT NULL\
        );\n"
    ));

    // View
    ddl.push_str(&format!(
        "CREATE VIEW {BENCH_SCHEMA}.v_category_totals AS \
         SELECT category, COUNT(*)::bigint AS cnt, SUM(amount)::numeric(18,4) AS total_amount \
         FROM {BENCH_SCHEMA}.bench_events GROUP BY category;\n"
    ));

    client.batch_execute(&ddl).await?;

    // Populate 100,000 rows via generate_series
    let insert_sql = format!(
        "INSERT INTO {BENCH_SCHEMA}.bench_events \
         SELECT \
            g, \
            ('00000000-0000-4000-8000-' || LPAD(TO_HEX(g), 12, '0'))::uuid, \
            (ARRAY['auth','payment','search','export','sync','audit'])[1 + (g % 6)], \
            'event payload message #' || g || ' user=' || (g % 5000), \
            ((g * 17) % 100000)::numeric(14,4) / 100.0 + 0.1234, \
            jsonb_build_object('seq', g, 'ok', (g % 2 = 0), 'region', (ARRAY['eu','us','ap'])[1 + (g % 3)]), \
            ARRAY['pg', 'bench', (ARRAY['fast','hot','cold'])[1 + (g % 3)]], \
            decode(LPAD(TO_HEX((g % 65535)), 8, '0'), 'hex'), \
            (g % 10 <> 0), \
            TIMESTAMPTZ '2026-01-01 00:00:00+00' + (g || ' seconds')::interval \
         FROM generate_series(1, 100000) AS g;\n\
         CREATE INDEX idx_bench_events_created ON {BENCH_SCHEMA}.bench_events (created_at DESC);\n\
         CREATE INDEX idx_bench_events_category ON {BENCH_SCHEMA}.bench_events (category);\n\
         ANALYZE {BENCH_SCHEMA}.bench_events;"
    );
    client.batch_execute(&insert_sql).await?;
    println!("  Seeded in {}", fmt_ms(t0.elapsed()));
    Ok(())
}

async fn run_pg_benchmarks(
    mgr: &PgConnectionManager,
    profile: &ConnectionProfile,
    client: &tokio_postgres::Client,
    tmp_dir: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    // 3. Connection & round-trip latency
    println!("\n=== 3. Connection & Query Round-Trip Latency ===");
    let t_conn = Instant::now();
    let test_res = mgr.test_connection(profile).await?;
    println!(
        "  test_connection (fresh): {} (reported={} ms, ssl={}, version={})",
        fmt_ms(t_conn.elapsed()),
        test_res.latency_ms,
        test_res.ssl_used,
        test_res.server_version.split(" on ").next().unwrap_or(&test_res.server_version)
    );

    let mut rtts_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t = Instant::now();
        let _ = client.query_one("SELECT 1", &[]).await?;
        rtts_ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    rtts_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "  SELECT 1 (20 iters)   : min={:.3} ms | p50={:.3} ms | p95={:.3} ms | max={:.3} ms",
        rtts_ms[0],
        percentile(&rtts_ms, 0.50),
        percentile(&rtts_ms, 0.95),
        rtts_ms[rtts_ms.len() - 1]
    );

    // 4. Large Query Execution & Binary Decoding
    println!("\n=== 4. Query Execution & Binary Decoding (10 diverse PG types) ===");
    for n in [5_000usize, 50_000usize] {
        let q = format!("SELECT * FROM {BENCH_SCHEMA}.bench_events ORDER BY id LIMIT {n}");
        let t0 = Instant::now();
        let res = execute_sql(client, &q, "bench", "bench-s", false, Some(n)).await;
        let d = t0.elapsed();
        let st = &res.statements[0];
        assert!(st.error.is_none(), "query error: {:?}", st.error);
        println!(
            "  SELECT {:>6} rows    : {} | {} | cols={} | truncated={}",
            st.rows.len(),
            fmt_ms(d),
            fmt_rate(st.rows.len(), d),
            st.columns.len(),
            st.is_truncated
        );
    }

    // 5. Paginated Table Data Viewer on 100k rows
    println!("\n=== 5. Table Data Viewer (fetch_table_data on 100k rows) ===");
    let t_p1 = Instant::now();
    let p1 = fetch_table_data(
        client,
        &TableDataRequest {
            schema: BENCH_SCHEMA.into(),
            table: "bench_events".into(),
            limit: 100,
            offset: 0,
            sort_by: vec![],
            filters: vec![],
            filter_logic: "AND".into(),
        },
    )
    .await?;
    println!(
        "  Page 1 (LIMIT 100)    : {} | total_count={}",
        fmt_ms(t_p1.elapsed()),
        p1.total_count
    );

    let t_pf = Instant::now();
    let pf = fetch_table_data(
        client,
        &TableDataRequest {
            schema: BENCH_SCHEMA.into(),
            table: "bench_events".into(),
            limit: 100,
            offset: 0,
            sort_by: vec![SortSpec {
                column: "created_at".into(),
                direction: "DESC".into(),
            }],
            filters: vec![FilterCondition {
                column: "message".into(),
                operator: "ILIKE".into(),
                value: "%user=42%".into(),
            }],
            filter_logic: "AND".into(),
        },
    )
    .await?;
    println!(
        "  ILIKE + ORDER BY      : {} | matched={} | returned={}",
        fmt_ms(t_pf.elapsed()),
        pf.total_count,
        pf.rows.len()
    );

    // 6. Transactional Batch Mutations (500 INSERT / 500 UPDATE / 500 DELETE)
    println!("\n=== 6. Transactional Batch Mutations (500 rows each) ===");
    let ins_muts: Vec<RowMutation> = (0..500)
        .map(|i| {
            let mut values = Map::new();
            values.insert("label".into(), json!(format!("batch_row_{i}")));
            values.insert("amount".into(), json!(i as f64 * 1.25));
            values.insert("active".into(), json!(true));
            RowMutation::Insert { values }
        })
        .collect();
    let t_ins = Instant::now();
    let ins_res = apply_table_mutations(client, BENCH_SCHEMA, "tbl_01", &ins_muts, false).await?;
    let d_ins = t_ins.elapsed();
    println!(
        "  500x INSERT (1 TX)    : {} | {} | affected={}",
        fmt_ms(d_ins),
        fmt_rate(ins_res.inserted as usize, d_ins),
        ins_res.affected_rows
    );

    let ids_rows = client
        .query(&format!("SELECT id FROM {BENCH_SCHEMA}.tbl_01 ORDER BY id LIMIT 500"), &[])
        .await?;
    let ids: Vec<i64> = ids_rows.into_iter().map(|r| r.get(0)).collect();

    let upd_muts: Vec<RowMutation> = ids
        .iter()
        .map(|id| {
            let mut key_values = Map::new();
            key_values.insert("id".into(), json!(id));
            let mut changes = Map::new();
            changes.insert("amount".into(), json!(99.95));
            changes.insert("active".into(), json!(false));
            RowMutation::Update {
                key_values,
                ctid: None,
                changes,
            }
        })
        .collect();
    let t_upd = Instant::now();
    let upd_res = apply_table_mutations(client, BENCH_SCHEMA, "tbl_01", &upd_muts, false).await?;
    let d_upd = t_upd.elapsed();
    println!(
        "  500x UPDATE (1 TX)    : {} | {} | affected={}",
        fmt_ms(d_upd),
        fmt_rate(upd_res.updated as usize, d_upd),
        upd_res.affected_rows
    );

    let del_muts: Vec<RowMutation> = ids
        .iter()
        .map(|id| {
            let mut key_values = Map::new();
            key_values.insert("id".into(), json!(id));
            RowMutation::Delete {
                key_values,
                ctid: None,
            }
        })
        .collect();
    let t_del = Instant::now();
    let del_res = apply_table_mutations(client, BENCH_SCHEMA, "tbl_01", &del_muts, false).await?;
    let d_del = t_del.elapsed();
    println!(
        "  500x DELETE (1 TX)    : {} | {} | affected={}",
        fmt_ms(d_del),
        fmt_rate(del_res.deleted as usize, d_del),
        del_res.affected_rows
    );

    // 7. Introspection, DDL, Autocomplete, ERD, Server Monitor
    println!("\n=== 7. Introspection, DDL, Autocomplete, ERD & Monitor (25 tables) ===");
    let t = Instant::now();
    let objs = list_schema_objects(client, BENCH_SCHEMA).await?;
    println!(
        "  list_schema_objects   : {} (tables={}, views={})",
        fmt_ms(t.elapsed()),
        objs.tables.len(),
        objs.views.len()
    );

    let t = Instant::now();
    let det = get_table_details(client, BENCH_SCHEMA, "bench_events").await?;
    println!(
        "  get_table_details     : {} (cols={}, idx={})",
        fmt_ms(t.elapsed()),
        det.columns.len(),
        det.indexes.len()
    );

    let t = Instant::now();
    let ddl = get_object_ddl(client, "table", BENCH_SCHEMA, "bench_events", None).await?;
    println!("  get_object_ddl        : {} ({} bytes)", fmt_ms(t.elapsed()), ddl.len());

    let t = Instant::now();
    let erd = get_erd_graph(client, BENCH_SCHEMA).await?;
    println!(
        "  get_erd_graph         : {} (nodes={}, edges={})",
        fmt_ms(t.elapsed()),
        erd.nodes.len(),
        erd.edges.len()
    );

    let t = Instant::now();
    let ac = get_autocomplete_catalog(client).await?;
    println!(
        "  autocomplete_catalog  : {} (schemas={}, tables={}, fns={})",
        fmt_ms(t.elapsed()),
        ac.schemas.len(),
        ac.tables.len(),
        ac.functions.len()
    );

    let t = Instant::now();
    let mon = get_server_monitor(client).await?;
    println!(
        "  get_server_monitor    : {} (sessions={}, locks={}, hit={:.2}%)",
        fmt_ms(t.elapsed()),
        mon.active_sessions.len(),
        mon.locks.len(),
        mon.db_stats.cache_hit_ratio
    );

    // 8. Visual Explain Plan
    println!("\n=== 8. EXPLAIN (ANALYZE, BUFFERS, VERBOSE, FORMAT JSON) on 100k rows ===");
    let exp_sql = format!(
        "SELECT category, COUNT(*), AVG(amount) FROM {BENCH_SCHEMA}.bench_events WHERE is_valid = TRUE GROUP BY category ORDER BY COUNT(*) DESC"
    );
    let t = Instant::now();
    let exp = explain_query(client, &exp_sql, true, false).await?;
    println!(
        "  explain_query analyze : {} (internal={} ms)",
        fmt_ms(t.elapsed()),
        exp.execution_ms
    );

    // 9. Bulk Export & Import
    println!("\n=== 9. Bulk Export (50k rows / 25k XLSX) & CSV Import (25k rows) ===");
    let export_cases: &[(&str, i64)] = &[
        ("csv", 50_000),
        ("json", 50_000),
        ("sql", 50_000),
        ("xml", 50_000),
        ("xlsx", 25_000),
    ];
    for (fmt, rows_limit) in export_cases {
        let out_file = tmp_dir.join(format!("bench_export.{fmt}"));
        let t0 = Instant::now();
        let er = export_data(
            client,
            &ExportConfig {
                format: (*fmt).into(),
                file_path: out_file.display().to_string(),
                schema: Some(BENCH_SCHEMA.into()),
                table: Some("bench_events".into()),
                sql: None,
                include_headers: true,
                csv_delimiter: ",".into(),
                sql_batch_size: 250,
                max_rows: Some(*rows_limit),
            },
        )
        .await?;
        let d = t0.elapsed();
        println!(
            "  Export {:>4} ({:>6})  : {} | {} | {:>6.2} MB | {}",
            fmt.to_uppercase(),
            er.rows_exported,
            fmt_ms(d),
            fmt_rate(er.rows_exported, d),
            er.bytes_written as f64 / 1_048_576.0,
            fmt_mb_s(er.bytes_written as usize, d)
        );
    }

    // Export 25k CSV for import round-trip
    let import_csv = tmp_dir.join("bench_import_25k.csv");
    export_data(
        client,
        &ExportConfig {
            format: "csv".into(),
            file_path: import_csv.display().to_string(),
            schema: Some(BENCH_SCHEMA.into()),
            table: Some("bench_events".into()),
            sql: None,
            include_headers: true,
            csv_delimiter: ",".into(),
            sql_batch_size: 250,
            max_rows: Some(25_000),
        },
    )
    .await?;

    let t_prev = Instant::now();
    let prev = preview_import(&import_csv.display().to_string(), "csv", true, ",")?;
    println!(
        "  Import preview (25k)  : {} | estimated={}",
        fmt_ms(t_prev.elapsed()),
        prev.total_rows_estimate
    );

    let mappings: Vec<ImportColumnMapping> = prev
        .guessed_columns
        .iter()
        .enumerate()
        .map(|(i, g)| ImportColumnMapping {
            source_index: i,
            target_column: g.source_name.clone(),
            data_type: if g.source_name == "payload" {
                "JSONB".into()
            } else if g.source_name == "tags" {
                "TEXT".into()
            } else {
                g.inferred_type.clone()
            },
            skip: false,
        })
        .collect();

    let t_imp = Instant::now();
    let imp = execute_import(
        client,
        &ImportConfig {
            file_path: import_csv.display().to_string(),
            format: "csv".into(),
            schema: BENCH_SCHEMA.into(),
            table: "bench_events_imported".into(),
            create_table: true,
            has_header: true,
            csv_delimiter: ",".into(),
            batch_size: 250,
            mappings,
        },
        false,
    )
    .await?;
    let d_imp = t_imp.elapsed();
    if !imp.errors.is_empty() {
        println!("  Import errors         : {:?}", imp.errors);
    }
    println!(
        "  Import CSV (25k, 1 TX): {} | {} | inserted={} | failed={}",
        fmt_ms(d_imp),
        fmt_rate(imp.rows_inserted, d_imp),
        imp.rows_inserted,
        imp.rows_failed
    );

    Ok(())
}

#[tokio::main]
async fn main() {
    println!("DbVis Pro — Release Performance Benchmark Suite");
    println!("================================================");

    bench_vault();
    bench_sql_splitter();

    let mgr = PgConnectionManager::new();
    let profile = local_profile();
    let active = mgr.connect(profile.clone()).await.expect("connect to local postgres");
    let handle = mgr.get(&active.connection_id).await.expect("get handle");
    let client = handle.get_client_for_db(None).await.expect("get client");

    let tmp_dir = std::env::temp_dir().join(format!("dbvis_perf_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).expect("create tmp dir");

    let result = async {
        seed_bench_schema(&client).await?;
        run_pg_benchmarks(&mgr, &profile, &client, &tmp_dir).await
    }
    .await;

    // Guaranteed cleanup
    println!("\n=== Cleanup ===");
    if let Err(e) = client
        .batch_execute(&format!("DROP SCHEMA IF EXISTS {BENCH_SCHEMA} CASCADE;"))
        .await
    {
        eprintln!("Warning: cleanup schema drop failed: {e}");
    } else {
        println!("  Dropped schema `{BENCH_SCHEMA}`");
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    mgr.disconnect(&active.connection_id).await;

    if let Err(e) = result {
        eprintln!("Benchmark failed: {e}");
        std::process::exit(1);
    }
    println!("\nBenchmark suite finished cleanly.");
}
