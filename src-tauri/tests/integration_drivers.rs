use dbvis_core::data_io::preview_import;
use dbvis_core::drivers::catalog::{list_driver_status, resolve_engine};
use dbvis_core::drivers::UniversalConnectionManager;
use dbvis_core::models::{
    ConnectionProfile, DesignerColumnSpec, ExportConfig, FilterCondition, ImportColumnMapping,
    ImportConfig, RowMutation, SortSpec, SshAuthType, SslMode, TableDataRequest,
    TableDesignerSpec,
};
use serde_json::{json, Map};
use std::fs;

fn sqlite_profile(file_path: String) -> ConnectionProfile {
    ConnectionProfile {
        id: "test-sqlite".into(),
        name: "Test SQLite".into(),
        driver: "sqlite".into(),
        folder: "".into(),
        color: "#06b6d4".into(),
        env_tag: "TEST".into(),
        host: "".into(),
        port: 0,
        database: "main".into(),
        file_path,
        jdbc_url: "".into(),
        jdbc_driver_class: "".into(),
        jdbc_jar_path: "".into(),
        username: "".into(),
        password: "".into(),
        ssl_mode: SslMode::Disable,
        ssl_accept_invalid_certs: false,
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

#[test]
fn driver_catalog_has_all_35_dbvisualizer_drivers() {
    let status = list_driver_status();
    assert_eq!(status.drivers.len(), 35);
    assert_eq!(resolve_engine("postgresql"), "postgres");
    assert_eq!(resolve_engine("redshift"), "postgres");
    assert_eq!(resolve_engine("cockroachdb"), "postgres");
    assert_eq!(resolve_engine("mysql"), "mysql");
    assert_eq!(resolve_engine("mariadb"), "mysql");
    assert_eq!(resolve_engine("tidb"), "mysql");
    assert_eq!(resolve_engine("sqlite"), "sqlite");
    assert_eq!(resolve_engine("mssql"), "mssql");
    assert_eq!(resolve_engine("azure-sql"), "mssql");
    assert_eq!(resolve_engine("clickhouse"), "clickhouse");
    assert_eq!(resolve_engine("oracle"), "jdbc");
    assert_eq!(resolve_engine("snowflake"), "jdbc");
    assert_eq!(resolve_engine("duckdb"), "jdbc");
    assert_eq!(resolve_engine("db2"), "jdbc");

    // Verify all native drivers report installed=true out of the box
    let native_count = status.drivers.iter().filter(|d| d.engine != "jdbc").count();
    assert_eq!(native_count, 20);
    assert!(status.drivers.iter().filter(|d| d.engine != "jdbc").all(|d| d.installed));
}

#[test]
fn legacy_vault_profile_without_driver_defaults_to_postgresql() {
    let raw = r#"{
        "id": "legacy-1",
        "name": "Old PG",
        "host": "127.0.0.1",
        "port": 5432,
        "database": "postgres",
        "username": "user"
    }"#;
    let parsed: ConnectionProfile = serde_json::from_str(raw).unwrap();
    assert_eq!(parsed.driver, "postgresql");
    assert!(parsed.file_path.is_empty());
    assert!(parsed.jdbc_url.is_empty());
}

#[tokio::test]
async fn live_sqlite_end_to_end_via_universal_manager() {
    let tmp_dir = std::env::temp_dir().join(format!("dbvis_sqlite_test_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("sample.sqlite").display().to_string();

    let mgr = UniversalConnectionManager::new();
    let profile = sqlite_profile(db_path);

    let test = mgr.test_connection(&profile).await.expect("sqlite test_connection");
    assert!(test.ok);
    assert_eq!(test.driver, "sqlite");

    let active = mgr.connect(profile).await.expect("sqlite connect");
    assert_eq!(active.database, "main");
    let cid = &active.connection_id;

    // Seed demo SQLite DB
    let seeded = mgr.seed_demo_schema(cid, None, None).await.expect("sqlite seed");
    assert_eq!(seeded.tables_created, 6);
    assert!(seeded.rows_inserted > 20);

    // Introspection
    let objs = mgr.list_schema_objects(cid, None, "main").await.unwrap();
    assert_eq!(objs.tables.len(), 6);
    assert_eq!(objs.views.len(), 1);

    let det = mgr.get_table_details(cid, None, "main", "orders").await.unwrap();
    assert_eq!(det.primary_keys, vec!["id".to_string()]);
    assert!(!det.foreign_keys.is_empty());

    let ddl = mgr.get_object_ddl(cid, None, "table", "main", "orders", None).await.unwrap();
    assert!(ddl.contains("CREATE TABLE"));

    let erd = mgr.get_erd_graph(cid, None, "main").await.unwrap();
    assert_eq!(erd.nodes.len(), 6);
    assert!(!erd.edges.is_empty());

    let ac = mgr.get_autocomplete_catalog(cid, None).await.unwrap();
    assert!(ac.tables.iter().any(|t| t.name == "products"));

    // Multi-statement SQL & EXPLAIN QUERY PLAN
    let (exec, _, _) = mgr
        .execute_sql(cid, None, "s1", "q1", "SELECT id, name, price FROM products ORDER BY id; SELECT COUNT(*) AS c FROM customers;", Some(100))
        .await
        .unwrap();
    assert_eq!(exec.statements.len(), 2);
    assert_eq!(exec.statements[0].rows.len(), 5);
    assert_eq!(exec.statements[1].rows[0][0], json!(5));

    let exp = mgr.explain_query(cid, None, "SELECT * FROM orders WHERE customer_id = 1", false).await.unwrap();
    assert!(exp.plan_json.is_array());

    // Fetch filtered + sorted data
    let td = mgr
        .fetch_table_data(
            cid,
            None,
            &TableDataRequest {
                schema: "main".into(),
                table: "products".into(),
                limit: 10,
                offset: 0,
                sort_by: vec![SortSpec { column: "price".into(), direction: "DESC".into() }],
                filters: vec![FilterCondition { column: "name".into(), operator: "LIKE".into(), value: "%Pro%".into() }],
                filter_logic: "AND".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(td.total_count, 1);
    assert!(td.is_editable);

    // Transactional INSERT / UPDATE / DELETE
    let mut ins = Map::new();
    ins.insert("slug".into(), json!("cables"));
    ins.insert("name".into(), json!("Cables"));
    let mut upd_k = Map::new();
    upd_k.insert("id".into(), json!(1));
    let mut upd_c = Map::new();
    upd_c.insert("name".into(), json!("Laptops Updated"));
    let mut_res = mgr
        .apply_table_mutations(
            cid,
            None,
            "main",
            "categories",
            vec![
                RowMutation::Insert { values: ins },
                RowMutation::Update { key_values: upd_k, ctid: None, changes: upd_c },
            ],
        )
        .await
        .unwrap();
    assert_eq!(mut_res.inserted, 1);
    assert_eq!(mut_res.updated, 1);

    // Visual Table Designer CREATE TABLE
    let create_ddl = mgr
        .preview_table_ddl(
            cid,
            None,
            &TableDesignerSpec {
                schema: "main".into(),
                table: "notes".into(),
                comment: None,
                columns: vec![
                    DesignerColumnSpec {
                        original_name: None, name: "id".into(), data_type: "INTEGER".into(),
                        nullable: false, default_value: None, is_primary_key: true, is_unique: true,
                        is_identity: true, comment: None,
                    },
                    DesignerColumnSpec {
                        original_name: None, name: "body".into(), data_type: "TEXT".into(),
                        nullable: false, default_value: None, is_primary_key: false, is_unique: false,
                        is_identity: false, comment: None,
                    },
                ],
                foreign_keys: vec![],
                indexes: vec![],
                checks: vec![],
            },
            true,
        )
        .await
        .unwrap();
    mgr.execute_ddl(cid, None, &create_ddl).await.unwrap();

    // Shared Export (CSV, JSON, SQL, XML, XLSX) & Import CSV round-trip
    for fmt in ["csv", "json", "sql", "xml", "xlsx"] {
        let out = tmp_dir.join(format!("products.{fmt}"));
        let er = mgr
            .export_data(
                cid,
                None,
                &ExportConfig {
                    format: fmt.into(),
                    file_path: out.display().to_string(),
                    schema: Some("main".into()),
                    table: Some("products".into()),
                    sql: None,
                    include_headers: true,
                    csv_delimiter: ",".into(),
                    sql_batch_size: 5,
                    max_rows: Some(100),
                },
            )
            .await
            .unwrap();
        assert_eq!(er.rows_exported, 5);
        assert!(er.bytes_written > 0);
    }

    let csv_path = tmp_dir.join("products.csv").display().to_string();
    let prev = preview_import(&csv_path, "csv", true, ",").unwrap();
    assert_eq!(prev.total_rows_estimate, 5);
    let imp = mgr
        .execute_import(
            cid,
            None,
            &ImportConfig {
                file_path: csv_path,
                format: "csv".into(),
                schema: "main".into(),
                table: "products_copy".into(),
                create_table: true,
                has_header: true,
                csv_delimiter: ",".into(),
                batch_size: 10,
                mappings: prev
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
        )
        .await
        .unwrap();
    assert_eq!(imp.rows_inserted, 5);
    assert!(imp.created_table);

    mgr.disconnect(cid).await;
    let _ = fs::remove_dir_all(&tmp_dir);
}
