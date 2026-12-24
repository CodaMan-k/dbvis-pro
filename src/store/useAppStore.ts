import { create } from 'zustand';
import { api, extractErrorMessage } from '@/lib/tauri';
import type {
  ActiveConnectionInfo,
  AutocompleteCatalog,
  BookmarkItem,
  ConnectionProfile,
  DatabaseInfo,
  DriverManagerStatus,
  HistoryEntry,
  SchemaInfo,
  SchemaObjects,
  VaultStatus,
} from '@/types/database';
import type {
  ExportModalState,
  ImportModalState,
  TableSubTab,
  ToastMessage,
  WorkspaceTab,
} from '@/types/workspace';

interface AppState {
  // Theme
  theme: 'dark' | 'light';
  toggleTheme: () => void;

  // Drivers
  driverStatus: DriverManagerStatus | null;
  driverManagerOpen: boolean;
  setDriverManagerOpen: (open: boolean) => void;
  refreshDrivers: () => Promise<void>;

  // Vault
  vaultStatus: VaultStatus | null;
  securityModalOpen: boolean;
  setSecurityModalOpen: (open: boolean) => void;
  initVault: () => Promise<void>;
  refreshVaultData: () => Promise<void>;
  lockVault: () => Promise<void>;

  // Connections
  connections: ConnectionProfile[];
  activeConnections: Record<string, ActiveConnectionInfo>;
  databasesCache: Record<string, DatabaseInfo[]>;
  schemasCache: Record<string, SchemaInfo[]>; // key: `${connId}::${db}`
  objectsCache: Record<string, SchemaObjects>; // key: `${connId}::${db}::${schema}`
  autocompleteCache: Record<string, AutocompleteCatalog>; // key: `${connId}::${db}`
  showSystemSchemas: boolean;
  setShowSystemSchemas: (show: boolean) => void;

  connectingId: string | null;
  connectionModalOpen: boolean;
  editingConnection: ConnectionProfile | null;
  preselectedDriverId: string | null;
  openNewConnectionModal: (driverId?: string) => void;
  openEditConnectionModal: (conn: ConnectionProfile) => void;
  closeConnectionModal: () => void;

  connect: (connectionId: string, databaseOverride?: string) => Promise<ActiveConnectionInfo | null>;
  disconnect: (connectionId: string) => Promise<void>;
  switchDb: (connectionId: string, database: string) => Promise<ActiveConnectionInfo | null>;
  refreshDatabases: (connectionId: string) => Promise<DatabaseInfo[]>;
  refreshSchemas: (connectionId: string, database?: string) => Promise<SchemaInfo[]>;
  refreshSchemaObjects: (connectionId: string, database: string | undefined, schema: string) => Promise<SchemaObjects | null>;
  refreshAutocomplete: (connectionId: string, database?: string) => Promise<void>;

  // Workspace tabs
  tabs: WorkspaceTab[];
  activeTabId: string;
  openTab: (tab: WorkspaceTab) => void;
  closeTab: (tabId: string) => void;
  setActiveTab: (tabId: string) => void;
  updateTab: (tabId: string, patch: Partial<WorkspaceTab>) => void;
  openSqlTab: (opts?: { connectionId?: string; database?: string; sql?: string; title?: string }) => void;
  openTableTab: (opts: {
    connectionId: string;
    database: string;
    schema: string;
    table: string;
    objectType?: WorkspaceTab['objectType'];
    oid?: number;
    subTab?: TableSubTab;
    isNewTable?: boolean;
  }) => void;
  openErdTab: (connectionId: string, database: string, schema: string) => void;
  openQueryBuilderTab: (connectionId: string, database: string, schema?: string) => void;
  openMonitorTab: (connectionId: string, database: string) => void;

  // Bookmarks & History
  bookmarks: BookmarkItem[];
  history: HistoryEntry[];
  refreshBookmarks: () => Promise<void>;
  refreshHistory: () => Promise<void>;

