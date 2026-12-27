import {
  Activity,
  Database,
  FileCode2,
  GitFork,
  HardDrive,
  Moon,
  PanelLeft,
  Plus,
  Shield,
  ShieldAlert,
  Sun,
  Workflow,
} from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';

interface TopBarProps {
  sidebarOpen?: boolean;
  onToggleSidebar?: () => void;
}

export function TopBar({ sidebarOpen = true, onToggleSidebar }: TopBarProps) {
  const theme = useAppStore((s) => s.theme);
  const toggleTheme = useAppStore((s) => s.toggleTheme);
  const vaultStatus = useAppStore((s) => s.vaultStatus);
  const setSecurityModalOpen = useAppStore((s) => s.setSecurityModalOpen);
  const setDriverManagerOpen = useAppStore((s) => s.setDriverManagerOpen);
  const driverStatus = useAppStore((s) => s.driverStatus);
  const openNewConnectionModal = useAppStore((s) => s.openNewConnectionModal);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const openErdTab = useAppStore((s) => s.openErdTab);
  const openQueryBuilderTab = useAppStore((s) => s.openQueryBuilderTab);
  const openMonitorTab = useAppStore((s) => s.openMonitorTab);
  const activeConnections = useAppStore((s) => s.activeConnections);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);

  const currentTab = tabs.find((t) => t.id === activeTabId);
  const firstActive = Object.values(activeConnections)[0];
  const ctxConnId = currentTab?.connectionId || firstActive?.connectionId;
  const ctxDb = currentTab?.database || (ctxConnId ? activeConnections[ctxConnId]?.database : undefined);
  const activeCount = Object.keys(activeConnections).length;

  return (
    <header className="h-12 shrink-0 flex items-center justify-between px-3 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)] select-none">
      {/* Brand + quick actions */}
      <div className="flex items-center gap-2 min-w-0">
        {onToggleSidebar && (
          <button
            onClick={onToggleSidebar}
            className={`h-7 w-7 rounded-md flex items-center justify-center transition-colors ${
              sidebarOpen
                ? 'text-[var(--text-primary)] bg-[var(--bg-hover)]/70 hover:bg-[var(--bg-hover)]'
                : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
            }`}
            title="Toggle Sidebar (Ctrl+B)"
          >
            <PanelLeft className="w-4 h-4" />
          </button>
        )}

        <div className="flex items-center gap-2 pr-3 mr-1 border-r border-[var(--border-subtle)]">
          <div className="w-6.5 h-6.5 rounded-lg bg-gradient-to-br from-blue-500 via-blue-600 to-indigo-600 flex items-center justify-center shadow-[0_2px_10px_rgba(59,130,246,0.35)]">
            <Database className="w-3.5 h-3.5 text-white" />
          </div>
          <span className="font-semibold text-[13.5px] tracking-tight">DbVis Pro</span>
          <span className="hidden xl:inline-flex text-[10px] font-medium px-1.5 py-0.5 rounded-md bg-blue-500/12 text-blue-400 border border-blue-500/25">
            {driverStatus ? `${driverStatus.drivers.length} Drivers` : 'Universal SQL'}
          </span>
        </div>

        <button
          onClick={() => openNewConnectionModal()}
          className="h-7 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 bg-blue-500/15 hover:bg-blue-500/25 text-blue-300 border border-blue-500/30 transition-colors"
          title="New Connection"
        >
          <Plus className="w-3.5 h-3.5" />
          Connection
        </button>

        <button
          onClick={() => setDriverManagerOpen(true)}
          className="h-7 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors"
          title="Database Driver Manager"
        >
          <HardDrive className="w-3.5 h-3.5 text-sky-400" />
          Drivers
        </button>

        <div className="flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-app)]/70 border border-[var(--border-subtle)] ml-1">
          <button
            onClick={() => openSqlTab({ connectionId: ctxConnId, database: ctxDb })}
            className="h-6.5 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] text-[var(--text-primary)] transition-colors"
            title="New SQL Commander Tab (Ctrl+N)"
          >
            <FileCode2 className="w-3.5 h-3.5 text-emerald-400" />
            SQL Tab
          </button>

          <button
            disabled={!ctxConnId || !ctxDb}
            onClick={() => ctxConnId && ctxDb && openQueryBuilderTab(ctxConnId, ctxDb, currentTab?.schema || 'public')}
            className="h-6.5 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] disabled:opacity-35 disabled:hover:bg-transparent text-[var(--text-primary)] transition-colors"
            title="Visual SQL Query Builder"
          >
            <Workflow className="w-3.5 h-3.5 text-violet-400" />
            Query Builder
          </button>

          <button
            disabled={!ctxConnId || !ctxDb}
            onClick={() => ctxConnId && ctxDb && openErdTab(ctxConnId, ctxDb, currentTab?.schema || 'public')}
            className="h-6.5 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] disabled:opacity-35 disabled:hover:bg-transparent text-[var(--text-primary)] transition-colors"
            title="Entity-Relationship Diagram"
          >
            <GitFork className="w-3.5 h-3.5 text-cyan-400" />
            ERD
          </button>

          <button
            disabled={!ctxConnId || !ctxDb}
            onClick={() => ctxConnId && ctxDb && openMonitorTab(ctxConnId, ctxDb)}
            className="h-6.5 px-2.5 rounded-md text-[12px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] disabled:opacity-35 disabled:hover:bg-transparent text-[var(--text-primary)] transition-colors"
            title="Server Activity & Lock Monitor"
          >
            <Activity className="w-3.5 h-3.5 text-amber-400" />
            Monitor
          </button>
        </div>
      </div>

      {/* Right controls */}
      <div className="flex items-center gap-1.5 shrink-0">
        <span
          className={`h-6 px-2 rounded-full text-[11px] font-medium inline-flex items-center gap-1.5 border mr-1 tabular-nums ${
            activeCount > 0
              ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-400'
              : 'bg-[var(--bg-app)] border-[var(--border-subtle)] text-[var(--text-muted)]'
          }`}
        >
          <span
            className={`w-1.5 h-1.5 rounded-full ${
              activeCount > 0 ? 'bg-emerald-400' : 'bg-[var(--text-muted)]'
            }`}
          />
          {activeCount} active
        </span>

        <button
          onClick={() => setSecurityModalOpen(true)}
          className="h-7 px-2.5 rounded-md text-[11.5px] font-medium flex items-center gap-1.5 hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors"
          title="Security & Master Password"
        >
          {vaultStatus?.protected ? (
            <Shield className="w-3.5 h-3.5 text-emerald-400" />
          ) : (
            <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
          )}
          Vault
        </button>

        <button
          onClick={toggleTheme}
          className="h-7 w-7 rounded-md flex items-center justify-center hover:bg-[var(--bg-hover)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition-colors"
          title="Toggle Dark / Light Theme"
        >
          {theme === 'dark' ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
        </button>
      </div>
    </header>
  );
}
