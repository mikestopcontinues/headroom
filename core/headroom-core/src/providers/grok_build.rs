#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::PathBuf;

use fs_err as fs;
use serde_json::Value;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::providers::{CapturedMetadata, ProviderAdapter};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, remove_path_if_exists, vault_keychain_service,
};

pub struct GrokBuildAdapter;

pub fn grok_auth_path(paths: &StorePaths) -> PathBuf {
    paths.home_dir.join(".grok").join("auth.json")
}

pub fn extract_grok_metadata(auth_json: &str) -> CapturedMetadata {
    let mut meta = CapturedMetadata::default();
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(auth_json) else {
        return meta;
    };

    if let Some((key, entry)) = map.iter().next() {
        meta.external_account_id = Some(key.clone());
        meta.email = entry
            .get("email")
            .or_else(|| entry.get("user_email"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        meta.plan_name = entry
            .get("auth_mode")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        meta.suggested_label.clone_from(&meta.email);
    }
    meta
}

impl ProviderAdapter for GrokBuildAdapter {
    fn provider(&self) -> Provider {
        Provider::GrokBuild
    }

    fn capture_current(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata> {
        let auth_path = grok_auth_path(paths);
        if !auth_path.exists() {
            return Err(CoreError::NoActiveSession {
                provider: Provider::GrokBuild.display_name().to_owned(),
                detail: format!("{} does not exist", auth_path.display()),
            });
        }

        let raw = fs::read_to_string(&auth_path)?;
        let meta = extract_grok_metadata(&raw);
        let vault_service = vault_keychain_service(Provider::GrokBuild, slot_id);
        keychain.set_generic(&vault_service, "auth_json", &raw)?;

        Ok(meta)
    }

    fn restore_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let vault_service = vault_keychain_service(Provider::GrokBuild, slot_id);
        if let Some(secret) = keychain.get_generic(&vault_service, "auth_json")? {
            atomic_write_bytes(&grok_auth_path(paths), secret.as_bytes(), 0o600)?;
        }
        Ok(())
    }

    fn clear_live_session(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
    ) -> CoreResult<()> {
        remove_path_if_exists(&grok_auth_path(paths))?;
        Ok(())
    }

    fn delete_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let vault_service = vault_keychain_service(Provider::GrokBuild, slot_id);
        keychain.delete_generic(&vault_service, "auth_json")?;
        remove_path_if_exists(&paths.slot_vault_dir(Provider::GrokBuild, slot_id))?;
        Ok(())
    }

    fn cli_login_command(&self) -> Vec<&'static str> {
        vec!["grok", "login", "--oauth"]
    }
}
