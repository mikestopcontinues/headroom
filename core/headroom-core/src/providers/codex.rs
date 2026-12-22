#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fs_err as fs;
use serde_json::Value;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::providers::{CapturedMetadata, ProviderAdapter};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, copy_file_atomic, remove_path_if_exists,
    vault_keychain_service,
};

pub const CODEX_DAEMON_PATTERN: &str = ".codex/packages/app-server-daemon/";

const CODEX_DESKTOP_FILES: [&str; 6] = [
    "Cookies",
    "Cookies-journal",
    "Preferences",
    "Partitions/codex-browser-app/Cookies",
    "Partitions/codex-browser-app/Cookies-journal",
    "Partitions/codex-browser-app/Preferences",
];

pub struct CodexAdapter;

pub fn codex_auth_path(paths: &StorePaths) -> PathBuf {
    paths.home_dir.join(".codex").join("auth.json")
}

pub fn codex_desktop_support_dir(paths: &StorePaths) -> PathBuf {
    paths
        .home_dir
        .join("Library")
        .join("Application Support")
        .join("Codex")
}

pub fn extract_codex_metadata(auth_json: &str) -> CapturedMetadata {
    let mut meta = CapturedMetadata::default();
    let Ok(val) = serde_json::from_str::<Value>(auth_json) else {
        return meta;
    };
    let tokens = val.get("tokens");
    meta.external_account_id = tokens
        .and_then(|t| t.get("account_id"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    if let Some(id_token) = tokens
        .and_then(|t| t.get("id_token"))
        .and_then(Value::as_str)
        && let Some(claims) = decode_jwt_payload(id_token)
    {
        meta.email = claims
            .get("email")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        meta.plan_name = claims
            .get("https://api.openai.com/auth")
            .and_then(|auth| auth.get("chatgpt_plan_type"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
    }

    meta.suggested_label = meta
        .email
        .clone()
        .or_else(|| meta.external_account_id.clone());
    meta
}

fn decode_jwt_payload(jwt: &str) -> Option<Value> {
    let payload_b64 = jwt.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn copy_codex_desktop_files(src_root: &Path, dst_root: &Path) -> CoreResult<bool> {
    let mut copied = false;
    for rel in CODEX_DESKTOP_FILES {
        let src = src_root.join(rel);
        if src.is_file() {
            copy_file_atomic(&src, &dst_root.join(rel))?;
            copied = true;
        }
    }
    Ok(copied)
}

impl ProviderAdapter for CodexAdapter {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn capture_current(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata> {
        let slot_dir = paths.slot_vault_dir(Provider::Codex, slot_id);
        fs::create_dir_all(&slot_dir)?;

        let auth_path = codex_auth_path(paths);
        let mut meta = CapturedMetadata::default();
        let mut captured_any = false;

        if auth_path.exists() {
            let raw = fs::read_to_string(&auth_path)?;
            meta = extract_codex_metadata(&raw);
            let vault_service = vault_keychain_service(Provider::Codex, slot_id);
            keychain.set_generic(&vault_service, "auth_json", &raw)?;
            captured_any = true;
        }

        if copy_codex_desktop_files(&codex_desktop_support_dir(paths), &slot_dir.join("desktop"))? {
            captured_any = true;
        }

        if !captured_any {
            return Err(CoreError::NoActiveSession {
                provider: Provider::Codex.display_name().to_owned(),
                detail: "no ~/.codex/auth.json or Codex desktop session found".to_owned(),
            });
        }

        Ok(meta)
    }

    fn restore_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let vault_service = vault_keychain_service(Provider::Codex, slot_id);
        let auth_path = codex_auth_path(paths);
        if let Some(secret) = keychain.get_generic(&vault_service, "auth_json")? {
            atomic_write_bytes(&auth_path, secret.as_bytes(), 0o600)?;
        } else {
            remove_path_if_exists(&auth_path)?;
        }

        let saved_desktop = paths
            .slot_vault_dir(Provider::Codex, slot_id)
            .join("desktop");
        let live_desktop = codex_desktop_support_dir(paths);
        if saved_desktop.exists() || live_desktop.exists() {
            for rel in CODEX_DESKTOP_FILES {
                let src = saved_desktop.join(rel);
                let dst = live_desktop.join(rel);
                if src.is_file() {
                    copy_file_atomic(&src, &dst)?;
                } else {
                    remove_path_if_exists(&dst)?;
                }
            }
        }
        Ok(())
    }

    fn clear_live_session(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
    ) -> CoreResult<()> {
        remove_path_if_exists(&codex_auth_path(paths))?;
        let live_desktop = codex_desktop_support_dir(paths);
        if live_desktop.exists() {
            for rel in CODEX_DESKTOP_FILES {
                remove_path_if_exists(&live_desktop.join(rel))?;
            }
        }
        Ok(())
    }

    fn delete_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let vault_service = vault_keychain_service(Provider::Codex, slot_id);
        keychain.delete_generic(&vault_service, "auth_json")?;
        remove_path_if_exists(&paths.slot_vault_dir(Provider::Codex, slot_id))?;
        Ok(())
    }

    fn cli_login_command(&self) -> Vec<&'static str> {
        vec!["codex", "login"]
    }
}
