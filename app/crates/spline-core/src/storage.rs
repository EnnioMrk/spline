//! Persistent stores: a key-value JSON store for platform storage and a
//! keyring-style secure storage abstraction with a file fallback.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;

/// Keyring-style secret storage interface.
/// A future OS keyring backend (macOS Keychain, Windows Credential Manager,
/// Linux Secret Service) implements this same trait.
pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// In-memory store for tests and headless runs.
#[derive(Default)]
pub struct MemorySecretStore {
    data: Mutex<BTreeMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        map.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        Ok(map.get(key).cloned())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let mut map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        map.remove(key);
        Ok(())
    }
}

/// File-backed fallback store. The file is created with mode 0600 on Unix.
/// This is not an OS keyring. It keeps the interface ready for one.
pub struct FileSecretStore {
    path: PathBuf,
    data: Mutex<BTreeMap<String, String>>,
}

impl FileSecretStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = if path.exists() {
            let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            path: path.to_path_buf(),
            data: Mutex::new(data),
        })
    }

    fn persist(&self, data: &BTreeMap<String, String>) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string(data).map_err(|e| e.to_string())?;
        let mut opts = fs::OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&self.path).map_err(|e| e.to_string())?;
        f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        Ok(())
    }
}

impl SecretStore for FileSecretStore {
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        map.insert(key.to_string(), value.to_string());
        self.persist(&map)
    }

    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        Ok(map.get(key).cloned())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let mut map = self.data.lock().map_err(|_| "secure store lock poisoned")?;
        map.remove(key);
        self.persist(&map)
    }
}

/// JSON key-value store for `platform_get_storage` / `platform_set_storage`.
pub struct KvStore {
    path: PathBuf,
    data: Mutex<BTreeMap<String, Value>>,
}

impl KvStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = if path.exists() {
            let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            path: path.to_path_buf(),
            data: Mutex::new(data),
        })
    }

    pub fn get_or(&self, key: &str, fallback: Value) -> Result<Value, String> {
        let map = self.data.lock().map_err(|_| "kv store lock poisoned")?;
        Ok(map.get(key).cloned().unwrap_or(fallback))
    }

    pub fn set(&self, key: &str, value: Value) -> Result<(), String> {
        let mut map = self.data.lock().map_err(|_| "kv store lock poisoned")?;
        map.insert(key.to_string(), value);
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string(&*map).map_err(|e| e.to_string())?;
        fs::write(&self.path, json).map_err(|e| e.to_string())?;
        Ok(())
    }
}
