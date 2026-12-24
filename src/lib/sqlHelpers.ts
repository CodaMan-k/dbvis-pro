import { format } from 'sql-formatter';

export function quoteIdent(name: string): string {
  return `"${name.replace(/"/g, '""')}"`;
}

export function qualifiedName(schema: string, name: string): string {
  return `${quoteIdent(schema)}.${quoteIdent(name)}`;
}

export function formatSql(sql: string, driver?: string): string {
  try {
    let language: 'postgresql' | 'mysql' | 'mariadb' | 'sqlite' | 'transactsql' | 'sql' = 'postgresql';
    if (driver) {
      const d = driver.toLowerCase();
      if (d === 'mysql' || d === 'tidb' || d === 'singlestore' || d === 'aurora-mysql') language = 'mysql';
      else if (d === 'mariadb') language = 'mariadb';
      else if (d === 'sqlite') language = 'sqlite';
      else if (d === 'mssql' || d === 'azure-sql' || d === 'sybase') language = 'transactsql';
      else if (['oracle', 'db2', 'snowflake', 'duckdb', 'h2', 'trino', 'clickhouse'].includes(d)) language = 'sql';
    }
    return format(sql, {
      language,
      tabWidth: 2,
      keywordCase: 'upper',
      linesBetweenQueries: 2,
    });
  } catch {
    return sql;
  }
}

/**
 * Extracts `${var}` and `:var` template placeholders while ignoring
 * PostgreSQL `::type` casts, quoted strings, comments, and dollar-quoted blocks.
 */
export function extractSqlVariables(sql: string): string[] {
  const vars = new Set<string>();
  const len = sql.length;
  let i = 0;

  while (i < len) {
    const ch = sql[i];
    const next = sql[i + 1];

    // Line comment
    if (ch === '-' && next === '-') {
      i += 2;
      while (i < len && sql[i] !== '\n') i++;
      continue;
    }
    // Block comment
    if (ch === '/' && next === '*') {
      i += 2;
      let depth = 1;
      while (i < len && depth > 0) {
        if (sql[i] === '/' && sql[i + 1] === '*') {
          depth++;
          i += 2;
        } else if (sql[i] === '*' && sql[i + 1] === '/') {
          depth--;
          i += 2;
        } else {
          i++;
        }
      }
      continue;
    }
    // Single-quoted string
    if (ch === "'") {
      i++;
      while (i < len) {
        if (sql[i] === "'" && sql[i + 1] === "'") {
          i += 2;
        } else if (sql[i] === "'") {
          i++;
          break;
        } else {
          i++;
        }
      }
      continue;
    }
    // Double-quoted identifier
    if (ch === '"') {
      i++;
      while (i < len) {
        if (sql[i] === '"' && sql[i + 1] === '"') {
          i += 2;
        } else if (sql[i] === '"') {
          i++;
          break;
        } else {
          i++;
        }
      }
      continue;
    }
    // ${var} syntax
    if (ch === '$' && next === '{') {
      const end = sql.indexOf('}', i + 2);
      if (end > i + 2) {
        const name = sql.slice(i + 2, end).trim();
        if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
          vars.add(name);
        }
        i = end + 1;
        continue;
      }
    }
    // :var syntax (skip :: cast and preceded by alphanumeric/:)
    if (ch === ':' && next !== ':' && (i === 0 || !/[A-Za-z0-9_:]/.test(sql[i - 1]))) {
      const match = sql.slice(i + 1).match(/^([A-Za-z_][A-Za-z0-9_]*)/);
      if (match) {
        vars.add(match[1]);
        i += 1 + match[1].length;
        continue;
      }
    }

    i++;
  }

  return Array.from(vars);
}

export function substituteSqlVariables(sql: string, values: Record<string, string>): string {
  let out = sql;
  for (const [key, val] of Object.entries(values)) {
    const escapedKey = key.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    out = out.replace(new RegExp(`\\$\\{\\s*${escapedKey}\\s*\\}`, 'g'), val);
    out = out.replace(new RegExp(`(?<![A-Za-z0-9_:]):${escapedKey}(?![A-Za-z0-9_])`, 'g'), val);
  }
  return out;
}

