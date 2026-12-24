import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Database,
  Download,
  FolderOpen,
  Lock,
  Palette,
  Plug,
  Server,
  Shield,
  Terminal,
  X,
  XCircle,
} from 'lucide-react';
import { api, extractErrorMessage, pickOpenFile, pickSaveFile } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ConnectionProfile, SshAuthType, SslMode, TestConnectionResult } from '@/types/database';

const COLOR_SWATCHES = ['#3b82f6', '#10b981', '#06b6d4', '#f59e0b', '#ef4444', '#8b5cf6', '#ec4899'];
const ENV_TAGS = ['', 'LOCAL', 'DEV', 'STAGING', 'PROD', 'TEST'];

const defaultProfile = (driverId = 'postgresql'): ConnectionProfile => ({
  id: '',
  name: driverId === 'sqlite' ? 'Local SQLite' : 'New Connection',
  driver: driverId,
  folder: '',
  color: '#3b82f6',
  envTag: 'LOCAL',
  host: '127.0.0.1',
  port: 5432,
  database: 'postgres',
  filePath: '',
  jdbcUrl: '',
  jdbcDriverClass: '',
  jdbcJarPath: '',
  username: 'user',
  password: '',
  sslMode: 'prefer',
  sslAcceptInvalidCerts: false,
  sshEnabled: false,
  sshHost: '',
  sshPort: 22,
  sshUser: '',
  sshAuthType: 'password',
  sshPassword: '',
  sshPrivateKeyPath: '',
  sshPassphrase: '',
  connectTimeoutSecs: 15,
  readOnly: false,
});

