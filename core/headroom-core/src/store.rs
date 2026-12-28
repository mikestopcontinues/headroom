#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use fs_err as fs;
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use tempfile::NamedTempFile;

use crate::error::{CoreError, CoreResult};
use crate::model::{AppSettings, PersistedState, Provider};

pub const STATE_SCHEMA_VERSION: u32 = 1;
pub const VAULT_MASTER_KEY_SERVICE: &str = "headroom.vault.master-key";
pub const VAULT_MASTER_KEY_ACCOUNT: &str = "master-key";
const KEYCHAIN_STDIN_HEX_LIMIT: usize = 4032;

/// Exclusive cross-process advisory file lock over `<data_dir>/.headroom.lock`.
pub struct DataDirLock {
    file: File,
}

impl Drop for DataDirLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

#[derive(Debug, Clone)]
pub struct StorePaths {
    pub data_dir: PathBuf,
    pub home_dir: PathBuf,
}

impl StorePaths {
    pub fn new(data_dir: PathBuf, home_dir: PathBuf) -> Self {
        Self { data_dir, home_dir }
    }

    pub fn default_for_current_user() -> CoreResult<Self> {
        let home_dir =
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| CoreError::Io {
                    message: "HOME environment variable is not set".to_owned(),
                })?;
        let data_dir = if let Some(override_dir) = std::env::var_os("HEADROOM_DATA_DIR") {
            PathBuf::from(override_dir)
        } else {
            home_dir
                .join("Library")
                .join("Application Support")
                .join("Headroom")
        };
        Ok(Self { data_dir, home_dir })
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.data_dir.join(".headroom.lock")
    }

    pub fn vault_dir(&self) -> PathBuf {
        self.data_dir.join("vault")
    }

    pub fn slot_vault_dir(&self, provider: Provider, slot_id: &str) -> PathBuf {
        self.vault_dir().join(provider.slug()).join(slot_id)
    }

    pub fn ensure_layout(&self) -> CoreResult<()> {
        fs::create_dir_all(&self.data_dir)?;
        let vault = self.vault_dir();
        fs::create_dir_all(&vault)?;
        fs::set_permissions(&vault, std::fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    pub fn acquire_lock(&self) -> CoreResult<DataDirLock> {
        self.ensure_layout()?;
        let lock_path = self.lock_file();
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|err| CoreError::Io {
                message: format!("failed to open lockfile {}: {err}", lock_path.display()),
            })?;
        file.lock().map_err(|err| CoreError::Io {
            message: format!("failed to lock {}: {err}", lock_path.display()),
        })?;
        Ok(DataDirLock { file })
    }

    pub fn load_state(&self) -> CoreResult<PersistedState> {
        let path = self.state_file();
        if !path.exists() {
            return Ok(PersistedState {
                schema_version: STATE_SCHEMA_VERSION,
                accounts: Vec::new(),
            });
        }
        let bytes = fs::read(&path)?;
        let mut state: PersistedState = serde_json::from_slice(&bytes)?;
        if state.schema_version == 0 {
            state.schema_version = STATE_SCHEMA_VERSION;
        }
        Ok(state)
    }

    pub fn save_state(&self, state: &PersistedState) -> CoreResult<()> {
        self.ensure_layout()?;
        let mut to_save = state.clone();
        to_save.schema_version = STATE_SCHEMA_VERSION;
        let bytes = serde_json::to_vec_pretty(&to_save)?;
        atomic_write_bytes(&self.state_file(), &bytes, 0o600)
    }

    pub fn load_settings(&self) -> CoreResult<AppSettings> {
        let path = self.settings_file();
        if !path.exists() {
            return Ok(AppSettings::default());
        }
        let bytes = fs::read(&path)?;
        let settings: AppSettings = serde_json::from_slice(&bytes)?;
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> CoreResult<()> {
        self.ensure_layout()?;
        let bytes = serde_json::to_vec_pretty(settings)?;
        atomic_write_bytes(&self.settings_file(), &bytes, 0o600)
    }
}

pub fn atomic_write_bytes(path: &Path, bytes: &[u8], mode: u32) -> CoreResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(mode))?;
    tmp.persist(path).map_err(|err| CoreError::Io {
        message: format!("failed to persist {}: {}", path.display(), err.error),
    })?;
    Ok(())
}

pub fn copy_file_atomic(src: &Path, dst: &Path) -> CoreResult<()> {
    let bytes = fs::read(src)?;
    let mode = fs::metadata(src).map_or(0o600, |m| m.permissions().mode() & 0o777);
    atomic_write_bytes(dst, &bytes, mode)
}

