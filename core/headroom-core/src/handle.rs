use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use fs_err as fs;
use jiff::Timestamp;

use crate::error::{CoreError, CoreResult};
use crate::importers::run_all_importers;
use crate::model::{
    AccountRecord, AccountView, AddAccountPrep, AppSettings, DashboardSnapshot, ImportReport,
    PersistedState, Provider, ProviderCard, ResetOutcome, RexPaneInfo, SwitchOutcome, UsageLevel,
    UsageSnapshot,
};
use crate::process::{
    DEFAULT_QUIT_TIMEOUT, MacOsProcessController, ProcessController, resolve_cli_binary,
};
use crate::providers::adapter_for;
use crate::providers::antigravity::{
    antigravity_isolated_token_path, encode_antigravity_keyring_payload,
    query_agy_status_email_in_home, validate_antigravity_token_json,
};
use crate::providers::codex::CODEX_DAEMON_PATTERN;
use crate::quota::{
    evaluate_usage_level, next_reset_iso_at, normalize_thresholds, tightest_remaining_at,
};
use crate::rex::{CliRexController, RexController};
use crate::store::{KeychainStore, MacOsKeychain, StorePaths};
use crate::usage::{LiveUsageFetcher, UsageFetcher};
use crate::vault::write_slot_secret;

#[derive(uniffi::Object)]
pub struct HeadroomCore {
    paths: StorePaths,
    /// In-process serialization lock paired with cross-process `DataDirLock` on disk.
    tx_lock: Mutex<()>,
    keychain: Arc<dyn KeychainStore>,
    process: Arc<dyn ProcessController>,
    rex: Arc<dyn RexController>,
    usage: Arc<dyn UsageFetcher>,
}

impl HeadroomCore {
    pub fn with_deps(
        paths: StorePaths,
        keychain: Arc<dyn KeychainStore>,
        process: Arc<dyn ProcessController>,
        rex: Arc<dyn RexController>,
        usage: Arc<dyn UsageFetcher>,
    ) -> CoreResult<Self> {
        paths.ensure_layout()?;
        Ok(Self {
            paths,
            tx_lock: Mutex::new(()),
            keychain,
            process,
            rex,
            usage,
        })
    }

    pub fn open_default() -> CoreResult<Self> {
        let paths = StorePaths::default_for_current_user()?;
        Self::with_deps(
            paths,
            Arc::new(MacOsKeychain::default()),
            Arc::new(MacOsProcessController),
            Arc::new(CliRexController),
            Arc::new(LiveUsageFetcher::default()),
        )
    }

    /// Runs a locked, cross-process-safe state+settings read or mutation, reloading fresh from disk
    /// every time so `Headroom.app` and `headroom` CLI never overwrite each other's changes.
    fn with_locked_store<T>(
        &self,
        f: impl FnOnce(&mut PersistedState, &mut AppSettings) -> CoreResult<(T, bool, bool)>,
    ) -> CoreResult<T> {
        let _in_proc = self.tx_lock.lock().map_err(|_| CoreError::Io {
            message: "core transaction lock poisoned".to_owned(),
        })?;
        let _file_lock = self.paths.acquire_lock()?;
        let mut state = self.paths.load_state()?;
        let mut settings = self.paths.load_settings()?;
        let (value, save_state, save_settings) = f(&mut state, &mut settings)?;
        if save_state {
            self.paths.save_state(&state)?;
        }
        if save_settings {
            self.paths.save_settings(&settings)?;
        }
        Ok(value)
    }

    fn read_snapshot_inputs(&self) -> CoreResult<(PersistedState, AppSettings)> {
        self.with_locked_store(|state, settings| {
            Ok(((state.clone(), settings.clone()), false, false))
        })
    }

    fn to_account_view(
        record: &AccountRecord,
        settings: &AppSettings,
        now: Timestamp,
    ) -> AccountView {
        let tightest = tightest_remaining_at(&record.usage.windows, now)
            .or(record.usage.tightest_remaining_percent);
        let next_reset = next_reset_iso_at(
            &record.usage.windows,
            record.manual_reset_at_iso.as_deref(),
            now,
        );
        let level = evaluate_usage_level(
            tightest,
            settings.caution_threshold_percent,
            settings.low_threshold_percent,
        );
        AccountView {
            id: record.id.clone(),
            provider: record.provider,
            label: record.label.clone(),
            email: record.email.clone(),
            plan_name: record
                .plan_name
                .clone()
                .or_else(|| record.usage.plan_name.clone()),
            manual_reset_at_iso: record.manual_reset_at_iso.clone(),
            is_active: record.is_active,
            captured_at_iso: record.captured_at_iso.clone(),
            last_used_at_iso: record.last_used_at_iso.clone(),
            usage: record.usage.clone(),
            usage_level: level,
            tightest_remaining_percent: tightest,
            next_reset_at_iso: next_reset,
        }
    }

