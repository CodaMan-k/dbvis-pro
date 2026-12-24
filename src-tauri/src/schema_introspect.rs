use crate::error::{AppError, AppResult};
use crate::models::{
    ActivitySession, AutocompleteCatalog, AutocompleteColumn, AutocompleteTable, ColumnInfo,
    ConstraintInfo, DatabaseInfo, DbStatSummary, EnumTypeInfo, ErdColumn, ErdEdge, ErdGraph,
    ErdNode, ForeignKeyInfo, FunctionInfo, IndexInfo, LockInfo, SchemaInfo, SchemaObjects,
    SequenceInfo, ServerMonitorSnapshot, TableDetails, TableSizeEntry, TableStats, TableSummary,
    TriggerInfo, ViewInfo,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use tokio_postgres::Client;

pub fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn quote_literal(val: &str) -> String {
    format!("'{}'", val.replace('\'', "''"))
}

pub fn qualified_name(schema: &str, name: &str) -> String {
    format!("{}.{}", quote_ident(schema), quote_ident(name))
}

pub async fn list_databases(client: &Client) -> AppResult<Vec<DatabaseInfo>> {
    let rows = client
        .query(
            r#"
            SELECT
                d.datname,
                pg_get_userbyid(d.datdba) AS owner,
                pg_encoding_to_char(d.encoding) AS encoding,
                COALESCE(pg_database_size(d.datname), 0)::bigint AS size_bytes,
                pg_size_pretty(COALESCE(pg_database_size(d.datname), 0)) AS size_pretty
            FROM pg_database d
            WHERE d.datistemplate = false
            ORDER BY d.datname
            "#,
            &[],
        )
        .await?;

    Ok(rows
        .into_iter()
        .map(|r| DatabaseInfo {
            name: r.get("datname"),
            owner: r.get("owner"),
            encoding: r.get("encoding"),
            size_bytes: r.get("size_bytes"),
            size_pretty: r.get("size_pretty"),
        })
        .collect())
}

pub async fn list_schemas(client: &Client, include_system: bool) -> AppResult<Vec<SchemaInfo>> {
    let sql = if include_system {
        r#"
        SELECT
            n.nspname AS name,
            pg_get_userbyid(n.nspowner) AS owner,
            COUNT(c.oid) FILTER (WHERE c.relkind IN ('r', 'p'))::bigint AS table_count,
            COUNT(c.oid) FILTER (WHERE c.relkind IN ('v', 'm'))::bigint AS view_count
        FROM pg_namespace n
        LEFT JOIN pg_class c ON c.relnamespace = n.oid
        GROUP BY n.nspname, n.nspowner
        ORDER BY
            CASE WHEN n.nspname = 'public' THEN 0 WHEN n.nspname LIKE 'pg_%' OR n.nspname = 'information_schema' THEN 2 ELSE 1 END,
            n.nspname
        "#
    } else {
        r#"
        SELECT
            n.nspname AS name,
            pg_get_userbyid(n.nspowner) AS owner,
            COUNT(c.oid) FILTER (WHERE c.relkind IN ('r', 'p'))::bigint AS table_count,
            COUNT(c.oid) FILTER (WHERE c.relkind IN ('v', 'm'))::bigint AS view_count
        FROM pg_namespace n
        LEFT JOIN pg_class c ON c.relnamespace = n.oid
        WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
          AND n.nspname NOT LIKE 'pg_toast%'
          AND n.nspname NOT LIKE 'pg_temp_%'
        GROUP BY n.nspname, n.nspowner
        ORDER BY
            CASE WHEN n.nspname = 'public' THEN 0 ELSE 1 END,
            n.nspname
        "#
    };

    let rows = client.query(sql, &[]).await?;
    Ok(rows
        .into_iter()
        .map(|r| SchemaInfo {
            name: r.get("name"),
            owner: r.get("owner"),
            table_count: r.get("table_count"),
            view_count: r.get("view_count"),
        })
        .collect())
}

pub async fn list_schema_objects(client: &Client, schema: &str) -> AppResult<SchemaObjects> {
    // Tables
    let table_rows = client
        .query(
            r#"
            SELECT
                c.relname AS name,
                GREATEST(c.reltuples::bigint, 0) AS estimated_rows,
                COALESCE(pg_total_relation_size(c.oid), 0)::bigint AS total_size_bytes,
                pg_size_pretty(COALESCE(pg_total_relation_size(c.oid), 0)) AS total_size_pretty,
                obj_description(c.oid, 'pg_class') AS comment
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1
              AND c.relkind IN ('r', 'p')
            ORDER BY c.relname
            "#,
            &[&schema],
        )
        .await?;

    let tables = table_rows
        .into_iter()
        .map(|r| TableSummary {
            schema: schema.to_string(),
            name: r.get("name"),
            estimated_rows: r.get("estimated_rows"),
            total_size_bytes: r.get("total_size_bytes"),
            total_size_pretty: r.get("total_size_pretty"),
            comment: r.get("comment"),
        })
        .collect();

    // Views & Materialized views
    let view_rows = client
        .query(
            r#"
            SELECT
                c.relname AS name,
                (c.relkind = 'm') AS is_materialized,
                pg_get_userbyid(c.relowner) AS owner,
                obj_description(c.oid, 'pg_class') AS comment
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1
              AND c.relkind IN ('v', 'm')
            ORDER BY c.relname
            "#,
            &[&schema],
        )
        .await?;

    let mut views = Vec::new();
    let mut materialized_views = Vec::new();
    for r in view_rows {
        let is_mat: bool = r.get("is_materialized");
        let item = ViewInfo {
            schema: schema.to_string(),
            name: r.get("name"),
            is_materialized: is_mat,
            owner: r.get("owner"),
            comment: r.get("comment"),
        };
        if is_mat {
            materialized_views.push(item);
        } else {
            views.push(item);
        }
    }

    // Functions & Procedures
    let fn_rows = client
        .query(
            r#"
            SELECT
                p.oid,
                p.proname AS name,
                pg_get_function_identity_arguments(p.oid) AS identity_args,
                pg_get_function_result(p.oid) AS return_type,
                l.lanname AS language,
                p.prokind::text AS kind
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            JOIN pg_language l ON l.oid = p.prolang
            WHERE n.nspname = $1
            ORDER BY p.proname, identity_args
            "#,
            &[&schema],
        )
        .await?;

    let functions = fn_rows
        .into_iter()
        .map(|r| {
            let pk: String = r.get("kind");
            let kind = match pk.as_str() {
                "p" => "procedure",
                "a" => "aggregate",
                "w" => "window",
                _ => "function",
            }
            .to_string();
            FunctionInfo {
                oid: r.get("oid"),
                schema: schema.to_string(),
                name: r.get("name"),
                identity_args: r.get("identity_args"),
                return_type: r.get::<_, Option<String>>("return_type").unwrap_or_default(),
                language: r.get("language"),
                kind,
            }
        })
        .collect();

    // Sequences
    let seq_rows = client
        .query(
            r#"
            SELECT
                s.sequencename AS name,
                s.data_type::text AS data_type,
                s.start_value::bigint AS start_value,
                s.increment_by::bigint AS increment_by,
                s.last_value::bigint AS last_value,
                s.cycle
            FROM pg_sequences s
            WHERE s.schemaname = $1
            ORDER BY s.sequencename
            "#,
            &[&schema],
        )
        .await?;

    let sequences = seq_rows
        .into_iter()
        .map(|r| SequenceInfo {
            schema: schema.to_string(),
            name: r.get("name"),
            data_type: r.get("data_type"),
            start_value: r.get("start_value"),
            increment_by: r.get("increment_by"),
            last_value: r.get("last_value"),
            cycle: r.get("cycle"),
        })
        .collect();

    // Enums
    let enum_rows = client
        .query(
            r#"
            SELECT
                t.typname AS name,
                array_agg(e.enumlabel ORDER BY e.enumsortorder) AS labels
            FROM pg_type t
            JOIN pg_namespace n ON n.oid = t.typnamespace
            JOIN pg_enum e ON e.enumtypid = t.oid
            WHERE n.nspname = $1
              AND t.typtype = 'e'
            GROUP BY t.typname
            ORDER BY t.typname
            "#,
            &[&schema],
        )
        .await?;

    let enums = enum_rows
        .into_iter()
        .map(|r| EnumTypeInfo {
            schema: schema.to_string(),
            name: r.get("name"),
            labels: r.get("labels"),
        })
        .collect();

    Ok(SchemaObjects {
        schema: schema.to_string(),
        tables,
        views,
        materialized_views,
        functions,
        sequences,
        enums,
    })
}

pub async fn get_table_details(
    client: &Client,
    schema: &str,
    table: &str,
) -> AppResult<TableDetails> {
    let rel_row = client
        .query_opt(
            r#"
            SELECT
                c.oid,
                c.relkind::text AS relkind,
                obj_description(c.oid, 'pg_class') AS comment
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1 AND c.relname = $2
            "#,
            &[&schema, &table],
        )
        .await?
        .ok_or_else(|| AppError::Message(format!("Relation {}.{} not found", schema, table)))?;

    let oid: u32 = rel_row.get("oid");
    let relkind: String = rel_row.get("relkind");
    let comment: Option<String> = rel_row.get("comment");
    let is_view = relkind == "v" || relkind == "m";
    let is_materialized = relkind == "m";

    // Primary keys
    let pk_rows = client
        .query(
            r#"
            SELECT a.attname AS col
            FROM pg_constraint con
            JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = ANY(con.conkey)
            WHERE con.conrelid = $1 AND con.contype = 'p'
            ORDER BY array_position(con.conkey, a.attnum)
            "#,
            &[&oid],
        )
        .await?;
    let primary_keys: Vec<String> = pk_rows.into_iter().map(|r| r.get("col")).collect();
    let pk_set: HashSet<String> = primary_keys.iter().cloned().collect();

    // Unique single-column constraints/indexes
    let unique_rows = client
        .query(
            r#"
            SELECT a.attname AS col
            FROM pg_index i
            JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
            WHERE i.indrelid = $1
              AND i.indisunique = true
              AND i.indnkeyatts = 1
              AND i.indpred IS NULL
            "#,
            &[&oid],
        )
        .await?;
    let unique_set: HashSet<String> = unique_rows.into_iter().map(|r| r.get("col")).collect();

    // Foreign keys
    let fk_rows = client
        .query(
            r#"
            SELECT
                con.conname AS name,
                ARRAY(
                    SELECT a.attname FROM unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord)
                    JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.attnum
                    ORDER BY k.ord
                ) AS source_columns,
                tn.nspname AS target_schema,
                tc.relname AS target_table,
                ARRAY(
                    SELECT a.attname FROM unnest(con.confkey) WITH ORDINALITY AS k(attnum, ord)
                    JOIN pg_attribute a ON a.attrelid = con.confrelid AND a.attnum = k.attnum
                    ORDER BY k.ord
                ) AS target_columns,
                con.confupdtype::text AS on_update,
                con.confdeltype::text AS on_delete,
                pg_get_constraintdef(con.oid) AS definition
            FROM pg_constraint con
            JOIN pg_class tc ON tc.oid = con.confrelid
            JOIN pg_namespace tn ON tn.oid = tc.relnamespace
            WHERE con.conrelid = $1 AND con.contype = 'f'
            ORDER BY con.conname
            "#,
            &[&oid],
        )
        .await?;

    let mut fk_map: HashMap<String, (String, String, String)> = HashMap::new();
    let foreign_keys: Vec<ForeignKeyInfo> = fk_rows
        .into_iter()
        .map(|r| {
            let source_columns: Vec<String> = r.get("source_columns");
            let target_schema: String = r.get("target_schema");
            let target_table: String = r.get("target_table");
            let target_columns: Vec<String> = r.get("target_columns");
            for (sc, tc) in source_columns.iter().zip(target_columns.iter()) {
                fk_map.insert(
                    sc.clone(),
                    (target_schema.clone(), target_table.clone(), tc.clone()),
                );
            }
            ForeignKeyInfo {
                name: r.get("name"),
                source_schema: schema.to_string(),
                source_table: table.to_string(),
                source_columns,
                target_schema,
                target_table,
                target_columns,
                on_update: fk_action_label(r.get("on_update")),
                on_delete: fk_action_label(r.get("on_delete")),
                definition: r.get("definition"),
            }
        })
        .collect();

    // Columns
    let col_rows = client
        .query(
            r#"
            SELECT
                a.attname AS name,
                a.attnum::int AS ordinal_position,
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
                t.typname AS udt_name,
                NOT a.attnotnull AS nullable,
                pg_get_expr(ad.adbin, ad.adrelid) AS default_value,
                (a.attidentity <> '') AS is_identity,
                CASE a.attidentity
                    WHEN 'a' THEN 'ALWAYS'
                    WHEN 'd' THEN 'BY DEFAULT'
                    ELSE NULL
                END AS identity_generation,
                col_description(a.attrelid, a.attnum) AS comment
            FROM pg_attribute a
            JOIN pg_type t ON t.oid = a.atttypid
            LEFT JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum
            WHERE a.attrelid = $1
              AND a.attnum > 0
              AND NOT a.attisdropped
            ORDER BY a.attnum
            "#,
            &[&oid],
        )
        .await?;

    let columns: Vec<ColumnInfo> = col_rows
        .into_iter()
        .map(|r| {
            let name: String = r.get("name");
            let fk = fk_map.get(&name);
            ColumnInfo {
                is_primary_key: pk_set.contains(&name),
                is_foreign_key: fk.is_some(),
                is_unique: unique_set.contains(&name),
                fk_target_schema: fk.map(|f| f.0.clone()),
                fk_target_table: fk.map(|f| f.1.clone()),
                fk_target_column: fk.map(|f| f.2.clone()),
                name,
                ordinal_position: r.get("ordinal_position"),
                data_type: r.get("data_type"),
                udt_name: r.get("udt_name"),
                nullable: r.get("nullable"),
                default_value: r.get("default_value"),
                is_identity: r.get("is_identity"),
                identity_generation: r.get("identity_generation"),
                comment: r.get("comment"),
            }
        })
        .collect();

    // Indexes
    let idx_rows = client
        .query(
            r#"
            SELECT
                ic.relname AS name,
                am.amname AS method,
                i.indisunique AS is_unique,
                i.indisprimary AS is_primary,
                ARRAY(
                    SELECT COALESCE(a.attname, pg_get_indexdef(i.indexrelid, k.ord::int, true))
                    FROM unnest(i.indkey::int2[]) WITH ORDINALITY AS k(attnum, ord)
                    LEFT JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum
                    WHERE k.ord <= i.indnkeyatts
                    ORDER BY k.ord
                ) AS columns,
                pg_size_pretty(COALESCE(pg_relation_size(ic.oid), 0)) AS size_pretty,
                pg_get_indexdef(i.indexrelid) AS definition
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE i.indrelid = $1
            ORDER BY i.indisprimary DESC, ic.relname
            "#,
            &[&oid],
        )
        .await?;

    let indexes: Vec<IndexInfo> = idx_rows
        .into_iter()
        .map(|r| IndexInfo {
            name: r.get("name"),
            method: r.get("method"),
            is_unique: r.get("is_unique"),
            is_primary: r.get("is_primary"),
            columns: r.get("columns"),
            size_pretty: r.get("size_pretty"),
            definition: r.get("definition"),
        })
        .collect();

    // Constraints
    let con_rows = client
        .query(
            r#"
            SELECT
                con.conname AS name,
                con.contype::text AS contype,
                pg_get_constraintdef(con.oid) AS definition
            FROM pg_constraint con
            WHERE con.conrelid = $1
            ORDER BY con.contype, con.conname
            "#,
            &[&oid],
        )
        .await?;

    let constraints: Vec<ConstraintInfo> = con_rows
        .into_iter()
        .map(|r| {
            let ct: String = r.get("contype");
            let label = match ct.as_str() {
                "p" => "PRIMARY KEY",
                "u" => "UNIQUE",
                "c" => "CHECK",
                "f" => "FOREIGN KEY",
                "x" => "EXCLUSION",
                _ => "OTHER",
            }
            .to_string();
            ConstraintInfo {
                name: r.get("name"),
                constraint_type: label,
                definition: r.get("definition"),
            }
        })
        .collect();

    // Triggers
    let trig_rows = client
        .query(
            r#"
            SELECT
                t.tgname AS name,
                t.tgtype::int AS tgtype,
                (t.tgenabled <> 'D') AS enabled,
                pg_get_triggerdef(t.oid) AS definition
            FROM pg_trigger t
            WHERE t.tgrelid = $1 AND NOT t.tgisinternal
            ORDER BY t.tgname
            "#,
            &[&oid],
        )
        .await?;

    let triggers: Vec<TriggerInfo> = trig_rows
        .into_iter()
        .map(|r| {
            let tgtype: i32 = r.get("tgtype");
            let timing = if (tgtype & 2) != 0 {
                "BEFORE"
            } else if (tgtype & 64) != 0 {
                "INSTEAD OF"
            } else {
                "AFTER"
            }
            .to_string();
            let mut events = Vec::new();
            if (tgtype & 4) != 0 {
                events.push("INSERT");
            }
            if (tgtype & 8) != 0 {
                events.push("DELETE");
            }
            if (tgtype & 16) != 0 {
                events.push("UPDATE");
            }
            if (tgtype & 32) != 0 {
                events.push("TRUNCATE");
            }
            TriggerInfo {
                name: r.get("name"),
                event: events.join(" OR "),
                timing,
                enabled: r.get("enabled"),
                definition: r.get("definition"),
            }
        })
        .collect();

    Ok(TableDetails {
        schema: schema.to_string(),
        name: table.to_string(),
        is_view,
        is_materialized,
        comment,
        columns,
        primary_keys,
        indexes,
        foreign_keys,
        constraints,
        triggers,
    })
}

