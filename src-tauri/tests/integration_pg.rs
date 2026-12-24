use dbvis_core::data_io::{execute_import, export_data, preview_import};
use dbvis_core::models::{
    ConnectionProfile, ExportConfig, FilterCondition, ImportColumnMapping, ImportConfig,
    RowMutation, SortSpec, SshAuthType, SslMode, TableDataRequest,
};
use dbvis_core::pg_manager::PgConnectionManager;
use dbvis_core::query_exec::{
    apply_table_mutations, execute_sql, explain_query, fetch_table_data, seed_demo_schema,
};
use dbvis_core::schema_introspect::{
    get_autocomplete_catalog, get_erd_graph, get_object_ddl, get_server_monitor, get_table_details,
    list_databases, list_schema_objects, list_schemas,
};
use serde_json::{json, Map};
use std::fs;

const TEST_SCHEMA: &str = "dbvis_test_suite_tmp";

fn local_profile() -> ConnectionProfile {
    let username = std::env::var("USER").unwrap_or_else(|_| "user".into());
    ConnectionProfile {
        id: "test-local".into(),
        name: "Test Local PG".into(),
        driver: "postgresql".into(),
        folder: "".into(),
        color: "#3b82f6".into(),
        env_tag: "TEST".into(),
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
        connect_timeout_secs: 10,
        read_only: false,
    }
}

