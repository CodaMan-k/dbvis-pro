# DbVis Pro — Universal SQL Studio

A fast, lightweight native multi-database desktop client & companion CLI built with **Tauri v2 (Rust) + React 19 + TypeScript + Tailwind CSS v4** — inspired by DbVisualizer Pro (with no AI bloat).

## Downloads (Prebuilt macOS & Windows)

Download ready-to-run compiled binaries from [**GitHub Releases (v1.1.0)**](https://github.com/CodaMan-k/dbvis-pro/releases/tag/v1.1.0):

**Windows (x64)**
- `DbVis.Pro_1.1.0_x64_en-US.msi` — Windows MSI installer
- `dbvis-pro.exe` — Standalone portable Windows executable

**macOS (Apple Silicon)**
- `DbVis-Pro_1.1.0_aarch64.dmg` — macOS installer image
- `DbVis-Pro-1.1.0-macos-arm64.app.zip` — Standalone macOS `.app` bundle
- `dbvis-cli-1.1.0-macos-arm64.tar.gz` — Companion command-line tool

> **Unsigned macOS build note:** If macOS Gatekeeper warns on first launch, run:
> ```bash
> xattr -cr "/Applications/DbVis Pro.app"
> ```

---

## Supported Database Drivers (35 DbVisualizer Drivers)

### 20 Built-in Native Drivers (Zero Setup)
- **PostgreSQL Engine:** PostgreSQL, Amazon Redshift, CockroachDB, Greenplum, TimescaleDB, YugabyteDB, CrateDB, QuestDB, Yellowbrick, Supabase
- **MySQL Engine (`mysql_async`):** MySQL, MariaDB, TiDB, SingleStore, Amazon Aurora MySQL
- **SQLite Engine (`rusqlite` bundled):** SQLite 3 (local files & `:memory:`)
- **MSSQL / TDS Engine (`tiberius`):** Microsoft SQL Server, Azure SQL Database, Sybase ASE / SAP ASE
- **ClickHouse Engine (HTTP/HTTPS):** ClickHouse

### 15 JDBC Bridge Drivers (Maven Central Auto-Download / Custom `.jar`)
Oracle Database, IBM Db2 (LUW), Snowflake, DuckDB, H2 Database, Apache Derby, HSQLDB, Trino / Presto, Firebird, Vertica, SAP HANA, Exasol, Teradata, Amazon Athena, and Custom Type-4 JDBC `.jar` drivers.

> JDBC drivers run through the built-in zero-dependency `JdbcBridge.java` bridge and require Java 11+ (`brew install openjdk`). All 20 native drivers work out of the box with no Java required.

---

## Features

- **SQL Commander** — Offline-bundled Monaco Editor with live schema/table/column/alias/function autocomplete, multi-statement PostgreSQL-compliant splitter (`$$` dollar-quoting, nested `/* /* */ */`, `E'...'`), SQL formatting, script variables (`${var}` / `:var`), SQL bookmarks, query history, query cancellation, and per-tab transaction sessions (`AUTO` / `BEGIN` / `COMMIT` / `ROLLBACK`).
- **Virtualized Result Grid & Cell Editors** — `@tanstack/react-virtual` grid handling large result sets smoothly, quick filter, sorting, Copy As (`CSV`, `TSV`, `JSON`, `SQL`, `Markdown`), plus dedicated Text, JSON, and Binary Hex Dump editors. Copyable error/message cards with one-click **Copy Errors** / **Copy All**.
- **Table Data Editor** — Server-side pagination, multi-condition filters (`AND`/`OR`, parameterized SQL-injection-safe), sorting, inline cell editing, add/duplicate/delete rows, visual diff highlights, SQL preview, and transactional batch commits (supports both PK and PK-less `ctid` tables).
- **Visual Table Designer** — Graphical `CREATE TABLE` and `ALTER TABLE` designer covering columns, types, defaults, identity, PK/Unique/Nullable, Foreign Keys, Indexes, and Check Constraints with live DDL preview.
- **ER Diagrams** — Auto-laid-out foreign key graphs via React Flow + Dagre (`LR`/`TB` toggle, table search/highlight, MiniMap, double-click to open table, PNG/SVG export).
- **Visual SQL Query Builder** — Drag tables from a schema picker, auto-join via foreign keys or draw custom joins (`INNER`/`LEFT`/`RIGHT`/`FULL`), configure aggregates (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`), `DISTINCT`, `WHERE`, `GROUP BY`, `ORDER BY`, `LIMIT`, live SQL preview, and inline execution.
- **Visual Explain Plan** — Parses `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, FORMAT JSON)` into an interactive node tree with cost/time percentages, bottleneck warnings, raw JSON toggle, and PNG export.
- **Result Charts** — Interactive Bar, Line, Area, Pie/Donut, and Scatter charts via Recharts with PNG export.
- **Import / Export** — Export to **CSV, TSV, JSON, SQL `INSERT`, XML, Excel (`.xlsx`), and Markdown**. Import **CSV / JSON** with header/type inference, column mapping, preview, and transactional batch inserts.
- **Server Monitor** — Live `pg_stat_activity`, `pg_locks`, cache hit ratio, DB size, top tables, auto-refresh, and `pg_cancel_backend` / `pg_terminate_backend` controls.
- **Security & Connectivity** — Pure-Rust TLS (`rustls` + `ring`: `disable`, `prefer`, `require`, `verify-ca`, `verify-full`), pure-Rust SSH local port forwarding (`russh`, password & private key auth), Read-Only connection mode, and **Argon2id + AES-256-GCM** Master Password encrypted vault.
- **Companion CLI (`dbvis-cli`)** — Scriptable PostgreSQL CLI sharing the same `dbvis_core` Rust library.

---

## Performance Benchmarks

Measured via `cargo run --release --manifest-path src-tauri/Cargo.toml --example perf_bench`:

### macOS Apple Silicon (PostgreSQL 19.0)
- **SQL Splitter (10,000 statements, 0.85 MB):** `1.65 ms` (**511.5 MB/s**)
- **Query Execution & Binary Decode (50,000 rows, 10 PG types):** `63.1 ms` (**792,548 rows/s**)
- **`SELECT 1` round-trip latency:** `p50 = 0.216 ms`, `p95 = 0.247 ms`
- **Fresh TLS connection test:** `3.28 ms`
- **ERD graph (25 tables, 23 FKs):** `3.89 ms`
- **Export 50,000 rows (CSV / SQL / JSON / XML):** `148 ms` / `189 ms` / `210 ms` / `271 ms`
- **Export 25,000 rows (XLSX):** `264 ms`
- **Import 25,000 CSV rows (1 TX):** `551 ms` (**45,344 rows/s**)
- **Vault unlock (`Argon2id` + `AES-256-GCM`):** `18.5 ms`

### Windows x64 — Ryzen 5 7500F (PostgreSQL 17.12, SSL)
- **SQL Splitter (10,000 statements, 0.85 MB):** `1.46 ms` (**580.88 MB/s**)
- **Query Execution & Binary Decode (5,000 / 50,000 rows, 10 PG types):** `12.33 ms` (**405,538 rows/s**) / `158.34 ms` (**315,781 rows/s**)
- **`SELECT 1` round-trip latency:** `min = 0.105 ms`, `p50 = 0.165 ms`, `p95 = 0.220 ms`
- **Fresh TLS connection test:** `19.85 ms`
- **Table Data Viewer (100k rows):** Page 1 (`LIMIT 100`) `18.59 ms` · `ILIKE + ORDER BY` `30.08 ms`
- **Transactional Batch Mutations (500 rows, 1 TX):** INSERT `103.74 ms` · UPDATE `126.09 ms` · DELETE `115.90 ms`
- **ERD graph (25 tables, 23 FKs):** `5.07 ms` · **Autocomplete catalog:** `4.75 ms` · **EXPLAIN ANALYZE (100k rows):** `24.04 ms`
- **Export 50,000 rows (CSV / SQL / JSON / XML):** `205.59 ms` / `255.87 ms` / `327.95 ms` / `329.09 ms`
- **Export 25,000 rows (XLSX):** `344.58 ms` (**72,552 rows/s**)
- **Import 25,000 CSV rows (1 TX):** `350.60 ms` (**71,307 rows/s**)
- **Vault unlock (`Argon2id` + `AES-256-GCM`, 50 profiles):** `16.78 ms`

---

## Development & Building from Source

### Prerequisites
- Node.js 20+ & npm
- Rust (stable) & Cargo
- Platform prerequisites for [Tauri v2](https://v2.tauri.app/start/prerequisites/)

### Commands
```bash
# Install frontend dependencies
npm install

# Run desktop app in dev mode
npm run tauri dev

# Build production desktop bundle (.app / .dmg)
npm run tauri build

# Run unit + live PostgreSQL integration tests
cargo test --manifest-path src-tauri/Cargo.toml

# Run companion CLI
cargo run --release --manifest-path src-tauri/Cargo.toml --bin dbvis-cli -- test --url "postgres://user@127.0.0.1:5432/postgres"
cargo run --release --manifest-path src-tauri/Cargo.toml --bin dbvis-cli -- query --url "postgres://user@127.0.0.1:5432/postgres" --sql "SELECT version()" --format table
cargo run --release --manifest-path src-tauri/Cargo.toml --bin dbvis-cli -- export --url "postgres://user@127.0.0.1:5432/postgres" --schema public --table users --format xlsx --output users.xlsx
```

## License

MIT
