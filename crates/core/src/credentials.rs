use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Default OS keychain service identifier for Rapier Desk.
pub const KEYCHAIN_SERVICE: &str = "com.rapierlab.rapier-desk";

/// Build the per-broker keychain account key.
pub fn broker_credential_account(broker_id: &str) -> String {
    format!("broker:{}", broker_id.trim())
}

/// Login credentials persisted securely in the OS keychain (never in `config.toml`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCredentials {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub auth_code: String,
}

impl SavedCredentials {
    /// Returns `true` when all four fields are empty or whitespace-only.
    pub fn is_empty(&self) -> bool {
        self.user_id.trim().is_empty()
            && self.password.trim().is_empty()
            && self.app_id.trim().is_empty()
            && self.auth_code.trim().is_empty()
    }
}

impl fmt::Debug for SavedCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedCredentials")
            .field("user_id", &self.user_id)
            .field("password", &"[REDACTED]")
            .field("app_id", &self.app_id)
            .field("auth_code", &"[REDACTED]")
            .finish()
    }
}

/// Abstraction over OS-backed or in-memory credential storage.
pub trait CredentialStore: Send + Sync {
    fn load(&self, broker_id: &str) -> Result<Option<SavedCredentials>, CoreError>;
    fn save(&self, broker_id: &str, creds: &SavedCredentials) -> Result<(), CoreError>;
    fn delete(&self, broker_id: &str) -> Result<(), CoreError>;
}

/// OS keychain-backed credential store using `keyring` (macOS Keychain, Windows Credential
/// Manager, Linux Secret Service).
///
/// Stores all fields for a broker as a single JSON entry so macOS Keychain prompts at most once
/// per broker.
#[derive(Debug, Clone)]
pub struct KeyringCredentialStore {
    service: String,
}

impl Default for KeyringCredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyringCredentialStore {
    pub fn new() -> Self {
        Self {
            service: KEYCHAIN_SERVICE.to_owned(),
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, broker_id: &str) -> Result<keyring::Entry, CoreError> {
        let account = broker_credential_account(broker_id);
        keyring::Entry::new(&self.service, &account)
            .map_err(|e| CoreError::CredentialStore(e.to_string()))
    }
}

impl CredentialStore for KeyringCredentialStore {
    fn load(&self, broker_id: &str) -> Result<Option<SavedCredentials>, CoreError> {
        if broker_id.trim().is_empty() {
            return Ok(None);
        }
        let entry = self.entry(broker_id)?;
        match entry.get_password() {
            Ok(raw) => {
                let creds: SavedCredentials = serde_json::from_str(&raw).map_err(|e| {
                    CoreError::CredentialStore(format!("corrupt keychain entry: {e}"))
                })?;
                Ok(Some(creds))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(CoreError::CredentialStore(err.to_string())),
        }
    }

    fn save(&self, broker_id: &str, creds: &SavedCredentials) -> Result<(), CoreError> {
        if broker_id.trim().is_empty() {
            return Err(CoreError::CredentialStore(
                "broker_id must not be empty".to_owned(),
            ));
        }
        let payload = serde_json::to_string(creds).map_err(|e| {
            CoreError::CredentialStore(format!("serialize credentials failed: {e}"))
        })?;
        let entry = self.entry(broker_id)?;
        entry
            .set_password(&payload)
            .map_err(|e| CoreError::CredentialStore(e.to_string()))
    }

    fn delete(&self, broker_id: &str) -> Result<(), CoreError> {
        if broker_id.trim().is_empty() {
            return Ok(());
        }
        let entry = self.entry(broker_id)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(CoreError::CredentialStore(err.to_string())),
        }
    }
}

/// In-memory credential store intended strictly for unit tests.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<HashMap<String, SavedCredentials>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn load(&self, broker_id: &str) -> Result<Option<SavedCredentials>, CoreError> {
        let map = self
            .entries
            .lock()
            .map_err(|_| CoreError::CredentialStore("memory store mutex poisoned".to_owned()))?;
        Ok(map.get(&broker_credential_account(broker_id)).cloned())
    }

    fn save(&self, broker_id: &str, creds: &SavedCredentials) -> Result<(), CoreError> {
        if broker_id.trim().is_empty() {
            return Err(CoreError::CredentialStore(
                "broker_id must not be empty".to_owned(),
            ));
        }
        let mut map = self
            .entries
            .lock()
            .map_err(|_| CoreError::CredentialStore("memory store mutex poisoned".to_owned()))?;
        map.insert(broker_credential_account(broker_id), creds.clone());
        Ok(())
    }

    fn delete(&self, broker_id: &str) -> Result<(), CoreError> {
        let mut map = self
            .entries
            .lock()
            .map_err(|_| CoreError::CredentialStore("memory store mutex poisoned".to_owned()))?;
        map.remove(&broker_credential_account(broker_id));
        Ok(())
    }
}