export function ConnectionModal() {
  const open = useAppStore((s) => s.connectionModalOpen);
  const editing = useAppStore((s) => s.editingConnection);
  const preselectedDriverId = useAppStore((s) => s.preselectedDriverId);
  const driverStatus = useAppStore((s) => s.driverStatus);
  const refreshDrivers = useAppStore((s) => s.refreshDrivers);
  const close = useAppStore((s) => s.closeConnectionModal);
  const refreshVaultData = useAppStore((s) => s.refreshVaultData);
  const connect = useAppStore((s) => s.connect);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = useState<'general' | 'ssl' | 'ssh' | 'appearance'>('general');
  const [form, setForm] = useState<ConnectionProfile>(defaultProfile());
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<TestConnectionResult | null>(null);
  const [testError, setTestError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [downloadingJar, setDownloadingJar] = useState(false);

  const drivers = driverStatus?.drivers ?? [];
  const selectedDriver = drivers.find((d) => d.id === form.driver);
  const isJdbc = selectedDriver?.engine === 'jdbc';
  const isFileBased = !!selectedDriver?.isFileBased;
  const isSqlite = selectedDriver?.engine === 'sqlite';

  useEffect(() => {
    if (!open) return;
    if (editing) {
      setForm({ ...defaultProfile(editing.driver || 'postgresql'), ...editing });
    } else {
      const targetDriverId = preselectedDriverId || 'postgresql';
      const desc = drivers.find((d) => d.id === targetDriverId);
      setForm({
        ...defaultProfile(targetDriverId),
        name: desc ? `${desc.name} Local` : 'Local PostgreSQL',
        color: desc?.color ?? '#3b82f6',
        port: desc?.defaultPort ?? 5432,
        database: desc?.defaultDatabase ?? 'postgres',
        username: desc?.engine === 'mysql' ? 'root' : desc?.engine === 'mssql' ? 'sa' : desc?.engine === 'clickhouse' ? 'default' : desc?.isFileBased ? '' : 'user',
        jdbcDriverClass: desc?.jdbcDriverClass ?? '',
      });
    }
    setTab('general');
    setTestResult(null);
    setTestError(null);
  }, [open, editing, preselectedDriverId]);

  if (!open) return null;

  const setField = <K extends keyof ConnectionProfile>(key: K, value: ConnectionProfile[K]) => {
    setForm((prev) => ({ ...prev, [key]: value }));
  };

  const handleSelectDriver = (driverId: string) => {
    const desc = drivers.find((d) => d.id === driverId);
    if (!desc) return;
    setForm((prev) => ({
      ...prev,
      driver: desc.id,
      color: editing ? prev.color : desc.color,
      port: desc.defaultPort,
      database: desc.defaultDatabase,
      name: editing ? prev.name : `${desc.name}`,
      jdbcDriverClass: desc.jdbcDriverClass ?? '',
      sslMode: desc.supportsSsl ? prev.sslMode : 'disable',
      sshEnabled: desc.supportsSsh ? prev.sshEnabled : false,
      username: desc.isFileBased
        ? ''
        : prev.username || (desc.engine === 'mysql' ? 'root' : desc.engine === 'mssql' ? 'sa' : 'default'),
    }));
    setTestResult(null);
    setTestError(null);
  };

  const handleTest = async () => {
    setTesting(true);
    setTestResult(null);
    setTestError(null);
    try {
      const res = await api.testConnection(form);
      setTestResult(res);
    } catch (err) {
      setTestError(extractErrorMessage(err));
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async (shouldConnect: boolean) => {
    if (!form.name.trim()) {
      setTestError('Connection name is required.');
      return;
    }
    if (!isFileBased && !isJdbc && !form.host.trim()) {
      setTestError('Host is required.');
      return;
    }
    setSaving(true);
    setTestError(null);
    try {
      const saved = await api.saveConnection(form);
      await refreshVaultData();
      pushToast('success', editing ? 'Connection updated' : 'Connection saved', saved.name);
      close();
      if (shouldConnect) {
        await connect(saved.id);
      }
    } catch (err) {
      setTestError(extractErrorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const pickKeyFile = async () => {
    const path = await pickOpenFile(['pem', 'key', 'ppk', 'id_rsa', 'id_ed25519', '*']);
    if (path) setField('sshPrivateKeyPath', path);
  };

  const pickDbFile = async () => {
    const exts = form.driver === 'duckdb' ? ['duckdb', 'ddb', 'db'] : form.driver === 'h2' ? ['mv.db', 'db'] : ['sqlite', 'sqlite3', 'db'];
    const path = await pickOpenFile(exts);
    if (path) setField('filePath', path);
  };

  const createNewDbFile = async () => {
    const path = await pickSaveFile('database.sqlite', ['sqlite', 'db']);
    if (path) setField('filePath', path);
  };

  const handleDownloadJar = async () => {
    if (!selectedDriver) return;
    setDownloadingJar(true);
    try {
      await api.downloadJdbcDriver(selectedDriver.id);
      await refreshDrivers();
      pushToast('success', `Downloaded ${selectedDriver.name} JDBC driver`);
    } catch (e) {
      pushToast('error', 'Download failed', extractErrorMessage(e));
    } finally {
      setDownloadingJar(false);
    }
  };

  const nativeDrivers = drivers.filter((d) => d.engine !== 'jdbc');
  const jdbcDrivers = drivers.filter((d) => d.engine === 'jdbc');

  return (
    <div className="fixed inset-0 z-[130] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <div className="w-[680px] max-h-[90vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <div className="flex items-center gap-2.5">
            <span
              className="px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
              style={{ backgroundColor: selectedDriver?.color || form.color }}
            >
              {selectedDriver?.shortBadge || 'DB'}
            </span>
            <h2 className="text-[14.5px] font-semibold">
              {editing ? `Edit Connection: ${editing.name}` : `New ${selectedDriver?.name || 'Database'} Connection`}
            </h2>
          </div>
          <button
            onClick={close}
            className="p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Sub-tabs */}
        <div className="flex border-b border-[var(--border-subtle)] px-4 bg-[var(--bg-panel)]">
          {[
            { id: 'general' as const, label: 'General', icon: Server, show: true },
            { id: 'ssl' as const, label: 'SSL / TLS', icon: Shield, show: !isSqlite },
            { id: 'ssh' as const, label: 'SSH Tunnel', icon: Terminal, show: !isSqlite },
            { id: 'appearance' as const, label: 'Appearance', icon: Palette, show: true },
          ]
            .filter((t) => t.show)
            .map((t) => {
              const Icon = t.icon;
              const active = tab === t.id;
              return (
                <button
                  key={t.id}
                  onClick={() => setTab(t.id)}
                  className={`flex items-center gap-1.5 px-3 py-2.5 text-[12px] font-medium border-b-2 transition-colors ${
                    active
                      ? 'border-blue-500 text-[var(--text-primary)]'
                      : 'border-transparent text-[var(--text-muted)] hover:text-[var(--text-secondary)]'
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  {t.label}
                  {t.id === 'ssh' && form.sshEnabled && (
                    <span className="ml-1 w-1.5 h-1.5 rounded-full bg-emerald-400" />
                  )}
                </button>
              );
            })}
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          {tab === 'general' && (
            <>
              {/* Driver Selector */}
              <div>
                <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1 flex items-center gap-1.5">
                  <Database className="w-3.5 h-3.5 text-blue-400" />
                  Database Driver
                </label>
                <select
                  value={form.driver}
                  onChange={(e) => handleSelectDriver(e.target.value)}
                  className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-2 text-[13px] focus:outline-none focus:border-blue-500"
                >
                  <optgroup label={`Built-in Native Drivers (${nativeDrivers.length} — zero setup)`}>
                    {nativeDrivers.map((d) => (
                      <option key={d.id} value={d.id}>
                        [{d.shortBadge}] {d.name} ({d.engine.toUpperCase()})
                      </option>
                    ))}
                  </optgroup>
                  <optgroup label={`JDBC Bridge Drivers (${jdbcDrivers.length} — Maven / custom .jar)`}>
                    {jdbcDrivers.map((d) => (
                      <option key={d.id} value={d.id}>
                        [{d.shortBadge}] {d.name} {d.installed ? '✓ JAR ready' : '(JAR required)'}
                      </option>
                    ))}
                  </optgroup>
                </select>
              </div>

              {/* JDBC JAR warning banner */}
              {isJdbc && selectedDriver && (
                <div
                  className={`rounded-md border p-3 text-[12px] flex items-center justify-between gap-3 ${
                    selectedDriver.installed && driverStatus?.javaAvailable
                      ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-300'
                      : 'border-amber-500/40 bg-amber-500/10 text-amber-300'
                  }`}
                >
                  <div className="min-w-0">
                    {!selectedDriver.installed
                      ? `JDBC driver JAR for ${selectedDriver.name} is not downloaded yet.`
                      : !driverStatus?.javaAvailable
                        ? 'JAR is ready, but Java 11+ is required to run JDBC drivers.'
                        : `${selectedDriver.name} JDBC driver ready.`}
                  </div>
                  {!selectedDriver.installed && selectedDriver.jdbcMavenCoord && (
                    <button
                      type="button"
                      disabled={downloadingJar}
                      onClick={handleDownloadJar}
                      className="shrink-0 px-2.5 py-1 rounded bg-blue-600 hover:bg-blue-500 text-white text-[11.5px] font-medium flex items-center gap-1"
                    >
                      <Download className="w-3 h-3" />
                      {downloadingJar ? 'Downloading...' : 'Download JAR'}
                    </button>
                  )}
                </div>
              )}

              <div className="grid grid-cols-3 gap-3">
                <div className="col-span-2">
                  <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                    Connection Name
                  </label>
                  <input
                    value={form.name}
                    onChange={(e) => setField('name', e.target.value)}
                    placeholder="Production Analytics"
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                  />
                </div>
                <div>
                  <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                    Folder
                  </label>
                  <input
                    value={form.folder}
                    onChange={(e) => setField('folder', e.target.value)}
                    placeholder="Optional"
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                  />
                </div>
              </div>

              {isFileBased ? (
                <div>
                  <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                    Database File Path (or <span className="font-mono">:memory:</span>)
                  </label>
                  <div className="flex gap-2">
                    <input
                      value={form.filePath}
                      onChange={(e) => setField('filePath', e.target.value)}
                      placeholder="/path/to/database.sqlite or :memory:"
                      className="flex-1 rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                    <button
                      type="button"
                      onClick={pickDbFile}
                      className="px-3 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1"
                    >
                      <FolderOpen className="w-3.5 h-3.5" /> Open
                    </button>
                    {isSqlite && (
                      <button
                        type="button"
                        onClick={createNewDbFile}
                        className="px-3 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px]"
                      >
                        New File
                      </button>
                    )}
                  </div>
                </div>
              ) : (
                <>
                  <div className="grid grid-cols-4 gap-3">
                    <div className="col-span-3">
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Host
                      </label>
                      <input
                        value={form.host}
                        onChange={(e) => setField('host', e.target.value)}
                        placeholder="127.0.0.1"
                        className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                      />
                    </div>
                    <div>
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Port
                      </label>
                      <input
                        type="number"
                        value={form.port}
                        onChange={(e) => setField('port', Number(e.target.value) || 0)}
                        className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                      />
                    </div>
                  </div>

                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      Database / Service
                    </label>
                    <input
                      value={form.database}
                      onChange={(e) => setField('database', e.target.value)}
                      placeholder={selectedDriver?.defaultDatabase || 'default'}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                </>
              )}

              {!isSqlite && (
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      Username
                    </label>
                    <input
                      value={form.username}
                      onChange={(e) => setField('username', e.target.value)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      Password
                    </label>
                    <input
                      type="password"
                      value={form.password}
                      onChange={(e) => setField('password', e.target.value)}
                      placeholder="(optional)"
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                    />
                  </div>
                </div>
              )}

              {isJdbc && (
                <div className="space-y-3 pt-1 border-t border-[var(--border-subtle)]">
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      Custom JDBC URL (optional override)
                    </label>
                    <input
                      value={form.jdbcUrl}
                      onChange={(e) => setField('jdbcUrl', e.target.value)}
                      placeholder={selectedDriver?.jdbcUrlTemplate || 'jdbc:...'}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[12px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Driver Class
                      </label>
                      <input
                        value={form.jdbcDriverClass}
                        onChange={(e) => setField('jdbcDriverClass', e.target.value)}
                        placeholder={selectedDriver?.jdbcDriverClass || 'com.example.Driver'}
                        className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[12px] font-mono focus:outline-none focus:border-blue-500"
                      />
                    </div>
                    <div>
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Custom JAR Path (optional)
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          value={form.jdbcJarPath}
                          onChange={(e) => setField('jdbcJarPath', e.target.value)}
                          placeholder="Auto from Drivers"
                          className="flex-1 min-w-0 rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-2.5 py-1.5 text-[12px] font-mono"
                        />
                        <button
                          type="button"
                          onClick={async () => {
                            const p = await pickOpenFile(['jar']);
                            if (p) setField('jdbcJarPath', p);
                          }}
                          className="px-2.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px]"
                        >
                          <FolderOpen className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              )}

              <div className="grid grid-cols-2 gap-3 pt-1">
                <div>
                  <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                    Connect Timeout (seconds)
                  </label>
                  <input
                    type="number"
                    min={3}
                    max={120}
                    value={form.connectTimeoutSecs}
                    onChange={(e) => setField('connectTimeoutSecs', Number(e.target.value) || 15)}
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                  />
                </div>
                <label className="flex items-center gap-2 pt-5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={form.readOnly}
                    onChange={(e) => setField('readOnly', e.target.checked)}
                    className="accent-blue-500"
                  />
                  <span className="text-[12.5px] flex items-center gap-1.5 text-[var(--text-secondary)]">
                    <Lock className="w-3.5 h-3.5" /> Read-Only Mode
                  </span>
                </label>
              </div>
            </>
          )}

          {tab === 'ssl' && (
            <div className="space-y-4">
              <div>
                <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                  SSL Mode
                </label>
                <select
                  value={form.sslMode}
                  onChange={(e) => setField('sslMode', e.target.value as SslMode)}
                  className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-2 text-[13px] focus:outline-none focus:border-blue-500"
                >
                  <option value="disable">disable — Never use TLS</option>
                  <option value="prefer">prefer — Try TLS, fall back to plain TCP (default)</option>
                  <option value="require">require — Require TLS encryption</option>
                  <option value="verify-ca">verify-ca — Require TLS & verify server certificate</option>
                  <option value="verify-full">verify-full — Require TLS & verify cert + hostname</option>
                </select>
              </div>

              <label className="flex items-start gap-2.5 cursor-pointer rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3">
                <input
                  type="checkbox"
                  checked={form.sslAcceptInvalidCerts}
                  onChange={(e) => setField('sslAcceptInvalidCerts', e.target.checked)}
                  className="mt-0.5 accent-blue-500"
                />
                <div>
                  <div className="text-[12.5px] font-medium">Accept self-signed / invalid certificates</div>
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    Useful for staging databases or SSH-forwarded hosts with self-signed TLS certs.
                  </div>
                </div>
              </label>
            </div>
          )}

          {tab === 'ssh' && (
            <div className="space-y-4">
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={form.sshEnabled}
                  onChange={(e) => setField('sshEnabled', e.target.checked)}
                  className="accent-blue-500 w-4 h-4"
                />
                <span className="text-[13px] font-medium">Enable pure-Rust SSH Tunnel (local port forwarding)</span>
              </label>

              <div className={form.sshEnabled ? 'space-y-3' : 'space-y-3 opacity-40 pointer-events-none'}>
                <div className="grid grid-cols-4 gap-3">
                  <div className="col-span-3">
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">SSH Host</label>
                    <input
                      value={form.sshHost}
                      onChange={(e) => setField('sshHost', e.target.value)}
                      placeholder="bastion.example.com"
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono"
                    />
                  </div>
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">SSH Port</label>
                    <input
                      type="number"
                      value={form.sshPort}
                      onChange={(e) => setField('sshPort', Number(e.target.value) || 22)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono"
                    />
                  </div>
                </div>
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">SSH Username</label>
                    <input
                      value={form.sshUser}
                      onChange={(e) => setField('sshUser', e.target.value)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono"
                    />
                  </div>
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Auth Method</label>
                    <select
                      value={form.sshAuthType}
                      onChange={(e) => setField('sshAuthType', e.target.value as SshAuthType)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px]"
                    >
                      <option value="password">Password</option>
                      <option value="key">Private Key File</option>
                    </select>
                  </div>
                </div>
                {form.sshAuthType === 'password' ? (
                  <input
                    type="password"
                    placeholder="SSH Password"
                    value={form.sshPassword}
                    onChange={(e) => setField('sshPassword', e.target.value)}
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px]"
                  />
                ) : (
                  <div className="space-y-3">
                    <div className="flex gap-2">
                      <input
                        value={form.sshPrivateKeyPath}
                        onChange={(e) => setField('sshPrivateKeyPath', e.target.value)}
                        placeholder="~/.ssh/id_ed25519"
                        className="flex-1 rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono"
                      />
                      <button
                        type="button"
                        onClick={pickKeyFile}
                        className="px-3 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1"
                      >
                        <FolderOpen className="w-3.5 h-3.5" /> Browse
                      </button>
                    </div>
                    <input
                      type="password"
                      placeholder="Key Passphrase (optional)"
                      value={form.sshPassphrase}
                      onChange={(e) => setField('sshPassphrase', e.target.value)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px]"
                    />
                  </div>
                )}
              </div>
            </div>
          )}

          {tab === 'appearance' && (
            <div className="space-y-4">
              <div>
                <label className="block text-[11.5px] text-[var(--text-secondary)] mb-2">
                  Connection Accent Color
                </label>
                <div className="flex items-center gap-2.5">
                  {COLOR_SWATCHES.map((c) => (
                    <button
                      key={c}
                      type="button"
                      onClick={() => setField('color', c)}
                      className={`w-7 h-7 rounded-full transition-transform ${
                        form.color === c ? 'ring-2 ring-white ring-offset-2 ring-offset-[var(--bg-panel)] scale-110' : ''
                      }`}
                      style={{ backgroundColor: c }}
                    />
                  ))}
                </div>
              </div>
              <div>
                <label className="block text-[11.5px] text-[var(--text-secondary)] mb-2">
                  Environment Tag
                </label>
                <div className="flex flex-wrap gap-2">
                  {ENV_TAGS.map((tag) => (
                    <button
                      key={tag || 'none'}
                      type="button"
                      onClick={() => setField('envTag', tag)}
                      className={`px-3 py-1 rounded-md border text-[11.5px] font-medium ${
                        form.envTag === tag
                          ? 'border-blue-500 bg-blue-500/20 text-blue-300'
                          : 'border-[var(--border-strong)] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]'
                      }`}
                    >
                      {tag || 'None'}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          )}

          {testResult && (
            <div className="rounded-md border border-emerald-500/40 bg-emerald-500/10 p-3 flex items-start gap-2.5 text-[12px]">
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              <div className="space-y-0.5 min-w-0">
                <div className="font-medium text-emerald-300">
                  Connection successful ({testResult.latencyMs} ms)
                  {testResult.sslUsed ? ' · SSL' : ''}
                  {testResult.sshUsed ? ' · SSH Tunnel' : ''}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] truncate selectable select-text">
                  {testResult.serverVersion}
                </div>
              </div>
            </div>
          )}
          {testError && (
            <div className="rounded-md border border-rose-500/40 bg-rose-500/10 p-3 flex items-start gap-2.5 text-[12px]">
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
              <div className="text-rose-300 break-words selectable select-text">{testError}</div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between px-5 py-3 border-t border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <button
            type="button"
            disabled={testing}
            onClick={handleTest}
            className="px-3.5 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] disabled:opacity-50 text-[12.5px] font-medium flex items-center gap-1.5"
          >
            <Plug className="w-3.5 h-3.5" />
            {testing ? 'Testing...' : 'Test Connection'}
          </button>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={close}
              className="px-3.5 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12.5px]"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={() => handleSave(false)}
              className="px-3.5 py-1.5 rounded-md bg-[var(--bg-active)] hover:bg-[var(--bg-hover)] border border-[var(--border-strong)] text-[12.5px] font-medium"
            >
              Save
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={() => handleSave(true)}
              className="px-4 py-1.5 rounded-md bg-blue-600 hover:bg-blue-500 text-[12.5px] font-medium text-white"
            >
              Save & Connect
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
