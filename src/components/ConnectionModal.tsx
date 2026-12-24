import { useEffect, useState } from 'react';
import {
  CheckCircle2,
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
import { api, extractErrorMessage, pickOpenFile } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';
import type { ConnectionProfile, SshAuthType, SslMode, TestConnectionResult } from '@/types/database';

const COLOR_SWATCHES = ['#3b82f6', '#10b981', '#f59e0b', '#ef4444', '#8b5cf6', '#06b6d4', '#ec4899'];
const ENV_TAGS = ['', 'LOCAL', 'DEV', 'STAGING', 'PROD', 'TEST'];

const defaultProfile = (): ConnectionProfile => ({
  id: '',
  name: 'Local PostgreSQL',
  folder: '',
  color: '#3b82f6',
  envTag: 'LOCAL',
  host: '127.0.0.1',
  port: 5432,
  database: 'postgres',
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

  useEffect(() => {
    if (open) {
      setForm(editing ? { ...editing } : defaultProfile());
      setTab('general');
      setTestResult(null);
      setTestError(null);
    }
  }, [open, editing]);

  if (!open) return null;

  const setField = <K extends keyof ConnectionProfile>(key: K, value: ConnectionProfile[K]) => {
    setForm((prev) => ({ ...prev, [key]: value }));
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
    if (!form.name.trim() || !form.host.trim()) {
      setTestError('Connection name and host are required.');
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

  return (
    <div className="fixed inset-0 z-[130] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <div className="w-[640px] max-h-[88vh] flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <div className="flex items-center gap-2.5">
            <span className="w-3 h-3 rounded-full" style={{ backgroundColor: form.color }} />
            <h2 className="text-[14.5px] font-semibold">
              {editing ? `Edit Connection: ${editing.name}` : 'New PostgreSQL Connection'}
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
            { id: 'general' as const, label: 'General', icon: Server },
            { id: 'ssl' as const, label: 'SSL / TLS', icon: Shield },
            { id: 'ssh' as const, label: 'SSH Tunnel', icon: Terminal },
            { id: 'appearance' as const, label: 'Appearance', icon: Palette },
          ].map((t) => {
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
                    onChange={(e) => setField('port', Number(e.target.value) || 5432)}
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                  />
                </div>
              </div>

              <div>
                <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                  Database
                </label>
                <input
                  value={form.database}
                  onChange={(e) => setField('database', e.target.value)}
                  placeholder="postgres"
                  className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                />
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                    Username
                  </label>
                  <input
                    value={form.username}
                    onChange={(e) => setField('username', e.target.value)}
                    placeholder="postgres"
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
                    placeholder="(optional for trust auth)"
                    className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                  />
                </div>
              </div>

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
                    <Lock className="w-3.5 h-3.5" /> Read-Only Mode (block writes & DDL)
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
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      SSH Host (Bastion)
                    </label>
                    <input
                      value={form.sshHost}
                      onChange={(e) => setField('sshHost', e.target.value)}
                      placeholder="bastion.example.com"
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      SSH Port
                    </label>
                    <input
                      type="number"
                      value={form.sshPort}
                      onChange={(e) => setField('sshPort', Number(e.target.value) || 22)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      SSH Username
                    </label>
                    <input
                      value={form.sshUser}
                      onChange={(e) => setField('sshUser', e.target.value)}
                      placeholder="ec2-user"
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                    />
                  </div>
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      Auth Method
                    </label>
                    <select
                      value={form.sshAuthType}
                      onChange={(e) => setField('sshAuthType', e.target.value as SshAuthType)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                    >
                      <option value="password">Password</option>
                      <option value="key">Private Key File</option>
                    </select>
                  </div>
                </div>

                {form.sshAuthType === 'password' ? (
                  <div>
                    <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                      SSH Password
                    </label>
                    <input
                      type="password"
                      value={form.sshPassword}
                      onChange={(e) => setField('sshPassword', e.target.value)}
                      className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                    />
                  </div>
                ) : (
                  <div className="space-y-3">
                    <div>
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Private Key Path
                      </label>
                      <div className="flex gap-2">
                        <input
                          value={form.sshPrivateKeyPath}
                          onChange={(e) => setField('sshPrivateKeyPath', e.target.value)}
                          placeholder="~/.ssh/id_ed25519"
                          className="flex-1 rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] font-mono focus:outline-none focus:border-blue-500"
                        />
                        <button
                          type="button"
                          onClick={pickKeyFile}
                          className="px-3 py-1.5 rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] text-[12px] flex items-center gap-1.5"
                        >
                          <FolderOpen className="w-3.5 h-3.5" /> Browse
                        </button>
                      </div>
                    </div>
                    <div>
                      <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                        Key Passphrase (optional)
                      </label>
                      <input
                        type="password"
                        value={form.sshPassphrase}
                        onChange={(e) => setField('sshPassphrase', e.target.value)}
                        className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
                      />
                    </div>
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
                      className={`px-3 py-1 rounded-md border text-[11.5px] font-medium transition-colors ${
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

          {/* Test feedback */}
          {testResult && (
            <div className="rounded-md border border-emerald-500/40 bg-emerald-500/10 p-3 flex items-start gap-2.5 text-[12px]">
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              <div className="space-y-0.5 min-w-0">
                <div className="font-medium text-emerald-300">
                  Connection successful ({testResult.latencyMs} ms)
                  {testResult.sslUsed ? ' · SSL' : ''}
                  {testResult.sshUsed ? ' · SSH Tunnel' : ''}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] truncate selectable">
                  {testResult.serverVersion}
                </div>
              </div>
            </div>
          )}
          {testError && (
            <div className="rounded-md border border-rose-500/40 bg-rose-500/10 p-3 flex items-start gap-2.5 text-[12px]">
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
              <div className="text-rose-300 break-words selectable">{testError}</div>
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
