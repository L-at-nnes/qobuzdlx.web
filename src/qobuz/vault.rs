//! The password kept to sign in again when Qobuz ends the session.
//!
//! It is enciphered (ChaCha20-Poly1305) before it reaches the disk, so that it is never readable in
//! a backup, a screenshot of a file listing or a folder copied around. The key is drawn once and
//! kept in a file of its own that only its owner can read, apart from the enciphered password; or
//! it comes from the operator (`SECRET_KEY`), in which case it is nowhere on the disk at all and a
//! copy of the configuration folder is useless without it.

use std::io;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::storage::{Access, JsonFile};

const LOGIN_FILE: &str = "login.json";
const KEY_FILE: &str = "vault-key.json";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
/// Ties an enciphered login to this use: it cannot be passed off as something else.
const CONTEXT: &[u8] = b"qobuzdlx-login-v1";

/// What it takes to sign in.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub email: String,
    pub password: String,
}

/// Debug output hides the password so it cannot end up in a log by accident.
impl std::fmt::Debug for Login {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Login")
            .field("email", &self.email)
            .field("password", &"<hidden>")
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    nonce: String,
    data: String,
}

#[derive(Serialize, Deserialize)]
struct StoredKey {
    key: String,
}

/// Where the login is kept, and the key that opens it.
#[derive(Debug)]
pub(super) struct Vault {
    file: JsonFile,
    key_file: JsonFile,
    /// The key the operator gave, if they did.
    secret: Option<[u8; KEY_LEN]>,
}

impl Vault {
    /// A vault in `config_dir`, with a key of its own kept beside it.
    pub(super) fn new(config_dir: &Path) -> Self {
        Self {
            file: JsonFile::new(config_dir.join(LOGIN_FILE), Access::OwnerOnly),
            key_file: JsonFile::new(config_dir.join(KEY_FILE), Access::OwnerOnly),
            secret: None,
        }
    }

    /// The same vault, opened with the key the operator gave instead.
    pub(super) fn with_secret(mut self, secret: &str) -> Self {
        let mut hash = Sha256::new();
        hash.update(CONTEXT);
        hash.update(secret.as_bytes());
        self.secret = Some(hash.finalize().into());
        self
    }

    /// The key, drawn and saved the first time when `create` is set.
    fn key(&self, create: bool) -> Option<[u8; KEY_LEN]> {
        if let Some(secret) = self.secret {
            return Some(secret);
        }
        if let Some(stored) = self.key_file.load::<StoredKey>()
            && let Ok(bytes) = URL_SAFE_NO_PAD.decode(&stored.key)
            && let Ok(key) = <[u8; KEY_LEN]>::try_from(bytes)
        {
            return Some(key);
        }
        if !create {
            return None;
        }
        let key: [u8; KEY_LEN] = rand::rng().random();
        let stored = StoredKey {
            key: URL_SAFE_NO_PAD.encode(key),
        };
        match self.key_file.save(&stored) {
            Ok(()) => Some(key),
            Err(error) => {
                tracing::warn!(%error, "the key of the saved password could not be written");
                None
            }
        }
    }