  // Export / Import Modals
  exportModal: ExportModalState;
  openExportModal: (state: Omit<ExportModalState, 'open'>) => void;
  closeExportModal: () => void;
  importModal: ImportModalState;
  openImportModal: (state: Omit<ImportModalState, 'open'>) => void;
  closeImportModal: () => void;

  // Sidebar
  sidebarTab: 'explorer' | 'bookmarks' | 'history';
  setSidebarTab: (tab: 'explorer' | 'bookmarks' | 'history') => void;

  // Toasts
  toasts: ToastMessage[];
  pushToast: (kind: ToastMessage['kind'], title: string, detail?: string) => void;
  dismissToast: (id: string) => void;
}

const WELCOME_TAB: WorkspaceTab = {
  id: 'welcome',
  kind: 'welcome',
  title: 'Welcome',
};

let tabCounter = 1;
const nextId = (prefix: string) => `${prefix}-${Date.now()}-${tabCounter++}`;

const savedTheme = ((): 'dark' | 'light' => {
  try {
    return localStorage.getItem('dbvis_theme') === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
})();
document.documentElement.classList.remove('dark', 'light');
document.documentElement.classList.add(savedTheme);

export const useAppStore = create<AppState>((set, get) => ({
  theme: savedTheme,
  toggleTheme: () => {
    const next = get().theme === 'dark' ? 'light' : 'dark';
    document.documentElement.classList.remove('dark', 'light');
    document.documentElement.classList.add(next);
    try {
      localStorage.setItem('dbvis_theme', next);
    } catch {
      // ignore
    }
    set({ theme: next });
  },

  driverStatus: null,
  driverManagerOpen: false,
  setDriverManagerOpen: (open) => set({ driverManagerOpen: open }),
  refreshDrivers: async () => {
    try {
      const ds = await api.listDrivers();
      set({ driverStatus: ds });
    } catch {
      // non-fatal
    }
  },

  vaultStatus: null,
  securityModalOpen: false,
  setSecurityModalOpen: (open) => set({ securityModalOpen: open }),

  initVault: async () => {
    try {
      const [status] = await Promise.all([api.vaultStatus(), get().refreshDrivers()]);
      set({ vaultStatus: status });
      if (status.unlocked) {
        await get().refreshVaultData();
      }
    } catch (e) {
      get().pushToast('error', 'Failed to initialize vault', extractErrorMessage(e));
    }
  },

  refreshVaultData: async () => {
    try {
      const [connections, bookmarks, history] = await Promise.all([
        api.listConnections(),
        api.listBookmarks(),
        api.listHistory(),
      ]);
      set({ connections, bookmarks, history });
    } catch (e) {
      get().pushToast('error', 'Failed to load vault data', extractErrorMessage(e));
    }
  },

  lockVault: async () => {
    try {
      const status = await api.vaultLock();
      set({ vaultStatus: status });
    } catch (e) {
      get().pushToast('error', 'Failed to lock vault', extractErrorMessage(e));
    }
  },

  connections: [],
  activeConnections: {},
  databasesCache: {},
  schemasCache: {},
  objectsCache: {},
  autocompleteCache: {},
  showSystemSchemas: false,
  setShowSystemSchemas: (show) => {
    set({ showSystemSchemas: show });
    const active = Object.values(get().activeConnections);
    for (const ac of active) {
      get().refreshSchemas(ac.connectionId, ac.database);
    }
  },

  connectingId: null,
  connectionModalOpen: false,
  editingConnection: null,
  preselectedDriverId: null,
  openNewConnectionModal: (driverId) =>
    set({ connectionModalOpen: true, editingConnection: null, preselectedDriverId: driverId ?? null }),
  openEditConnectionModal: (conn) =>
    set({ connectionModalOpen: true, editingConnection: conn, preselectedDriverId: null }),
  closeConnectionModal: () =>
    set({ connectionModalOpen: false, editingConnection: null, preselectedDriverId: null }),

  connect: async (connectionId, databaseOverride) => {
    set({ connectingId: connectionId });
    try {
      const info = await api.connectDatabase(connectionId, databaseOverride);
      set((s) => ({
        activeConnections: { ...s.activeConnections, [connectionId]: info },
        connectingId: null,
      }));
      get().pushToast(
        'success',
        `Connected to ${info.profileName}`,
        `${info.database} (${info.latencyMs}ms${info.sslUsed ? ', SSL' : ''}${info.sshUsed ? ', SSH' : ''})`,
      );
      await Promise.all([
        get().refreshDatabases(connectionId),
        get().refreshSchemas(connectionId, info.database),
        get().refreshAutocomplete(connectionId, info.database),
      ]);
      return info;
    } catch (e) {
      set({ connectingId: null });
      get().pushToast('error', 'Connection failed', extractErrorMessage(e));
      return null;
    }
  },

  disconnect: async (connectionId) => {
    try {
      await api.disconnectDatabase(connectionId);
      set((s) => {
        const nextActive = { ...s.activeConnections };
        delete nextActive[connectionId];
        return { activeConnections: nextActive };
      });
      get().pushToast('info', 'Disconnected');
    } catch (e) {
      get().pushToast('error', 'Disconnect error', extractErrorMessage(e));
    }
  },

  switchDb: async (connectionId, database) => {
    try {
      const info = await api.switchDatabase(connectionId, database);
      set((s) => ({
        activeConnections: { ...s.activeConnections, [connectionId]: info },
      }));
      await Promise.all([
        get().refreshSchemas(connectionId, database),
        get().refreshAutocomplete(connectionId, database),
      ]);
      return info;
    } catch (e) {
      get().pushToast('error', 'Failed to switch database', extractErrorMessage(e));
      return null;
    }
  },

  refreshDatabases: async (connectionId) => {
    try {
      const dbs = await api.listDatabases(connectionId);
      set((s) => ({
        databasesCache: { ...s.databasesCache, [connectionId]: dbs },
      }));
      return dbs;
    } catch (e) {
      get().pushToast('error', 'Failed to list databases', extractErrorMessage(e));
      return [];
    }
  },

  refreshSchemas: async (connectionId, database) => {
    try {
      const active = get().activeConnections[connectionId];
      const db = database || active?.database || '';
      const schemas = await api.listSchemas(connectionId, db || undefined, get().showSystemSchemas);
      const key = `${connectionId}::${db}`;
      set((s) => ({
        schemasCache: { ...s.schemasCache, [key]: schemas },
      }));
      return schemas;
    } catch (e) {
      get().pushToast('error', 'Failed to list schemas', extractErrorMessage(e));
      return [];
    }
  },

  refreshSchemaObjects: async (connectionId, database, schema) => {
    try {
      const active = get().activeConnections[connectionId];
      const db = database || active?.database || '';
      const objs = await api.listSchemaObjects(connectionId, db || undefined, schema);
      const key = `${connectionId}::${db}::${schema}`;
      set((s) => ({
        objectsCache: { ...s.objectsCache, [key]: objs },
      }));
      return objs;
    } catch (e) {
      get().pushToast('error', `Failed to load objects for ${schema}`, extractErrorMessage(e));
      return null;
    }
  },

  refreshAutocomplete: async (connectionId, database) => {
    try {
      const active = get().activeConnections[connectionId];
      const db = database || active?.database || '';
      const cat = await api.getAutocompleteCatalog(connectionId, db || undefined);
      set((s) => ({
        autocompleteCache: { ...s.autocompleteCache, [`${connectionId}::${db}`]: cat },
      }));
    } catch {
      // non-fatal
    }
  },

  tabs: [WELCOME_TAB],
  activeTabId: 'welcome',

  openTab: (tab) =>
    set((s) => {
      const existing = s.tabs.find((t) => t.id === tab.id);
      if (existing) {
        return {
          tabs: s.tabs.map((t) => (t.id === tab.id ? { ...t, ...tab } : t)),
          activeTabId: tab.id,
        };
      }
      return {
        tabs: [...s.tabs, tab],
        activeTabId: tab.id,
      };
    }),

  closeTab: (tabId) => {
    const tab = get().tabs.find((t) => t.id === tabId);
    if (tab?.kind === 'sql' && tab.connectionId && tab.sessionId) {
      api.closeQuerySession(tab.connectionId, tab.sessionId).catch(() => {});
    }
    set((s) => {
      const idx = s.tabs.findIndex((t) => t.id === tabId);
      const next = s.tabs.filter((t) => t.id !== tabId);
      if (next.length === 0) {
        return { tabs: [WELCOME_TAB], activeTabId: 'welcome' };
      }
      if (s.activeTabId === tabId) {
        const nextActive = next[Math.min(idx, next.length - 1)]?.id ?? next[0].id;
        return { tabs: next, activeTabId: nextActive };
      }
      return { tabs: next };
    });
  },

  setActiveTab: (tabId) => set({ activeTabId: tabId }),

  updateTab: (tabId, patch) =>
    set((s) => ({
      tabs: s.tabs.map((t) => (t.id === tabId ? { ...t, ...patch } : t)),
    })),

  openSqlTab: (opts) => {
    const activeConns = Object.values(get().activeConnections);
    const connId = opts?.connectionId ?? activeConns[0]?.connectionId;
    const db =
      opts?.database ??
      (connId ? get().activeConnections[connId]?.database : undefined);
    const sqlNum = get().tabs.filter((t) => t.kind === 'sql').length + 1;
    const id = nextId('sql');
    get().openTab({
      id,
      kind: 'sql',
      title: opts?.title ?? `SQL ${sqlNum}`,
      connectionId: connId,
      database: db,
      sql: opts?.sql ?? '',
      sessionId: nextId('sess'),
    });
  },

  openTableTab: (opts) => {
    const id = opts.isNewTable
      ? nextId('new-table')
      : `tbl::${opts.connectionId}::${opts.database}::${opts.schema}::${opts.table}`;
    get().openTab({
      id,
      kind: 'table',
      title: opts.isNewTable ? `New Table (${opts.schema})` : `${opts.schema}.${opts.table}`,
      connectionId: opts.connectionId,
      database: opts.database,
      schema: opts.schema,
      table: opts.table,
      objectType: opts.objectType ?? 'table',
      oid: opts.oid,
      tableSubTab: opts.subTab ?? (opts.isNewTable ? 'designer' : 'data'),
      isNewTable: opts.isNewTable ?? false,
    });
  },

  openErdTab: (connectionId, database, schema) => {
    const id = `erd::${connectionId}::${database}::${schema}`;
    get().openTab({
      id,
      kind: 'erd',
      title: `ERD: ${schema}`,
      connectionId,
      database,
      schema,
    });
  },

  openQueryBuilderTab: (connectionId, database, schema) => {
    const id = nextId('qb');
    get().openTab({
      id,
      kind: 'query-builder',
      title: 'Query Builder',
      connectionId,
      database,
      schema: schema ?? 'public',
    });
  },

  openMonitorTab: (connectionId, database) => {
    const id = `monitor::${connectionId}::${database}`;
    get().openTab({
      id,
      kind: 'monitor',
      title: `Monitor: ${database}`,
      connectionId,
      database,
    });
  },

  bookmarks: [],
  history: [],
  refreshBookmarks: async () => {
    try {
      const bookmarks = await api.listBookmarks();
      set({ bookmarks });
    } catch {
      // ignore
    }
  },
  refreshHistory: async () => {
    try {
      const history = await api.listHistory();
      set({ history });
    } catch {
      // ignore
    }
  },

  exportModal: { open: false },
  openExportModal: (state) => set({ exportModal: { ...state, open: true } }),
  closeExportModal: () => set({ exportModal: { open: false } }),

  importModal: { open: false },
  openImportModal: (state) => set({ importModal: { ...state, open: true } }),
  closeImportModal: () => set({ importModal: { open: false } }),

  sidebarTab: 'explorer',
  setSidebarTab: (tab) => set({ sidebarTab: tab }),

  toasts: [],
  pushToast: (kind, title, detail) => {
    const id = nextId('toast');
    set((s) => ({ toasts: [...s.toasts.slice(-4), { id, kind, title, detail }] }));
    setTimeout(() => {
      get().dismissToast(id);
    }, kind === 'error' ? 7000 : 4000);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));
