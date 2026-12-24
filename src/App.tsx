import { useEffect, useState } from 'react';
import { useAppStore } from '@/store/useAppStore';
import { TopBar } from '@/components/TopBar';
import { Sidebar } from '@/components/Sidebar';
import { TabBar } from '@/components/TabBar';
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
  const [sidebarWidth, setSidebarWidth] = useState(272);

  useEffect(() => {
    initVault();
  }, [initVault]);

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onMove = (ev: MouseEvent) => {
      setSidebarWidth(Math.min(480, Math.max(200, startW + (ev.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[var(--bg-app)] text-[var(--text-primary)]">
      <TopBar />

      <div className="flex-1 min-h-0 flex overflow-hidden">
        <Sidebar width={sidebarWidth} />
        <div className="resize-handle-x" onMouseDown={startResize} />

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
