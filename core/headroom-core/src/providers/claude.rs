#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::{Path, PathBuf};

use fs_err as fs;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::providers::{CapturedMetadata, ProviderAdapter};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, copy_file_atomic, current_username,
    remove_path_if_exists, replace_dir_atomic,
};
use crate::vault::{read_slot_secret, write_slot_secret};

pub const CLAUDE_DESKTOP_LOGIN_KEYS: [&str; 5] = [
    "oauth:tokenCache",
    "oauth:tokenCacheV2",
    "lastKnownAccountUuid",
    "bootSidebarPlaceholder",
    "bootSideSessions",
];

pub const CLAUDE_DESKTOP_LOGIN_FILES: [&str; 3] =
    ["cowork-enabled-cli-ops.json", "Cookies", "Cookies-journal"];

pub struct ClaudeAdapter;

pub fn claude_keychain_service() -> String {
    let raw_dir = std::env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .or_else(|| std::env::var("CLAUDE_SECURESTORAGE_CONFIG_DIR").ok());
    claude_keychain_service_for_dir(raw_dir.as_deref())
}

pub fn claude_keychain_service_for_dir(config_dir: Option<&str>) -> String {
    let Some(dir) = config_dir.filter(|s| !s.is_empty()) else {
        return "Claude Code-credentials".to_owned();
    };
    let nfc: String = dir.nfc().collect();
    let digest = Sha256::digest(nfc.as_bytes());
    let suffix = hex::encode(digest);
    format!("Claude Code-credentials-{}", &suffix[..8])
}

pub fn claude_config_path(paths: &StorePaths) -> PathBuf {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir).join(".claude.json");
    }
    let primary = paths.home_dir.join(".claude.json");
    if primary.exists() {
        return primary;
    }
    let legacy = paths.home_dir.join(".claude").join(".config.json");
    if legacy.exists() {
        return legacy;
    }
    primary
}

pub fn claude_credentials_file_path(paths: &StorePaths) -> PathBuf {
    if let Ok(dir) = std::env::var("CLAUDE_SECURESTORAGE_CONFIG_DIR") {
        if dir.trim().is_empty() {
            return paths.home_dir.join(".claude").join(".credentials.json");
        }
        return PathBuf::from(dir).join(".credentials.json");
    }
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR")
        && !dir.trim().is_empty()
    {
        return PathBuf::from(dir).join(".credentials.json");
    }
    paths.home_dir.join(".claude").join(".credentials.json")
}

pub fn claude_desktop_support_dir(paths: &StorePaths) -> PathBuf {
    paths
        .home_dir
        .join("Library")
        .join("Application Support")
        .join("Claude")
}

fn read_json_object(path: &Path) -> CoreResult<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let bytes = fs::read(path)?;
    if bytes.is_empty() {
        return Ok(Map::new());
    }
    let val: Value = serde_json::from_slice(&bytes)?;
    match val {
        Value::Object(map) => Ok(map),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(CoreError::Serialization {
                message: format!("{} is not a JSON object", path.display()),
            })
        }
    }
}

fn capture_desktop_session(support_dir: &Path, dst_dir: &Path) -> CoreResult<Option<String>> {
    if !support_dir.exists() {
        return Ok(None);
    }
    fs::create_dir_all(dst_dir)?;

    let mut account_uuid = None;
    let cfg_path = support_dir.join("config.json");
    if cfg_path.exists() {
        let cfg = read_json_object(&cfg_path)?;
        let mut extracted = Map::new();
        for key in CLAUDE_DESKTOP_LOGIN_KEYS {
            if let Some(val) = cfg.get(key) {
                if key == "lastKnownAccountUuid" {
                    account_uuid = val.as_str().map(ToOwned::to_owned);
                }
                extracted.insert(key.to_owned(), val.clone());
            }
        }
        if !extracted.is_empty() {
            let bytes = serde_json::to_vec_pretty(&Value::Object(extracted))?;
            atomic_write_bytes(&dst_dir.join("config-keys.json"), &bytes, 0o600)?;
        }
    }

    for file in CLAUDE_DESKTOP_LOGIN_FILES {
        let src = support_dir.join(file);
        if src.exists() {
            copy_file_atomic(&src, &dst_dir.join(file))?;
        }
    }

    let idb = support_dir.join("IndexedDB");
    if idb.is_dir() {
        replace_dir_atomic(&idb, &dst_dir.join("IndexedDB"))?;
    }

    Ok(account_uuid)
}

