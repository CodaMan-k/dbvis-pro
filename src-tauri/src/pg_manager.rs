use crate::error::{AppError, AppResult};
use crate::models::{ActiveConnectionInfo, ConnectionProfile, SslMode, TestConnectionResult};
use crate::ssh_tunnel::{open_ssh_tunnel, SshTunnelHandle};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use tokio_postgres::{CancelToken, Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

#[derive(Debug)]
struct AcceptAnyCertVerifier;

impl ServerCertVerifier for AcceptAnyCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn init_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn build_tls_connector(accept_invalid: bool) -> MakeRustlsConnect {
    init_tls_provider();
    let cfg = if accept_invalid {
        ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyCertVerifier))
            .with_no_client_auth()
    } else {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Ok(native) = rustls_native_certs::load_native_certs().certs.into_iter().fold(
            Ok::<_, ()>(Vec::new()),
            |mut acc, c| {
                if let Ok(ref mut v) = acc {
                    v.push(c);
                }
                acc
            },
        ) {
            for cert in native {
                let _ = root_store.add(cert);
            }
        }
        ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth()
    };
    MakeRustlsConnect::new(cfg)
}

fn make_pg_config(profile: &ConnectionProfile, host: &str, port: u16, database: &str) -> Config {
    let mut cfg = Config::new();
    cfg.host(host);
    cfg.port(port);
    cfg.dbname(database);
    cfg.user(&profile.username);
    if !profile.password.is_empty() {
        cfg.password(&profile.password);
    }
    cfg.application_name("DbVis Pro");
    cfg.connect_timeout(Duration::from_secs(profile.connect_timeout_secs.max(5)));
    cfg
}

async fn connect_pg_with_ssl(
    profile: &ConnectionProfile,
    host: &str,
    port: u16,
    database: &str,
) -> AppResult<(Arc<Client>, bool)> {
    let cfg = make_pg_config(profile, host, port, database);
    let timeout = Duration::from_secs(profile.connect_timeout_secs.max(5));

    match profile.ssl_mode {
        SslMode::Disable => {
            let (client, conn) = tokio::time::timeout(timeout, cfg.connect(NoTls))
                .await
                .map_err(|_| AppError::Message("Connection timed out.".into()))??;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            Ok((Arc::new(client), false))
        }
        SslMode::Prefer => {
            let tls = build_tls_connector(profile.ssl_accept_invalid_certs);
            match tokio::time::timeout(timeout, cfg.connect(tls)).await {
                Ok(Ok((client, conn))) => {
                    tokio::spawn(async move {
                        let _ = conn.await;
                    });
                    Ok((Arc::new(client), true))
                }
                _ => {
                    let (client, conn) = tokio::time::timeout(timeout, cfg.connect(NoTls))
                        .await
                        .map_err(|_| AppError::Message("Connection timed out.".into()))??;
                    tokio::spawn(async move {
                        let _ = conn.await;
                    });
                    Ok((Arc::new(client), false))
                }
            }
        }
        SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull => {
            let accept_invalid = profile.ssl_accept_invalid_certs
                || matches!(profile.ssl_mode, SslMode::Require);
            let tls = build_tls_connector(accept_invalid);
            let (client, conn) = tokio::time::timeout(timeout, cfg.connect(tls))
                .await
                .map_err(|_| AppError::Message("TLS connection timed out.".into()))??;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            Ok((Arc::new(client), true))
        }
    }
}

pub struct ManagedSession {
    pub client: Arc<Client>,
    pub database: String,
    pub exec_lock: Arc<Mutex<()>>,
}

pub struct PgConnectionHandle {
    pub profile: ConnectionProfile,
    pub ssh_tunnel: Option<SshTunnelHandle>,
    pub effective_host: String,
    pub effective_port: u16,
    pub default_database: RwLock<String>,
    pub primary_client: RwLock<Arc<Client>>,
    pub ssl_used: bool,
    pub sessions: RwLock<HashMap<String, Arc<ManagedSession>>>,
}