fn copy_dir_contents(src: &Path, dst: &Path) -> CoreResult<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_contents(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Copies `src` into a sibling staging directory first, then swaps it into `dst`
/// with rollback protection so `dst` is never deleted before the copy succeeds.
pub fn replace_dir_atomic(src: &Path, dst: &Path) -> CoreResult<()> {
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let name = dst.file_name().and_then(|s| s.to_str()).unwrap_or("dir");
    let pid = std::process::id();
    let staging = parent.join(format!(".{name}.staging.{pid}"));
    let backup = parent.join(format!(".{name}.backup.{pid}"));

    remove_path_if_exists(&staging)?;
    remove_path_if_exists(&backup)?;

    if let Err(err) = copy_dir_contents(src, &staging) {
        let _ = remove_path_if_exists(&staging);
        return Err(err);
    }

    let had_dst = dst.exists();
    if had_dst {
        fs::rename(dst, &backup)?;
    }

    if let Err(err) = fs::rename(&staging, dst) {
        if had_dst && backup.exists() {
            let _ = fs::rename(&backup, dst);
        }
        let _ = remove_path_if_exists(&staging);
        return Err(err.into());
    }

    let _ = remove_path_if_exists(&backup);
    Ok(())
}

pub fn remove_path_if_exists(path: &Path) -> CoreResult<()> {
    if !path.exists() {
        return Ok(());
    }
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub trait KeychainStore: Send + Sync {
    fn get_generic(&self, service: &str, account: &str) -> CoreResult<Option<String>>;
    fn set_generic(&self, service: &str, account: &str, secret: &str) -> CoreResult<()>;
    fn delete_generic(&self, service: &str, account: &str) -> CoreResult<()>;
}

/// Keychain adapter for macOS.
/// - For external CLI items (e.g. `"Claude Code-credentials"` or `"gemini"`), uses
///   `/usr/bin/security` stdin with hex encoding (`-X`) when under 4KB to preserve external CLI ACLs
///   without exposing secrets in process `argv`.
/// - For Headroom's single vault master key (`headroom.vault.master-key`), reads/writes directly via
///   macOS `Security.framework` and caches the unlocked key in memory so Keychain is queried at
///   most once per process lifetime.
#[derive(Debug, Default)]
pub struct MacOsKeychain {
    master_key_cache: Mutex<Option<String>>,
}

impl MacOsKeychain {
    fn is_own_vault_service(service: &str) -> bool {
        service == VAULT_MASTER_KEY_SERVICE
    }

    fn is_master_key(service: &str, account: &str) -> bool {
        service == VAULT_MASTER_KEY_SERVICE && account == VAULT_MASTER_KEY_ACCOUNT
    }

    fn decode_security_output(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.len() >= 2
            && trimmed.len().is_multiple_of(2)
            && let Ok(bytes) = hex::decode(trimmed)
            && let Ok(text) = String::from_utf8(bytes)
            && (text.trim_start().starts_with('{')
                || text.trim_start().starts_with('[')
                || text.is_ascii())
        {
            return text;
        }
        trimmed.to_owned()
    }

    fn get_via_framework(service: &str, account: &str) -> CoreResult<Option<String>> {
        match get_generic_password(service, account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|err| CoreError::Keychain {
                    message: format!("Keychain item '{service}' is not valid UTF-8: {err}"),
                }),
            Err(err) if err.code() == -25300 => Ok(None), // errSecItemNotFound
            Err(err) => Err(CoreError::Keychain {
                message: format!("Security.framework read failed for '{service}': {err}"),
            }),
        }
    }

    fn set_via_framework(service: &str, account: &str, secret: &str) -> CoreResult<()> {
        set_generic_password(service, account, secret.as_bytes()).map_err(|err| {
            CoreError::Keychain {
                message: format!("Security.framework write failed for '{service}': {err}"),
            }
        })
    }

    fn delete_via_framework(service: &str, account: &str) -> CoreResult<()> {
        match delete_generic_password(service, account) {
            Ok(()) => Ok(()),
            Err(err) if err.code() == -25300 => Ok(()),
            Err(err) => Err(CoreError::Keychain {
                message: format!("Security.framework delete failed for '{service}': {err}"),
            }),
        }
    }
}

impl KeychainStore for MacOsKeychain {
    fn get_generic(&self, service: &str, account: &str) -> CoreResult<Option<String>> {
        if Self::is_master_key(service, account) {
            if let Some(cached) = self
                .master_key_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
            {
                return Ok(Some(cached));
            }
            let loaded = Self::get_via_framework(service, account)?;
            if let Some(ref value) = loaded {
                *self
                    .master_key_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(value.clone());
            }
            return Ok(loaded);
        }

        if Self::is_own_vault_service(service) {
            return Self::get_via_framework(service, account);
        }

        let output = Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", service, "-a", account, "-w"])
            .output()
            .map_err(|err| CoreError::Keychain {
                message: format!("failed to invoke /usr/bin/security: {err}"),
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("could not be found") || output.status.code() == Some(44) {
                return Ok(None);
            }
            return Err(CoreError::Keychain {
                message: format!("security find-generic-password failed for '{service}': {stderr}"),
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(Some(Self::decode_security_output(&stdout)))
    }

    fn set_generic(&self, service: &str, account: &str, secret: &str) -> CoreResult<()> {
        if Self::is_own_vault_service(service) {
            Self::set_via_framework(service, account, secret)?;
            if Self::is_master_key(service, account) {
                *self
                    .master_key_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(secret.to_owned());
            }
            return Ok(());
        }

        let hex_payload = hex::encode(secret.as_bytes());
        let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let cmd_line = format!(
            "add-generic-password -U -s \"{}\" -a \"{}\" -X \"{}\"\n",
            escape(service),
            escape(account),
            hex_payload
        );

        if cmd_line.len() < KEYCHAIN_STDIN_HEX_LIMIT {
            let mut child = Command::new("/usr/bin/security")
                .arg("-i")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|err| CoreError::Keychain {
                    message: format!("failed to spawn /usr/bin/security -i: {err}"),
                })?;

            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(cmd_line.as_bytes())
                    .map_err(|err| CoreError::Keychain {
                        message: format!("failed to write to security stdin: {err}"),
                    })?;
            }

            let output = child
                .wait_with_output()
                .map_err(|err| CoreError::Keychain {
                    message: format!("security -i wait failed: {err}"),
                })?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(CoreError::Keychain {
                    message: format!("security -i add-generic-password failed: {stderr}"),
                });
            }
            return Ok(());
        }

        // Never fall back to passing secrets on process argv; use Security.framework directly.
        Self::set_via_framework(service, account, secret)
    }

    fn delete_generic(&self, service: &str, account: &str) -> CoreResult<()> {
        if Self::is_own_vault_service(service) {
            if Self::is_master_key(service, account) {
                *self
                    .master_key_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            }
            return Self::delete_via_framework(service, account);
        }

        let output = Command::new("/usr/bin/security")
            .args(["delete-generic-password", "-s", service, "-a", account])
            .output()
            .map_err(|err| CoreError::Keychain {
                message: format!("failed to invoke /usr/bin/security: {err}"),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("could not be found") || output.status.code() == Some(44) {
                return Ok(());
            }
            return Err(CoreError::Keychain {
                message: format!("security delete-generic-password failed: {stderr}"),
            });
        }
        Ok(())
    }
}

/// In-memory Keychain implementation for isolated unit & integration tests.
#[derive(Debug, Default)]
pub struct MemoryKeychain {
    entries: Mutex<HashMap<(String, String), String>>,
}

impl KeychainStore for MemoryKeychain {
    fn get_generic(&self, service: &str, account: &str) -> CoreResult<Option<String>> {
        let guard = self.entries.lock().map_err(|_| CoreError::Keychain {
            message: "memory keychain mutex poisoned".to_owned(),
        })?;
        Ok(guard
            .get(&(service.to_owned(), account.to_owned()))
            .cloned())
    }

    fn set_generic(&self, service: &str, account: &str, secret: &str) -> CoreResult<()> {
        let mut guard = self.entries.lock().map_err(|_| CoreError::Keychain {
            message: "memory keychain mutex poisoned".to_owned(),
        })?;
        guard.insert((service.to_owned(), account.to_owned()), secret.to_owned());
        Ok(())
    }

    fn delete_generic(&self, service: &str, account: &str) -> CoreResult<()> {
        let mut guard = self.entries.lock().map_err(|_| CoreError::Keychain {
            message: "memory keychain mutex poisoned".to_owned(),
        })?;
        guard.remove(&(service.to_owned(), account.to_owned()));
        Ok(())
    }
}

pub fn current_username() -> String {
    std::env::var("USER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "headroom-user".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_state_and_settings_roundtrip() -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        paths.ensure_layout()?;

        let _lock = paths.acquire_lock()?;
        let settings = AppSettings {
            poll_interval_minutes: 7,
            pinned_providers: vec![Provider::Claude, Provider::Codex],
            launch_at_login: true,
            restart_idle_rex_panes: true,
            caution_threshold_percent: 45,
            low_threshold_percent: 15,
        };
        paths.save_settings(&settings)?;
        let loaded = paths.load_settings()?;
        assert_eq!(loaded, settings);

        let vault_mode = fs::metadata(paths.vault_dir())?.permissions().mode() & 0o777;
        assert_eq!(vault_mode, 0o700);
        Ok(())
    }

    #[test]
    fn replace_dir_atomic_swaps_contents_cleanly() -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        fs::create_dir_all(&src)?;
        fs::create_dir_all(&dst)?;
        atomic_write_bytes(&src.join("new.txt"), b"new", 0o600)?;
        atomic_write_bytes(&dst.join("old.txt"), b"old", 0o600)?;

        replace_dir_atomic(&src, &dst)?;
        assert!(dst.join("new.txt").exists());
        assert!(!dst.join("old.txt").exists());
        Ok(())
    }
}
