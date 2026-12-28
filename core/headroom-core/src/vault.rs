#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::PathBuf;
use std::sync::Mutex;

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, Nonce, RandomizedNonceKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use fs_err as fs;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::store::{
    KeychainStore, StorePaths, VAULT_MASTER_KEY_ACCOUNT, VAULT_MASTER_KEY_SERVICE,
    atomic_write_bytes, remove_path_if_exists,
};

const VAULT_MAGIC: &[u8; 4] = b"HRV1";
const MASTER_KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

static MASTER_KEY_INIT_LOCK: Mutex<()> = Mutex::new(());

pub fn slot_secret_path(
    paths: &StorePaths,
    provider: Provider,
    slot_id: &str,
    name: &str,
) -> PathBuf {
    paths
        .slot_vault_dir(provider, slot_id)
        .join(format!("{name}.enc"))
}

fn secret_aad(provider: Provider, slot_id: &str, name: &str) -> Vec<u8> {
    format!("headroom-vault-v1:{}:{slot_id}:{name}", provider.slug()).into_bytes()
}

fn decode_master_key(raw: &str) -> CoreResult<[u8; MASTER_KEY_LEN]> {
    let bytes = BASE64_STANDARD
        .decode(raw.trim())
        .map_err(|err| CoreError::Keychain {
            message: format!("Invalid vault master key encoding: {err}"),
        })?;
    bytes.try_into().map_err(|_| CoreError::Keychain {
        message: "Vault master key has unexpected length".to_owned(),
    })
}

fn load_master_key(keychain: &dyn KeychainStore) -> CoreResult<[u8; MASTER_KEY_LEN]> {
    let raw = keychain
        .get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?
        .ok_or_else(|| CoreError::Keychain {
            message: "Vault master key not found in Keychain".to_owned(),
        })?;
    decode_master_key(&raw)
}

fn load_or_create_master_key(keychain: &dyn KeychainStore) -> CoreResult<[u8; MASTER_KEY_LEN]> {
    if let Some(existing) =
        keychain.get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?
    {
        return decode_master_key(&existing);
    }

    let _guard = MASTER_KEY_INIT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) =
        keychain.get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?
    {
        return decode_master_key(&existing);
    }

    let mut key = [0_u8; MASTER_KEY_LEN];
    aws_lc_rs::rand::fill(&mut key).map_err(|_| CoreError::Keychain {
        message: "Failed to generate random vault master key".to_owned(),
    })?;
    let encoded = BASE64_STANDARD.encode(key);
    keychain.set_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT, &encoded)?;
    Ok(key)
}

