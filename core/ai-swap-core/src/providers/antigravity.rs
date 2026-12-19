#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::path::PathBuf;

use fs_err as fs;

use crate::error::{CoreError, CoreResult};
use crate::model::Provider;
use crate::providers::{CapturedMetadata, ProviderAdapter};
use crate::store::{
    KeychainStore, StorePaths, copy_file_atomic, remove_path_if_exists, replace_dir_atomic,
};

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

impl ProviderAdapter for AntigravityAdapter {
    fn provider(&self) -> Provider {
        Provider::Antigravity
    }

    fn capture_current(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata> {
        let support_dir = antigravity_support_dir(paths);
        if !support_dir.exists() {
            return Err(CoreError::NoActiveSession {
                provider: Provider::Antigravity.display_name().to_owned(),
                detail: format!("{} does not exist", support_dir.display()),
            });
        }

        let dst_dir = paths
            .slot_vault_dir(Provider::Antigravity, slot_id)
            .join("desktop");
        fs::create_dir_all(&dst_dir)?;

        let mut captured_any = false;
        let mut meta = CapturedMetadata::default();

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

        if !captured_any {
            return Err(CoreError::NoActiveSession {
                provider: Provider::Antigravity.display_name().to_owned(),
                detail: "no Antigravity session files found".to_owned(),
            });
        }

        Ok(meta)
    }

    fn restore_slot(
        &self,
        paths: &StorePaths,
        _keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()> {
        let src_dir = paths
            .slot_vault_dir(Provider::Antigravity, slot_id)
            .join("desktop");
        if !src_dir.exists() {
            return Ok(());
        }
        let support_dir = antigravity_support_dir(paths);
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
