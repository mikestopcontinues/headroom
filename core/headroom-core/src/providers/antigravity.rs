#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use fs_err as fs;
use serde_json::Value;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::process::resolve_cli_binary;
use crate::providers::{CapturedMetadata, ProviderAdapter};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, copy_file_atomic, remove_path_if_exists,
    replace_dir_atomic,
};
use crate::vault::{read_slot_secret, write_slot_secret};

pub const ANTIGRAVITY_KEYCHAIN_SERVICE: &str = "gemini";
pub const ANTIGRAVITY_KEYCHAIN_ACCOUNT: &str = "antigravity-unified";
pub const GO_KEYRING_BASE64_PREFIX: &str = "go-keyring-base64:";

const ANTIGRAVITY_LOGIN_FILES: [&str; 4] = [
    "Cookies",
    "Cookies-journal",
    "app_storage.json",
    "credential-user-scope",
];

const ANTIGRAVITY_LOGIN_DIRS: [&str; 2] = ["Local Storage", "Session Storage"];

pub struct AntigravityAdapter;

pub fn antigravity_support_dir(paths: &StorePaths) -> PathBuf {
    paths
        .home_dir
        .join("Library")
        .join("Application Support")
        .join("Antigravity")
}

pub fn antigravity_unified_session_path(paths: &StorePaths) -> PathBuf {
    paths
        .home_dir
        .join(".gemini")
        .join("antigravity-unified-session")
}

pub fn antigravity_isolated_token_path(home_dir: &Path) -> PathBuf {
    home_dir
        .join(".gemini")
        .join("antigravity-cli")
        .join("antigravity-oauth-token-unified")
}

pub fn decode_antigravity_keyring_payload(stored: &str) -> Option<(Vec<u8>, bool)> {
    let trimmed = stored.trim();
    if let Some(encoded) = trimmed.strip_prefix(GO_KEYRING_BASE64_PREFIX) {
        let bytes = BASE64_STANDARD.decode(encoded.trim()).ok()?;
        Some((bytes, true))
    } else if trimmed.starts_with('{') {
        Some((trimmed.as_bytes().to_vec(), false))
    } else {
        None
    }
}

pub fn encode_antigravity_keyring_payload(
    json_bytes: &[u8],
    use_go_keyring_prefix: bool,
) -> String {
    if use_go_keyring_prefix {
        format!(
            "{GO_KEYRING_BASE64_PREFIX}{}",
            BASE64_STANDARD.encode(json_bytes)
        )
    } else {
        String::from_utf8_lossy(json_bytes).into_owned()
    }
}

pub fn validate_antigravity_token_json(json_bytes: &[u8]) -> CoreResult<()> {
    let val: Value = serde_json::from_slice(json_bytes).map_err(|err| CoreError::Usage {
        message: format!("Isolated Antigravity token file is not valid JSON: {err}"),
    })?;
    let has_token = val
        .get("token")
        .and_then(Value::as_object)
        .is_some_and(|tok| {
            tok.get("access_token")
                .or_else(|| tok.get("refresh_token"))
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        });
    if !has_token {
        return Err(CoreError::Usage {
            message: "Isolated Antigravity token file is missing OAuth token fields".to_owned(),
        });
    }
    Ok(())
}

pub fn parse_agy_status_email(stdout: &str) -> Option<String> {
    // Expected format: "Signed in as user@example.com (Google OAuth)."
    let after = stdout.split("Signed in as ").nth(1)?;
    let email = after.split_whitespace().next()?.trim();
    if email.contains('@') {
        Some(email.to_owned())
    } else {
        None
    }
}

pub fn query_agy_status_email_in_home(agy_bin: &Path, isolated_home: &Path) -> Option<String> {
    let output = Command::new(agy_bin)
        .args(["--no-server", "login", "--status"])
        .env("HOME", isolated_home)
        .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_agy_status_email(&String::from_utf8_lossy(&output.stdout))
}

impl ProviderAdapter for AntigravityAdapter {
    fn provider(&self) -> Provider {
        Provider::Antigravity
    }

