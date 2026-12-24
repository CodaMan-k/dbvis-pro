use crate::error::{AppError, AppResult};
use crate::models::{DriverDescriptor, DriverManagerStatus};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub fn drivers_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dbvis-pro")
        .join("drivers")
}

fn manifest_path() -> PathBuf {
    drivers_dir().join("custom_jars.json")
}

pub fn load_custom_jars() -> HashMap<String, String> {
    let path = manifest_path();
    if let Ok(raw) = fs::read_to_string(path) {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        HashMap::new()
    }
}

pub fn save_custom_jar(driver_id: &str, jar_path: &str) -> AppResult<()> {
    let dir = drivers_dir();
    fs::create_dir_all(&dir)?;
    let mut map = load_custom_jars();
    map.insert(driver_id.to_string(), jar_path.to_string());
    let json = serde_json::to_string_pretty(&map)?;
    fs::write(manifest_path(), json)?;
    Ok(())
}

pub fn detect_java() -> (bool, Option<String>) {
    match Command::new("java").arg("-version").output() {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stderr);
            let fallback = String::from_utf8_lossy(&out.stdout);
            let line = text
                .lines()
                .chain(fallback.lines())
                .next()
                .map(|s| s.trim().to_string());
            (true, line)
        }
        _ => (false, None),
    }
}

fn maven_jar_filename(coord: &str) -> Option<String> {
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() == 3 {
        Some(format!("{}-{}.jar", parts[1], parts[2]))
    } else {
        None
    }
}

fn maven_url(coord: &str) -> Option<String> {
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() == 3 {
        let group_path = parts[0].replace('.', "/");
        let artifact = parts[1];
        let version = parts[2];
        Some(format!(
            "https://repo1.maven.org/maven2/{}/{}/{}/{}-{}.jar",
            group_path, artifact, version, artifact, version
        ))
    } else {
        None
    }
}

struct DriverTemplate {
    id: &'static str,
    name: &'static str,
    short_badge: &'static str,
    category: &'static str,
    engine: &'static str,
    default_port: u16,
    default_database: &'static str,
    is_file_based: bool,
    supports_ssl: bool,
    supports_ssh: bool,
    supports_schemas: bool,
    supports_monitor: bool,
    supports_explain: bool,
    color: &'static str,
    description: &'static str,
    jdbc_maven_coord: Option<&'static str>,
    jdbc_driver_class: Option<&'static str>,
    jdbc_url_template: Option<&'static str>,
}

