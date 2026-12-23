//! Cookies are saved encrypted with the Windows account's key (DPAPI): another account or PC can't read them.
use std::path::{Path, PathBuf};

use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::Value;

use crate::Vault;

pub struct AccountVault {
    /// The data folder of ODM 1.x, which kept its own key there.
    old_key_file: PathBuf,
}

impl AccountVault {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            old_key_file: data_dir.join("Local State"),
        }
    }

    /// ODM 1.x (Electron) encrypted with a key of its own, itself encrypted with the account's key.
    fn open_v1(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let file: Value = serde_json::from_slice(&std::fs::read(&self.old_key_file).ok()?).ok()?;
        let key = BASE64_STANDARD
            .decode(file["os_crypt"]["encrypted_key"].as_str()?)
            .ok()?;
        let key = unprotect(key.strip_prefix(b"DPAPI")?)?;
        let (nonce, text) = sealed.split_at_checked(12)?;
        let nonce: [u8; 12] = nonce.try_into().ok()?;
        Aes256Gcm::new_from_slice(&key)
            .ok()?
            .decrypt(&Nonce::from(nonce), text)
            .ok()
    }
}

impl Vault for AccountVault {
    fn seal(&self, text: &str) -> Option<String> {
        Some(BASE64_STANDARD.encode(protect(text.as_bytes())?))
    }

    fn open(&self, sealed: &str) -> Option<String> {
        let sealed = BASE64_STANDARD.decode(sealed).ok()?;
        let text = match sealed.strip_prefix(b"v10") {
            Some(v1) => self.open_v1(v1)?,
            None => unprotect(&sealed)?,
        };
        String::from_utf8(text).ok()
    }
}

#[cfg(windows)]
use win::{protect, unprotect};

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into().ok()?,
            pbData: data.as_ptr().cast_mut(),
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` points to `data`, which outlives the call; Windows allocates `out`, which is copied and
        // then freed as the documentation asks.
        unsafe {
            let flags = CRYPTPROTECT_UI_FORBIDDEN;
            if protect {
                CryptProtectData(&input, None, None, None, None, flags, &mut out).ok()?;
            } else {
                CryptUnprotectData(&input, None, None, None, None, flags, &mut out).ok()?;
            }
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(out.pbData.cast::<c_void>())));
            Some(bytes)
        }
    }

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        crypt(data, true)
    }
    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        crypt(data, false)
    }
}

/// Other systems are only used for development: nothing secret is saved there.
#[cfg(not(windows))]
fn protect(_: &[u8]) -> Option<Vec<u8>> {
    None
}
#[cfg(not(windows))]
fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn opens_its_own_cookies_and_those_of_odm_1() {
        let dir = std::env::temp_dir().join(format!("odm-vault-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vault = AccountVault::new(&dir);
        let sealed = vault.seal("sid=كعكة").unwrap();
        assert_eq!(vault.open(&sealed).unwrap(), "sid=كعكة");

        // what Electron's safeStorage writes
        let key = [7u8; 32];
        let v1 = Aes256Gcm::new_from_slice(&key)
            .unwrap()
            .encrypt(&Nonce::from([9u8; 12]), b"sid=old".as_slice())
            .unwrap();
        let v1 = BASE64_STANDARD.encode([b"v10".as_slice(), &[9u8; 12], &v1].concat());
        assert_eq!(vault.open(&v1), None, "no key file");
        let key = [b"DPAPI".as_slice(), &protect(&key).unwrap()].concat();
        let state =
            serde_json::json!({ "os_crypt": { "encrypted_key": BASE64_STANDARD.encode(key) } });
        std::fs::write(dir.join("Local State"), state.to_string()).unwrap();
        assert_eq!(vault.open(&v1).unwrap(), "sid=old");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