impl PgConnectionHandle {
    pub async fn get_client_for_db(&self, database: Option<&str>) -> AppResult<Arc<Client>> {
        let current_db = self.default_database.read().await.clone();
        let target_db = database.unwrap_or(&current_db);
        if target_db == current_db {
            let client = self.primary_client.read().await.clone();
            if !client.is_closed() {
                return Ok(client);
            }
            // Reconnect seamlessly if primary dropped
            let (new_client, _) = connect_pg_with_ssl(
                &self.profile,
                &self.effective_host,
                self.effective_port,
                target_db,
            )
            .await?;
            *self.primary_client.write().await = new_client.clone();
            return Ok(new_client);
        }
        // Check cached db session
        let key = format!("__db__:{}", target_db);
        if let Some(sess) = self.sessions.read().await.get(&key) {
            if !sess.client.is_closed() {
                return Ok(sess.client.clone());
            }
        }
        let (new_client, _) = connect_pg_with_ssl(
            &self.profile,
            &self.effective_host,
            self.effective_port,
            target_db,
        )
        .await?;
        let sess = Arc::new(ManagedSession {
            client: new_client.clone(),
            database: target_db.to_string(),
            exec_lock: Arc::new(Mutex::new(())),
        });
        self.sessions.write().await.insert(key, sess);
        Ok(new_client)
    }

    pub async fn get_or_open_session(
        &self,
        session_id: &str,
        database: Option<&str>,
    ) -> AppResult<Arc<ManagedSession>> {
        let current_db = self.default_database.read().await.clone();
        let target_db = database.unwrap_or(&current_db).to_string();

        if let Some(sess) = self.sessions.read().await.get(session_id) {
            if !sess.client.is_closed() && sess.database == target_db {
                return Ok(sess.clone());
            }
        }

        let (new_client, _) = connect_pg_with_ssl(
            &self.profile,
            &self.effective_host,
            self.effective_port,
            &target_db,
        )
        .await?;
        let sess = Arc::new(ManagedSession {
            client: new_client,
            database: target_db,
            exec_lock: Arc::new(Mutex::new(())),
        });
        self.sessions
            .write()
            .await
            .insert(session_id.to_string(), sess.clone());
        Ok(sess)
    }

    pub async fn close_session(&self, session_id: &str) {
        self.sessions.write().await.remove(session_id);
    }

    pub async fn shutdown(&self) {
        self.sessions.write().await.clear();
        if let Some(ref tunnel) = self.ssh_tunnel {
            tunnel.shutdown().await;
        }
    }
}

pub struct PgConnectionManager {
    connections: RwLock<HashMap<String, Arc<PgConnectionHandle>>>,
    cancel_tokens: RwLock<HashMap<String, CancelToken>>,
}

impl Default for PgConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PgConnectionManager {
    pub fn new() -> Self {
        init_tls_provider();
        Self {
            connections: RwLock::new(HashMap::new()),
            cancel_tokens: RwLock::new(HashMap::new()),
        }
    }

    pub async fn test_connection(&self, profile: &ConnectionProfile) -> AppResult<TestConnectionResult> {
        let t0 = Instant::now();
        let tunnel = if profile.ssh_enabled {
            Some(open_ssh_tunnel(profile).await?)
        } else {
            None
        };
        let (host, port) = if let Some(ref t) = tunnel {
            ("127.0.0.1", t.local_port())
        } else {
            (profile.host.trim(), profile.port)
        };

        let result = connect_pg_with_ssl(profile, host, port, &profile.database).await;
        let (client, ssl_used) = match result {
            Ok(pair) => pair,
            Err(e) => {
                if let Some(t) = tunnel {
                    t.shutdown().await;
                }
                return Err(e);
            }
        };

        let row = client
            .query_one(
                "SELECT version(), current_database(), current_user",
                &[],
            )
            .await;
        let ssh_used = tunnel.is_some();
        if let Some(t) = tunnel {
            t.shutdown().await;
        }

        let r = row?;
        Ok(TestConnectionResult {
            ok: true,
            driver: profile.driver.clone(),
            server_version: r.get(0),
            latency_ms: t0.elapsed().as_millis() as u64,
            ssl_used,
            ssh_used,
            database: r.get(1),
            current_user: r.get(2),
        })
    }