    fn build_dashboard_unlocked(
        &self,
        state: &PersistedState,
        settings: AppSettings,
    ) -> DashboardSnapshot {
        let now = Timestamp::now();
        // Run external OS & Rex probes outside any file/state lock.
        let busy_rex_panes = self
            .rex
            .discover_panes(None)
            .unwrap_or_default()
            .into_iter()
            .filter(|pane| !pane.state.is_safe_to_auto_restart())
            .collect();

        let mut cards = Vec::with_capacity(Provider::ALL.len());
        let mut overall_worst = UsageLevel::Unknown;

        for provider in Provider::ALL {
            let mut accounts: Vec<AccountView> = state
                .accounts
                .iter()
                .filter(|a| a.provider == provider)
                .map(|a| Self::to_account_view(a, &settings, now))
                .collect();

            accounts.sort_by(|a, b| {
                a.label
                    .to_ascii_lowercase()
                    .cmp(&b.label.to_ascii_lowercase())
                    .then_with(|| a.id.cmp(&b.id))
            });

            let active_account_id = accounts.iter().find(|a| a.is_active).map(|a| a.id.clone());
            let card_level = accounts
                .iter()
                .find(|a| a.is_active)
                .map_or(UsageLevel::Unknown, |a| a.usage_level);

            overall_worst = UsageLevel::worst(overall_worst, card_level);

            let cli_available = self.process.cli_available(provider.cli_binary());
            let gui_app_running = self
                .process
                .is_bundle_running(provider.gui_bundle_id())
                .unwrap_or(false);

            cards.push(ProviderCard {
                provider,
                active_account_id,
                accounts,
                worst_level: card_level,
                cli_available,
                gui_app_running,
            });
        }

        DashboardSnapshot {
            providers: cards,
            worst_level: overall_worst,
            settings,
            busy_rex_panes,
        }
    }

    fn find_account_index(
        accounts: &[AccountRecord],
        provider: Provider,
        query: &str,
    ) -> CoreResult<usize> {
        let q = query.trim().to_ascii_lowercase();
        accounts
            .iter()
            .position(|a| {
                a.provider == provider
                    && (a.id.to_ascii_lowercase() == q
                        || a.label.to_ascii_lowercase() == q
                        || a.email
                            .as_deref()
                            .is_some_and(|e| e.to_ascii_lowercase() == q))
            })
            .ok_or_else(|| CoreError::AccountNotFound {
                provider: provider.display_name().to_owned(),
                query: query.to_owned(),
            })
    }

    fn make_unique_slot_id(accounts: &[AccountRecord], provider: Provider, label: &str) -> String {
        let clean: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = clean.trim_matches('-');
        let base_part = if trimmed.is_empty() {
            "account"
        } else {
            trimmed
        };
        let short: String = base_part.chars().take(32).collect();
        let base = format!("{}-{short}", provider.slug());

        if !accounts.iter().any(|a| a.id == base) {
            return base;
        }
        for idx in 2..10_000 {
            let candidate = format!("{base}-{idx}");
            if !accounts.iter().any(|a| a.id == candidate) {
                return candidate;
            }
        }
        format!("{base}-{}", Timestamp::now().as_second())
    }

    /// Stores an Antigravity unified OAuth token JSON payload obtained from an isolated
    /// `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` login directly into the encrypted vault without
    /// modifying live Keychain entries, active slot status, or any saved desktop session files.
    pub fn save_isolated_antigravity_token(
        &self,
        slot_query: Option<&str>,
        token_json_bytes: &[u8],
        verified_email: Option<&str>,
    ) -> CoreResult<AccountView> {
        validate_antigravity_token_json(token_json_bytes)?;
        let clean_email = verified_email
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let encoded = encode_antigravity_keyring_payload(token_json_bytes, true);

        self.with_locked_store(|state, settings| {
            let now_ts = Timestamp::now();
            let now = now_ts.to_string();

            let target_idx = if let Some(query) = slot_query {
                let idx = Self::find_account_index(&state.accounts, Provider::Antigravity, query)?;
                if let (Some(got), Some(expected)) =
                    (clean_email.as_deref(), state.accounts[idx].email.as_deref())
                    && !got.eq_ignore_ascii_case(expected)
                {
                    return Err(CoreError::Usage {
                        message: format!(
                            "Signed in as '{got}', which does not match target slot '{}' ({expected}); no credentials were modified",
                            state.accounts[idx].label
                        ),
                    });
                }
                Some(idx)
            } else {
                clean_email.as_deref().and_then(|email| {
                    state.accounts.iter().position(|a| {
                        a.provider == Provider::Antigravity
                            && (a
                                .email
                                .as_deref()
                                .is_some_and(|e| e.eq_ignore_ascii_case(email))
                                || a.label.eq_ignore_ascii_case(email))
                    })
                })
            };

            let view = if let Some(idx) = target_idx {
                let slot_id = state.accounts[idx].id.clone();
                write_slot_secret(
                    &self.paths,
                    self.keychain.as_ref(),
                    Provider::Antigravity,
                    &slot_id,
                    "unified_credentials",
                    &encoded,
                )?;
                let rec = &mut state.accounts[idx];
                if rec.email.is_none() && clean_email.is_some() {
                    rec.email = clean_email;
                }
                rec.captured_at_iso = now;
                Self::to_account_view(rec, settings, now_ts)
            } else {
                let label = clean_email
                    .clone()
                    .unwrap_or_else(|| "Antigravity Account".to_owned());
                let slot_id =
                    Self::make_unique_slot_id(&state.accounts, Provider::Antigravity, &label);
                write_slot_secret(
                    &self.paths,
                    self.keychain.as_ref(),
                    Provider::Antigravity,
                    &slot_id,
                    "unified_credentials",
                    &encoded,
                )?;
                let rec = AccountRecord {
                    id: slot_id,
                    provider: Provider::Antigravity,
                    label,
                    email: clean_email,
                    external_account_id: None,
                    plan_name: None,
                    manual_reset_at_iso: None,
                    is_active: false,
                    captured_at_iso: now,
                    last_used_at_iso: None,
                    usage: UsageSnapshot::default(),
                };
                let view = Self::to_account_view(&rec, settings, now_ts);
                state.accounts.push(rec);
                view
            };

            Ok((view, true, false))
        })
    }