fn fk_action_label(code: String) -> String {
    match code.as_str() {
        "a" => "NO ACTION",
        "r" => "RESTRICT",
        "c" => "CASCADE",
        "n" => "SET NULL",
        "d" => "SET DEFAULT",
        _ => "NO ACTION",
    }
    .to_string()
}

pub async fn get_object_ddl(
    client: &Client,
    object_type: &str,
    schema: &str,
    name: &str,
    oid: Option<u32>,
) -> AppResult<String> {
    match object_type {
        "table" => {
            let details = get_table_details(client, schema, name).await?;
            let mut ddl = String::new();
            ddl.push_str(&format!(
                "CREATE TABLE {} (\n",
                qualified_name(schema, name)
            ));
            let mut lines: Vec<String> = Vec::new();
            for col in &details.columns {
                let mut line = format!("    {} {}", quote_ident(&col.name), col.data_type);
                if col.is_identity {
                    if let Some(ref gen_mode) = col.identity_generation {
                        line.push_str(&format!(" GENERATED {} AS IDENTITY", gen_mode));
                    }
                } else if let Some(ref def) = col.default_value {
                    line.push_str(&format!(" DEFAULT {}", def));
                }
                if !col.nullable {
                    line.push_str(" NOT NULL");
                }
                lines.push(line);
            }
            for con in &details.constraints {
                if con.constraint_type == "PRIMARY KEY"
                    || con.constraint_type == "UNIQUE"
                    || con.constraint_type == "CHECK"
                    || con.constraint_type == "EXCLUSION"
                {
                    lines.push(format!(
                        "    CONSTRAINT {} {}",
                        quote_ident(&con.name),
                        con.definition
                    ));
                }
            }
            for fk in &details.foreign_keys {
                lines.push(format!(
                    "    CONSTRAINT {} {}",
                    quote_ident(&fk.name),
                    fk.definition
                ));
            }
            ddl.push_str(&lines.join(",\n"));
            ddl.push_str("\n);\n");

            if let Some(ref c) = details.comment {
                ddl.push_str(&format!(
                    "\nCOMMENT ON TABLE {} IS {};\n",
                    qualified_name(schema, name),
                    quote_literal(c)
                ));
            }
            for col in &details.columns {
                if let Some(ref c) = col.comment {
                    ddl.push_str(&format!(
                        "COMMENT ON COLUMN {}.{} IS {};\n",
                        qualified_name(schema, name),
                        quote_ident(&col.name),
                        quote_literal(c)
                    ));
                }
            }

            let non_pk_indexes: Vec<&IndexInfo> = details
                .indexes
                .iter()
                .filter(|idx| {
                    !idx.is_primary
                        && !details.constraints.iter().any(|c| {
                            c.constraint_type == "UNIQUE" && c.name == idx.name
                        })
                })
                .collect();
            if !non_pk_indexes.is_empty() {
                ddl.push('\n');
                for idx in non_pk_indexes {
                    ddl.push_str(&format!("{};\n", idx.definition));
                }
            }

            if !details.triggers.is_empty() {
                ddl.push('\n');
                for trig in &details.triggers {
                    ddl.push_str(&format!("{};\n", trig.definition));
                }
            }

            Ok(ddl)
        }
        "view" => {
            let row = client
                .query_one(
                    "SELECT pg_get_viewdef(c.oid, true) AS def FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relname = $2",
                    &[&schema, &name],
                )
                .await?;
            let def: String = row.get("def");
            Ok(format!(
                "CREATE OR REPLACE VIEW {} AS\n{}",
                qualified_name(schema, name),
                def
            ))
        }
        "materialized_view" => {
            let row = client
                .query_one(
                    "SELECT pg_get_viewdef(c.oid, true) AS def FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relname = $2",
                    &[&schema, &name],
                )
                .await?;
            let def: String = row.get("def");
            Ok(format!(
                "CREATE MATERIALIZED VIEW {} AS\n{}\nWITH DATA;",
                qualified_name(schema, name),
                def.trim_end_matches(';')
            ))
        }
        "function" | "procedure" => {
            let target_oid = if let Some(o) = oid {
                o
            } else {
                let row = client
                    .query_one(
                        "SELECT p.oid FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = $1 AND p.proname = $2 LIMIT 1",
                        &[&schema, &name],
                    )
                    .await?;
                row.get("oid")
            };
            let row = client
                .query_one("SELECT pg_get_functiondef($1) AS def", &[&target_oid])
                .await?;
            Ok(row.get("def"))
        }
        "sequence" => {
            let row = client
                .query_one(
                    r#"
                    SELECT data_type::text, start_value, min_value, max_value, increment_by, cache_size, cycle
                    FROM pg_sequences
                    WHERE schemaname = $1 AND sequencename = $2
                    "#,
                    &[&schema, &name],
                )
                .await?;
            let data_type: String = row.get(0);
            let start: i64 = row.get(1);
            let min: i64 = row.get(2);
            let max: i64 = row.get(3);
            let inc: i64 = row.get(4);
            let cache: i64 = row.get(5);
            let cycle: bool = row.get(6);
            Ok(format!(
                "CREATE SEQUENCE {}\n    AS {}\n    INCREMENT BY {}\n    MINVALUE {}\n    MAXVALUE {}\n    START WITH {}\n    CACHE {}\n    {}CYCLE;",
                qualified_name(schema, name),
                data_type,
                inc,
                min,
                max,
                start,
                cache,
                if cycle { "" } else { "NO " }
            ))
        }
        "enum" => {
            let rows = client
                .query(
                    r#"
                    SELECT e.enumlabel
                    FROM pg_type t
                    JOIN pg_namespace n ON n.oid = t.typnamespace
                    JOIN pg_enum e ON e.enumtypid = t.oid
                    WHERE n.nspname = $1 AND t.typname = $2
                    ORDER BY e.enumsortorder
                    "#,
                    &[&schema, &name],
                )
                .await?;
            let labels: Vec<String> = rows
                .into_iter()
                .map(|r| quote_literal(&r.get::<_, String>(0)))
                .collect();
            Ok(format!(
                "CREATE TYPE {} AS ENUM (\n    {}\n);",
                qualified_name(schema, name),
                labels.join(",\n    ")
            ))
        }
        _ => Err(AppError::Message(format!(
            "Unsupported object type: {}",
            object_type
        ))),
    }
}

