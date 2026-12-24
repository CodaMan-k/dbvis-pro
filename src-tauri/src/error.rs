use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),

    #[error("Vault is locked. Please unlock with your master password.")]
    VaultLocked,

    #[error("Invalid master password.")]
    InvalidMasterPassword,

    #[error("Connection not found: {0}")]
    ConnectionNotFound(String),

    #[error("Not connected: {0}")]
    NotConnected(String),

    #[error("Read-only connection: write operations are disabled.")]
    ReadOnly,

    #[error("SSH tunnel error: {0}")]
    Ssh(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),

    #[error("Excel error: {0}")]
    Xlsx(#[from] rust_xlsxwriter::XlsxError),

    #[error("PostgreSQL error: {message}")]
    Postgres {
        message: String,
        code: Option<String>,
        detail: Option<String>,
        hint: Option<String>,
        position: Option<u32>,
        schema: Option<String>,
        table: Option<String>,
        constraint: Option<String>,
    },
}

impl From<tokio_postgres::Error> for AppError {
    fn from(err: tokio_postgres::Error) -> Self {
        if let Some(db) = err.as_db_error() {
            let pos = db.position().and_then(|p| match p {
                tokio_postgres::error::ErrorPosition::Original(n) => Some(*n),
                tokio_postgres::error::ErrorPosition::Internal { position, .. } => Some(*position),
            });
            Self::Postgres {
                message: db.message().to_string(),
                code: Some(db.code().code().to_string()),
                detail: db.detail().map(|s| s.to_string()),
                hint: db.hint().map(|s| s.to_string()),
                position: pos,
                schema: db.schema().map(|s| s.to_string()),
                table: db.table().map(|s| s.to_string()),
                constraint: db.constraint().map(|s| s.to_string()),
            }
        } else {
            Self::Message(err.to_string())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SerializedError {
    pub message: String,
    pub code: Option<String>,
    pub detail: Option<String>,
    pub hint: Option<String>,
    pub position: Option<u32>,
    pub schema: Option<String>,
    pub table: Option<String>,
    pub constraint: Option<String>,
}

impl AppError {
    pub fn to_serialized(&self) -> SerializedError {
        match self {
            AppError::Postgres {
                message,
                code,
                detail,
                hint,
                position,
                schema,
                table,
                constraint,
            } => SerializedError {
                message: message.clone(),
                code: code.clone(),
                detail: detail.clone(),
                hint: hint.clone(),
                position: *position,
                schema: schema.clone(),
                table: table.clone(),
                constraint: constraint.clone(),
            },
            AppError::VaultLocked => SerializedError {
                message: self.to_string(),
                code: Some("VAULT_LOCKED".into()),
                detail: None,
                hint: None,
                position: None,
                schema: None,
                table: None,
                constraint: None,
            },
            AppError::InvalidMasterPassword => SerializedError {
                message: self.to_string(),
                code: Some("INVALID_MASTER_PASSWORD".into()),
                detail: None,
                hint: None,
                position: None,
                schema: None,
                table: None,
                constraint: None,
            },
            other => SerializedError {
                message: other.to_string(),
                code: None,
                detail: None,
                hint: None,
                position: None,
                schema: None,
                table: None,
                constraint: None,
            },
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_serialized().serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
