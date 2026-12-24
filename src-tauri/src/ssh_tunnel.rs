use crate::error::{AppError, AppResult};
use crate::models::{ConnectionProfile, SshAuthType};
use russh::client::{self, Config, Handle, Handler};
use russh::keys::{load_secret_key, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::AbortHandle;

struct ClientHandler;

impl Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

pub struct SshTunnelHandle {
    local_port: u16,
    abort_handle: AbortHandle,
    session: Arc<Handle<ClientHandler>>,
}

impl SshTunnelHandle {
    pub fn local_port(&self) -> u16 {
        self.local_port
    }

    pub async fn shutdown(&self) {
        self.abort_handle.abort();
        let _ = self
            .session
            .disconnect(russh::Disconnect::ByApplication, "DbVis Pro disconnect", "en")
            .await;
    }
}

impl Drop for SshTunnelHandle {
    fn drop(&mut self) {
        self.abort_handle.abort();
    }
}

pub async fn open_ssh_tunnel(profile: &ConnectionProfile) -> AppResult<SshTunnelHandle> {
    if profile.ssh_host.trim().is_empty() {
        return Err(AppError::Ssh("SSH host is required.".into()));
    }
    if profile.ssh_user.trim().is_empty() {
        return Err(AppError::Ssh("SSH username is required.".into()));
    }

    let timeout = Duration::from_secs(profile.connect_timeout_secs.max(5));
    let mut cfg = Config::default();
    cfg.inactivity_timeout = Some(Duration::from_secs(300));
    cfg.keepalive_interval = Some(Duration::from_secs(30));
    let config = Arc::new(cfg);

    let addr = format!("{}:{}", profile.ssh_host.trim(), profile.ssh_port);
    let mut session = tokio::time::timeout(timeout, client::connect(config, addr, ClientHandler))
        .await
        .map_err(|_| AppError::Ssh("SSH connection timed out.".into()))?
        .map_err(|e| AppError::Ssh(format!("SSH connect failed: {}", e)))?;

    let auth_res = match profile.ssh_auth_type {
        SshAuthType::Password => session
            .authenticate_password(&profile.ssh_user, &profile.ssh_password)
            .await
            .map_err(|e| AppError::Ssh(format!("SSH password auth failed: {}", e)))?,
        SshAuthType::Key => {
            if profile.ssh_private_key_path.trim().is_empty() {
                return Err(AppError::Ssh("SSH private key path is required.".into()));
            }
            let passphrase = if profile.ssh_passphrase.is_empty() {
                None
            } else {
                Some(profile.ssh_passphrase.as_str())
            };
            let key = load_secret_key(&profile.ssh_private_key_path, passphrase)
                .map_err(|e| AppError::Ssh(format!("Failed to load SSH key: {}", e)))?;
            let hash_alg = if key.algorithm().is_rsa() {
                session
                    .best_supported_rsa_hash()
                    .await
                    .ok()
                    .flatten()
                    .flatten()
            } else {
                None
            };
            let key_with_hash = PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
            session
                .authenticate_publickey(&profile.ssh_user, key_with_hash)
                .await
                .map_err(|e| AppError::Ssh(format!("SSH key auth failed: {}", e)))?
        }
    };

    if !auth_res.success() {
        return Err(AppError::Ssh("SSH authentication rejected by server.".into()));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AppError::Ssh(format!("Failed to bind local tunnel port: {}", e)))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| AppError::Ssh(format!("Failed to read local tunnel address: {}", e)))?
        .port();

    let session_arc = Arc::new(session);
    let sess_for_loop = session_arc.clone();
    let target_host = profile.host.trim().to_string();
    let target_port = profile.port as u32;

    let join = tokio::spawn(async move {
        loop {
            let Ok((mut inbound, peer)) = listener.accept().await else {
                break;
            };
            let sess = sess_for_loop.clone();
            let host = target_host.clone();
            tokio::spawn(async move {
                let channel = match sess
                    .channel_open_direct_tcpip(
                        host,
                        target_port,
                        peer.ip().to_string(),
                        peer.port() as u32,
                    )
                    .await
                {
                    Ok(ch) => ch,
                    Err(_) => return,
                };
                let mut stream = channel.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut stream).await;
            });
        }
    });

    Ok(SshTunnelHandle {
        local_port,
        abort_handle: join.abort_handle(),
        session: session_arc,
    })
}
