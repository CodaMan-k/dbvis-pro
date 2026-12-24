import * as monaco from 'monaco-editor';
import { loader } from '@monaco-editor/react';
import editorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker';
import jsonWorker from 'monaco-editor/esm/vs/language/json/json.worker?worker';
import type { AutocompleteCatalog } from '@/types/database';

let configured = false;
let completionDisposable: monaco.IDisposable | null = null;
let currentCatalog: AutocompleteCatalog | null = null;

export function setActiveAutocompleteCatalog(cat: AutocompleteCatalog | null) {
  currentCatalog = cat;
}

const PG_KEYWORDS = [
  'SELECT', 'FROM', 'WHERE', 'JOIN', 'INNER JOIN', 'LEFT JOIN', 'RIGHT JOIN', 'FULL OUTER JOIN',
  'CROSS JOIN', 'ON', 'GROUP BY', 'HAVING', 'ORDER BY', 'ASC', 'DESC', 'NULLS FIRST', 'NULLS LAST',
  'LIMIT', 'OFFSET', 'DISTINCT', 'DISTINCT ON', 'AS', 'AND', 'OR', 'NOT', 'IN', 'IS NULL',
  'IS NOT NULL', 'LIKE', 'ILIKE', 'BETWEEN', 'CASE', 'WHEN', 'THEN', 'ELSE', 'END', 'UNION',
  'UNION ALL', 'INTERSECT', 'EXCEPT', 'WITH', 'RECURSIVE', 'INSERT INTO', 'VALUES', 'RETURNING',
  'UPDATE', 'SET', 'DELETE FROM', 'CREATE TABLE', 'ALTER TABLE', 'DROP TABLE', 'CREATE INDEX',
  'CREATE VIEW', 'CREATE MATERIALIZED VIEW', 'REFRESH MATERIALIZED VIEW', 'TRUNCATE', 'EXPLAIN',
  'EXPLAIN ANALYZE', 'BEGIN', 'COMMIT', 'ROLLBACK', 'COALESCE', 'NULLIF', 'CAST', 'EXISTS',
  'WINDOW', 'OVER', 'PARTITION BY', 'PRIMARY KEY', 'FOREIGN KEY', 'REFERENCES', 'UNIQUE',
  'DEFAULT', 'CHECK', 'NOT NULL', 'ON CONFLICT', 'DO NOTHING', 'DO UPDATE SET',
];

export function initMonacoOffline() {
  if (configured) return;
  configured = true;

  self.MonacoEnvironment = {
    getWorker(_: unknown, label: string) {
      if (label === 'json') {
        return new jsonWorker();
      }
      return new editorWorker();
    },
  };

  loader.config({ monaco });

  // Register live PostgreSQL completion provider
  completionDisposable?.dispose();
  completionDisposable = monaco.languages.registerCompletionItemProvider('sql', {
    triggerCharacters: ['.', ' '],
    provideCompletionItems(model, position) {
      const word = model.getWordUntilPosition(position);
      const range: monaco.IRange = {
        startLineNumber: position.lineNumber,
        endLineNumber: position.lineNumber,
        startColumn: word.startColumn,
        endColumn: word.endColumn,
      };
      const lineBefore = model
        .getValueInRange({
          startLineNumber: position.lineNumber,
          startColumn: 1,
          endLineNumber: position.lineNumber,
          endColumn: position.column,
        })
        .trimEnd();

      const suggestions: monaco.languages.CompletionItem[] = [];

      // Dot completion: schema.table or table.column
      const dotMatch = lineBefore.match(/([A-Za-z_][A-Za-z0-9_]*)\.([A-Za-z0-9_]*)$/);
      if (dotMatch && currentCatalog) {
        const prefix = dotMatch[1].toLowerCase();
        // Matching schema
        for (const t of currentCatalog.tables) {
          if (t.schema.toLowerCase() === prefix) {
            suggestions.push({
              label: t.name,
              kind:
                t.kind === 'view' || t.kind === 'matview'
                  ? monaco.languages.CompletionItemKind.Interface
                  : monaco.languages.CompletionItemKind.Struct,
              detail: `${t.schema}.${t.name} (${t.kind})`,
              insertText: t.name,
              range,
            });
          }
        }
        // Matching table name (or alias inside full text)
        const fullText = model.getValue();
        const aliasRegex = new RegExp(
          `(?:FROM|JOIN)\\s+(?:[A-Za-z_][A-Za-z0-9_]*\\.)?"?([A-Za-z_][A-Za-z0-9_]*)"?\\s+(?:AS\\s+)?${prefix}\\b`,
          'i',
        );
        const aliasMatch = fullText.match(aliasRegex);
        const targetTblName = (aliasMatch ? aliasMatch[1] : prefix).toLowerCase();
        for (const t of currentCatalog.tables) {
          if (t.name.toLowerCase() === targetTblName) {
            for (const c of t.columns) {
              suggestions.push({
                label: c.name,
                kind: monaco.languages.CompletionItemKind.Field,
                detail: `${c.dataType}${c.isPrimaryKey ? ' PK' : ''}`,
                documentation: `${t.schema}.${t.name}.${c.name}`,
                insertText: c.name,
                range,
              });
            }
          }
        }
        if (suggestions.length > 0) {
          return { suggestions };
        }
      }

      if (currentCatalog) {
        for (const s of currentCatalog.schemas) {
          suggestions.push({
            label: s,
            kind: monaco.languages.CompletionItemKind.Module,
            detail: 'schema',
            insertText: s,
            range,
          });
        }
        for (const t of currentCatalog.tables) {
          suggestions.push({
            label: t.name,
            kind:
              t.kind === 'view' || t.kind === 'matview'
                ? monaco.languages.CompletionItemKind.Interface
                : monaco.languages.CompletionItemKind.Struct,
            detail: `${t.schema} (${t.kind})`,
            insertText: t.name,
            range,
          });
          suggestions.push({
            label: `${t.schema}.${t.name}`,
            kind: monaco.languages.CompletionItemKind.Struct,
            detail: t.kind,
            insertText: `${t.schema}.${t.name}`,
            range,
          });
        }
        for (const fn of currentCatalog.functions) {
          suggestions.push({
            label: fn,
            kind: monaco.languages.CompletionItemKind.Function,
            detail: 'PostgreSQL function',
            insertText: `${fn}()`,
            range,
          });
        }
      }

      for (const kw of PG_KEYWORDS) {
        suggestions.push({
          label: kw,
          kind: monaco.languages.CompletionItemKind.Keyword,
          insertText: kw,
          range,
        });
      }

      return { suggestions };
    },
  });
}

export { monaco };