    /// Runs `agy --no-server login` inside an isolated `chmod 0700` temporary `HOME` with
    /// `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` so the live Keychain and running `Antigravity.app`
    /// session/agents are never disturbed, then encrypts the resulting unified OAuth token into
    /// the target (or newly created parked) Antigravity slot.
    pub fn login_antigravity_isolated(
        &self,
        slot_query: Option<&str>,
        no_browser: bool,
    ) -> CoreResult<AccountView> {
        if let Some(query) = slot_query {
            self.with_locked_store(|state, _settings| {
                Self::find_account_index(&state.accounts, Provider::Antigravity, query)?;
                Ok(((), false, false))
            })?;
        }

        let agy_bin = resolve_cli_binary("agy").ok_or_else(|| CoreError::Process {
            message: "agy CLI not found on PATH".to_owned(),
        })?;

        let tmp_home = tempfile::tempdir()?;
        fs::set_permissions(tmp_home.path(), std::fs::Permissions::from_mode(0o700))?;

        let mut cmd = Command::new(&agy_bin);
        cmd.args(["--no-server", "login"]);
        if no_browser {
            cmd.arg("--no-browser");
        }
        let status = cmd
            .env("HOME", tmp_home.path())
            .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
            .status()
            .map_err(|err| CoreError::Process {
                message: format!("Failed to invoke agy login: {err}"),
            })?;
        if !status.success() {
            return Err(CoreError::Process {
                message: format!("agy login exited with status {status}"),
            });
        }

        let token_path = antigravity_isolated_token_path(tmp_home.path());
        if !token_path.is_file() {
            return Err(CoreError::Usage {
                message: format!(
                    "Isolated agy login succeeded but did not write expected token file at {}",
                    token_path.display()
                ),
            });
        }
        let token_bytes = fs::read(&token_path)?;
        let verified_email = query_agy_status_email_in_home(&agy_bin, tmp_home.path());

        self.save_isolated_antigravity_token(slot_query, &token_bytes, verified_email.as_deref())
    }

