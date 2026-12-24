use crate::error::{AppError, AppResult};
use crate::models::{BookmarkItem, ConnectionProfile, HistoryEntry, VaultStatus};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use zeroize::Zeroize;

const VAULT_VERSION: u32 = 1;
const MAX_HISTORY_ENTRIES: usize = 500;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultPayload {
    #[serde(default)]
    pub connections: Vec<ConnectionProfile>,
    #[serde(default)]
    pub bookmarks: Vec<BookmarkItem>,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultFile {
    version: u32,
    protected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ciphertext: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plain: Option<VaultPayload>,
}

struct VaultInner {
    file: Option<VaultFile>,
    key: Option<[u8; 32]>,
    payload: Option<VaultPayload>,
}

impl Drop for VaultInner {
    fn drop(&mut self) {
        if let Some(ref mut k) = self.key {
            k.zeroize();
        }
    }
}

pub struct VaultService {
    path: PathBuf,
    inner: RwLock<VaultInner>,
}

impl VaultService {
    pub fn default_path() -> PathBuf {
        let base = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("dbvis-pro");
        base.join("vault.json")
    }

    pub fn open(path: PathBuf) -> AppResult<Self> {
        let file = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            Some(serde_json::from_str::<VaultFile>(&raw)?)
        } else {
            None
        };

        let (key, payload) = match &file {
            Some(f) if !f.protected => (None, Some(f.plain.clone().unwrap_or_default())),
            _ => (None, None),
        };

        Ok(Self {
            path,
            inner: RwLock::new(VaultInner { file, key, payload }),
        })
    }

    pub fn status(&self) -> VaultStatus {
        let guard = self.inner.read().unwrap();
        match &guard.file {
            None => VaultStatus {
                initialized: false,
                protected: false,
                unlocked: false,
                vault_path: self.path.display().to_string(),
            },
            Some(f) => VaultStatus {
                initialized: true,
                protected: f.protected,
                unlocked: !f.protected || guard.payload.is_some(),
                vault_path: self.path.display().to_string(),
            },
        }
    }

    fn derive_key(password: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
        let params = Params::new(19 * 1024, 2, 1, Some(32))
            .map_err(|e| AppError::Message(format!("Argon2 params error: {}", e)))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut key = [0u8; 32];
        argon2
            .hash_password_into(password.as_bytes(), salt, &mut key)
            .map_err(|e| AppError::Message(format!("Key derivation error: {}", e)))?;
        Ok(key)
    }

    fn encrypt_payload(key: &[u8; 32], payload: &VaultPayload) -> AppResult<(String, String)> {
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| AppError::Message(format!("Cipher init error: {}", e)))?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let plaintext = serde_json::to_vec(payload)?;
        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_ref())
            .map_err(|e| AppError::Message(format!("Encryption error: {}", e)))?;
        Ok((B64.encode(nonce_bytes), B64.encode(ciphertext)))
    }

    fn decrypt_payload(key: &[u8; 32], nonce_b64: &str, ct_b64: &str) -> AppResult<VaultPayload> {
        let nonce_bytes = B64
            .decode(nonce_b64)
            .map_err(|_| AppError::Message("Corrupted vault nonce".into()))?;
        let ct_bytes = B64
            .decode(ct_b64)
            .map_err(|_| AppError::Message("Corrupted vault ciphertext".into()))?;
        if nonce_bytes.len() != 12 {
            return Err(AppError::Message("Invalid vault nonce length".into()));
        }
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| AppError::Message(format!("Cipher init error: {}", e)))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ct_bytes.as_ref())
            .map_err(|_| AppError::InvalidMasterPassword)?;
        let payload = serde_json::from_slice::<VaultPayload>(&plaintext)?;
        Ok(payload)
    }

    fn persist_file(&self, file: &VaultFile) -> AppResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(file)?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    fn save_locked_state(&self, inner: &mut VaultInner) -> AppResult<()> {
        let payload = inner.payload.clone().ok_or(AppError::VaultLocked)?;
        let is_protected = inner.file.as_ref().map(|f| f.protected).unwrap_or(false);
        let new_file = if is_protected {
            let key = inner.key.as_ref().ok_or(AppError::VaultLocked)?;
            let salt = inner
                .file
                .as_ref()
                .and_then(|f| f.salt.clone())
                .ok_or_else(|| AppError::Message("Missing vault salt".into()))?;
            let (nonce, ciphertext) = Self::encrypt_payload(key, &payload)?;
            VaultFile {
                version: VAULT_VERSION,
                protected: true,
                salt: Some(salt),
                nonce: Some(nonce),
                ciphertext: Some(ciphertext),
                plain: None,
            }
        } else {
            VaultFile {
                version: VAULT_VERSION,
                protected: false,
                salt: None,
                nonce: None,
                ciphertext: None,
                plain: Some(payload),
            }
        };
        self.persist_file(&new_file)?;
        inner.file = Some(new_file);
        Ok(())
    }

    /// Initialize a new vault (or upgrade an unprotected vault) with a Master Password.
    pub fn setup_master_password(&self, password: &str) -> AppResult<VaultStatus> {
        if password.len() < 4 {
            return Err(AppError::Message(
                "Master password must be at least 4 characters.".into(),
            ));
        }
        let mut inner = self.inner.write().unwrap();
        let existing_payload = inner.payload.clone().unwrap_or_default();

        let mut salt = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut salt);
        let key = Self::derive_key(password, &salt)?;
        let (nonce, ciphertext) = Self::encrypt_payload(&key, &existing_payload)?;
        let file = VaultFile {
            version: VAULT_VERSION,
            protected: true,
            salt: Some(B64.encode(salt)),
            nonce: Some(nonce),
            ciphertext: Some(ciphertext),
            plain: None,
        };
        self.persist_file(&file)?;
        if let Some(ref mut old_key) = inner.key {
            old_key.zeroize();
        }
        inner.file = Some(file);
        inner.key = Some(key);
        inner.payload = Some(existing_payload);
        drop(inner);
        Ok(self.status())
    }

    /// Initialize vault in unprotected (no master password) mode.
    pub fn skip_master_password(&self) -> AppResult<VaultStatus> {
        let mut inner = self.inner.write().unwrap();
        if let Some(ref f) = inner.file {
            if f.protected {
                return Err(AppError::Message(
                    "Vault is already protected by a master password.".into(),
                ));
            }
        }
        let payload = inner.payload.clone().unwrap_or_default();
        let file = VaultFile {
            version: VAULT_VERSION,
            protected: false,
            salt: None,
            nonce: None,
            ciphertext: None,
            plain: Some(payload.clone()),
        };
        self.persist_file(&file)?;
        inner.file = Some(file);
        inner.key = None;
        inner.payload = Some(payload);
        drop(inner);
        Ok(self.status())
    }

    pub fn unlock(&self, password: &str) -> AppResult<VaultStatus> {
        let mut inner = self.inner.write().unwrap();
        let file = inner
            .file
            .clone()
            .ok_or_else(|| AppError::Message("Vault not initialized.".into()))?;
        if !file.protected {
            inner.payload = Some(file.plain.unwrap_or_default());
            drop(inner);
            return Ok(self.status());
        }
        let salt_b64 = file
            .salt
            .as_deref()
            .ok_or_else(|| AppError::Message("Missing vault salt.".into()))?;
        let nonce_b64 = file
            .nonce
            .as_deref()
            .ok_or_else(|| AppError::Message("Missing vault nonce.".into()))?;
        let ct_b64 = file
            .ciphertext
            .as_deref()
            .ok_or_else(|| AppError::Message("Missing vault ciphertext.".into()))?;
        let salt = B64
            .decode(salt_b64)
            .map_err(|_| AppError::Message("Corrupted vault salt".into()))?;
        let key = Self::derive_key(password, &salt)?;
        let payload = Self::decrypt_payload(&key, nonce_b64, ct_b64)?;
        if let Some(ref mut old_key) = inner.key {
            old_key.zeroize();
        }
        inner.key = Some(key);
        inner.payload = Some(payload);
        drop(inner);
        Ok(self.status())
    }

    pub fn lock(&self) -> VaultStatus {
        let mut inner = self.inner.write().unwrap();
        let protected = inner.file.as_ref().map(|f| f.protected).unwrap_or(false);
        if protected {
            if let Some(ref mut k) = inner.key {
                k.zeroize();
            }
            inner.key = None;
            inner.payload = None;
        }
        drop(inner);
        self.status()
    }

    pub fn change_master_password(&self, old_password: &str, new_password: &str) -> AppResult<VaultStatus> {
        if new_password.len() < 4 {
            return Err(AppError::Message(
                "New master password must be at least 4 characters.".into(),
            ));
        }
        // Verify old password by decrypting
        self.unlock(old_password)?;
        self.setup_master_password(new_password)
    }

    pub fn disable_master_password(&self, old_password: &str) -> AppResult<VaultStatus> {
        self.unlock(old_password)?;
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.clone().unwrap_or_default();
        let file = VaultFile {
            version: VAULT_VERSION,
            protected: false,
            salt: None,
            nonce: None,
            ciphertext: None,
            plain: Some(payload.clone()),
        };
        self.persist_file(&file)?;
        if let Some(ref mut k) = inner.key {
            k.zeroize();
        }
        inner.key = None;
        inner.file = Some(file);
        inner.payload = Some(payload);
        drop(inner);
        Ok(self.status())
    }

    // --- Connections CRUD ---

    pub fn list_connections(&self) -> AppResult<Vec<ConnectionProfile>> {
        let inner = self.inner.read().unwrap();
        let payload = inner.payload.as_ref().ok_or(AppError::VaultLocked)?;
        Ok(payload.connections.clone())
    }

    pub fn get_connection(&self, id: &str) -> AppResult<ConnectionProfile> {
        let inner = self.inner.read().unwrap();
        let payload = inner.payload.as_ref().ok_or(AppError::VaultLocked)?;
        payload
            .connections
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| AppError::ConnectionNotFound(id.into()))
    }

    pub fn upsert_connection(&self, mut profile: ConnectionProfile) -> AppResult<ConnectionProfile> {
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.as_mut().ok_or(AppError::VaultLocked)?;
        if profile.id.trim().is_empty() {
            profile.id = uuid::Uuid::new_v4().to_string();
        }
        if let Some(existing) = payload.connections.iter_mut().find(|c| c.id == profile.id) {
            *existing = profile.clone();
        } else {
            payload.connections.push(profile.clone());
        }
        self.save_locked_state(&mut inner)?;
        Ok(profile)
    }

    pub fn delete_connection(&self, id: &str) -> AppResult<()> {
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.as_mut().ok_or(AppError::VaultLocked)?;
        payload.connections.retain(|c| c.id != id);
        self.save_locked_state(&mut inner)?;
        Ok(())
    }

    // --- Bookmarks CRUD ---

    pub fn list_bookmarks(&self) -> AppResult<Vec<BookmarkItem>> {
        let inner = self.inner.read().unwrap();
        let payload = inner.payload.as_ref().ok_or(AppError::VaultLocked)?;
        Ok(payload.bookmarks.clone())
    }

    pub fn upsert_bookmark(&self, mut item: BookmarkItem) -> AppResult<BookmarkItem> {
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.as_mut().ok_or(AppError::VaultLocked)?;
        if item.id.trim().is_empty() {
            item.id = uuid::Uuid::new_v4().to_string();
        }
        if item.created_at.trim().is_empty() {
            item.created_at = chrono::Utc::now().to_rfc3339();
        }
        if let Some(existing) = payload.bookmarks.iter_mut().find(|b| b.id == item.id) {
            *existing = item.clone();
        } else {
            payload.bookmarks.insert(0, item.clone());
        }
        self.save_locked_state(&mut inner)?;
        Ok(item)
    }

    pub fn delete_bookmark(&self, id: &str) -> AppResult<()> {
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.as_mut().ok_or(AppError::VaultLocked)?;
        payload.bookmarks.retain(|b| b.id != id);
        self.save_locked_state(&mut inner)?;
        Ok(())
    }

    // --- History ---

    pub fn list_history(&self) -> AppResult<Vec<HistoryEntry>> {
        let inner = self.inner.read().unwrap();
        let payload = inner.payload.as_ref().ok_or(AppError::VaultLocked)?;
        Ok(payload.history.clone())
    }

    pub fn append_history(&self, entry: HistoryEntry) -> AppResult<()> {
        let mut inner = self.inner.write().unwrap();
        let payload = match inner.payload.as_mut() {
            Some(p) => p,
            None => return Ok(()),
        };
        payload.history.insert(0, entry);
        if payload.history.len() > MAX_HISTORY_ENTRIES {
            payload.history.truncate(MAX_HISTORY_ENTRIES);
        }
        self.save_locked_state(&mut inner)?;
        Ok(())
    }

    pub fn clear_history(&self) -> AppResult<()> {
        let mut inner = self.inner.write().unwrap();
        let payload = inner.payload.as_mut().ok_or(AppError::VaultLocked)?;
        payload.history.clear();
        self.save_locked_state(&mut inner)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SshAuthType, SslMode};

    fn temp_vault_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("dbvis_vault_test_{}_{}.json", name, uuid::Uuid::new_v4()))
    }

    fn sample_conn() -> ConnectionProfile {
        ConnectionProfile {
            id: "c1".into(),
            name: "Local PG".into(),
            driver: "postgresql".into(),
            folder: "Dev".into(),
            color: "#3b82f6".into(),
            env_tag: "LOCAL".into(),
            host: "127.0.0.1".into(),
            port: 5432,
            database: "postgres".into(),
            file_path: "".into(),
            jdbc_url: "".into(),
            jdbc_driver_class: "".into(),
            jdbc_jar_path: "".into(),
            username: "user".into(),
            password: "super-secret-password".into(),
            ssl_mode: SslMode::Prefer,
            ssl_accept_invalid_certs: false,
            ssh_enabled: false,
            ssh_host: "".into(),
            ssh_port: 22,
            ssh_user: "".into(),
            ssh_auth_type: SshAuthType::Password,
            ssh_password: "".into(),
            ssh_private_key_path: "".into(),
            ssh_passphrase: "".into(),
            connect_timeout_secs: 15,
            read_only: false,
        }
    }

    #[test]
    fn encrypt_lock_unlock_and_rotate() {
        let path = temp_vault_path("crypto");
        let vault = VaultService::open(path.clone()).unwrap();
        assert!(!vault.status().initialized);

        vault.setup_master_password("MyMaster123!").unwrap();
        assert!(vault.status().protected);
        assert!(vault.status().unlocked);

        vault.upsert_connection(sample_conn()).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("super-secret-password"), "Secret leaked in vault file!");

        vault.lock();
        assert!(!vault.status().unlocked);
        assert!(vault.list_connections().is_err());

        assert!(vault.unlock("WrongPassword").is_err());
        assert!(!vault.status().unlocked);

        vault.unlock("MyMaster123!").unwrap();
        let conns = vault.list_connections().unwrap();
        assert_eq!(conns.len(), 1);
        assert_eq!(conns[0].password, "super-secret-password");

        vault.change_master_password("MyMaster123!", "NewMaster456!").unwrap();
        vault.lock();
        assert!(vault.unlock("MyMaster123!").is_err());
        vault.unlock("NewMaster456!").unwrap();
        assert_eq!(vault.list_connections().unwrap()[0].name, "Local PG");

        let _ = fs::remove_file(&path);
    }
}
