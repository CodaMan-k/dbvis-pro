export type WorkspaceTabKind =
  | 'welcome'
  | 'sql'
  | 'table'
  | 'erd'
  | 'query-builder'
  | 'monitor';

export type TableSubTab = 'data' | 'structure' | 'designer' | 'ddl' | 'stats';

export interface WorkspaceTab {
  id: string;
  kind: WorkspaceTabKind;
  title: string;
  connectionId?: string;
  database?: string;
  schema?: string;
  table?: string;
  objectType?: 'table' | 'view' | 'materialized_view' | 'function' | 'procedure' | 'sequence' | 'enum';
  oid?: number;
  sql?: string;
  sessionId?: string;
  tableSubTab?: TableSubTab;
  isNewTable?: boolean;
}

export interface ToastMessage {
  id: string;
  kind: 'success' | 'error' | 'info' | 'warning';
  title: string;
  detail?: string;
}

export interface ExportModalState {
  open: boolean;
  connectionId?: string;
  database?: string;
  schema?: string | null;
  table?: string | null;
  sql?: string | null;
  defaultFileName?: string;
}

export interface ImportModalState {
  open: boolean;
  connectionId?: string;
  database?: string;
  schema?: string;
  table?: string;
}