    fn refresh_usage_with_ttl(
        &self,
        provider_filter: Option<Provider>,
        force: bool,
        max_age_seconds: u32,
    ) -> CoreResult<DashboardSnapshot> {
        let (state, _settings) = self.read_snapshot_inputs()?;
        let targets: Vec<AccountRecord> = state
            .accounts
            .into_iter()
            .filter(|a| provider_filter.is_none_or(|p| a.provider == p))
            .collect();

        // Perform network / CLI fetches concurrently outside the file and state locks.
        let fetched: Vec<(String, UsageSnapshot)> = std::thread::scope(|scope| {
            let handles: Vec<_> = targets
                .iter()
                .map(|acct| {
                    scope.spawn(move || {
                        let snap = self.usage.fetch_account_usage(
                            &self.paths,
                            self.keychain.as_ref(),
                            acct,
                            force,
                            max_age_seconds,
                        );
                        (acct.id.clone(), snap)
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect()
        });

        let (updated_state, updated_settings) =
            self.with_locked_store(|fresh_state, fresh_settings| {
                for (id, snap) in fetched {
                    if let Some(acct) = fresh_state.accounts.iter_mut().find(|a| a.id == id) {
                        if acct.plan_name.is_none() && snap.plan_name.is_some() {
                            acct.plan_name.clone_from(&snap.plan_name);
                        }
                        acct.usage = snap;
                    }
                }

                Ok(((fresh_state.clone(), fresh_settings.clone()), true, false))
            })?;

        Ok(self.build_dashboard_unlocked(&updated_state, updated_settings))
    }
}

#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
impl HeadroomCore {
    #[uniffi::constructor]
    pub fn open(data_dir: String) -> CoreResult<Self> {
        let home_dir =
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| CoreError::Io {
                    message: "HOME environment variable is not set".to_owned(),
                })?;
        let paths = StorePaths::new(PathBuf::from(data_dir), home_dir);
        Self::with_deps(
            paths,
            Arc::new(MacOsKeychain::default()),
            Arc::new(MacOsProcessController),
            Arc::new(CliRexController),
            Arc::new(LiveUsageFetcher::default()),
        )
    }

    pub fn dashboard(&self) -> CoreResult<DashboardSnapshot> {
        let (state, settings) = self.read_snapshot_inputs()?;
        Ok(self.build_dashboard_unlocked(&state, settings))
    }

    pub fn refresh_usage(
        &self,
        provider_filter: Option<Provider>,
        force: bool,
    ) -> CoreResult<DashboardSnapshot> {
        let (_state, settings) = self.read_snapshot_inputs()?;
        let max_age_seconds = settings.poll_interval_minutes.max(1).saturating_mul(60);
        self.refresh_usage_with_ttl(provider_filter, force, max_age_seconds)
    }

    pub fn refresh_usage_if_stale(
        &self,
        provider_filter: Option<Provider>,
        max_age_seconds: u32,
    ) -> CoreResult<DashboardSnapshot> {
        self.refresh_usage_with_ttl(provider_filter, false, max_age_seconds)
    }

    pub fn capture_current_account(
        &self,
        provider: Provider,
        label: String,
    ) -> CoreResult<AccountView> {
        self.with_locked_store(|state, settings| {
            let trimmed_label = label.trim().to_owned();
            let existing_idx = if trimmed_label.is_empty() {
                None
            } else {
                state.accounts.iter().position(|a| {
                    a.provider == provider && a.label.eq_ignore_ascii_case(trimmed_label.as_str())
                })
            };

            let slot_id = if let Some(idx) = existing_idx {
                state.accounts[idx].id.clone()
            } else {
                let seed = if trimmed_label.is_empty() {
                    format!("{}-account", provider.slug())
                } else {
                    trimmed_label.clone()
                };
                Self::make_unique_slot_id(&state.accounts, provider, &seed)
            };

            let adapter = adapter_for(provider);
            let meta = adapter.capture_current(&self.paths, self.keychain.as_ref(), &slot_id)?;

            let final_label = if trimmed_label.is_empty() {
                meta.suggested_label
                    .clone()
                    .unwrap_or_else(|| format!("{} Account", provider.display_name()))
            } else {
                trimmed_label
            };

            for existing in state.accounts.iter_mut().filter(|a| a.provider == provider) {
                existing.is_active = false;
            }

            let now_ts = Timestamp::now();
            let now = now_ts.to_string();
            let view = if let Some(idx) = existing_idx {
                let rec = &mut state.accounts[idx];
                rec.label = final_label;
                if meta.email.is_some() {
                    rec.email = meta.email;
                }
                if meta.external_account_id.is_some() {
                    rec.external_account_id = meta.external_account_id;
                }
                if meta.plan_name.is_some() {
                    rec.plan_name = meta.plan_name;
                }
                rec.is_active = true;
                rec.captured_at_iso.clone_from(&now);
                rec.last_used_at_iso = Some(now);
                Self::to_account_view(rec, settings, now_ts)
            } else {
                let rec = AccountRecord {
                    id: slot_id,
                    provider,
                    label: final_label,
                    email: meta.email,
                    external_account_id: meta.external_account_id,
                    plan_name: meta.plan_name,
                    manual_reset_at_iso: None,
                    is_active: true,
                    captured_at_iso: now.clone(),
                    last_used_at_iso: Some(now),
                    usage: UsageSnapshot::default(),
                };
                let view = Self::to_account_view(&rec, settings, now_ts);
                state.accounts.push(rec);
                view
            };

            Ok((view, true, false))
        })
    }

    pub fn switch_account(
        &self,
        provider: Provider,
        account_query: String,
        force_quit_apps: bool,
    ) -> CoreResult<SwitchOutcome> {
        // Resolve target & settings first under lock, then release lock before slow GUI quit.
        let (target_id, target_label, outgoing_active_id, restart_idle_rex) = self
            .with_locked_store(|state, settings| {
                let target_idx =
                    Self::find_account_index(&state.accounts, provider, &account_query)?;
                let target_id = state.accounts[target_idx].id.clone();
                let target_label = state.accounts[target_idx].label.clone();
                let outgoing_active_id = state
                    .accounts
                    .iter()
                    .find(|a| a.provider == provider && a.is_active && a.id != target_id)
                    .map(|a| a.id.clone());
                Ok((
                    (
                        target_id,
                        target_label,
                        outgoing_active_id,
                        settings.restart_idle_rex_panes,
                    ),
                    false,
                    false,
                ))
            })?;

        let mut warnings = Vec::new();
        let mut restarted_gui_apps = Vec::new();

        // 1. Gracefully quit running GUI app OUTSIDE state/file locks (5s timeout, aborts safely).
        let bundle_id = provider.gui_bundle_id();
        let app_name = provider.gui_app_name();
        let was_running =
            self.process
                .quit_bundle(bundle_id, app_name, DEFAULT_QUIT_TIMEOUT, force_quit_apps)?;

        if provider == Provider::Codex {
            let _ = self.process.terminate_matching_daemon(CODEX_DAEMON_PATTERN);
        }

        // 2. Under exclusive lock: save back outgoing credentials, restore target with rollback, persist state.
        let swap_warnings = self.with_locked_store(|state, _settings| {
            let mut local_warnings = Vec::new();
            let adapter = adapter_for(provider);

            if let Some(prev_id) = outgoing_active_id.as_deref()
                && let Err(err) =
                    adapter.capture_current(&self.paths, self.keychain.as_ref(), prev_id)
            {
                local_warnings.push(format!(
                    "Could not refresh backup for outgoing slot '{prev_id}': {err}"
                ));
            }

            if let Err(err) = adapter.restore_slot(&self.paths, self.keychain.as_ref(), &target_id)
            {
                if let Some(prev_id) = outgoing_active_id.as_deref() {
                    let _ = adapter.restore_slot(&self.paths, self.keychain.as_ref(), prev_id);
                }
                return Err(err);
            }

            let now = Timestamp::now().to_string();
            for acct in state.accounts.iter_mut().filter(|a| a.provider == provider) {
                acct.is_active = acct.id == target_id;
                if acct.is_active {
                    acct.last_used_at_iso = Some(now.clone());
                }
            }
            Ok((local_warnings, true, false))
        })?;
        warnings.extend(swap_warnings);

        // 3. Relaunch GUI app if it was running before the switch (outside locks).
        if was_running {
            if let Err(err) = self.process.relaunch_bundle(bundle_id) {
                warnings.push(format!(
                    "Switched account, but could not relaunch {app_name}: {err}"
                ));
            } else {
                restarted_gui_apps.push(app_name.to_owned());
            }
        }

        // 4. Inspect Rex panes outside locks: auto-restart idle/done panes, flag working/unknown panes.
        let mut restarted_rex_panes = Vec::new();
        let mut busy_rex_panes = Vec::new();
        if restart_idle_rex {
            match self.rex.discover_panes(Some(provider)) {
                Ok(panes) => {
                    for pane in panes {
                        if pane.state.is_safe_to_auto_restart() {
                            match self.rex.restart_pane(&pane) {
                                Ok(()) => restarted_rex_panes.push(pane),
                                Err(err) => {
                                    warnings.push(err.to_string());
                                    busy_rex_panes.push(pane);
                                }
                            }
                        } else {
                            busy_rex_panes.push(pane);
                        }
                    }
                }
                Err(err) => warnings.push(format!("Rex pane check skipped: {err}")),
            }
        }

        Ok(SwitchOutcome {
            provider,
            account_id: target_id,
            account_label: target_label,
            restarted_gui_apps,
            restarted_rex_panes,
            busy_rex_panes,
            warnings,
        })
    }

    pub fn discover_rex_panes(&self, provider: Option<Provider>) -> CoreResult<Vec<RexPaneInfo>> {
        self.rex.discover_panes(provider)
    }

    pub fn restart_rex_pane(&self, session_id: String, block_id: String) -> CoreResult<()> {
        let panes = self.rex.discover_panes(None)?;
        let Some(pane) = panes
            .into_iter()
            .find(|p| p.session_id == session_id && p.block_id == block_id)
        else {
            return Err(CoreError::Rex {
                message: format!("Rex pane {block_id} in session {session_id} is no longer active"),
            });
        };
        self.rex.restart_pane(&pane)
    }

    pub fn set_manual_reset_date(
        &self,
        provider: Provider,
        account_id: String,
        reset_at_iso: Option<String>,
    ) -> CoreResult<AccountView> {
        self.with_locked_store(|state, settings| {
            let idx = Self::find_account_index(&state.accounts, provider, &account_id)?;
            let normalized = reset_at_iso
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            state.accounts[idx].manual_reset_at_iso = normalized;
            let view = Self::to_account_view(&state.accounts[idx], settings, Timestamp::now());
            Ok((view, true, false))
        })
    }

    pub fn rename_account(
        &self,
        provider: Provider,
        account_id: String,
        new_label: String,
    ) -> CoreResult<AccountView> {
        let trimmed = new_label.trim().to_owned();
        if trimmed.is_empty() {
            return Err(CoreError::Serialization {
                message: "Account label cannot be empty".to_owned(),
            });
        }
        self.with_locked_store(|state, settings| {
            let idx = Self::find_account_index(&state.accounts, provider, &account_id)?;
            state.accounts[idx].label = trimmed;
            let view = Self::to_account_view(&state.accounts[idx], settings, Timestamp::now());
            Ok((view, true, false))
        })
    }

    pub fn delete_account(&self, provider: Provider, account_id: String) -> CoreResult<()> {
        self.with_locked_store(|state, _settings| {
            let idx = Self::find_account_index(&state.accounts, provider, &account_id)?;
            let removed = state.accounts.remove(idx);
            let adapter = adapter_for(provider);
            adapter.delete_slot(&self.paths, self.keychain.as_ref(), &removed.id)?;
            Ok(((), true, false))
        })
    }

    pub fn update_settings(&self, mut settings: AppSettings) -> CoreResult<AppSettings> {
        settings.poll_interval_minutes = settings.poll_interval_minutes.clamp(1, 60);
        let (caution, low) = normalize_thresholds(
            settings.caution_threshold_percent,
            settings.low_threshold_percent,
        );
        settings.caution_threshold_percent = caution;
        settings.low_threshold_percent = low;
        let mut deduped = Vec::with_capacity(settings.pinned_providers.len());
        for provider in settings.pinned_providers {
            if !deduped.contains(&provider) {
                deduped.push(provider);
            }
        }
        settings.pinned_providers = deduped;
        self.with_locked_store(|_state, current| {
            *current = settings.clone();
            Ok((settings, false, true))
        })
    }

    pub fn import_existing_switchers(&self) -> CoreResult<ImportReport> {
        self.with_locked_store(|state, _settings| {
            let report = run_all_importers(&self.paths, self.keychain.as_ref(), state)?;
            Ok((report, true, false))
        })
    }

    pub fn cli_login_command(&self, provider: Provider) -> String {
        adapter_for(provider).cli_login_command().join(" ")
    }

    /// Always-capture zero-revocation preparation for adding a new account:
    /// 1. Gracefully quits the provider's running GUI app (aborting on timeout unless `force_quit`).
    /// 2. Always captures/saves back the currently signed-in account so it is never lost.
    /// 3. Clears ONLY local live credentials (never calling server-side logout/revocation).
    /// 4. Returns the login and single-command finalize script to sign in and auto-capture.
    pub fn prepare_add_account(
        &self,
        provider: Provider,
        force_quit_apps: bool,
    ) -> CoreResult<AddAccountPrep> {
        let bundle_id = provider.gui_bundle_id();
        let app_name = provider.gui_app_name();
        let was_running =
            self.process
                .quit_bundle(bundle_id, app_name, DEFAULT_QUIT_TIMEOUT, force_quit_apps)?;

        if provider == Provider::Codex {
            let _ = self.process.terminate_matching_daemon(CODEX_DAEMON_PATTERN);
        }

        let parked_account_label = self.with_locked_store(|state, _settings| {
            let adapter = adapter_for(provider);
            let mut parked_label: Option<String> = None;

            if let Some(active_idx) = state
                .accounts
                .iter()
                .position(|a| a.provider == provider && a.is_active)
            {
                let active_id = state.accounts[active_idx].id.clone();
                if adapter
                    .capture_current(&self.paths, self.keychain.as_ref(), &active_id)
                    .is_ok()
                {
                    parked_label = Some(state.accounts[active_idx].label.clone());
                }
            } else {
                // Capture an un-enrolled live session automatically before clearing it.
                let seed = format!("{}-parked", provider.slug());
                let slot_id = Self::make_unique_slot_id(&state.accounts, provider, &seed);
                if let Ok(meta) =
                    adapter.capture_current(&self.paths, self.keychain.as_ref(), &slot_id)
                {
                    let label = meta
                        .suggested_label
                        .clone()
                        .or_else(|| meta.email.clone())
                        .unwrap_or_else(|| format!("{} Account", provider.display_name()));
                    let now = Timestamp::now().to_string();
                    parked_label = Some(label.clone());
                    state.accounts.push(AccountRecord {
                        id: slot_id,
                        provider,
                        label,
                        email: meta.email,
                        external_account_id: meta.external_account_id,
                        plan_name: meta.plan_name,
                        manual_reset_at_iso: None,
                        is_active: false,
                        captured_at_iso: now,
                        last_used_at_iso: None,
                        usage: UsageSnapshot::default(),
                    });
                }
            }

            for acct in state.accounts.iter_mut().filter(|a| a.provider == provider) {
                acct.is_active = false;
            }

            adapter.clear_live_session(&self.paths, self.keychain.as_ref())?;
            Ok((parked_label, true, false))
        })?;

        let login_parts = adapter_for(provider).cli_login_command();
        let login_command = login_parts.join(" ");
        let resolved_login = if let Some((bin, rest)) = login_parts.split_first() {
            let full_bin = resolve_cli_binary(bin)
                .map_or_else(|| (*bin).to_owned(), |p| p.display().to_string());
            let mut full = vec![full_bin];
            full.extend(rest.iter().map(|s| (*s).to_owned()));
            crate::rex::shell_join(&full)
        } else {
            login_command.clone()
        };

        let headroom_bin = resolve_cli_binary("headroom").map_or_else(
            || {
                let bundled = PathBuf::from("/Applications/Headroom.app/Contents/MacOS/cli");
                if bundled.is_file() {
                    bundled.display().to_string()
                } else {
                    self.paths
                        .home_dir
                        .join(".local/bin/headroom")
                        .display()
                        .to_string()
                }
            },
            |p| p.display().to_string(),
        );
        let slug = provider.slug();
        let quoted_cli = crate::rex::shell_join(std::slice::from_ref(&headroom_bin));
        let mut finalize_command = format!(
            "{resolved_login} && {quoted_cli} capture {slug} && {quoted_cli} usage --provider {slug} --force",
        );
        if was_running {
            finalize_command.push_str(" && /usr/bin/open -b ");
            finalize_command.push_str(bundle_id);
        }

        Ok(AddAccountPrep {
            provider,
            parked_account_label,
            gui_app_was_running: was_running,
            login_command,
            finalize_command,
        })
    }

    pub fn relaunch_provider_app(&self, provider: Provider) -> CoreResult<()> {
        self.process.relaunch_bundle(provider.gui_bundle_id())
    }

    pub fn redeem_rate_limit_reset(
        &self,
        provider: Provider,
        account_query: String,
        credit_id: Option<String>,
    ) -> CoreResult<ResetOutcome> {
        let account = self.with_locked_store(|state, _settings| {
            let idx = Self::find_account_index(&state.accounts, provider, &account_query)?;
            Ok((state.accounts[idx].clone(), false, false))
        })?;

        let outcome = self.usage.redeem_reset(
            &self.paths,
            self.keychain.as_ref(),
            &account,
            credit_id.as_deref(),
        )?;

        // Always refresh provider usage & remaining reset counts after a reset attempt.
        let _ = self.refresh_usage(Some(provider), true);
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{QuotaWindow, QuotaWindowKind, RexPaneState, UsageStatus};
    use crate::store::{MemoryKeychain, atomic_write_bytes};

    struct FakeProcess {
        running: Mutex<bool>,
        refuse_graceful_quit: Mutex<bool>,
        relaunch_count: Mutex<u32>,
    }

    impl FakeProcess {
        fn new(running: bool, refuse_graceful_quit: bool) -> Self {
            Self {
                running: Mutex::new(running),
                refuse_graceful_quit: Mutex::new(refuse_graceful_quit),
                relaunch_count: Mutex::new(0),
            }
        }
    }

    impl ProcessController for FakeProcess {
        fn is_bundle_running(&self, _bundle_id: &str) -> CoreResult<bool> {
            Ok(*self
                .running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner))
        }

        fn quit_bundle(
            &self,
            bundle_id: &str,
            app_name: &str,
            _timeout: std::time::Duration,
            force_quit: bool,
        ) -> CoreResult<bool> {
            let mut running = self
                .running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !*running {
                return Ok(false);
            }
            let refuse = *self
                .refuse_graceful_quit
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if refuse && !force_quit {
                return Err(CoreError::AppQuitTimedOut {
                    app_name: app_name.to_owned(),
                    bundle_id: bundle_id.to_owned(),
                });
            }
            *running = false;
            Ok(true)
        }

        fn relaunch_bundle(&self, _bundle_id: &str) -> CoreResult<()> {
            *self
                .running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            *self
                .relaunch_count
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
            Ok(())
        }

        fn terminate_matching_daemon(&self, _pattern: &str) -> CoreResult<bool> {
            Ok(false)
        }

        fn cli_available(&self, _binary: &str) -> bool {
            true
        }
    }

    struct FakeRex {
        panes: Vec<RexPaneInfo>,
        restarted: Mutex<Vec<String>>,
    }

    impl RexController for FakeRex {
        fn discover_panes(
            &self,
            filter_provider: Option<Provider>,
        ) -> CoreResult<Vec<RexPaneInfo>> {
            Ok(self
                .panes
                .iter()
                .filter(|p| filter_provider.is_none_or(|f| f == p.provider))
                .cloned()
                .collect())
        }

        fn restart_pane(&self, pane: &RexPaneInfo) -> CoreResult<()> {
            self.restarted
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(pane.block_id.clone());
            Ok(())
        }
    }

    struct FakeUsage {
        remaining: f64,
    }

    impl UsageFetcher for FakeUsage {
        fn fetch_account_usage(
            &self,
            _paths: &StorePaths,
            _keychain: &dyn KeychainStore,
            account: &AccountRecord,
            _force: bool,
            _max_age_seconds: u32,
        ) -> UsageSnapshot {
            UsageSnapshot {
                status: UsageStatus::Ok,
                windows: vec![QuotaWindow {
                    id: format!("{}-5h", account.id),
                    label: "5-hour".to_owned(),
                    kind: QuotaWindowKind::FiveHour,
                    remaining_percent: self.remaining,
                    resets_at_iso: Some("2099-12-20T00:00:00Z".to_owned()),
                }],
                tightest_remaining_percent: Some(self.remaining),
                next_reset_at_iso: Some("2099-12-20T00:00:00Z".to_owned()),
                fetched_at_iso: Some("2026-12-19T18:00:00Z".to_owned()),
                plan_name: Some("Pro".to_owned()),
                error_message: None,
                backoff_until_iso: None,
                available_resets_count: 3,
                reset_credits: Vec::new(),
            }
        }

        fn redeem_reset(
            &self,
            _paths: &StorePaths,
            _keychain: &dyn KeychainStore,
            account: &AccountRecord,
            _credit_id: Option<&str>,
        ) -> CoreResult<ResetOutcome> {
            Ok(ResetOutcome {
                provider: account.provider,
                account_id: account.id.clone(),
                account_label: account.label.clone(),
                code: "reset".to_owned(),
                message: "Reset applied".to_owned(),
                remaining_resets_count: Some(2),
            })
        }
    }

    #[test]
    fn switch_aborts_safely_on_quit_timeout_and_succeeds_with_force_quit_and_rex_split()
    -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        let kc = Arc::new(MemoryKeychain::default());
        let proc_ctrl = Arc::new(FakeProcess::new(true, true));
        let rex_ctrl = Arc::new(FakeRex {
            panes: vec![
                RexPaneInfo {
                    session_id: "s1".to_owned(),
                    session_label: "Work".to_owned(),
                    block_id: "b-idle".to_owned(),
                    block_label: "grok".to_owned(),
                    provider: Provider::GrokBuild,
                    cli_name: "grok".to_owned(),
                    pid: 101,
                    cwd: Some("/tmp".to_owned()),
                    state: RexPaneState::Idle,
                    resume_command: vec!["grok".to_owned(), "--continue".to_owned()],
                },
                RexPaneInfo {
                    session_id: "s1".to_owned(),
                    session_label: "Work".to_owned(),
                    block_id: "b-busy".to_owned(),
                    block_label: "grok-busy".to_owned(),
                    provider: Provider::GrokBuild,
                    cli_name: "grok".to_owned(),
                    pid: 102,
                    cwd: Some("/tmp".to_owned()),
                    state: RexPaneState::Working,
                    resume_command: vec!["grok".to_owned(), "--continue".to_owned()],
                },
            ],
            restarted: Mutex::new(Vec::new()),
        });
        let usage = Arc::new(FakeUsage { remaining: 18.0 });

        let core = HeadroomCore::with_deps(
            paths.clone(),
            kc.clone(),
            proc_ctrl.clone(),
            rex_ctrl.clone(),
            usage.clone(),
        )?;

        let grok_auth = paths.home_dir.join(".grok/auth.json");
        atomic_write_bytes(&grok_auth, br#"{"xai::1":{"access_token":"tok-a"}}"#, 0o600)?;
        let acct_a = core.capture_current_account(Provider::GrokBuild, "Personal".to_owned())?;

        atomic_write_bytes(&grok_auth, br#"{"xai::2":{"access_token":"tok-b"}}"#, 0o600)?;
        let _acct_b = core.capture_current_account(Provider::GrokBuild, "Project".to_owned())?;

        // Cross-process visibility test: a second HeadroomCore instance over the same data dir
        // immediately sees accounts created by the first instance without clobbering.
        let cli_core = HeadroomCore::with_deps(paths.clone(), kc, proc_ctrl, rex_ctrl, usage)?;
        let cli_dash = cli_core.dashboard()?;
        let grok_card = cli_dash
            .providers
            .iter()
            .find(|c| c.provider == Provider::GrokBuild);
        assert_eq!(grok_card.map(|c| c.accounts.len()), Some(2));

        // Graceful quit refusal MUST abort safely without mutating auth.json!
        let err = core.switch_account(Provider::GrokBuild, acct_a.id.clone(), false);
        assert!(matches!(err, Err(CoreError::AppQuitTimedOut { .. })));
        let live_raw = fs_err::read_to_string(&grok_auth)?;
        assert!(live_raw.contains("tok-b"));

        // Explicit force_quit succeeds, restores tok-a, relaunches GUI app, restarts idle Rex pane.
        let outcome = core.switch_account(Provider::GrokBuild, "Personal".to_owned(), true)?;
        assert_eq!(outcome.restarted_gui_apps, vec!["Grok Build"]);
        assert_eq!(outcome.restarted_rex_panes.len(), 1);
        assert_eq!(outcome.restarted_rex_panes[0].block_id, "b-idle");
        assert_eq!(outcome.busy_rex_panes.len(), 1);
        assert_eq!(outcome.busy_rex_panes[0].block_id, "b-busy");
        assert!(fs_err::read_to_string(&grok_auth)?.contains("tok-a"));

        // Refreshing usage (18% <= 20% default Low threshold) should report UsageLevel::Low.
        let dash = core.refresh_usage(Some(Provider::GrokBuild), true)?;
        assert_eq!(dash.worst_level, UsageLevel::Low);

        // Raising/lowering global thresholds updates UsageLevel dynamically without per-account floors.
        let mut settings = dash.settings;
        settings.caution_threshold_percent = 50;
        settings.low_threshold_percent = 15;
        core.update_settings(settings)?;
        let updated_dash = core.dashboard()?;
        assert_eq!(updated_dash.worst_level, UsageLevel::Caution);

        Ok(())
    }

    #[test]
    fn isolated_antigravity_token_updates_parked_slot_and_rejects_email_mismatch() -> CoreResult<()>
    {
        use crate::providers::antigravity::{
            ANTIGRAVITY_KEYCHAIN_ACCOUNT, ANTIGRAVITY_KEYCHAIN_SERVICE,
            decode_antigravity_keyring_payload,
        };
        use crate::vault::read_slot_secret;

        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        let kc = Arc::new(MemoryKeychain::default());
        let proc_ctrl = Arc::new(FakeProcess::new(true, false));
        let rex_ctrl = Arc::new(FakeRex {
            panes: Vec::new(),
            restarted: Mutex::new(Vec::new()),
        });
        let usage = Arc::new(FakeUsage { remaining: 100.0 });
        let core = HeadroomCore::with_deps(paths.clone(), kc.clone(), proc_ctrl, rex_ctrl, usage)?;

        // Seed active and parked Antigravity slots plus an existing desktop session on the parked slot.
        kc.set_generic(
            ANTIGRAVITY_KEYCHAIN_SERVICE,
            ANTIGRAVITY_KEYCHAIN_ACCOUNT,
            "live-active-token",
        )?;
        let active_desktop = paths
            .home_dir
            .join("Library/Application Support/Antigravity/app_storage.json");
        atomic_write_bytes(
            &active_desktop,
            br#"{"agy.onboarding.lastLoginUsername":"active@example.com"}"#,
            0o600,
        )?;
        let active = core.capture_current_account(Provider::Antigravity, "Active".to_owned())?;

        // Seed a parked slot via state + preserved desktop file.
        let parked_desktop_file = paths
            .slot_vault_dir(Provider::Antigravity, "antigravity-parked")
            .join("desktop/app_storage.json");
        atomic_write_bytes(&parked_desktop_file, b"preserved-desktop-state", 0o600)?;
        core.with_locked_store(|state, _| {
            state.accounts.push(AccountRecord {
                id: "antigravity-parked".to_owned(),
                provider: Provider::Antigravity,
                label: "parked@example.com".to_owned(),
                email: Some("parked@example.com".to_owned()),
                external_account_id: None,
                plan_name: None,
                manual_reset_at_iso: None,
                is_active: false,
                captured_at_iso: "2026-12-22T00:00:00Z".to_owned(),
                last_used_at_iso: None,
                usage: UsageSnapshot::default(),
            });
            Ok(((), true, false))
        })?;

        let valid_token =
            br#"{"token":{"access_token":"parked-access","refresh_token":"parked-refresh"}}"#;

        // Wrong Google account must abort without touching the vault.
        let mismatch = core.save_isolated_antigravity_token(
            Some("parked@example.com"),
            valid_token,
            Some("active@example.com"),
        );
        assert!(mismatch.is_err());
        assert_eq!(
            read_slot_secret(
                &paths,
                kc.as_ref(),
                Provider::Antigravity,
                "antigravity-parked",
                "unified_credentials"
            )?,
            None
        );

        // Matching account saves encrypted unified_credentials while preserving desktop files,
        // active status, and live Keychain completely untouched.
        let updated = core.save_isolated_antigravity_token(
            Some("parked@example.com"),
            valid_token,
            Some("parked@example.com"),
        )?;
        assert_eq!(updated.id, "antigravity-parked");
        assert!(!updated.is_active);
        assert_eq!(fs::read(&parked_desktop_file)?, b"preserved-desktop-state");
        assert_eq!(
            kc.get_generic(ANTIGRAVITY_KEYCHAIN_SERVICE, ANTIGRAVITY_KEYCHAIN_ACCOUNT)?
                .as_deref(),
            Some("live-active-token")
        );

        let stored = read_slot_secret(
            &paths,
            kc.as_ref(),
            Provider::Antigravity,
            "antigravity-parked",
            "unified_credentials",
        )?;
        let (decoded, was_prefixed) = stored
            .as_deref()
            .and_then(decode_antigravity_keyring_payload)
            .ok_or_else(|| CoreError::Usage {
                message: "expected stored go-keyring-base64 payload".to_owned(),
            })?;
        assert!(was_prefixed);
        assert_eq!(decoded, valid_token);

        // Active slot remained active.
        let dash = core.dashboard()?;
        let agy_card = dash
            .providers
            .iter()
            .find(|c| c.provider == Provider::Antigravity);
        assert_eq!(
            agy_card.and_then(|c| c.active_account_id.as_deref()),
            Some(active.id.as_str())
        );

        // Isolated login with no --slot creates a new parked slot when email is unseen.
        let created = core.save_isolated_antigravity_token(
            None,
            br#"{"token":{"access_token":"third-access"}}"#,
            Some("third@example.com"),
        )?;
        assert!(!created.is_active);
        assert_eq!(created.label, "third@example.com");

        // Invalid token JSON is rejected.
        assert!(
            core.save_isolated_antigravity_token(Some("parked@example.com"), b"{}", None)
                .is_err()
        );

        Ok(())
    }
}