pub async fn get_table_stats(
    client: &Client,
    schema: &str,
    table: &str,
) -> AppResult<TableStats> {
    let row = client
        .query_one(
            r#"
            SELECT
                COALESCE(pg_total_relation_size(c.oid), 0)::bigint AS total_size_bytes,
                pg_size_pretty(COALESCE(pg_total_relation_size(c.oid), 0)) AS total_size_pretty,
                COALESCE(pg_table_size(c.oid), 0)::bigint AS table_size_bytes,
                pg_size_pretty(COALESCE(pg_table_size(c.oid), 0)) AS table_size_pretty,
                COALESCE(pg_indexes_size(c.oid), 0)::bigint AS indexes_size_bytes,
                pg_size_pretty(COALESCE(pg_indexes_size(c.oid), 0)) AS indexes_size_pretty,
                COALESCE(pg_total_relation_size(c.reltoastrelid), 0)::bigint AS toast_size_bytes,
                pg_size_pretty(COALESCE(pg_total_relation_size(c.reltoastrelid), 0)) AS toast_size_pretty,
                COALESCE(st.n_live_tup, GREATEST(c.reltuples::bigint, 0))::bigint AS live_tuples,
                COALESCE(st.n_dead_tup, 0)::bigint AS dead_tuples,
                COALESCE(st.seq_scan, 0)::bigint AS seq_scan,
                COALESCE(st.idx_scan, 0)::bigint AS idx_scan,
                COALESCE(st.n_tup_ins, 0)::bigint AS n_tup_ins,
                COALESCE(st.n_tup_upd, 0)::bigint AS n_tup_upd,
                COALESCE(st.n_tup_del, 0)::bigint AS n_tup_del,
                st.last_vacuum::text AS last_vacuum,
                st.last_autovacuum::text AS last_autovacuum,
                st.last_analyze::text AS last_analyze,
                st.last_autoanalyze::text AS last_autoanalyze
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            LEFT JOIN pg_stat_user_tables st ON st.relid = c.oid
            WHERE n.nspname = $1 AND c.relname = $2
            "#,
            &[&schema, &table],
        )
        .await?;

    Ok(TableStats {
        schema: schema.to_string(),
        name: table.to_string(),
        total_size_bytes: row.get("total_size_bytes"),
        total_size_pretty: row.get("total_size_pretty"),
        table_size_bytes: row.get("table_size_bytes"),
        table_size_pretty: row.get("table_size_pretty"),
        indexes_size_bytes: row.get("indexes_size_bytes"),
        indexes_size_pretty: row.get("indexes_size_pretty"),
        toast_size_bytes: row.get("toast_size_bytes"),
        toast_size_pretty: row.get("toast_size_pretty"),
        live_tuples: row.get("live_tuples"),
        dead_tuples: row.get("dead_tuples"),
        seq_scan: row.get("seq_scan"),
        idx_scan: row.get("idx_scan"),
        n_tup_ins: row.get("n_tup_ins"),
        n_tup_upd: row.get("n_tup_upd"),
        n_tup_del: row.get("n_tup_del"),
        last_vacuum: row.get("last_vacuum"),
        last_autovacuum: row.get("last_autovacuum"),
        last_analyze: row.get("last_analyze"),
        last_autoanalyze: row.get("last_autoanalyze"),
    })
}