fn restore_desktop_session(src_dir: &Path, support_dir: &Path) -> CoreResult<()> {
    if !support_dir.exists() && !src_dir.exists() {
        return Ok(());
    }
    fs::create_dir_all(support_dir)?;

    let live_cfg_path = support_dir.join("config.json");
    let cfg_keys_path = src_dir.join("config-keys.json");
    if cfg_keys_path.exists() {
        let saved_keys = read_json_object(&cfg_keys_path)?;
        let mut live_cfg = read_json_object(&live_cfg_path)?;
        for key in CLAUDE_DESKTOP_LOGIN_KEYS {
            live_cfg.remove(key);
            if let Some(val) = saved_keys.get(key) {
                live_cfg.insert(key.to_owned(), val.clone());
            }
        }
        let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
        atomic_write_bytes(&live_cfg_path, &bytes, 0o600)?;
    } else if live_cfg_path.exists() {
        let mut live_cfg = read_json_object(&live_cfg_path)?;
        for key in CLAUDE_DESKTOP_LOGIN_KEYS {
            live_cfg.remove(key);
        }
        let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
        atomic_write_bytes(&live_cfg_path, &bytes, 0o600)?;
    }

    for file in CLAUDE_DESKTOP_LOGIN_FILES {
        let saved = src_dir.join(file);
        let live = support_dir.join(file);
        if saved.exists() {
            copy_file_atomic(&saved, &live)?;
        } else {
            remove_path_if_exists(&live)?;
        }
    }

    let saved_idb = src_dir.join("IndexedDB");
    let live_idb = support_dir.join("IndexedDB");
    if saved_idb.is_dir() {
        replace_dir_atomic(&saved_idb, &live_idb)?;
    } else {
        remove_path_if_exists(&live_idb)?;
    }
    Ok(())
}

