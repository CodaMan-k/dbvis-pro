pub mod commands;
pub mod data_io;
pub mod drivers;
pub mod error;
pub mod models;
pub mod pg_manager;
pub mod pg_value;
pub mod query_exec;
pub mod schema_introspect;
pub mod sql_splitter;
pub mod ssh_tunnel;
pub mod vault;

use commands::AppState;
use drivers::UniversalConnectionManager;
use std::sync::Arc;
use vault::VaultService;

pub fn run() {
    pg_manager::init_tls_provider();

    let vault_path = VaultService::default_path();
    let vault = Arc::new(
        VaultService::open(vault_path).expect("Failed to initialize DbVis Pro vault"),
    );
    let db = Arc::new(UniversalConnectionManager::new());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(AppState { vault, db })
        .invoke_handler(tauri::generate_handler![
            // Drivers
            commands::list_drivers,
            commands::download_jdbc_driver,
            commands::register_custom_jdbc_jar,
            commands::create_demo_sqlite_db,
            // Vault
            commands::vault_status,
            commands::vault_setup_master_password,
            commands::vault_skip_master_password,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_change_master_password,
            commands::vault_disable_master_password,
            // Connections
            commands::list_connections,
            commands::save_connection,
            commands::delete_connection,
            commands::test_connection,
            commands::connect_database,
            commands::disconnect_database,
            commands::switch_database,
            // Schema
            commands::list_databases,
            commands::list_schemas,
            commands::list_schema_objects,
            commands::get_table_details,
            commands::get_object_ddl,
            commands::get_table_stats,
            commands::get_erd_graph,
            commands::get_autocomplete_catalog,
            // Execution
            commands::execute_sql,
            commands::cancel_query,
            commands::close_query_session,
            commands::explain_query,
            // Data Editing
            commands::fetch_table_data,
            commands::preview_table_mutations,
            commands::apply_table_mutations,
            // Designer & DDL
            commands::preview_table_ddl,
            commands::execute_ddl,
            commands::drop_object,
            commands::truncate_table,
            commands::refresh_materialized_view,
            commands::vacuum_analyze_table,
            commands::seed_demo_schema,
            // Monitor
            commands::get_server_monitor,
            commands::cancel_backend,
            commands::terminate_backend,
            // IO
            commands::export_data,
            commands::preview_import,
            commands::execute_import,
            // Bookmarks & History
            commands::list_bookmarks,
            commands::save_bookmark,
            commands::delete_bookmark,
            commands::list_history,
            commands::clear_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DbVis Pro");
}