    pub async fn connect(&self, profile: ConnectionProfile) -> AppResult<ActiveConnectionInfo> {
        // Clean up any existing connection with same id
        self.disconnect(&profile.id).await;

        let t0 = Instant::now();
        let ssh_tunnel = if profile.ssh_enabled {
            Some(open_ssh_tunnel(&profile).await?)
        } else {
            None
        };
        let (host, port) = if let Some(ref t) = ssh_tunnel {
            ("127.0.0.1".to_string(), t.local_port())
        } else {
            (profile.host.trim().to_string(), profile.port)
        };

        let (client, ssl_used) = match connect_pg_with_ssl(&profile, &host, port, &profile.database).await {
            Ok(pair) => pair,
            Err(e) => {
                if let Some(t) = ssh_tunnel {
                    t.shutdown().await;
                }
                return Err(e);
            }
        };

        let r = client
            .query_one("SELECT version(), current_database(), current_user", &[])
            .await?;
        let server_version: String = r.get(0);
        let db: String = r.get(1);
        let current_user: String = r.get(2);
        let ssh_used = ssh_tunnel.is_some();
        let read_only = profile.read_only;
        let profile_name = profile.name.clone();
        let conn_id = profile.id.clone();
        let handle_driver = profile.driver.clone();

        let handle = Arc::new(PgConnectionHandle {
            profile,
            ssh_tunnel,
            effective_host: host,
            effective_port: port,
            default_database: RwLock::new(db.clone()),
            primary_client: RwLock::new(client),
            ssl_used,
            sessions: RwLock::new(HashMap::new()),
        });

        self.connections.write().await.insert(conn_id.clone(), handle);

        Ok(ActiveConnectionInfo {
            connection_id: conn_id,
            profile_name,
            driver: handle_driver.clone(),
            database: db,
            server_version,
            current_user,
            ssl_used,
            ssh_used,
            read_only,
            latency_ms: t0.elapsed().as_millis() as u64,
        })
    }

    pub async fn disconnect(&self, connection_id: &str) {
        if let Some(handle) = self.connections.write().await.remove(connection_id) {
            handle.shutdown().await;
        }
    }

    pub async fn get(&self, connection_id: &str) -> AppResult<Arc<PgConnectionHandle>> {
        self.connections
            .read()
            .await
            .get(connection_id)
            .cloned()
            .ok_or_else(|| AppError::NotConnected(connection_id.into()))
    }

    pub async fn register_cancel_token(&self, query_id: String, token: CancelToken) {
        self.cancel_tokens.write().await.insert(query_id, token);
    }

    pub async fn unregister_cancel_token(&self, query_id: &str) {
        self.cancel_tokens.write().await.remove(query_id);
    }

    pub async fn cancel_query(&self, query_id: &str) -> AppResult<bool> {
        let token = self.cancel_tokens.read().await.get(query_id).cloned();
        if let Some(tok) = token {
            let tls = build_tls_connector(true);
            match tok.cancel_query(tls).await {
                Ok(_) => Ok(true),
                Err(_) => {
                    let _ = tok.cancel_query(NoTls).await;
                    Ok(true)
                }
            }
        } else {
            Ok(false)
        }
    }
}

/// Helper for `dbvis-cli` to connect directly from a PostgreSQL connection URL.
pub async fn connect_from_url(url_str: &str) -> AppResult<(Arc<Client>, String)> {
    init_tls_provider();
    let parsed = url::Url::parse(url_str)
        .map_err(|e| AppError::Message(format!("Invalid PostgreSQL URL: {}", e)))?;
    let host = parsed.host_str().unwrap_or("127.0.0.1").to_string();
    let port = parsed.port().unwrap_or(5432);
    let database = parsed.path().trim_start_matches('/');
    let database = if database.is_empty() { "postgres" } else { database }.to_string();
    let username = if parsed.username().is_empty() {
        whoami_fallback()
    } else {
        parsed.username().to_string()
    };
    let password = parsed.password().unwrap_or("").to_string();
    let ssl_param = parsed
        .query_pairs()
        .find(|(k, _)| k == "sslmode")
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| "prefer".into());
    let ssl_mode = match ssl_param.as_str() {
        "disable" => SslMode::Disable,
        "require" => SslMode::Require,
        "verify-ca" => SslMode::VerifyCa,
        "verify-full" => SslMode::VerifyFull,
        _ => SslMode::Prefer,
    };

    let profile = ConnectionProfile {
        id: "cli".into(),
        name: "CLI".into(),
        driver: "postgresql".into(),
        folder: "".into(),
        color: "#3b82f6".into(),
        env_tag: "".into(),
        host: host.clone(),
        port,
        database: database.clone(),
        file_path: "".into(),
        jdbc_url: "".into(),
        jdbc_driver_class: "".into(),
        jdbc_jar_path: "".into(),
        username,
        password,
        ssl_mode,
        ssl_accept_invalid_certs: true,
        ssh_enabled: false,
        ssh_host: "".into(),
        ssh_port: 22,
        ssh_user: "".into(),
        ssh_auth_type: crate::models::SshAuthType::Password,
        ssh_password: "".into(),
        ssh_private_key_path: "".into(),
        ssh_passphrase: "".into(),
        connect_timeout_secs: 15,
        read_only: false,
    };

    let (client, _) = connect_pg_with_ssl(&profile, &host, port, &database).await?;
    Ok((client, database))
}

fn whoami_fallback() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "postgres".into())
}