pub async fn get_erd_graph(client: &Client, schema: &str) -> AppResult<ErdGraph> {
    let tables_rows = client
        .query(
            r#"
            SELECT c.oid, c.relname AS name, GREATEST(c.reltuples::bigint, 0) AS est_rows
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1 AND c.relkind IN ('r', 'p')
            ORDER BY c.relname
            "#,
            &[&schema],
        )
        .await?;

    let pk_rows = client
        .query(
            r#"
            SELECT c.relname AS tbl, a.attname AS col
            FROM pg_constraint con
            JOIN pg_class c ON c.oid = con.conrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = ANY(con.conkey)
            WHERE n.nspname = $1 AND con.contype = 'p'
            "#,
            &[&schema],
        )
        .await?;
    let mut pk_set: HashSet<(String, String)> = HashSet::new();
    for r in pk_rows {
        pk_set.insert((r.get("tbl"), r.get("col")));
    }

    let fk_rows = client
        .query(
            r#"
            SELECT
                con.conname AS name,
                sc.relname AS source_table,
                sa.attname AS source_col,
                tn.nspname AS target_schema,
                tc.relname AS target_table,
                ta.attname AS target_col,
                con.confdeltype::text AS on_delete,
                con.confupdtype::text AS on_update
            FROM pg_constraint con
            JOIN pg_class sc ON sc.oid = con.conrelid
            JOIN pg_namespace sn ON sn.oid = sc.relnamespace
            JOIN pg_class tc ON tc.oid = con.confrelid
            JOIN pg_namespace tn ON tn.oid = tc.relnamespace
            JOIN unnest(con.conkey, con.confkey) AS cols(s_att, t_att) ON true
            JOIN pg_attribute sa ON sa.attrelid = sc.oid AND sa.attnum = cols.s_att
            JOIN pg_attribute ta ON ta.attrelid = tc.oid AND ta.attnum = cols.t_att
            WHERE sn.nspname = $1 AND con.contype = 'f'
            ORDER BY con.conname
            "#,
            &[&schema],
        )
        .await?;

    let mut fk_col_set: HashSet<(String, String)> = HashSet::new();
    let mut edges = Vec::new();
    for (idx, r) in fk_rows.into_iter().enumerate() {
        let src_table: String = r.get("source_table");
        let src_col: String = r.get("source_col");
        let tgt_schema: String = r.get("target_schema");
        let tgt_table: String = r.get("target_table");
        let tgt_col: String = r.get("target_col");
        let fk_name: String = r.get("name");
        fk_col_set.insert((src_table.clone(), src_col.clone()));
        if tgt_schema == schema {
            edges.push(ErdEdge {
                id: format!("{}_{}_{}", fk_name, src_col, idx),
                name: fk_name,
                source: format!("{}.{}", schema, src_table),
                target: format!("{}.{}", tgt_schema, tgt_table),
                source_column: src_col,
                target_column: tgt_col,
                on_delete: fk_action_label(r.get("on_delete")),
                on_update: fk_action_label(r.get("on_update")),
            });
        }
    }

    let col_rows = client
        .query(
            r#"
            SELECT
                c.relname AS tbl,
                a.attname AS col,
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
                NOT a.attnotnull AS nullable
            FROM pg_attribute a
            JOIN pg_class c ON c.oid = a.attrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = $1
              AND c.relkind IN ('r', 'p')
              AND a.attnum > 0
              AND NOT a.attisdropped
            ORDER BY c.relname, a.attnum
            "#,
            &[&schema],
        )
        .await?;

    let mut cols_by_table: BTreeMap<String, Vec<ErdColumn>> = BTreeMap::new();
    for r in col_rows {
        let tbl: String = r.get("tbl");
        let col: String = r.get("col");
        let is_pk = pk_set.contains(&(tbl.clone(), col.clone()));
        let is_fk = fk_col_set.contains(&(tbl.clone(), col.clone()));
        cols_by_table.entry(tbl).or_default().push(ErdColumn {
            name: col,
            data_type: r.get("data_type"),
            nullable: r.get("nullable"),
            is_primary_key: is_pk,
            is_foreign_key: is_fk,
        });
    }

    let nodes = tables_rows
        .into_iter()
        .map(|r| {
            let tbl: String = r.get("name");
            let est_rows: i64 = r.get("est_rows");
            ErdNode {
                id: format!("{}.{}", schema, tbl),
                schema: schema.to_string(),
                columns: cols_by_table.remove(&tbl).unwrap_or_default(),
                table: tbl,
                estimated_rows: est_rows,
            }
        })
        .collect();

    Ok(ErdGraph {
        schema: schema.to_string(),
        nodes,
        edges,
    })
}

