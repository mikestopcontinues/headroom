use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, uniffi::Enum,
)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
    GrokBuild,
}

impl Provider {
    pub const ALL: [Self; 4] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::GrokBuild,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::GrokBuild => "grok-build",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::GrokBuild => "Grok Build",
        }
    }

    pub const fn short_glyph(self) -> &'static str {
        match self {
            Self::Claude => "C",
            Self::Codex => "O",
            Self::Antigravity => "A",
            Self::GrokBuild => "G",
        }
    }

    pub const fn cli_binary(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
            Self::GrokBuild => "grok",
        }
    }

    pub const fn gui_bundle_id(self) -> &'static str {
        match self {
            Self::Claude => "com.anthropic.claudefordesktop",
            Self::Codex => "com.openai.codex",
            Self::Antigravity => "com.google.antigravity",
            Self::GrokBuild => "com.todesktop.230313mzl4w4u92",
        }
    }

    pub const fn gui_app_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "ChatGPT",
            Self::Antigravity => "Antigravity",
            Self::GrokBuild => "Grok Build",
        }
    }

    pub fn from_slug(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "codex" | "openai" | "chatgpt" => Some(Self::Codex),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "grok-build" | "grok_build" | "grokbuild" | "grok" => Some(Self::GrokBuild),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, uniffi::Enum,
)]
#[serde(rename_all = "snake_case")]
pub enum ReserveHealth {
    Healthy,
    Approaching,
    Breached,
    Unknown,
}

impl ReserveHealth {
    /// Severity rank for aggregating worst-case menu bar indicator.
    pub const fn severity(self) -> u8 {
        match self {
            Self::Breached => 3,
            Self::Approaching => 2,
            Self::Healthy => 1,
            Self::Unknown => 0,
        }
    }

    pub fn worst(a: Self, b: Self) -> Self {
        if a.severity() >= b.severity() { a } else { b }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum QuotaWindowKind {
    FiveHour,
    Weekly,
    Monthly,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    pub kind: QuotaWindowKind,
    /// Remaining capacity percentage in `0.0..=100.0`.
    pub remaining_percent: f64,
    /// RFC3339 timestamp when this window resets, if known.
    pub resets_at_iso: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum UsageStatus {
    Ok,
    Cached,
    RateLimited,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ResetCredit {
    pub id: String,
    pub program: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub expires_at_iso: Option<String>,
    pub resets_left: u32,
    pub usable_now: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ResetOutcome {
    pub provider: Provider,
    pub account_id: String,
    pub account_label: String,
    pub code: String,
    pub message: String,
    pub remaining_resets_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct UsageSnapshot {
    pub status: UsageStatus,
    pub windows: Vec<QuotaWindow>,
    pub tightest_remaining_percent: Option<f64>,
    pub next_reset_at_iso: Option<String>,
    pub fetched_at_iso: Option<String>,
    pub plan_name: Option<String>,
    pub error_message: Option<String>,
    pub backoff_until_iso: Option<String>,
    #[serde(default)]
    pub available_resets_count: u32,
    #[serde(default)]
    pub reset_credits: Vec<ResetCredit>,
}

impl Default for UsageSnapshot {
    fn default() -> Self {
        Self {
            status: UsageStatus::Unavailable,
            windows: Vec::new(),
            tightest_remaining_percent: None,
            next_reset_at_iso: None,
            fetched_at_iso: None,
            plan_name: None,
            error_message: None,
            backoff_until_iso: None,
            available_resets_count: 0,
            reset_credits: Vec::new(),
        }
    }
}

/// Non-secret persisted account metadata stored in `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRecord {
    pub id: String,
    pub provider: Provider,
    pub label: String,
    pub email: Option<String>,
    pub external_account_id: Option<String>,
    pub plan_name: Option<String>,
    pub reserve_floor_percent: u8,
    pub manual_reset_at_iso: Option<String>,
    pub is_active: bool,
    pub captured_at_iso: String,
    pub last_used_at_iso: Option<String>,
    #[serde(default)]
    pub usage: UsageSnapshot,
    #[serde(default)]
    pub last_notified_reset_key: Option<String>,
    #[serde(default = "default_true")]
    pub alert_armed: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct AccountView {
    pub id: String,
    pub provider: Provider,
    pub label: String,
    pub email: Option<String>,
    pub plan_name: Option<String>,
    pub reserve_floor_percent: u8,
    pub manual_reset_at_iso: Option<String>,
    pub is_active: bool,
    pub captured_at_iso: String,
    pub last_used_at_iso: Option<String>,
    pub usage: UsageSnapshot,
    pub reserve_health: ReserveHealth,
    pub tightest_remaining_percent: Option<f64>,
    pub next_reset_at_iso: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct ProviderCard {
    pub provider: Provider,
    pub active_account_id: Option<String>,
    pub accounts: Vec<AccountView>,
    pub worst_health: ReserveHealth,
    pub cli_available: bool,
    pub gui_app_running: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum RexPaneState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
    Unknown,
}

impl RexPaneState {
    pub fn from_rex_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "idle" => Self::Idle,
            "working" => Self::Working,
            "done" => Self::Done,
            "blocked" => Self::Blocked,
            "error" => Self::Error,
            _ => Self::Unknown,
        }
    }

    pub const fn is_safe_to_auto_restart(self) -> bool {
        matches!(self, Self::Idle | Self::Done)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct RexPaneInfo {
    pub session_id: String,
    pub session_label: String,
    pub block_id: String,
    pub block_label: String,
    pub provider: Provider,
    pub cli_name: String,
    pub pid: u32,
    pub cwd: Option<String>,
    pub state: RexPaneState,
    pub resume_command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct AddAccountPrep {
    pub provider: Provider,
    pub parked_account_label: Option<String>,
    pub gui_app_was_running: bool,
    pub login_command: String,
    pub finalize_command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct SwitchOutcome {
    pub provider: Provider,
    pub account_id: String,
    pub account_label: String,
    pub restarted_gui_apps: Vec<String>,
    pub restarted_rex_panes: Vec<RexPaneInfo>,
    pub busy_rex_panes: Vec<RexPaneInfo>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct ReserveAlert {
    pub provider: Provider,
    pub account_id: String,
    pub account_label: String,
    pub remaining_percent: f64,
    pub reserve_floor_percent: u8,
    pub reset_at_iso: Option<String>,
    pub fallback_account_id: Option<String>,
    pub fallback_account_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ImportReport {
    pub claude_cli_imported: u32,
    pub claude_desktop_imported: u32,
    pub codex_imported: u32,
    pub antigravity_imported: u32,
    pub grok_build_imported: u32,
    pub skipped_existing: u32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct AppSettings {
    pub poll_interval_minutes: u32,
    pub pinned_providers: Vec<Provider>,
    pub launch_at_login: bool,
    pub restart_idle_rex_panes: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            poll_interval_minutes: 5,
            pinned_providers: Vec::new(),
            launch_at_login: false,
            restart_idle_rex_panes: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct DashboardSnapshot {
    pub providers: Vec<ProviderCard>,
    pub worst_health: ReserveHealth,
    pub settings: AppSettings,
    pub busy_rex_panes: Vec<RexPaneInfo>,
    pub pending_alerts: Vec<ReserveAlert>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedState {
    pub schema_version: u32,
    pub accounts: Vec<AccountRecord>,
}
