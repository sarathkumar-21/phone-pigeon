//! On-disk state. Identity keys and the storage key live in the OS keychain (macOS Keychain, Windows Credential
//! Manager, Linux Secret Service); when that is unavailable (headless Linux) they fall back to 0600 files.
//! The data file itself is sealed with ChaCha20-Poly1305, so message history never sits on disk in clear text.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use x25519_dalek::StaticSecret;

const SERVICE: &str = "dev.phonepigeon.desktop";

pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("PhonePigeon");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn write_private(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600); // private from the first byte, not only after a later chmod
    }
    let mut f = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?; // a file from an older version
    }
    f.write_all(data)
}

/// A secret kept in the OS keychain, or in a private file when there is no keychain. `valid` guards against a damaged value.
fn secret(account: &str, valid: impl Fn(&[u8]) -> bool, make: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    let entry = keyring::Entry::new(SERVICE, account).ok();
    // Only "there is no such item" may lead to a new keychain item. Any other error (locked, denied) means a key may well
    // exist: replacing it would lose every pairing and the saved data.
    let mut may_store = false;
    if let Some(e) = &entry {
        match e.get_secret() {
            Ok(v) if valid(&v) => return v,
            Ok(_) | Err(keyring::Error::NoEntry) => may_store = true,
            Err(err) => log::warn!("the system keychain is not available: {err}"),
        }
    }
    let file = data_dir().join(format!(".{account}.key"));
    if let Ok(v) = std::fs::read(&file) {
        if valid(&v) {
            return v;
        }
    }
    let fresh = make();
    let stored = may_store && entry.as_ref().map(|e| e.set_secret(&fresh).is_ok()).unwrap_or(false);
    if !stored {
        if let Err(e) = write_private(&file, &fresh) {
            log::error!("could not save {account}: {e}");
        }
    }
    fresh
}

/// A 32-byte secret. A value of the wrong length is replaced by a new random one, never by a fixed key.
fn secret32(account: &str) -> [u8; 32] {
    let raw = secret(account, |v| v.len() == 32, || {
        let mut b = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut b);
        b.to_vec()
    });
    raw.try_into().expect("checked to be 32 bytes")
}

pub fn identity() -> StaticSecret {
    StaticSecret::from(secret32("x25519-identity"))
}

pub fn device_id() -> String {
    let raw = secret("device-id", |v| !v.is_empty() && std::str::from_utf8(v).is_ok(), || uuid::Uuid::new_v4().to_string().into_bytes());
    String::from_utf8(raw).expect("checked to be UTF-8")
}

/// Forgets this computer's identity, so the next start makes a new one (and a new device id, which the key is bound to).
pub fn rotate_identity() {
    for account in ["x25519-identity", "device-id"] {
        if let Ok(e) = keyring::Entry::new(SERVICE, account) {
            let _ = e.delete_credential();
        }
        let _ = std::fs::remove_file(data_dir().join(format!(".{account}.key")));
    }
}

fn storage_key() -> [u8; 32] {
    secret32("store-key")
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PairedDevice {
    pub android_device_id: String,
    pub device_name: String,
    pub manufacturer: String,
    pub os_version: String,
    /// base64 X25519 public key.
    pub android_public_key: String,
    pub session_id: String,
    pub paired_at_ms: i64,
    #[serde(default)]
    pub out_seq: u64,
    #[serde(default)]
    pub in_seq: u64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct StoreData {
    pub devices: Vec<PairedDevice>,
    /// Opaque per-phone UI state (messages, contacts, calls…), sealed together with the rest.
    pub snapshots: HashMap<String, String>,
    #[serde(default)]
    pub settings: String,
    /// Last LAN port in use: tried first so a phone that remembers `host:port` keeps connecting after a restart.
    #[serde(default)]
    pub lan_port: u16,
}

pub struct Store {
    path: PathBuf,
    key: [u8; 32],
    pub data: StoreData,
}

impl Store {
    pub fn load() -> Store {
        let path = data_dir().join("store.bin");
        let key = storage_key();
        let raw = std::fs::read(&path).ok();
        let opened = raw.as_ref().and_then(|raw| {
            if raw.len() < 12 {
                return None;
            }
            let (nonce, ct) = raw.split_at(12);
            let pt = ChaCha20Poly1305::new(Key::from_slice(&key)).decrypt(Nonce::from_slice(nonce), ct).ok()?;
            serde_json::from_slice(&pt).ok()
        });
        if raw.is_some() && opened.is_none() {
            // Unreadable (key out of reach, corruption): keep a copy so the next save cannot destroy it.
            let backup = path.with_extension("bak");
            if !backup.exists() {
                let _ = std::fs::copy(&path, &backup);
            }
            log::error!("the local store could not be read; kept a copy at {}", backup.display());
        }
        let data = opened.unwrap_or_default();
        Store { path, key, data }
    }

    pub fn save(&self) {
        let Ok(pt) = serde_json::to_vec(&self.data) else { return };
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let Ok(ct) = ChaCha20Poly1305::new(Key::from_slice(&self.key)).encrypt(Nonce::from_slice(&nonce), pt.as_slice()) else { return };
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        let tmp = self.path.with_extension("tmp");
        // Atomic replace: a crash or a full disk never leaves a half-written store.
        match write_private(&tmp, &out) {
            Ok(()) => {
                let _ = std::fs::rename(&tmp, &self.path);
            }
            Err(e) => log::error!("could not save the local store: {e}"),
        }
    }
}