pub async fn get_autocomplete_catalog(client: &Client) -> AppResult<AutocompleteCatalog> {
    let schema_rows = client
        .query(
            r#"
            SELECT nspname FROM pg_namespace
            WHERE nspname NOT IN ('pg_catalog', 'information_schema')
              AND nspname NOT LIKE 'pg_toast%'
              AND nspname NOT LIKE 'pg_temp_%'
            ORDER BY nspname
            "#,
            &[],
        )
        .await?;
    let schemas: Vec<String> = schema_rows.into_iter().map(|r| r.get(0)).collect();

    let pk_rows = client
        .query(
            r#"
            SELECT n.nspname AS sch, c.relname AS tbl, a.attname AS col
            FROM pg_constraint con
            JOIN pg_class c ON c.oid = con.conrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = ANY(con.conkey)
            WHERE con.contype = 'p'
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
            "#,
            &[],
        )
        .await?;
    let mut pks: HashSet<(String, String, String)> = HashSet::new();
    for r in pk_rows {
        pks.insert((r.get(0), r.get(1), r.get(2)));
    }

    let col_rows = client
        .query(
            r#"
            SELECT
                n.nspname AS sch,
                c.relname AS tbl,
                c.relkind::text AS kind,
                a.attname AS col,
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            JOIN pg_attribute a ON a.attrelid = c.oid
            WHERE c.relkind IN ('r', 'p', 'v', 'm')
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND n.nspname NOT LIKE 'pg_temp_%'
              AND a.attnum > 0
              AND NOT a.attisdropped
            ORDER BY n.nspname, c.relname, a.attnum
            "#,
            &[],
        )
        .await?;

    let mut table_map: BTreeMap<(String, String), (String, Vec<AutocompleteColumn>)> =
        BTreeMap::new();
    for r in col_rows {
        let sch: String = r.get("sch");
        let tbl: String = r.get("tbl");
        let kind_code: String = r.get("kind");
        let kind = match kind_code.as_str() {
            "v" => "view",
            "m" => "matview",
            _ => "table",
        }
        .to_string();
        let col: String = r.get("col");
        let is_pk = pks.contains(&(sch.clone(), tbl.clone(), col.clone()));
        table_map
            .entry((sch, tbl))
            .or_insert_with(|| (kind, Vec::new()))
            .1
            .push(AutocompleteColumn {
                name: col,
                data_type: r.get("data_type"),
                is_primary_key: is_pk,
            });
    }

    let tables = table_map
        .into_iter()
        .map(|((schema, name), (kind, columns))| AutocompleteTable {
            schema,
            name,
            kind,
            columns,
        })
        .collect();

    let fn_rows = client
        .query(
            r#"
            SELECT DISTINCT p.proname
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
               OR p.proname IN ('count','sum','avg','min','max','coalesce','nullif','now','current_date','current_timestamp','lower','upper','trim','substring','length','concat','jsonb_build_object','jsonb_agg','array_agg','string_agg','row_number','rank','dense_rank','lag','lead','date_trunc','extract','generate_series','age','to_char','round','ceil','floor','abs')
            ORDER BY p.proname
            LIMIT 400
            "#,
            &[],
        )
        .await?;
    let functions = fn_rows.into_iter().map(|r| r.get(0)).collect();

    Ok(AutocompleteCatalog {
        schemas,
        tables,
        functions,
    })
}

