import { useEffect, useState } from 'react';
import { useAppStore } from '@/store/useAppStore';
import { TopBar } from '@/components/TopBar';
import { Sidebar } from '@/components/Sidebar';
import { TabBar } from '@/components/TabBar';
import { StatusBar } from '@/components/StatusBar';
import { WelcomeTab } from '@/components/WelcomeTab';
import { SqlCommanderTab } from '@/components/SqlCommanderTab';
import { TableWorkspaceTab } from '@/components/TableWorkspaceTab';
import { ErDiagramTab } from '@/components/ErDiagramTab';
import { QueryBuilderTab } from '@/components/QueryBuilderTab';
import { ServerMonitorTab } from '@/components/ServerMonitorTab';
import { ConnectionModal } from '@/components/ConnectionModal';
import { DriverManagerModal } from '@/components/DriverManagerModal';
import { SecuritySettingsModal, VaultGateModal } from '@/components/VaultUnlockModal';
import { ExportModal } from '@/components/ExportModal';
import { ImportModal } from '@/components/ImportModal';
import { ToastContainer } from '@/components/ToastContainer';

export default function App() {
  const initVault = useAppStore((s) => s.initVault);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const openSqlTab = useAppStore((s) => s.openSqlTab);
  const closeTab = useAppStore((s) => s.closeTab);
  const activeConnections = useAppStore((s) => s.activeConnections);
  const [sidebarWidth, setSidebarWidth] = useState(276);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [resizing, setResizing] = useState(false);

  useEffect(() => {
    initVault();
  }, [initVault]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const key = e.key.toLowerCase();
      if (key === 'b') {
        e.preventDefault();
        setSidebarOpen((v) => !v);
      } else if (key === 'n') {
        e.preventDefault();
        const currentTab = tabs.find((t) => t.id === activeTabId);
        const firstActive = Object.values(activeConnections)[0];
        const ctxConnId = currentTab?.connectionId || firstActive?.connectionId;
        const ctxDb = currentTab?.database || (ctxConnId ? activeConnections[ctxConnId]?.database : undefined);
        openSqlTab({ connectionId: ctxConnId, database: ctxDb });
      } else if (key === 'w' && tabs.length > 1 && activeTabId) {
        e.preventDefault();
        closeTab(activeTabId);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [tabs, activeTabId, activeConnections, openSqlTab, closeTab]);

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    setResizing(true);
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onMove = (ev: MouseEvent) => {
      setSidebarWidth(Math.min(480, Math.max(210, startW + (ev.clientX - startX))));
    };
    const onUp = () => {
      setResizing(false);
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[var(--bg-app)] text-[var(--text-primary)]">
      <TopBar sidebarOpen={sidebarOpen} onToggleSidebar={() => setSidebarOpen((v) => !v)} />

      <div className="flex-1 min-h-0 flex overflow-hidden">
        {sidebarOpen && (
          <>
            <Sidebar width={sidebarWidth} />
            <div
              className="resize-handle-x"
              data-dragging={resizing ? 'true' : 'false'}
              onMouseDown={startResize}
            />
          </>
        )}

        <main className="flex-1 min-w-0 flex flex-col overflow-hidden">
          <TabBar />
          <div className="flex-1 min-h-0 relative overflow-hidden">
            {tabs.map((tab) => {
              const visible = tab.id === activeTabId;
              return (
                <div
                  key={tab.id}
                  className={visible ? 'h-full w-full' : 'hidden'}
                >
                  {tab.kind === 'welcome' && <WelcomeTab />}
                  {tab.kind === 'sql' && <SqlCommanderTab tab={tab} />}
                  {tab.kind === 'table' && <TableWorkspaceTab tab={tab} />}
                  {tab.kind === 'erd' && <ErDiagramTab tab={tab} />}
                  {tab.kind === 'query-builder' && <QueryBuilderTab tab={tab} />}
                  {tab.kind === 'monitor' && <ServerMonitorTab tab={tab} />}
                </div>
              );
            })}
          </div>
        </main>
      </div>

      <StatusBar />

      {/* Global Modals */}
      <VaultGateModal />
      <SecuritySettingsModal />
      <ConnectionModal />
      <DriverManagerModal />
      <ExportModal />
      <ImportModal />
      <ToastContainer />
    </div>
  );
}
