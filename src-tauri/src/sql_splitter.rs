#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlStatement {
    pub sql: String,
    pub start_line: usize,
    pub start_offset: usize,
    pub end_offset: usize,
}

/// PostgreSQL-compliant SQL script splitter.
/// Handles:
/// - Single-quoted strings `'...'` with `''` escapes
/// - Escape strings `E'...'` / `e'...'` with backslash escapes
/// - Double-quoted identifiers `"..."` with `""` escapes
/// - Line comments `-- ... \n`
/// - Nested block comments `/* /* ... */ */`
/// - Dollar-quoted strings `$$...$$` and `$tag$...$tag$`
pub fn split_sql_statements(input: &str) -> Vec<SqlStatement> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut stmt_start = 0;
    let mut line = 1usize;
    let mut stmt_start_line: Option<usize> = None;
    let mut results = Vec::new();

    while i < len {
        let b = bytes[i];

        if stmt_start_line.is_none() && !b.is_ascii_whitespace() {
            // Skip setting start line on comments if nothing else precedes
            let is_line_comment = b == b'-' && i + 1 < len && bytes[i + 1] == b'-';
            let is_block_comment = b == b'/' && i + 1 < len && bytes[i + 1] == b'*';
            if !is_line_comment && !is_block_comment {
                stmt_start_line = Some(line);
            }
        }

        // Line comment --
        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Nested block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            let mut depth = 1usize;
            while i < len && depth > 0 {
                if bytes[i] == b'\n' {
                    line += 1;
                    i += 1;
                } else if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        // Escape string E'...' / e'...'
        if (b == b'E' || b == b'e')
            && i + 1 < len
            && bytes[i + 1] == b'\''
            && (i == 0 || !is_ident_char(bytes[i - 1]))
        {
            i += 2;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        // Single-quoted string '...'
        if b == b'\'' {
            i += 1;
            while i < len {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        // Double-quoted identifier "..."
        if b == b'"' {
            i += 1;
            while i < len {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        // Dollar-quoted string $tag$...$tag$
        if b == b'$' {
            if let Some(tag_len) = parse_dollar_tag(&bytes[i..]) {
                let tag = &bytes[i..i + tag_len];
                i += tag_len;
                let mut found = false;
                while i + tag_len <= len {
                    if &bytes[i..i + tag_len] == tag {
                        i += tag_len;
                        found = true;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                if !found {
                    i = len;
                }
                continue;
            }
        }

        if b == b';' {
            let slice = &input[stmt_start..i];
            if has_executable_sql(slice) {
                let trimmed = slice.trim();
                let leading_ws = slice.len() - slice.trim_start().len();
                let start_off = stmt_start + leading_ws;
                let end_off = start_off + trimmed.len();
                results.push(SqlStatement {
                    sql: trimmed.to_string(),
                    start_line: stmt_start_line.unwrap_or(line),
                    start_offset: start_off,
                    end_offset: end_off,
                });
            }
            i += 1;
            stmt_start = i;
            stmt_start_line = None;
            continue;
        }

        if b == b'\n' {
            line += 1;
        }
        i += 1;
    }

    if stmt_start < len {
        let slice = &input[stmt_start..len];
        if has_executable_sql(slice) {
            let trimmed = slice.trim();
            let leading_ws = slice.len() - slice.trim_start().len();
            let start_off = stmt_start + leading_ws;
            let end_off = start_off + trimmed.len();
            results.push(SqlStatement {
                sql: trimmed.to_string(),
                start_line: stmt_start_line.unwrap_or(1),
                start_offset: start_off,
                end_offset: end_off,
            });
        }
    }

    results
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn parse_dollar_tag(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() || bytes[0] != b'$' {
        return None;
    }
    if bytes.len() >= 2 && bytes[1] == b'$' {
        return Some(2);
    }
    if bytes.len() >= 2 && (bytes[1].is_ascii_alphabetic() || bytes[1] == b'_') {
        let mut j = 2;
        while j < bytes.len() {
            let c = bytes[j];
            if c == b'$' {
                return Some(j + 1);
            }
            if c.is_ascii_alphanumeric() || c == b'_' {
                j += 1;
            } else {
                return None;
            }
        }
    }
    None
}

/// Checks if a SQL snippet contains anything other than whitespace and comments.
fn has_executable_sql(s: &str) -> bool {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            let mut depth = 1usize;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        return true;
    }
    false
}

/// Returns true if the given single SQL statement appears to be read-only (safe for read-only mode / EXPLAIN).
pub fn is_mutating_statement(sql: &str) -> bool {
    let first = sql
        .trim_start()
        .lines()
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("--") {
                ""
            } else {
                t
            }
        })
        .find(|l| !l.is_empty())
        .unwrap_or("");

    let keyword = first
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();

    matches!(
        keyword.as_str(),
        "INSERT"
            | "UPDATE"
            | "DELETE"
            | "MERGE"
            | "CREATE"
            | "ALTER"
            | "DROP"
            | "TRUNCATE"
            | "GRANT"
            | "REVOKE"
            | "COMMENT"
            | "VACUUM"
            | "REINDEX"
            | "CLUSTER"
            | "REFRESH"
            | "CALL"
            | "DO"
            | "COPY"
            | "LOCK"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_basic_statements() {
        let sql = "SELECT 1; SELECT 2;\n  -- only comment\n; SELECT 3";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 3);
        assert_eq!(stmts[0].sql, "SELECT 1");
        assert_eq!(stmts[1].sql, "SELECT 2");
        assert_eq!(stmts[2].sql, "SELECT 3");
    }

    #[test]
    fn handles_quotes_and_escapes() {
        let sql = r#"SELECT 'a;b''c', E'x\';y', "col;name"; SELECT 2;"#;
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[1].sql, "SELECT 2");
    }

    #[test]
    fn handles_dollar_quoting_functions() {
        let sql = r#"
        CREATE FUNCTION f() RETURNS text LANGUAGE plpgsql AS $$
        BEGIN
            RETURN 'hello; world';
        END;
        $$;
        CREATE FUNCTION g() RETURNS text LANGUAGE plpgsql AS $body$
        BEGIN
            RETURN 'nested $$ ; tag';
        END;
        $body$;
        SELECT f(), g();
        "#;
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 3);
        assert!(stmts[0].sql.starts_with("CREATE FUNCTION f()"));
        assert!(stmts[1].sql.starts_with("CREATE FUNCTION g()"));
        assert_eq!(stmts[2].sql, "SELECT f(), g()");
    }

    #[test]
    fn handles_nested_block_comments() {
        let sql = "/* outer /* inner ; */ still comment ; */ SELECT 42; /* trailing */";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 1);
        assert_eq!(stmts[0].sql, "/* outer /* inner ; */ still comment ; */ SELECT 42");
    }

    #[test]
    fn tracks_start_lines() {
        let sql = "-- header\n\nSELECT 1;\n\n\nSELECT 2;";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0].start_line, 3);
        assert_eq!(stmts[1].start_line, 6);
    }
}
