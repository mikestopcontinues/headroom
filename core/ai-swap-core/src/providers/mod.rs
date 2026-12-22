#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod grok_build;

use crate::error::CoreResult;
use crate::model::Provider;
use crate::store::{KeychainStore, StorePaths};

#[derive(Debug, Clone, Default)]
pub struct CapturedMetadata {
    pub email: Option<String>,
    pub external_account_id: Option<String>,
    pub plan_name: Option<String>,
    pub suggested_label: Option<String>,
}

pub trait ProviderAdapter {
    fn provider(&self) -> Provider;

    /// Captures the currently active on-disk / Keychain credentials into the vault slot.
    fn capture_current(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<CapturedMetadata>;

    /// Restores the specified vault slot into the live app/CLI locations.
    /// Caller has already stopped running GUI apps cleanly.
    fn restore_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()>;

    /// Clears ONLY the local live credentials/session files without calling any
    /// server-side logout/revocation endpoint, so the parked copy stays valid.
    fn clear_live_session(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
    ) -> CoreResult<()>;

    /// Deletes parked secrets and vault blobs for a removed slot.
    fn delete_slot(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        slot_id: &str,
    ) -> CoreResult<()>;

    /// Returns CLI login command args for hybrid enrollment.
    fn cli_login_command(&self) -> Vec<&'static str>;
}

pub fn adapter_for(provider: Provider) -> Box<dyn ProviderAdapter> {
    match provider {
        Provider::Claude => Box::new(claude::ClaudeAdapter),
        Provider::Codex => Box::new(codex::CodexAdapter),
        Provider::Antigravity => Box::new(antigravity::AntigravityAdapter),
        Provider::GrokBuild => Box::new(grok_build::GrokBuildAdapter),
    }
}
