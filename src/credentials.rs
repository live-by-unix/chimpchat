//! Credential resolution: environment variables, then the OS credential
//! store (Keychain / Credential Manager / Secret Service), with an
//! explicit-consent file fallback.

use crate::errors::{ChimpError, Result};
use std::path::PathBuf;

const KEYRING_SERVICE: &str = "chimpchat";

/// A reference to a credential. Can be:
/// - `env:VAR_NAME` — read from the process environment.
/// - any other string — a keyring entry name; `env_vars` list is tried first.
pub fn resolve_credential(
    credential_ref: Option<&str>,
    env_vars: &[String],
) -> Result<Option<String>> {
    // 1. Explicit env: reference.
    if let Some(r) = credential_ref {
        if let Some(var) = r.strip_prefix("env:") {
            return Ok(std::env::var(var).ok().filter(|v| !v.is_empty()));
        }
    }
    // 2. Well-known env vars.
    for var in env_vars {
        if let Ok(v) = std::env::var(var) {
            if !v.is_empty() {
                return Ok(Some(v));
            }
        }
    }
    // 3. Credential store.
    if let Some(name) = credential_ref {
        if !name.starts_with("env:") {
            match keyring_get(name) {
                Ok(Some(v)) => return Ok(Some(v)),
                Ok(None) => {}
                Err(e) => {
                    tracing::debug!("keyring lookup failed for {name}: {e}")
                }
            }
        }
    }
    Ok(None)
}

/// Probe whether the OS credential store is usable (writes+deletes a
/// throwaway entry).
pub fn keyring_probe() -> bool {
    let name = "__chimpchat_probe__";
    match keyring_set(name, "probe") {
        Ok(()) => {
            let _ = keyring_delete(name);
            true
        }
        Err(_) => false,
    }
}

fn keyring_get(name: &str) -> Result<Option<String>> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, name)
        .map_err(|e| ChimpError::Credential(e.to_string()))?;
    match entry.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(ChimpError::Credential(e.to_string())),
    }
}

pub fn keyring_set(name: &str, secret: &str) -> Result<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, name)
        .map_err(|e| ChimpError::Credential(e.to_string()))?;
    entry
        .set_password(secret)
        .map_err(|e| ChimpError::Credential(e.to_string()))
}

pub fn keyring_delete(name: &str) -> Result<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, name)
        .map_err(|e| ChimpError::Credential(e.to_string()))?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(ChimpError::Credential(e.to_string())),
    }
}

/// Fallback credential file used ONLY with explicit user consent.
/// Stored at <config_dir>/credentials with 0600 permissions.
pub fn fallback_credential_path() -> PathBuf {
    crate::config::config_dir().join("credentials")
}

pub fn fallback_get(name: &str) -> Result<Option<String>> {
    let path = fallback_credential_path();
    if !path.exists() {
        return Ok(None);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(&path)
            .map_err(|e| ChimpError::Fs(format!("cannot stat credentials file: {e}")))?;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(ChimpError::Credential(
                "credentials fallback file has insecure permissions; fix with chmod 600".into(),
            ));
        }
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| ChimpError::Fs(format!("cannot read credentials file: {e}")))?;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == name {
                return Ok(Some(v.trim().to_string()));
            }
        }
    }
    Ok(None)
}

pub fn fallback_set(name: &str, secret: &str) -> Result<()> {
    let path = fallback_credential_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ChimpError::Fs(e.to_string()))?;
    }
    let mut entries: Vec<(String, String)> = Vec::new();
    if path.exists() {
        let text = std::fs::read_to_string(&path).map_err(|e| ChimpError::Fs(e.to_string()))?;
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                entries.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    entries.retain(|(k, _)| k != name);
    entries.push((name.to_string(), secret.to_string()));
    let body = entries
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&path, format!("{body}\n")).map_err(|e| ChimpError::Fs(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| ChimpError::Fs(e.to_string()))?;
    }
    Ok(())
}

/// Store a credential, preferring the OS keyring and falling back to the
/// protected file only when the caller explicitly allows it.
pub fn store_credential(name: &str, secret: &str, allow_fallback: bool) -> Result<()> {
    match keyring_set(name, secret) {
        Ok(()) => Ok(()),
        Err(e) => {
            if allow_fallback {
                tracing::warn!(
                    "OS credential store unavailable ({e}); using protected file fallback"
                );
                fallback_set(name, secret)
            } else {
                Err(ChimpError::Credential(format!(
                    "OS credential store unavailable: {e}. Re-run with explicit consent to use the protected file fallback."
                )))
            }
        }
    }
}

/// Delete a credential from both stores.
pub fn delete_credential(name: &str) -> Result<()> {
    let _ = keyring_delete(name);
    // Also remove from fallback file if present.
    let path = fallback_credential_path();
    if path.exists() {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| !l.starts_with(&format!("{name}=")))
            .collect();
        let _ = std::fs::write(&path, kept.join("\n") + "\n");
    }
    Ok(())
}