    fn capture_current(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata> {
        let support_dir = antigravity_support_dir(paths);
        let dst_dir = paths
            .slot_vault_dir(Provider::Antigravity, slot_id)
            .join("desktop");

        let mut captured_any = false;
        let mut meta = CapturedMetadata::default();

        // Capture shared Antigravity unified Keychain credential into encrypted vault.
        if let Some(secret) =
            keychain.get_generic(ANTIGRAVITY_KEYCHAIN_SERVICE, ANTIGRAVITY_KEYCHAIN_ACCOUNT)?
        {
            write_slot_secret(
                paths,
                keychain,
                Provider::Antigravity,
                slot_id,
                "unified_credentials",
                &secret,
            )?;
            captured_any = true;
        }

        if support_dir.exists() {
            fs::create_dir_all(&dst_dir)?;

            for file in ANTIGRAVITY_LOGIN_FILES {
                let src = support_dir.join(file);
                if src.is_file() {
                    copy_file_atomic(&src, &dst_dir.join(file))?;
                    captured_any = true;
                    if file == "credential-user-scope"
                        && let Ok(scope) = fs::read_to_string(&src)
                    {
                        let trimmed = scope.trim();
                        if !trimmed.is_empty() {
                            meta.external_account_id = Some(trimmed.to_owned());
                        }
                    } else if file == "app_storage.json"
                        && let Ok(raw) = fs::read(&src)
                        && let Ok(val) = serde_json::from_slice::<Value>(&raw)
                        && let Some(username) = val
                            .get("agy.onboarding.lastLoginUsername")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    {
                        meta.email = Some(username.to_owned());
                        meta.suggested_label = Some(username.to_owned());
                    }
                }
            }

            for dir in ANTIGRAVITY_LOGIN_DIRS {
                let src = support_dir.join(dir);
                if src.is_dir() {
                    replace_dir_atomic(&src, &dst_dir.join(dir))?;
                    captured_any = true;
                }
            }
        }

        if meta.email.is_none()
            && let Some(email) = query_agy_status_email()
        {
            meta.suggested_label = Some(email.clone());
            meta.email = Some(email);
        }

        if !captured_any {
            return Err(CoreError::NoActiveSession {
                provider: Provider::Antigravity.display_name().to_owned(),
                detail: "no Antigravity Keychain credential or desktop session found".to_owned(),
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
        let session_marker = antigravity_unified_session_path(paths);
        if let Some(secret) = read_slot_secret(
            paths,
            keychain,
            Provider::Antigravity,
            slot_id,
            "unified_credentials",
        )? {
            keychain.set_generic(
                ANTIGRAVITY_KEYCHAIN_SERVICE,
                ANTIGRAVITY_KEYCHAIN_ACCOUNT,
                &secret,
            )?;
            atomic_write_bytes(&session_marker, b"", 0o600)?;
        } else {
            keychain.delete_generic(ANTIGRAVITY_KEYCHAIN_SERVICE, ANTIGRAVITY_KEYCHAIN_ACCOUNT)?;
            remove_path_if_exists(&session_marker)?;
        }

        let src_dir = paths
            .slot_vault_dir(Provider::Antigravity, slot_id)
            .join("desktop");
        let support_dir = antigravity_support_dir(paths);
        if !src_dir.exists() && !support_dir.exists() {
            return Ok(());
        }
        fs::create_dir_all(&support_dir)?;

        for file in ANTIGRAVITY_LOGIN_FILES {
            let saved = src_dir.join(file);
            let live = support_dir.join(file);
            if saved.is_file() {
                copy_file_atomic(&saved, &live)?;
            } else {
                remove_path_if_exists(&live)?;
            }
        }

        for dir in ANTIGRAVITY_LOGIN_DIRS {
            let saved = src_dir.join(dir);
            let live = support_dir.join(dir);
            if saved.is_dir() {
                replace_dir_atomic(&saved, &live)?;
            } else {
                remove_path_if_exists(&live)?;
            }
        }

        Ok(())
    }

    fn clear_live_session(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
    ) -> CoreResult<()> {
        keychain.delete_generic(ANTIGRAVITY_KEYCHAIN_SERVICE, ANTIGRAVITY_KEYCHAIN_ACCOUNT)?;
        remove_path_if_exists(&antigravity_unified_session_path(paths))?;
        let support_dir = antigravity_support_dir(paths);
        if support_dir.exists() {
            for file in ANTIGRAVITY_LOGIN_FILES {
                remove_path_if_exists(&support_dir.join(file))?;
            }
            for dir in ANTIGRAVITY_LOGIN_DIRS {
                remove_path_if_exists(&support_dir.join(dir))?;
            }
        }
        Ok(())
    }

    fn delete_slot(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        remove_path_if_exists(&paths.slot_vault_dir(Provider::Antigravity, slot_id))?;
        Ok(())
    }

    fn cli_login_command(&self) -> Vec<&'static str> {
        vec!["agy", "login"]
    }
}

fn query_agy_status_email() -> Option<String> {
    let agy_bin = resolve_cli_binary("agy")?;
    let output = Command::new(agy_bin)
        .args(["login", "--status"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_agy_status_email(&String::from_utf8_lossy(&output.stdout))
}