    /// Enciphers the login and writes it.
    pub(super) fn save(&self, login: &Login) -> io::Result<()> {
        let key = self
            .key(true)
            .ok_or_else(|| io::Error::other("no key to keep the password with"))?;
        let nonce: [u8; NONCE_LEN] = rand::rng().random();
        let plain = serde_json::to_vec(login).map_err(io::Error::from)?;
        let data = ChaCha20Poly1305::new(Key::from_slice(&key))
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: CONTEXT,
                },
            )
            .map_err(|_| io::Error::other("the password could not be enciphered"))?;
        self.file.save(&Sealed {
            nonce: URL_SAFE_NO_PAD.encode(nonce),
            data: URL_SAFE_NO_PAD.encode(data),
        })
    }

    /// The saved login, if there is one that this key opens.
    pub(super) fn load(&self) -> Option<Login> {
        let sealed = self.file.load::<Sealed>()?;
        let key = self.key(false)?;
        let nonce = URL_SAFE_NO_PAD.decode(&sealed.nonce).ok()?;
        let data = URL_SAFE_NO_PAD.decode(&sealed.data).ok()?;
        if nonce.len() != NONCE_LEN {
            return None;
        }
        let plain = ChaCha20Poly1305::new(Key::from_slice(&key))
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &data,
                    aad: CONTEXT,
                },
            )
            .inspect_err(|_| {
                tracing::warn!("the saved password cannot be opened with this key: it is ignored");
            })
            .ok()?;
        serde_json::from_slice(&plain).ok()
    }

    /// Deletes the login, and the backups that hold it.
    pub(super) fn forget(&self) {
        let path = self.file.path();
        for name in [LOGIN_FILE.to_owned(), format!("{LOGIN_FILE}.bak")] {
            if let Err(error) = std::fs::remove_file(path.with_file_name(name))
                && error.kind() != io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "the saved password could not be removed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn login() -> Login {
        Login {
            email: "ada@example.com".into(),
            password: "correct horse battery staple".into(),
        }
    }

    #[test]
    fn a_saved_login_is_read_back() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path());

        vault.save(&login()).unwrap();

        assert_eq!(vault.load(), Some(login()));
    }

    #[test]
    fn the_password_is_not_readable_on_the_disk() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path());

        vault.save(&login()).unwrap();

        for entry in std::fs::read_dir(directory.path()).unwrap().flatten() {
            let content = std::fs::read(entry.path()).unwrap();
            let text = String::from_utf8_lossy(&content);
            assert!(!text.contains("correct horse"), "{:?}", entry.path());
            assert!(!text.contains("ada@example.com"), "{:?}", entry.path());
        }
    }

    #[test]
    fn two_saves_of_the_same_login_do_not_look_alike() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path());

        vault.save(&login()).unwrap();
        let first = std::fs::read(directory.path().join(LOGIN_FILE)).unwrap();
        vault.save(&login()).unwrap();
        let second = std::fs::read(directory.path().join(LOGIN_FILE)).unwrap();

        assert_ne!(first, second);
    }

    #[test]
    fn the_key_of_the_operator_keeps_the_disk_free_of_any_key() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path()).with_secret("from the environment");

        vault.save(&login()).unwrap();

        assert!(!directory.path().join(KEY_FILE).exists());
        assert_eq!(vault.load(), Some(login()));
        let other = Vault::new(directory.path()).with_secret("another one");
        assert_eq!(other.load(), None, "a wrong key opens nothing");
        let none = Vault::new(directory.path());
        assert_eq!(none.load(), None, "neither does a missing one");
    }

    #[test]
    fn a_file_that_was_tampered_with_is_ignored() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path());
        vault.save(&login()).unwrap();
        let path = directory.path().join(LOGIN_FILE);
        let mut sealed: Sealed = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut data = URL_SAFE_NO_PAD.decode(&sealed.data).unwrap();
        data[0] ^= 1;
        sealed.data = URL_SAFE_NO_PAD.encode(data);
        std::fs::write(&path, serde_json::to_vec(&sealed).unwrap()).unwrap();

        assert_eq!(vault.load(), None);
    }

    #[test]
    fn forgetting_removes_the_login_and_its_backup() {
        let directory = TempDir::new().unwrap();
        let vault = Vault::new(directory.path());
        vault.save(&login()).unwrap();
        vault.save(&login()).unwrap();
        assert!(directory.path().join("login.json.bak").exists());

        vault.forget();

        assert!(!directory.path().join(LOGIN_FILE).exists());
        assert!(!directory.path().join("login.json.bak").exists());
        assert_eq!(vault.load(), None);
    }

    #[test]
    fn nothing_saved_yields_nothing() {
        let directory = TempDir::new().unwrap();

        assert_eq!(Vault::new(directory.path()).load(), None);
    }

    #[test]
    fn the_password_stays_out_of_debug_output() {
        assert!(!format!("{:?}", login()).contains("correct horse"));
    }
}