fn seal_secret(key: &[u8; MASTER_KEY_LEN], aad: &[u8], plaintext: &str) -> CoreResult<Vec<u8>> {
    let sealing_key =
        RandomizedNonceKey::new(&AES_256_GCM_SIV, key).map_err(|_| CoreError::Keychain {
            message: "Failed to initialize vault AEAD key".to_owned(),
        })?;
    let mut ciphertext = plaintext.as_bytes().to_vec();
    let nonce = sealing_key
        .seal_in_place_append_tag(Aad::from(aad), &mut ciphertext)
        .map_err(|_| CoreError::Keychain {
            message: "Failed to encrypt vault secret".to_owned(),
        })?;

    let mut blob = Vec::with_capacity(VAULT_MAGIC.len() + NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(VAULT_MAGIC);
    blob.extend_from_slice(nonce.as_ref());
    blob.extend_from_slice(&ciphertext);
    Ok(blob)
}

fn open_secret(key: &[u8; MASTER_KEY_LEN], aad: &[u8], blob: &[u8]) -> CoreResult<String> {
    let header_len = VAULT_MAGIC.len() + NONCE_LEN;
    if blob.len() < header_len + TAG_LEN || &blob[..VAULT_MAGIC.len()] != VAULT_MAGIC {
        return Err(CoreError::Keychain {
            message: "Encrypted vault secret is truncated or has invalid header".to_owned(),
        });
    }
    let nonce =
        Nonce::try_assume_unique_for_key(&blob[VAULT_MAGIC.len()..header_len]).map_err(|_| {
            CoreError::Keychain {
                message: "Encrypted vault secret has invalid nonce".to_owned(),
            }
        })?;
    let opening_key =
        RandomizedNonceKey::new(&AES_256_GCM_SIV, key).map_err(|_| CoreError::Keychain {
            message: "Failed to initialize vault AEAD key".to_owned(),
        })?;
    let mut buf = blob[header_len..].to_vec();
    let plaintext = opening_key
        .open_in_place(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| CoreError::Keychain {
            message: "Failed to decrypt vault secret (key mismatch or tampered file)".to_owned(),
        })?;
    String::from_utf8(plaintext.to_vec()).map_err(|err| CoreError::Keychain {
        message: format!("Decrypted vault secret is not valid UTF-8: {err}"),
    })
}

/// Reads and decrypts a vaulted slot secret from `<data_dir>/vault/<provider>/<slot_id>/<name>.enc`.
pub fn read_slot_secret(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    provider: Provider,
    slot_id: &str,
    name: &str,
) -> CoreResult<Option<String>> {
    let path = slot_secret_path(paths, provider, slot_id, name);
    if !path.is_file() {
        return Ok(None);
    }
    let blob = fs::read(&path)?;
    let key = load_master_key(keychain)?;
    let aad = secret_aad(provider, slot_id, name);
    open_secret(&key, &aad, &blob).map(Some)
}

/// Encrypts and atomically writes a slot secret (`chmod 0600`), skipping disk writes when the
/// existing encrypted file already holds the exact same plaintext.
pub fn write_slot_secret(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    provider: Provider,
    slot_id: &str,
    name: &str,
    secret: &str,
) -> CoreResult<()> {
    let path = slot_secret_path(paths, provider, slot_id, name);
    let key = load_or_create_master_key(keychain)?;
    let aad = secret_aad(provider, slot_id, name);

    if path.is_file()
        && let Ok(existing_blob) = fs::read(&path)
        && let Ok(existing_plaintext) = open_secret(&key, &aad, &existing_blob)
        && existing_plaintext == secret
    {
        return Ok(());
    }

    let blob = seal_secret(&key, &aad, secret)?;
    atomic_write_bytes(&path, &blob, 0o600)
}

/// Deletes an individual encrypted slot secret file if present.
pub fn delete_slot_secret(
    paths: &StorePaths,
    provider: Provider,
    slot_id: &str,
    name: &str,
) -> CoreResult<()> {
    remove_path_if_exists(&slot_secret_path(paths, provider, slot_id, name))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::store::MemoryKeychain;

    #[test]
    fn vault_secret_roundtrips_with_single_master_key_and_rejects_tampering() -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        paths.ensure_layout()?;
        let kc = MemoryKeychain::default();

        // Missing secret returns None without creating a master key.
        assert_eq!(
            read_slot_secret(&paths, &kc, Provider::Claude, "slot-a", "oauth_credentials")?,
            None
        );

        write_slot_secret(
            &paths,
            &kc,
            Provider::Claude,
            "slot-a",
            "oauth_credentials",
            r#"{"accessToken":"secret-1"}"#,
        )?;
        let master_after_first =
            kc.get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?;
        assert!(master_after_first.is_some());

        // Writing a second slot reuses the exact same Keychain master key.
        write_slot_secret(
            &paths,
            &kc,
            Provider::Antigravity,
            "slot-b",
            "unified_credentials",
            r#"{"token":{"access_token":"secret-2"}}"#,
        )?;
        assert_eq!(
            kc.get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?,
            master_after_first
        );

        let path_a = slot_secret_path(&paths, Provider::Claude, "slot-a", "oauth_credentials");
        let mode = fs::metadata(&path_a)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let bytes_first = fs::read(&path_a)?;
        assert!(bytes_first.starts_with(VAULT_MAGIC));
        assert!(!String::from_utf8_lossy(&bytes_first).contains("secret-1"));

        assert_eq!(
            read_slot_secret(&paths, &kc, Provider::Claude, "slot-a", "oauth_credentials")?
                .as_deref(),
            Some(r#"{"accessToken":"secret-1"}"#)
        );

        // Unchanged write is a no-op (exact same ciphertext bytes kept on disk).
        write_slot_secret(
            &paths,
            &kc,
            Provider::Claude,
            "slot-a",
            "oauth_credentials",
            r#"{"accessToken":"secret-1"}"#,
        )?;
        assert_eq!(fs::read(&path_a)?, bytes_first);

        // Copying slot-a's ciphertext into slot-b must fail AAD authentication.
        let path_forged = slot_secret_path(&paths, Provider::Claude, "slot-b", "oauth_credentials");
        atomic_write_bytes(&path_forged, &bytes_first, 0o600)?;
        assert!(
            read_slot_secret(&paths, &kc, Provider::Claude, "slot-b", "oauth_credentials").is_err()
        );

        // Flipping a ciphertext byte must fail AEAD authentication.
        let mut tampered = bytes_first;
        if let Some(last) = tampered.last_mut() {
            *last ^= 0xff;
        }
        atomic_write_bytes(&path_a, &tampered, 0o600)?;
        assert!(
            read_slot_secret(&paths, &kc, Provider::Claude, "slot-a", "oauth_credentials").is_err()
        );

        // Reading an encrypted file when the master key is absent must fail without creating a key.
        let empty_kc = MemoryKeychain::default();
        assert!(
            read_slot_secret(
                &paths,
                &empty_kc,
                Provider::Antigravity,
                "slot-b",
                "unified_credentials"
            )
            .is_err()
        );
        assert_eq!(
            empty_kc.get_generic(VAULT_MASTER_KEY_SERVICE, VAULT_MASTER_KEY_ACCOUNT)?,
            None
        );

        Ok(())
    }
}