export function formatCellValue(value: unknown): string {
  if (value === null || value === undefined) return '';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') return String(value);
  if (typeof value === 'string') return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export function rowsToCsv(headers: string[], rows: unknown[][], delimiter = ','): string {
  const esc = (s: string) => {
    if (s.includes(delimiter) || s.includes('"') || s.includes('\n') || s.includes('\r')) {
      return `"${s.replace(/"/g, '""')}"`;
    }
    return s;
  };
  const lines = [headers.map(esc).join(delimiter)];
  for (const row of rows) {
    lines.push(row.map((c) => esc(formatCellValue(c))).join(delimiter));
  }
  return lines.join('\n');
}

export function rowsToJson(headers: string[], rows: unknown[][]): string {
  const objs = rows.map((row) => {
    const obj: Record<string, unknown> = {};
    headers.forEach((h, i) => {
      obj[h] = row[i] ?? null;
    });
    return obj;
  });
  return JSON.stringify(objs, null, 2);
}

export function rowsToSqlInserts(tableName: string, headers: string[], rows: unknown[][]): string {
  const cols = headers.map(quoteIdent).join(', ');
  return rows
    .map((row) => {
      const vals = row
        .map((v) => {
          if (v === null || v === undefined) return 'NULL';
          if (typeof v === 'boolean') return v ? 'TRUE' : 'FALSE';
          if (typeof v === 'number') return String(v);
          const s = typeof v === 'string' ? v : JSON.stringify(v);
          return `'${s.replace(/'/g, "''")}'`;
        })
        .join(', ');
      return `INSERT INTO ${tableName} (${cols}) VALUES (${vals});`;
    })
    .join('\n');
}

export function rowsToMarkdown(headers: string[], rows: unknown[][]): string {
  const head = `| ${headers.join(' | ')} |`;
  const sep = `| ${headers.map(() => '---').join(' | ')} |`;
  const body = rows.map(
    (r) =>
      `| ${r
        .map((v) =>
          v === null || v === undefined
            ? '*NULL*'
            : formatCellValue(v).replace(/\|/g, '\\|').replace(/\n/g, ' '),
        )
        .join(' | ')} |`,
  );
  return [head, sep, ...body].join('\n');
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatDuration(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const mins = Math.floor(seconds / 60);
  if (mins < 60) return `${mins}m ${seconds % 60}s`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ${mins % 60}m`;
  const days = Math.floor(hours / 24);
  return `${days}d ${hours % 24}h`;
}

export const PG_COMMON_TYPES = [
  'BIGINT',
  'INTEGER',
  'SMALLINT',
  'SERIAL',
  'BIGSERIAL',
  'TEXT',
  'VARCHAR(255)',
  'CHAR(10)',
  'BOOLEAN',
  'NUMERIC(12,2)',
  'NUMERIC',
  'DOUBLE PRECISION',
  'REAL',
  'DATE',
  'TIME',
  'TIMETZ',
  'TIMESTAMP',
  'TIMESTAMPTZ',
  'INTERVAL',
  'UUID',
  'JSONB',
  'JSON',
  'BYTEA',
  'INET',
  'CIDR',
  'TEXT[]',
  'INTEGER[]',
];

export const ENV_TAG_COLORS: Record<string, string> = {
  PROD: 'bg-rose-500/20 text-rose-400 border-rose-500/40',
  STAGING: 'bg-amber-500/20 text-amber-400 border-amber-500/40',
  DEV: 'bg-emerald-500/20 text-emerald-400 border-emerald-500/40',
  LOCAL: 'bg-blue-500/20 text-blue-400 border-blue-500/40',
  TEST: 'bg-violet-500/20 text-violet-400 border-violet-500/40',
};