const TEMPLATES: &[DriverTemplate] = &[
    // === Built-in Native: PostgreSQL Wire Family (10) ===
    DriverTemplate {
        id: "postgresql", name: "PostgreSQL", short_badge: "PG", category: "Relational",
        engine: "postgres", default_port: 5432, default_database: "postgres",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#3b82f6",
        description: "Built-in native PostgreSQL driver (PG 10–19) with TLS, SSH tunnel, binary NUMERIC/JSONB & EXPLAIN ANALYZE.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "redshift", name: "Amazon Redshift", short_badge: "RS", category: "Analytics",
        engine: "postgres", default_port: 5439, default_database: "dev",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#e11d48",
        description: "Built-in PostgreSQL wire protocol driver for Amazon Redshift data warehouses.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "cockroachdb", name: "CockroachDB", short_badge: "CR", category: "Relational",
        engine: "postgres", default_port: 26257, default_database: "defaultdb",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#6366f1",
        description: "Built-in PostgreSQL wire protocol driver for CockroachDB distributed SQL.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "greenplum", name: "Greenplum", short_badge: "GP", category: "Analytics",
        engine: "postgres", default_port: 5432, default_database: "postgres",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#16a34a",
        description: "Built-in PostgreSQL wire driver for Greenplum MPP analytical clusters.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "timescaledb", name: "TimescaleDB", short_badge: "TS", category: "Time Series",
        engine: "postgres", default_port: 5432, default_database: "postgres",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#eab308",
        description: "Built-in PostgreSQL wire driver for TimescaleDB time-series databases.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "yugabytedb", name: "YugabyteDB", short_badge: "YB", category: "Relational",
        engine: "postgres", default_port: 5433, default_database: "yugabyte",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#f97316",
        description: "Built-in PostgreSQL wire driver for YugabyteDB YSQL clusters.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "cratedb", name: "CrateDB", short_badge: "CD", category: "Analytics",
        engine: "postgres", default_port: 5432, default_database: "doc",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: true, color: "#0ea5e9",
        description: "Built-in PostgreSQL wire driver for CrateDB distributed time-series & search SQL.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "questdb", name: "QuestDB", short_badge: "QD", category: "Time Series",
        engine: "postgres", default_port: 8812, default_database: "qdb",
        is_file_based: false, supports_ssl: false, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#db2777",
        description: "Built-in PostgreSQL wire driver for QuestDB high-throughput time-series engine.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "yellowbrick", name: "Yellowbrick", short_badge: "YL", category: "Analytics",
        engine: "postgres", default_port: 5432, default_database: "yellowbrick",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#f59e0b",
        description: "Built-in PostgreSQL wire driver for Yellowbrick Data Warehouse.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "supabase", name: "Supabase", short_badge: "SB", category: "Cloud",
        engine: "postgres", default_port: 5432, default_database: "postgres",
        is_file_based: false, supports_ssl: true, supports_ssh: false, supports_schemas: true,
        supports_monitor: true, supports_explain: true, color: "#10b981",
        description: "Built-in PostgreSQL driver pre-configured for Supabase cloud instances.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },

    // === Built-in Native: MySQL Wire Family (5) ===
    DriverTemplate {
        id: "mysql", name: "MySQL", short_badge: "MY", category: "Relational",
        engine: "mysql", default_port: 3306, default_database: "mysql",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#0284c7",
        description: "Built-in pure-Rust MySQL 5.7 / 8.x / 9.x driver with TLS, SSH tunnel & EXPLAIN JSON.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "mariadb", name: "MariaDB", short_badge: "MD", category: "Relational",
        engine: "mysql", default_port: 3306, default_database: "mysql",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#0d9488",
        description: "Built-in pure-Rust driver compatible with MariaDB 10/11 servers.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "tidb", name: "TiDB", short_badge: "TI", category: "Relational",
        engine: "mysql", default_port: 4000, default_database: "test",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#dc2626",
        description: "Built-in MySQL wire driver for TiDB distributed HTAP clusters.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "singlestore", name: "SingleStore", short_badge: "S2", category: "Analytics",
        engine: "mysql", default_port: 3306, default_database: "information_schema",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#7c3aed",
        description: "Built-in MySQL wire driver for SingleStore / MemSQL databases.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "aurora-mysql", name: "Amazon Aurora MySQL", short_badge: "AM", category: "Cloud",
        engine: "mysql", default_port: 3306, default_database: "mysql",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#f97316",
        description: "Built-in pure-Rust MySQL driver for AWS Aurora MySQL clusters.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },

    // === Built-in Native: SQLite (1) ===
    DriverTemplate {
        id: "sqlite", name: "SQLite", short_badge: "SL", category: "Embedded",
        engine: "sqlite", default_port: 0, default_database: "main",
        is_file_based: true, supports_ssl: false, supports_ssh: false, supports_schemas: false,
        supports_monitor: false, supports_explain: true, color: "#06b6d4",
        description: "Bundled SQLite 3 engine (no external driver needed) — local files & :memory: databases.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },

    // === Built-in Native: SQL Server / TDS Family (3) ===
    DriverTemplate {
        id: "mssql", name: "Microsoft SQL Server", short_badge: "MS", category: "Relational",
        engine: "mssql", default_port: 1433, default_database: "master",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: true, supports_explain: false, color: "#b91c1c",
        description: "Built-in pure-Rust TDS 7.3/8.0 driver for SQL Server 2014–2025.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "azure-sql", name: "Azure SQL Database", short_badge: "AZ", category: "Cloud",
        engine: "mssql", default_port: 1433, default_database: "master",
        is_file_based: false, supports_ssl: true, supports_ssh: false, supports_schemas: true,
        supports_monitor: true, supports_explain: false, color: "#2563eb",
        description: "Built-in TDS driver configured with TLS encryption for Azure SQL Database.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },
    DriverTemplate {
        id: "sybase", name: "Sybase ASE / SAP ASE", short_badge: "SY", category: "Relational",
        engine: "mssql", default_port: 5000, default_database: "master",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#d97706",
        description: "Built-in TDS wire protocol driver for Sybase / SAP Adaptive Server Enterprise.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },

    // === Built-in Native: ClickHouse (1) ===
    DriverTemplate {
        id: "clickhouse", name: "ClickHouse", short_badge: "CH", category: "Analytics",
        engine: "clickhouse", default_port: 8123, default_database: "default",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: false,
        supports_monitor: true, supports_explain: true, color: "#facc15",
        description: "Built-in HTTP/HTTPS ClickHouse driver using JSONCompact wire format.",
        jdbc_maven_coord: None, jdbc_driver_class: None, jdbc_url_template: None,
    },

    // === JDBC Bridge Drivers (15) — Auto-download from Maven Central or custom .jar ===
    DriverTemplate {
        id: "oracle", name: "Oracle Database", short_badge: "ORA", category: "Relational",
        engine: "jdbc", default_port: 1521, default_database: "ORCL",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#ef4444",
        description: "Official Oracle Thin JDBC driver (ojdbc11) via Java 11+ bridge.",
        jdbc_maven_coord: Some("com.oracle.database.jdbc:ojdbc11:23.7.0.25.01"),
        jdbc_driver_class: Some("oracle.jdbc.OracleDriver"),
        jdbc_url_template: Some("jdbc:oracle:thin:@//{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "db2", name: "IBM Db2 (LUW)", short_badge: "DB2", category: "Relational",
        engine: "jdbc", default_port: 50000, default_database: "SAMPLE",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#0369a1",
        description: "Official IBM Db2 JCC JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("com.ibm.db2:jcc:11.5.9.0"),
        jdbc_driver_class: Some("com.ibm.db2.jcc.DB2Driver"),
        jdbc_url_template: Some("jdbc:db2://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "snowflake", name: "Snowflake", short_badge: "SF", category: "Cloud",
        engine: "jdbc", default_port: 443, default_database: "SNOWFLAKE",
        is_file_based: false, supports_ssl: true, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#38bdf8",
        description: "Official Snowflake JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("net.snowflake:snowflake-jdbc:3.22.0"),
        jdbc_driver_class: Some("net.snowflake.client.jdbc.SnowflakeDriver"),
        jdbc_url_template: Some("jdbc:snowflake://{host}/?db={database}"),
    },
    DriverTemplate {
        id: "duckdb", name: "DuckDB", short_badge: "DK", category: "Embedded",
        engine: "jdbc", default_port: 0, default_database: "main",
        is_file_based: true, supports_ssl: false, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#f59e0b",
        description: "Official DuckDB JDBC driver (embedded analytical files & :memory:).",
        jdbc_maven_coord: Some("org.duckdb:duckdb_jdbc:1.2.1"),
        jdbc_driver_class: Some("org.duckdb.DuckDBDriver"),
        jdbc_url_template: Some("jdbc:duckdb:{file_path}"),
    },
    DriverTemplate {
        id: "h2", name: "H2 Database", short_badge: "H2", category: "Embedded",
        engine: "jdbc", default_port: 9092, default_database: "test",
        is_file_based: true, supports_ssl: false, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#60a5fa",
        description: "Official H2 embedded/server JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("com.h2database:h2:2.3.232"),
        jdbc_driver_class: Some("org.h2.Driver"),
        jdbc_url_template: Some("jdbc:h2:file:{file_path}"),
    },
    DriverTemplate {
        id: "derby", name: "Apache Derby", short_badge: "DRB", category: "Embedded",
        engine: "jdbc", default_port: 1527, default_database: "sample",
        is_file_based: false, supports_ssl: false, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#9333ea",
        description: "Apache Derby network client JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("org.apache.derby:derbyclient:10.17.1.0"),
        jdbc_driver_class: Some("org.apache.derby.jdbc.ClientDriver"),
        jdbc_url_template: Some("jdbc:derby://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "hsqldb", name: "HSQLDB", short_badge: "HSQ", category: "Embedded",
        engine: "jdbc", default_port: 9001, default_database: "xdb",
        is_file_based: false, supports_ssl: false, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#8b5cf6",
        description: "HyperSQL Database (HSQLDB) JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("org.hsqldb:hsqldb:2.7.4"),
        jdbc_driver_class: Some("org.hsqldb.jdbc.JDBCDriver"),
        jdbc_url_template: Some("jdbc:hsqldb:hsql://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "trino", name: "Trino / Presto", short_badge: "TRN", category: "Analytics",
        engine: "jdbc", default_port: 8080, default_database: "memory",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#ec4899",
        description: "Official Trino distributed SQL query engine JDBC driver.",
        jdbc_maven_coord: Some("io.trino:trino-jdbc:472"),
        jdbc_driver_class: Some("io.trino.jdbc.TrinoDriver"),
        jdbc_url_template: Some("jdbc:trino://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "firebird", name: "Firebird", short_badge: "FB", category: "Relational",
        engine: "jdbc", default_port: 3050, default_database: "employee",
        is_file_based: false, supports_ssl: false, supports_ssh: true, supports_schemas: false,
        supports_monitor: false, supports_explain: false, color: "#ea580c",
        description: "Official Firebird Jaybird JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("org.firebirdsql.jdbc:jaybird:5.0.6.java11"),
        jdbc_driver_class: Some("org.firebirdsql.jdbc.FBDriver"),
        jdbc_url_template: Some("jdbc:firebirdsql://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "vertica", name: "Vertica", short_badge: "VRT", category: "Analytics",
        engine: "jdbc", default_port: 5433, default_database: "VMart",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#0ea5e9",
        description: "Official OpenText Vertica analytical database JDBC driver.",
        jdbc_maven_coord: Some("com.vertica.jdbc:vertica-jdbc:24.4.0-0"),
        jdbc_driver_class: Some("com.vertica.jdbc.Driver"),
        jdbc_url_template: Some("jdbc:vertica://{host}:{port}/{database}"),
    },
    DriverTemplate {
        id: "saphana", name: "SAP HANA", short_badge: "HNA", category: "Relational",
        engine: "jdbc", default_port: 30015, default_database: "HDB",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#0284c7",
        description: "Official SAP HANA JDBC driver (ngdbc) via Java 11+ bridge.",
        jdbc_maven_coord: Some("com.sap.cloud.db.jdbc:ngdbc:2.23.13"),
        jdbc_driver_class: Some("com.sap.db.jdbc.Driver"),
        jdbc_url_template: Some("jdbc:sap://{host}:{port}/?databaseName={database}"),
    },
    DriverTemplate {
        id: "exasol", name: "Exasol", short_badge: "EXA", category: "Analytics",
        engine: "jdbc", default_port: 8563, default_database: "SYS",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#84cc16",
        description: "Official Exasol in-memory analytics JDBC driver.",
        jdbc_maven_coord: Some("com.exasol:exasol-jdbc:24.2.0"),
        jdbc_driver_class: Some("com.exasol.jdbc.EXADriver"),
        jdbc_url_template: Some("jdbc:exa:{host}:{port}"),
    },
    DriverTemplate {
        id: "teradata", name: "Teradata", short_badge: "TD", category: "Analytics",
        engine: "jdbc", default_port: 1025, default_database: "DBC",
        is_file_based: false, supports_ssl: true, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#f97316",
        description: "Teradata Vantage JDBC driver via Java 11+ bridge.",
        jdbc_maven_coord: Some("com.teradata.jdbc:terajdbc:20.00.00.40"),
        jdbc_driver_class: Some("com.teradata.jdbc.TeraDriver"),
        jdbc_url_template: Some("jdbc:teradata://{host}/DATABASE={database}"),
    },
    DriverTemplate {
        id: "athena", name: "Amazon Athena", short_badge: "ATH", category: "Cloud",
        engine: "jdbc", default_port: 443, default_database: "default",
        is_file_based: false, supports_ssl: true, supports_ssh: false, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#a855f7",
        description: "Amazon Athena JDBC driver (supply AWS SDK/uber-jar or download).",
        jdbc_maven_coord: None,
        jdbc_driver_class: Some("com.amazon.athena.jdbc.AthenaDriver"),
        jdbc_url_template: Some("jdbc:athena://AwsRegion=us-east-1;"),
    },
    DriverTemplate {
        id: "custom-jdbc", name: "Custom JDBC Driver", short_badge: "JDB", category: "Custom",
        engine: "jdbc", default_port: 0, default_database: "",
        is_file_based: false, supports_ssl: false, supports_ssh: true, supports_schemas: true,
        supports_monitor: false, supports_explain: false, color: "#64748b",
        description: "Load any Type-4 JDBC .jar driver (Db2 AS/400, Hive, Impala, Neo4j, Informix, etc.).",
        jdbc_maven_coord: None,
        jdbc_driver_class: None,
        jdbc_url_template: Some("jdbc:custom://{host}:{port}/{database}"),
    },
];

fn template_to_descriptor(t: &DriverTemplate, custom: &HashMap<String, String>) -> DriverDescriptor {
    let dir = drivers_dir();
    let (installed, jar_path) = if t.engine != "jdbc" {
        (true, None)
    } else if let Some(p) = custom.get(t.id) {
        let exists = PathBuf::from(p).exists();
        (exists, if exists { Some(p.clone()) } else { None })
    } else if let Some(coord) = t.jdbc_maven_coord {
        if let Some(fname) = maven_jar_filename(coord) {
            let p = dir.join(fname);
            if p.exists() {
                (true, Some(p.display().to_string()))
            } else {
                (false, None)
            }
        } else {
            (false, None)
        }
    } else {
        (false, None)
    };

    DriverDescriptor {
        id: t.id.into(),
        name: t.name.into(),
        short_badge: t.short_badge.into(),
        category: t.category.into(),
        engine: t.engine.into(),
        default_port: t.default_port,
        default_database: t.default_database.into(),
        is_file_based: t.is_file_based,
        supports_ssl: t.supports_ssl,
        supports_ssh: t.supports_ssh,
        supports_schemas: t.supports_schemas,
        supports_monitor: t.supports_monitor,
        supports_explain: t.supports_explain,
        color: t.color.into(),
        description: t.description.into(),
        jdbc_maven_coord: t.jdbc_maven_coord.map(String::from),
        jdbc_driver_class: t.jdbc_driver_class.map(String::from),
        jdbc_url_template: t.jdbc_url_template.map(String::from),
        installed,
        jar_path,
    }
}

pub fn get_driver_descriptor(driver_id: &str) -> Option<DriverDescriptor> {
    let custom = load_custom_jars();
    TEMPLATES
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(driver_id))
        .map(|t| template_to_descriptor(t, &custom))
}

pub fn resolve_engine(driver_id: &str) -> String {
    TEMPLATES
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(driver_id))
        .map(|t| t.engine.to_string())
        .unwrap_or_else(|| "postgres".into())
}

pub fn list_driver_status() -> DriverManagerStatus {
    let custom = load_custom_jars();
    let drivers = TEMPLATES
        .iter()
        .map(|t| template_to_descriptor(t, &custom))
        .collect();
    let (java_available, java_version) = detect_java();
    DriverManagerStatus {
        drivers,
        drivers_dir: drivers_dir().display().to_string(),
        java_available,
        java_version,
    }
}

pub async fn download_jdbc_driver(driver_id: &str) -> AppResult<DriverDescriptor> {
    let tmpl = TEMPLATES
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(driver_id))
        .ok_or_else(|| AppError::Message(format!("Unknown driver: {}", driver_id)))?;
    if tmpl.engine != "jdbc" {
        return Err(AppError::Message(format!(
            "{} is already a built-in native driver — no download required.",
            tmpl.name
        )));
    }
    let coord = tmpl.jdbc_maven_coord.ok_or_else(|| {
        AppError::Message(format!(
            "{} has no public Maven Central artifact. Please select a local .jar file.",
            tmpl.name
        ))
    })?;
    let url = maven_url(coord)
        .ok_or_else(|| AppError::Message(format!("Invalid Maven coordinate: {}", coord)))?;
    let fname = maven_jar_filename(coord).unwrap();
    let dir = drivers_dir();
    fs::create_dir_all(&dir)?;
    let target_path = dir.join(&fname);

    crate::pg_manager::init_tls_provider();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::Message(format!("HTTP client error: {}", e)))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Message(format!("Failed to download {}: {}", coord, e)))?;

    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "Maven Central returned HTTP {} for {}",
            resp.status(),
            url
        )));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Message(format!("Failed reading download stream: {}", e)))?;
    let tmp = target_path.with_extension("jar.tmp");
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, &target_path)?;

    let custom = load_custom_jars();
    Ok(template_to_descriptor(tmpl, &custom))
}

pub fn register_custom_jdbc_jar(driver_id: &str, jar_path: &str) -> AppResult<DriverDescriptor> {
    let tmpl = TEMPLATES
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(driver_id))
        .ok_or_else(|| AppError::Message(format!("Unknown driver: {}", driver_id)))?;
    if !PathBuf::from(jar_path).exists() {
        return Err(AppError::Message(format!("JAR file not found: {}", jar_path)));
    }
    save_custom_jar(driver_id, jar_path)?;
    let custom = load_custom_jars();
    Ok(template_to_descriptor(tmpl, &custom))
}