impl ProviderAdapter for ClaudeAdapter {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn capture_current(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata> {
        let slot_dir = paths.slot_vault_dir(Provider::Claude, slot_id);
        fs::create_dir_all(&slot_dir)?;

        let mut meta = CapturedMetadata::default();
        let mut captured_any = false;

        // 1. Capture CLI ~/.claude.json oauthAccount
        let cfg_path = claude_config_path(paths);
        if cfg_path.exists() {
            let cfg = read_json_object(&cfg_path)?;
            if let Some(oauth_account) = cfg.get("oauthAccount")
                && oauth_account.is_object()
            {
                let bytes = serde_json::to_vec_pretty(oauth_account)?;
                atomic_write_bytes(&slot_dir.join("oauth-account.json"), &bytes, 0o600)?;
                meta.email = oauth_account
                    .get("emailAddress")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                meta.external_account_id = oauth_account
                    .get("accountUuid")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                meta.plan_name = oauth_account
                    .get("billingType")
                    .or_else(|| oauth_account.get("organizationName"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                captured_any = true;
            }
        }

        // 2. Capture CLI Keychain credentials (or .credentials.json fallback) into encrypted vault
        let kc_service = claude_keychain_service();
        let kc_account = current_username();
        let live_creds = keychain.get_generic(&kc_service, &kc_account)?;
        if let Some(secret) = live_creds {
            write_slot_secret(
                paths,
                keychain,
                Provider::Claude,
                slot_id,
                "oauth_credentials",
                &secret,
            )?;
            captured_any = true;
        } else {
            let creds_file = claude_credentials_file_path(paths);
            if creds_file.exists() {
                let raw = fs::read_to_string(&creds_file)?;
                write_slot_secret(
                    paths,
                    keychain,
                    Provider::Claude,
                    slot_id,
                    "oauth_credentials",
                    &raw,
                )?;
                captured_any = true;
            }
        }

        // 3. Capture targeted Claude.app session files
        let desktop_uuid = capture_desktop_session(
            &claude_desktop_support_dir(paths),
            &slot_dir.join("desktop"),
        )?;
        if let Some(uuid) = desktop_uuid {
            if meta.external_account_id.is_none() {
                meta.external_account_id = Some(uuid);
            }
            captured_any = true;
        }

        if !captured_any {
            return Err(CoreError::NoActiveSession {
                provider: Provider::Claude.display_name().to_owned(),
                detail: "no Claude CLI credentials or Claude.app session found".to_owned(),
            });
        }

        meta.suggested_label.clone_from(&meta.email);
        Ok(meta)
    }

    fn restore_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let slot_dir = paths.slot_vault_dir(Provider::Claude, slot_id);

        // 1. Restore (or clear if absent) CLI Keychain credentials
        let kc_service = claude_keychain_service();
        let kc_account = current_username();
        let creds_file = claude_credentials_file_path(paths);
        if let Some(secret) = read_slot_secret(
            paths,
            keychain,
            Provider::Claude,
            slot_id,
            "oauth_credentials",
        )? {
            keychain.set_generic(&kc_service, &kc_account, &secret)?;
            if creds_file.exists() {
                atomic_write_bytes(&creds_file, secret.as_bytes(), 0o600)?;
            }
        } else {
            keychain.delete_generic(&kc_service, &kc_account)?;
            remove_path_if_exists(&creds_file)?;
        }

        // 2. Splice (or remove) oauthAccount in ~/.claude.json preserving all other keys
        let oauth_path = slot_dir.join("oauth-account.json");
        let cfg_path = claude_config_path(paths);
        if oauth_path.exists() {
            let oauth_val: Value = serde_json::from_slice(&fs::read(&oauth_path)?)?;
            let mut live_cfg = read_json_object(&cfg_path)?;
            live_cfg.insert("oauthAccount".to_owned(), oauth_val);
            let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
            atomic_write_bytes(&cfg_path, &bytes, 0o600)?;
        } else if cfg_path.exists() {
            let mut live_cfg = read_json_object(&cfg_path)?;
            live_cfg.remove("oauthAccount");
            let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
            atomic_write_bytes(&cfg_path, &bytes, 0o600)?;
        }

        // 3. Restore targeted Claude.app session files
        restore_desktop_session(
            &slot_dir.join("desktop"),
            &claude_desktop_support_dir(paths),
        )?;

        Ok(())
    }

    fn clear_live_session(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
    ) -> CoreResult<()> {
        let kc_service = claude_keychain_service();
        let kc_account = current_username();
        keychain.delete_generic(&kc_service, &kc_account)?;
        remove_path_if_exists(&claude_credentials_file_path(paths))?;

        let cfg_path = claude_config_path(paths);
        if cfg_path.exists() {
            let mut live_cfg = read_json_object(&cfg_path)?;
            live_cfg.remove("oauthAccount");
            let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
            atomic_write_bytes(&cfg_path, &bytes, 0o600)?;
        }

        let support_dir = claude_desktop_support_dir(paths);
        if support_dir.exists() {
            let live_cfg_path = support_dir.join("config.json");
            if live_cfg_path.exists() {
                let mut live_cfg = read_json_object(&live_cfg_path)?;
                for key in CLAUDE_DESKTOP_LOGIN_KEYS {
                    live_cfg.remove(key);
                }
                let bytes = serde_json::to_vec_pretty(&Value::Object(live_cfg))?;
                atomic_write_bytes(&live_cfg_path, &bytes, 0o600)?;
            }
            for file in CLAUDE_DESKTOP_LOGIN_FILES {
                remove_path_if_exists(&support_dir.join(file))?;
            }
            remove_path_if_exists(&support_dir.join("IndexedDB"))?;
        }
        Ok(())
    }

    fn delete_slot(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        remove_path_if_exists(&paths.slot_vault_dir(Provider::Claude, slot_id))?;
        Ok(())
    }

    fn cli_login_command(&self) -> Vec<&'static str> {
        vec!["claude", "auth", "login"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryKeychain;

    #[test]
    fn claude_keychain_service_matches_default_and_hashed_dir() {
        assert_eq!(
            claude_keychain_service_for_dir(None),
            "Claude Code-credentials"
        );
        let hashed = claude_keychain_service_for_dir(Some("/tmp/custom-claude"));
        assert!(hashed.starts_with("Claude Code-credentials-"));
        assert_eq!(hashed.len(), "Claude Code-credentials-".len() + 8);
    }

    #[test]
    fn claude_capture_and_restore_preserves_unrelated_config_keys() -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        paths.ensure_layout()?;
        let kc = MemoryKeychain::default();

        // Seed Account A
        let cfg_path = paths.home_dir.join(".claude.json");
        atomic_write_bytes(
            &cfg_path,
            br#"{"mcpServers":{"foo":{}},"oauthAccount":{"emailAddress":"a@example.com","accountUuid":"uuid-a"}}"#,
            0o600,
        )?;
        let desktop_dir = claude_desktop_support_dir(&paths);
        fs::create_dir_all(desktop_dir.join("IndexedDB"))?;
        atomic_write_bytes(
            &desktop_dir.join("config.json"),
            br#"{"theme":"dark","lastKnownAccountUuid":"uuid-a","oauth:tokenCache":{"v":1}}"#,
            0o600,
        )?;
        atomic_write_bytes(&desktop_dir.join("Cookies"), b"cookie-a", 0o600)?;
        kc.set_generic(
            "Claude Code-credentials",
            &current_username(),
            r#"{"claudeAiOauth":{"accessToken":"tok-a"}}"#,
        )?;

        let adapter = ClaudeAdapter;
        let meta_a = adapter.capture_current(&paths, &kc, "slot-a")?;
        assert_eq!(meta_a.email.as_deref(), Some("a@example.com"));

        // Mutate live state to Account B (and add a new MCP server that must survive restore!)
        atomic_write_bytes(
            &cfg_path,
            br#"{"mcpServers":{"foo":{},"bar":{}},"oauthAccount":{"emailAddress":"b@example.com","accountUuid":"uuid-b"}}"#,
            0o600,
        )?;
        atomic_write_bytes(
            &desktop_dir.join("config.json"),
            br#"{"theme":"light","lastKnownAccountUuid":"uuid-b","oauth:tokenCache":{"v":2}}"#,
            0o600,
        )?;
        atomic_write_bytes(&desktop_dir.join("Cookies"), b"cookie-b", 0o600)?;
        kc.set_generic(
            "Claude Code-credentials",
            &current_username(),
            r#"{"claudeAiOauth":{"accessToken":"tok-b"}}"#,
        )?;

        // Restore Account A
        adapter.restore_slot(&paths, &kc, "slot-a")?;

        let restored_cfg: Value = serde_json::from_slice(&fs::read(&cfg_path)?)?;
        assert_eq!(
            restored_cfg["oauthAccount"]["emailAddress"].as_str(),
            Some("a@example.com")
        );
        // Unrelated MCP config from Account B era must still be preserved!
        assert!(restored_cfg["mcpServers"]["bar"].is_object());

        let restored_desktop_cfg: Value =
            serde_json::from_slice(&fs::read(desktop_dir.join("config.json"))?)?;
        assert_eq!(restored_desktop_cfg["theme"].as_str(), Some("light"));
        assert_eq!(
            restored_desktop_cfg["lastKnownAccountUuid"].as_str(),
            Some("uuid-a")
        );
        assert_eq!(fs::read(desktop_dir.join("Cookies"))?, b"cookie-a");
        assert_eq!(
            kc.get_generic("Claude Code-credentials", &current_username())?
                .as_deref(),
            Some(r#"{"claudeAiOauth":{"accessToken":"tok-a"}}"#)
        );

        Ok(())
    }
}
