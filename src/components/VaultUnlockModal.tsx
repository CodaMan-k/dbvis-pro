import { useState } from 'react';
import { Lock, ShieldCheck, ShieldOff, KeyRound, Database, X } from 'lucide-react';
import { api, extractErrorMessage } from '@/lib/tauri';
import { useAppStore } from '@/store/useAppStore';

export function VaultGateModal() {
  const vaultStatus = useAppStore((s) => s.vaultStatus);
  const refreshVaultData = useAppStore((s) => s.refreshVaultData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  if (!vaultStatus || vaultStatus.unlocked) return null;

  const isFirstRun = !vaultStatus.initialized;

  const handleSetup = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (password.length < 4) {
      setError('Master password must be at least 4 characters.');
      return;
    }
    if (password !== confirm) {
      setError('Passwords do not match.');
      return;
    }
    setBusy(true);
    try {
      const st = await api.vaultSetupMasterPassword(password);
      useAppStore.setState({ vaultStatus: st });
      await refreshVaultData();
      setPassword('');
      setConfirm('');
      pushToast('success', 'Master Password vault enabled', 'AES-256-GCM + Argon2id encryption active.');
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSkip = async () => {
    setBusy(true);
    setError('');
    try {
      const st = await api.vaultSkipMasterPassword();
      useAppStore.setState({ vaultStatus: st });
      await refreshVaultData();
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleUnlock = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const st = await api.vaultUnlock(password);
      useAppStore.setState({ vaultStatus: st });
      await refreshVaultData();
      setPassword('');
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[150] flex items-center justify-center bg-black/70 backdrop-blur-sm">
      <div className="w-[440px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] p-6 shadow-2xl">
        <div className="flex items-center gap-3 mb-5">
          <div className="w-10 h-10 rounded-lg bg-blue-500/15 border border-blue-500/30 flex items-center justify-center">
            {isFirstRun ? (
              <Database className="w-5 h-5 text-blue-400" />
            ) : (
              <Lock className="w-5 h-5 text-amber-400" />
            )}
          </div>
          <div>
            <h1 className="text-[16px] font-semibold text-[var(--text-primary)]">
              {isFirstRun ? 'Welcome to DbVis Pro' : 'Unlock Vault'}
            </h1>
            <p className="text-[12px] text-[var(--text-secondary)]">
              {isFirstRun
                ? 'Protect saved database & SSH passwords with AES-256-GCM.'
                : 'Enter your master password to decrypt saved connections.'}
            </p>
          </div>
        </div>

        {error && (
          <div className="mb-4 rounded-md border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-[12px] text-rose-300">
            {error}
          </div>
        )}

        {isFirstRun ? (
          <form onSubmit={handleSetup} className="space-y-3">
            <div>
              <label className="block text-[11.5px] font-medium text-[var(--text-secondary)] mb-1">
                Create Master Password
              </label>
              <input
                type="password"
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="At least 4 characters"
                className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:outline-none focus:border-blue-500"
              />
            </div>
            <div>
              <label className="block text-[11.5px] font-medium text-[var(--text-secondary)] mb-1">
                Confirm Master Password
              </label>
              <input
                type="password"
                value={confirm}
                onChange={(e) => setConfirm(e.target.value)}
                placeholder="Repeat password"
                className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:outline-none focus:border-blue-500"
              />
            </div>
            <div className="pt-2 flex flex-col gap-2">
              <button
                type="submit"
                disabled={busy}
                className="w-full rounded-md bg-blue-600 hover:bg-blue-500 disabled:opacity-50 py-2 text-[13px] font-medium text-white flex items-center justify-center gap-2 transition-colors"
              >
                <ShieldCheck className="w-4 h-4" />
                Enable Master Password & Continue
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={handleSkip}
                className="w-full rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] py-2 text-[12.5px] text-[var(--text-secondary)] transition-colors"
              >
                Continue without Master Password (can enable later)
              </button>
            </div>
          </form>
        ) : (
          <form onSubmit={handleUnlock} className="space-y-3">
            <div>
              <label className="block text-[11.5px] font-medium text-[var(--text-secondary)] mb-1">
                Master Password
              </label>
              <input
                type="password"
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Enter master password"
                className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:outline-none focus:border-blue-500"
              />
            </div>
            <button
              type="submit"
              disabled={busy || !password}
              className="w-full rounded-md bg-blue-600 hover:bg-blue-500 disabled:opacity-50 py-2 text-[13px] font-medium text-white flex items-center justify-center gap-2 transition-colors"
            >
              <KeyRound className="w-4 h-4" />
              Unlock Vault
            </button>
          </form>
        )}
      </div>
    </div>
  );
}

export function SecuritySettingsModal() {
  const open = useAppStore((s) => s.securityModalOpen);
  const setOpen = useAppStore((s) => s.setSecurityModalOpen);
  const vaultStatus = useAppStore((s) => s.vaultStatus);
  const lockVault = useAppStore((s) => s.lockVault);
  const pushToast = useAppStore((s) => s.pushToast);

  const [oldPw, setOldPw] = useState('');
  const [newPw, setNewPw] = useState('');
  const [confirmPw, setConfirmPw] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  if (!open || !vaultStatus) return null;

  const reset = () => {
    setOldPw('');
    setNewPw('');
    setConfirmPw('');
    setError('');
  };

  const handleEnableOrChange = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (newPw.length < 4) {
      setError('New master password must be at least 4 characters.');
      return;
    }
    if (newPw !== confirmPw) {
      setError('Passwords do not match.');
      return;
    }
    setBusy(true);
    try {
      const st = vaultStatus.protected
        ? await api.vaultChangeMasterPassword(oldPw, newPw)
        : await api.vaultSetupMasterPassword(newPw);
      useAppStore.setState({ vaultStatus: st });
      pushToast('success', vaultStatus.protected ? 'Master password changed' : 'Master password enabled');
      reset();
      setOpen(false);
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDisable = async () => {
    if (!oldPw) {
      setError('Enter your current master password to disable encryption.');
      return;
    }
    setBusy(true);
    setError('');
    try {
      const st = await api.vaultDisableMasterPassword(oldPw);
      useAppStore.setState({ vaultStatus: st });
      pushToast('warning', 'Master password disabled', 'Credentials are now stored unencrypted.');
      reset();
      setOpen(false);
    } catch (err) {
      setError(extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[140] flex items-center justify-center bg-black/60 backdrop-blur-xs">
      <div className="w-[460px] rounded-xl border border-[var(--border-strong)] bg-[var(--bg-panel)] p-5 shadow-2xl">
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            {vaultStatus.protected ? (
              <ShieldCheck className="w-5 h-5 text-emerald-400" />
            ) : (
              <ShieldOff className="w-5 h-5 text-amber-400" />
            )}
            <h2 className="text-[15px] font-semibold">Security & Master Password</h2>
          </div>
          <button
            onClick={() => {
              reset();
              setOpen(false);
            }}
            className="p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="mb-4 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3 text-[12px]">
          <div className="flex items-center justify-between">
            <span className="text-[var(--text-secondary)]">Encryption status</span>
            <span className={vaultStatus.protected ? 'text-emerald-400 font-medium' : 'text-amber-400 font-medium'}>
              {vaultStatus.protected ? 'AES-256-GCM Protected' : 'Unprotected'}
            </span>
          </div>
          <div className="mt-1 text-[11px] text-[var(--text-muted)] font-mono truncate selectable">
            {vaultStatus.vaultPath}
          </div>
        </div>

        {error && (
          <div className="mb-3 rounded-md border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-[12px] text-rose-300">
            {error}
          </div>
        )}

        <form onSubmit={handleEnableOrChange} className="space-y-3">
          {vaultStatus.protected && (
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                Current Master Password
              </label>
              <input
                type="password"
                value={oldPw}
                onChange={(e) => setOldPw(e.target.value)}
                className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
              />
            </div>
          )}
          <div>
            <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
              {vaultStatus.protected ? 'New Master Password' : 'Master Password'}
            </label>
            <input
              type="password"
              value={newPw}
              onChange={(e) => setNewPw(e.target.value)}
              className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
            />
          </div>
          <div>
            <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
              Confirm Password
            </label>
            <input
              type="password"
              value={confirmPw}
              onChange={(e) => setConfirmPw(e.target.value)}
              className="w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-input)] px-3 py-1.5 text-[13px] focus:outline-none focus:border-blue-500"
            />
          </div>

          <div className="pt-2 flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              {vaultStatus.protected && (
                <>
                  <button
                    type="button"
                    onClick={async () => {
                      await lockVault();
                      setOpen(false);
                    }}
                    className="rounded-md border border-[var(--border-strong)] hover:bg-[var(--bg-hover)] px-3 py-1.5 text-[12px] text-[var(--text-secondary)]"
                  >
                    Lock Now
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={handleDisable}
                    className="rounded-md border border-rose-500/40 hover:bg-rose-500/15 px-3 py-1.5 text-[12px] text-rose-400"
                  >
                    Disable
                  </button>
                </>
              )}
            </div>
            <button
              type="submit"
              disabled={busy}
              className="rounded-md bg-blue-600 hover:bg-blue-500 px-4 py-1.5 text-[12.5px] font-medium text-white"
            >
              {vaultStatus.protected ? 'Update Password' : 'Enable Encryption'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