#[tokio::test]
async fn live_postgresql_end_to_end() {
    let mgr = PgConnectionManager::new();
    let profile = local_profile();

    let test_res = mgr.test_connection(&profile).await.expect("test_connection failed");
    assert!(test_res.ok);

    let active = mgr.connect(profile).await.expect("connect failed");
    assert_eq!(active.database, "postgres");

    let handle = mgr.get(&active.connection_id).await.unwrap();
    let client = handle.get_client_for_db(None).await.unwrap();

    // 1. Seed isolated temp schema
    let seeded = seed_demo_schema(&client, Some(TEST_SCHEMA), false)
        .await
        .expect("seed_demo_schema failed");
    assert_eq!(seeded.tables_created, 6);
    assert!(seeded.rows_inserted > 250);

    // 2. Introspection
    let dbs = list_databases(&client).await.unwrap();
    assert!(dbs.iter().any(|d| d.name == "postgres"));

    let schemas = list_schemas(&client, false).await.unwrap();
    assert!(schemas.iter().any(|s| s.name == TEST_SCHEMA));

    let objs = list_schema_objects(&client, TEST_SCHEMA).await.unwrap();
    assert_eq!(objs.tables.len(), 6);
    assert_eq!(objs.views.len(), 1);
    assert_eq!(objs.materialized_views.len(), 1);
    assert_eq!(objs.enums.len(), 1);
    assert!(!objs.functions.is_empty());

    let details = get_table_details(&client, TEST_SCHEMA, "orders").await.unwrap();
    assert_eq!(details.primary_keys, vec!["id".to_string()]);
    assert!(!details.foreign_keys.is_empty());
    assert!(!details.triggers.is_empty());

    let ddl = get_object_ddl(&client, "table", TEST_SCHEMA, "orders", None)
        .await
        .unwrap();
    assert!(ddl.contains("CREATE TABLE"));
    assert!(ddl.contains("FOREIGN KEY"));

    let erd = get_erd_graph(&client, TEST_SCHEMA).await.unwrap();
    assert_eq!(erd.nodes.len(), 6);
    assert!(!erd.edges.is_empty());

    let ac = get_autocomplete_catalog(&client).await.unwrap();
    assert!(ac.tables.iter().any(|t| t.schema == TEST_SCHEMA && t.name == "products"));

    // 3. Multi-statement SQL execution & decoding numeric/jsonb/enum/bytea/array
    let exec = execute_sql(
        &client,
        &format!(
            "SELECT id, price, metadata, thumbnail, active FROM {TEST_SCHEMA}.products ORDER BY id LIMIT 3;
             SELECT count(*)::bigint AS cnt FROM {TEST_SCHEMA}.customers;"
        ),
        "q1",
        "s1",
        false,
        Some(100),
    )
    .await;
    assert_eq!(exec.statements.len(), 2);
    assert!(exec.statements[0].error.is_none());
    assert_eq!(exec.statements[0].rows.len(), 3);
    assert!(exec.statements[0].rows[0][1].as_str().unwrap().contains('.')); // exact numeric
    assert!(exec.statements[0].rows[0][2].is_object()); // JSONB
    assert!(exec.statements[0].rows[0][3].as_str().unwrap().starts_with("\\x")); // BYTEA
    assert_eq!(exec.statements[1].rows[0][0], json!(30));

    // 4. Explain Analyze JSON
    let exp = explain_query(
        &client,
        &format!("SELECT o.order_number, c.full_name FROM {TEST_SCHEMA}.orders o JOIN {TEST_SCHEMA}.customers c ON c.id = o.customer_id"),
        true,
        false,
    )
    .await
    .expect("explain_query failed");
    assert!(exp.analyzed);
    assert!(exp.plan_json.is_array());

    // 5. Fetch paginated + filtered table data
    let tdata = fetch_table_data(
        &client,
        &TableDataRequest {
            schema: TEST_SCHEMA.into(),
            table: "products".into(),
            limit: 5,
            offset: 0,
            sort_by: vec![SortSpec {
                column: "id".into(),
                direction: "ASC".into(),
            }],
            filters: vec![FilterCondition {
                column: "active".into(),
                operator: "=".into(),
                value: "true".into(),
            }],
            filter_logic: "AND".into(),
        },
    )
    .await
    .expect("fetch_table_data failed");
    assert_eq!(tdata.rows.len(), 5);
    assert_eq!(tdata.total_count, 15);
    assert!(tdata.is_editable);

    // 6. Transactional INSERT / UPDATE / DELETE on PK table
    let mut ins = Map::new();
    ins.insert("slug".into(), json!("cables"));
    ins.insert("name".into(), json!("Cables & Hubs"));
    let mut upd_key = Map::new();
    upd_key.insert("id".into(), json!(1));
    let mut upd_chg = Map::new();
    upd_chg.insert("description".into(), json!("Updated description"));

    let mut_res = apply_table_mutations(
        &client,
        TEST_SCHEMA,
        "categories",
        &[
            RowMutation::Insert { values: ins },
            RowMutation::Update {
                key_values: upd_key,
                ctid: None,
                changes: upd_chg,
            },
        ],
        false,
    )
    .await
    .expect("apply_table_mutations failed");
    assert_eq!(mut_res.inserted, 1);
    assert_eq!(mut_res.updated, 1);

    // Also test ctid editing on a PK-less table
    client
        .batch_execute(&format!(
            "CREATE TABLE {TEST_SCHEMA}.nopk_tbl (label TEXT, qty INT);
             INSERT INTO {TEST_SCHEMA}.nopk_tbl VALUES ('alpha', 10);"
        ))
        .await
        .unwrap();
    let nopk = fetch_table_data(
        &client,
        &TableDataRequest {
            schema: TEST_SCHEMA.into(),
            table: "nopk_tbl".into(),
            limit: 10,
            offset: 0,
            sort_by: vec![],
            filters: vec![],
            filter_logic: "AND".into(),
        },
    )
    .await
    .unwrap();
    let ctid = nopk.ctids[0].clone().expect("missing ctid");
    let mut chg = Map::new();
    chg.insert("qty".into(), json!(42));
    let nopk_res = apply_table_mutations(
        &client,
        TEST_SCHEMA,
        "nopk_tbl",
        &[RowMutation::Update {
            key_values: Map::new(),
            ctid: Some(ctid),
            changes: chg,
        }],
        false,
    )
    .await
    .unwrap();
    assert_eq!(nopk_res.updated, 1);

    // 7. Export CSV, JSON, SQL, XML, XLSX & Import CSV round-trip
    let tmp_dir = std::env::temp_dir().join(format!("dbvis_io_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    for fmt in ["csv", "json", "sql", "xml", "xlsx"] {
        let out_file = tmp_dir.join(format!("categories.{fmt}"));
        let er = export_data(
            &client,
            &ExportConfig {
                format: fmt.into(),
                file_path: out_file.display().to_string(),
                schema: Some(TEST_SCHEMA.into()),
                table: Some("categories".into()),
                sql: None,
                include_headers: true,
                csv_delimiter: ",".into(),
                sql_batch_size: 2,
                max_rows: Some(100),
            },
        )
        .await
        .expect("export failed");
        assert_eq!(er.rows_exported, 6);
        assert!(er.bytes_written > 0);
    }

    let csv_path = tmp_dir.join("categories.csv").display().to_string();
    let preview = preview_import(&csv_path, "csv", true, ",").unwrap();
    assert_eq!(preview.total_rows_estimate, 6);
    let imp_res = execute_import(
        &client,
        &ImportConfig {
            file_path: csv_path,
            format: "csv".into(),
            schema: TEST_SCHEMA.into(),
            table: "categories_imported".into(),
            create_table: true,
            has_header: true,
            csv_delimiter: ",".into(),
            batch_size: 10,
            mappings: preview
                .guessed_columns
                .iter()
                .enumerate()
                .map(|(i, g)| ImportColumnMapping {
                    source_index: i,
                    target_column: g.source_name.clone(),
                    data_type: g.inferred_type.clone(),
                    skip: false,
                })
                .collect(),
        },
        false,
    )
    .await
    .expect("import failed");
    assert_eq!(imp_res.rows_inserted, 6);
    assert!(imp_res.created_table);

    // 8. Server Monitor
    let mon = get_server_monitor(&client).await.expect("server monitor failed");
    assert!(mon.max_connections > 0);
    assert!(!mon.active_sessions.is_empty());

    // Cleanup temp schema & temp dir
    client
        .batch_execute(&format!("DROP SCHEMA IF EXISTS {TEST_SCHEMA} CASCADE;"))
        .await
        .unwrap();
    let _ = fs::remove_dir_all(&tmp_dir);
    mgr.disconnect(&active.connection_id).await;
}