pub async fn get_server_monitor(client: &Client) -> AppResult<ServerMonitorSnapshot> {
    let info_row = client
        .query_one(
            r#"
            SELECT
                version() AS server_version,
                EXTRACT(EPOCH FROM (now() - pg_postmaster_start_time()))::bigint AS uptime_seconds,
                current_setting('max_connections')::int AS max_connections
            "#,
            &[],
        )
        .await?;

    let act_rows = client
        .query(
            r#"
            SELECT
                pid,
                COALESCE(usename, '') AS usename,
                COALESCE(datname, '') AS datname,
                COALESCE(application_name, '') AS application_name,
                COALESCE(client_addr::text, 'local') AS client_addr,
                COALESCE(state, 'background') AS state,
                wait_event_type,
                wait_event,
                COALESCE(EXTRACT(EPOCH FROM (now() - query_start)) * 1000, 0)::bigint AS duration_ms,
                COALESCE(query, '') AS query
            FROM pg_stat_activity
            ORDER BY
                CASE WHEN state = 'active' THEN 0 WHEN state = 'idle in transaction' THEN 1 ELSE 2 END,
                duration_ms DESC
            LIMIT 200
            "#,
            &[],
        )
        .await?;

    let active_sessions = act_rows
        .into_iter()
        .map(|r| ActivitySession {
            pid: r.get("pid"),
            user: r.get("usename"),
            database: r.get("datname"),
            application_name: r.get("application_name"),
            client_addr: r.get("client_addr"),
            state: r.get("state"),
            wait_event_type: r.get("wait_event_type"),
            wait_event: r.get("wait_event"),
            duration_ms: r.get("duration_ms"),
            query: r.get("query"),
        })
        .collect();

    let lock_rows = client
        .query(
            r#"
            SELECT
                l.pid,
                l.locktype,
                CASE WHEN l.relation IS NOT NULL THEN l.relation::regclass::text ELSE NULL END AS relation,
                l.mode,
                l.granted,
                COALESCE(a.query, '') AS query
            FROM pg_locks l
            LEFT JOIN pg_stat_activity a ON a.pid = l.pid
            WHERE l.pid <> pg_backend_pid()
            ORDER BY l.granted ASC, l.pid
            LIMIT 200
            "#,
            &[],
        )
        .await?;

    let locks = lock_rows
        .into_iter()
        .map(|r| LockInfo {
            pid: r.get("pid"),
            lock_type: r.get("locktype"),
            relation: r.get("relation"),
            mode: r.get("mode"),
            granted: r.get("granted"),
            query: r.get("query"),
        })
        .collect();

    let db_row = client
        .query_one(
            r#"
            SELECT
                d.datname,
                d.numbackends,
                d.xact_commit,
                d.xact_rollback,
                d.blks_read,
                d.blks_hit,
                CASE WHEN (d.blks_hit + d.blks_read) > 0
                    THEN (d.blks_hit::float8 / (d.blks_hit + d.blks_read)::float8) * 100.0
                    ELSE 100.0
                END AS cache_hit_ratio,
                COALESCE(pg_database_size(d.datname), 0)::bigint AS size_bytes,
                pg_size_pretty(COALESCE(pg_database_size(d.datname), 0)) AS size_pretty,
                d.tup_inserted,
                d.tup_updated,
                d.tup_deleted
            FROM pg_stat_database d
            WHERE d.datname = current_database()
            "#,
            &[],
        )
        .await?;

    let db_stats = DbStatSummary {
        database: db_row.get("datname"),
        num_backends: db_row.get("numbackends"),
        xact_commit: db_row.get("xact_commit"),
        xact_rollback: db_row.get("xact_rollback"),
        blks_read: db_row.get("blks_read"),
        blks_hit: db_row.get("blks_hit"),
        cache_hit_ratio: db_row.get("cache_hit_ratio"),
        size_bytes: db_row.get("size_bytes"),
        size_pretty: db_row.get("size_pretty"),
        tup_inserted: db_row.get("tup_inserted"),
        tup_updated: db_row.get("tup_updated"),
        tup_deleted: db_row.get("tup_deleted"),
    };

    let size_rows = client
        .query(
            r#"
            SELECT
                n.nspname AS schema,
                c.relname AS name,
                COALESCE(pg_total_relation_size(c.oid), 0)::bigint AS total_size_bytes,
                pg_size_pretty(COALESCE(pg_total_relation_size(c.oid), 0)) AS total_size_pretty,
                GREATEST(c.reltuples::bigint, 0) AS estimated_rows
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE c.relkind IN ('r', 'p', 'm')
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
            ORDER BY pg_total_relation_size(c.oid) DESC
            LIMIT 25
            "#,
            &[],
        )
        .await?;

    let top_tables = size_rows
        .into_iter()
        .map(|r| TableSizeEntry {
            schema: r.get("schema"),
            name: r.get("name"),
            total_size_bytes: r.get("total_size_bytes"),
            total_size_pretty: r.get("total_size_pretty"),
            estimated_rows: r.get("estimated_rows"),
        })
        .collect();

    Ok(ServerMonitorSnapshot {
        captured_at: chrono::Utc::now().to_rfc3339(),
        server_version: info_row.get("server_version"),
        uptime_seconds: info_row.get("uptime_seconds"),
        max_connections: info_row.get("max_connections"),
        active_sessions,
        locks,
        db_stats,
        top_tables,
    })
}

pub async fn cancel_backend(client: &Client, pid: i32) -> AppResult<bool> {
    let row = client
        .query_one("SELECT pg_cancel_backend($1)", &[&pid])
        .await?;
    Ok(row.get(0))
}

pub async fn terminate_backend(client: &Client, pid: i32) -> AppResult<bool> {
    let row = client
        .query_one("SELECT pg_terminate_backend($1)", &[&pid])
        .await?;
    Ok(row.get(0))
}
