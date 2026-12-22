#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::collections::HashMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fs_err as fs;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;

use crate::error::CoreResult;
use crate::model::{
    AccountRecord, ImportReport, PersistedState, Provider, QuotaWindow, QuotaWindowKind,
    UsageSnapshot, UsageStatus,
};
use crate::providers::adapter_for;
use crate::providers::claude::{CLAUDE_DESKTOP_LOGIN_FILES, claude_keychain_service};
use crate::providers::codex::extract_codex_metadata;
use crate::reserve::{next_reset_iso, tightest_remaining};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, copy_file_atomic, current_username,
    replace_dir_atomic, vault_keychain_service,
};

#[derive(Debug, Deserialize)]
struct CswapSequence {
    #[serde(rename = "activeAccountNumber")]
    active_account_number: Option<u32>,
    #[serde(default)]
    accounts: HashMap<String, CswapAccount>,
}

#[derive(Debug, Deserialize)]
struct CswapAccount {
    email: String,
    uuid: Option<String>,
    #[serde(rename = "organizationName")]
    organization_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CodexRegistry {
    active_account_key: Option<String>,
    #[serde(default)]
    accounts: Vec<CodexRegistryAccount>,
}

#[derive(Debug, Deserialize)]
struct CodexRegistryAccount {
    account_key: String,
    chatgpt_account_id: Option<String>,
    email: Option<String>,
    alias: Option<String>,
    plan: Option<String>,
    last_usage: Option<CodexLastUsage>,
    last_usage_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct CodexLastUsage {
    primary: Option<CodexUsageWindow>,
    secondary: Option<CodexUsageWindow>,
    plan_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CodexUsageWindow {
    used_percent: Option<f64>,
    window_minutes: Option<u64>,
    resets_at: Option<i64>,
}

pub fn run_all_importers(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    state: &mut PersistedState,
) -> CoreResult<ImportReport> {
    let mut report = ImportReport {
        claude_cli_imported: 0,
        claude_desktop_imported: 0,
        codex_imported: 0,
        antigravity_imported: 0,
        grok_build_imported: 0,
        skipped_existing: 0,
        warnings: Vec::new(),
    };

    import_cswap(paths, keychain, state, &mut report)?;
    import_cdswap(paths, state, &mut report)?;
    import_codex_auth(paths, keychain, state, &mut report)?;
    import_active_provider_if_empty(paths, keychain, state, Provider::Antigravity, &mut report);
    import_active_provider_if_empty(paths, keychain, state, Provider::GrokBuild, &mut report);

    Ok(report)
}

fn import_active_provider_if_empty(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    state: &mut PersistedState,
    provider: Provider,
    report: &mut ImportReport,
) {
    if state.accounts.iter().any(|a| a.provider == provider) {
        report.skipped_existing += 1;
        return;
    }

    let seed = format!("{}-current", provider.slug());
    let slot_id = make_unique_slot_id(&state.accounts, provider, &seed);
    let adapter = adapter_for(provider);
    let Ok(meta) = adapter.capture_current(paths, keychain, &slot_id) else {
        return;
    };

    let label = meta
        .suggested_label
        .clone()
        .or_else(|| meta.email.clone())
        .unwrap_or_else(|| format!("{} Current", provider.display_name()));

    let now = now_iso();
    state.accounts.push(AccountRecord {
        id: slot_id,
        provider,
        label,
        email: meta.email,
        external_account_id: meta.external_account_id,
        plan_name: meta.plan_name,
        reserve_floor_percent: 0,
        manual_reset_at_iso: None,
        is_active: true,
        captured_at_iso: now.clone(),
        last_used_at_iso: Some(now),
        usage: UsageSnapshot::default(),
        last_notified_reset_key: None,
        alert_armed: true,
    });

    match provider {
        Provider::Antigravity => report.antigravity_imported += 1,
        Provider::GrokBuild => report.grok_build_imported += 1,
        Provider::Claude | Provider::Codex => {}
    }
}

fn make_unique_slot_id(accounts: &[AccountRecord], provider: Provider, seed: &str) -> String {
    let clean: String = seed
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
    let base_part = if trimmed.is_empty() { "slot" } else { trimmed };
    let short: String = base_part.chars().take(36).collect();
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

fn now_iso() -> String {
    Timestamp::now().to_string()
}

fn import_cswap(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    state: &mut PersistedState,
    report: &mut ImportReport,
) -> CoreResult<()> {
    let backup_dir = paths.home_dir.join(".claude-swap-backup");
    let seq_path = backup_dir.join("sequence.json");
    if !seq_path.exists() {
        return Ok(());
    }

    let raw = fs::read(&seq_path)?;
    let seq: CswapSequence = match serde_json::from_slice(&raw) {
        Ok(parsed) => parsed,
        Err(err) => {
            report.warnings.push(format!(
                "Could not parse ~/.claude-swap-backup/sequence.json: {err}"
            ));
            return Ok(());
        }
    };

    let mut ordered: Vec<(u32, CswapAccount)> = seq
        .accounts
        .into_iter()
        .filter_map(|(k, v)| k.parse::<u32>().ok().map(|n| (n, v)))
        .collect();
    ordered.sort_by_key(|(n, _)| *n);

    for (num, acct) in ordered {
        let already_exists = state.accounts.iter().any(|existing| {
            existing.provider == Provider::Claude
                && (existing.email.as_deref() == Some(acct.email.as_str())
                    || (acct.uuid.is_some() && existing.external_account_id == acct.uuid))
        });
        if already_exists {
            report.skipped_existing += 1;
            continue;
        }

        let slot_id = make_unique_slot_id(&state.accounts, Provider::Claude, &acct.email);
        let slot_dir = paths.slot_vault_dir(Provider::Claude, &slot_id);
        fs::create_dir_all(&slot_dir)?;

        // Import oauthAccount config snapshot if present.
        let cfg_src = backup_dir
            .join("configs")
            .join(format!(".claude-config-{num}-{}.json", acct.email));
        if cfg_src.is_file()
            && let Ok(bytes) = fs::read(&cfg_src)
            && let Ok(val) = serde_json::from_slice::<Value>(&bytes)
        {
            let oauth_obj = val.get("oauthAccount").unwrap_or(&val);
            let out = serde_json::to_vec_pretty(oauth_obj)?;
            atomic_write_bytes(&slot_dir.join("oauth-account.json"), &out, 0o600)?;
        }

        let is_active = seq.active_account_number == Some(num);
        let mut creds_imported = false;

        // If active, pull live CLI credentials directly from Keychain so we don't depend on cswap's wrapper cipher.
        if is_active {
            let live_service = claude_keychain_service();
            if let Ok(Some(secret)) = keychain.get_generic(&live_service, &current_username()) {
                let vault_service = vault_keychain_service(Provider::Claude, &slot_id);
                keychain.set_generic(&vault_service, "oauth_credentials", &secret)?;
                creds_imported = true;
            }
        }

        // Also try plaintext JSON fallback in cswap's credentials directory.
        if !creds_imported {
            let cred_src = backup_dir
                .join("credentials")
                .join(format!(".creds-{num}-{}.enc", acct.email));
            if cred_src.is_file()
                && let Ok(text) = fs::read_to_string(&cred_src)
                && text.trim_start().starts_with('{')
            {
                let vault_service = vault_keychain_service(Provider::Claude, &slot_id);
                keychain.set_generic(&vault_service, "oauth_credentials", &text)?;
                creds_imported = true;
            }
        }

        if !creds_imported {
            report.warnings.push(format!(
                "Imported Claude profile '{}' metadata from cswap; its parked CLI credentials are encrypted by cswap — switch to it once or run `claude auth login` and recapture to store CLI OAuth tokens in Headroom.",
                acct.email
            ));
        }

        if is_active {
            for existing in state
                .accounts
                .iter_mut()
                .filter(|a| a.provider == Provider::Claude)
            {
                existing.is_active = false;
            }
        }

        state.accounts.push(AccountRecord {
            id: slot_id,
            provider: Provider::Claude,
            label: acct.email.clone(),
            email: Some(acct.email),
            external_account_id: acct.uuid,
            plan_name: acct.organization_name,
            reserve_floor_percent: 0,
            manual_reset_at_iso: None,
            is_active,
            captured_at_iso: now_iso(),
            last_used_at_iso: is_active.then(now_iso),
            usage: UsageSnapshot::default(),
            last_notified_reset_key: None,
            alert_armed: true,
        });
        report.claude_cli_imported += 1;
    }

    Ok(())
}

fn import_cdswap(
    paths: &StorePaths,
    state: &mut PersistedState,
    report: &mut ImportReport,
) -> CoreResult<()> {
    let logins_dir = paths
        .home_dir
        .join(".local")
        .join("state")
        .join("cdswap")
        .join("logins");
    if !logins_dir.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(&logins_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let account_uuid = entry.file_name().to_string_lossy().into_owned();
        let src_dir = entry.path();

        // Match an existing Claude account by external_account_id (UUID) if present.
        let existing_slot = state
            .accounts
            .iter()
            .find(|a| {
                a.provider == Provider::Claude
                    && a.external_account_id.as_deref() == Some(account_uuid.as_str())
            })
            .map(|a| a.id.clone());

        let slot_id = if let Some(id) = existing_slot {
            id
        } else {
            let short_uuid: String = account_uuid.chars().take(8).collect();
            let id = make_unique_slot_id(
                &state.accounts,
                Provider::Claude,
                &format!("desktop-{short_uuid}"),
            );
            state.accounts.push(AccountRecord {
                id: id.clone(),
                provider: Provider::Claude,
                label: format!("Claude ({short_uuid})"),
                email: None,
                external_account_id: Some(account_uuid.clone()),
                plan_name: None,
                reserve_floor_percent: 0,
                manual_reset_at_iso: None,
                is_active: false,
                captured_at_iso: now_iso(),
                last_used_at_iso: None,
                usage: UsageSnapshot::default(),
                last_notified_reset_key: None,
                alert_armed: true,
            });
            id
        };

        let dst_dir = paths
            .slot_vault_dir(Provider::Claude, &slot_id)
            .join("desktop");
        if dst_dir.join("config-keys.json").exists() || dst_dir.join("Cookies").exists() {
            report.skipped_existing += 1;
            continue;
        }
        fs::create_dir_all(&dst_dir)?;

        let cfg_keys = src_dir.join("config-keys.json");
        if cfg_keys.is_file() {
            copy_file_atomic(&cfg_keys, &dst_dir.join("config-keys.json"))?;
        }
        for file in CLAUDE_DESKTOP_LOGIN_FILES {
            let src = src_dir.join(file);
            if src.is_file() {
                copy_file_atomic(&src, &dst_dir.join(file))?;
            }
        }
        let idb = src_dir.join("IndexedDB");
        if idb.is_dir() {
            replace_dir_atomic(&idb, &dst_dir.join("IndexedDB"))?;
        }

        report.claude_desktop_imported += 1;
    }

    Ok(())
}

fn find_codex_auth_file(accounts_dir: &Path, account_key: &str) -> Option<std::path::PathBuf> {
    let encoded = URL_SAFE_NO_PAD.encode(account_key.as_bytes());
    let candidate = accounts_dir.join(format!("{encoded}.auth.json"));
    if candidate.is_file() {
        return Some(candidate);
    }
    let std_encoded = base64::engine::general_purpose::STANDARD.encode(account_key.as_bytes());
    let std_candidate = accounts_dir.join(format!("{std_encoded}.auth.json"));
    if std_candidate.is_file() {
        return Some(std_candidate);
    }
    None
}

fn import_codex_auth(
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    state: &mut PersistedState,
    report: &mut ImportReport,
) -> CoreResult<()> {
    let accounts_dir = paths.home_dir.join(".codex").join("accounts");
    let reg_path = accounts_dir.join("registry.json");
    if !reg_path.exists() {
        return Ok(());
    }

    let raw = fs::read(&reg_path)?;
    let reg: CodexRegistry = match serde_json::from_slice(&raw) {
        Ok(parsed) => parsed,
        Err(err) => {
            report.warnings.push(format!(
                "Could not parse ~/.codex/accounts/registry.json: {err}"
            ));
            return Ok(());
        }
    };

    for acct in reg.accounts {
        let label = acct
            .alias
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| acct.email.clone())
            .unwrap_or_else(|| acct.account_key.clone());

        let already_exists = state.accounts.iter().any(|existing| {
            if existing.provider != Provider::Codex {
                return false;
            }
            match (
                existing.external_account_id.as_deref(),
                acct.chatgpt_account_id.as_deref(),
            ) {
                (Some(a), Some(b)) => a == b,
                _ => acct.email.is_some() && existing.email == acct.email,
            }
        });
        if already_exists {
            report.skipped_existing += 1;
            continue;
        }

        let is_active = reg.active_account_key.as_deref() == Some(acct.account_key.as_str());
        let auth_file = find_codex_auth_file(&accounts_dir, &acct.account_key).or_else(|| {
            if is_active {
                let live = paths.home_dir.join(".codex").join("auth.json");
                live.is_file().then_some(live)
            } else {
                None
            }
        });

        let Some(auth_path) = auth_file else {
            report.warnings.push(format!(
                "Skipped Codex account '{label}': matching .auth.json file not found"
            ));
            continue;
        };

        let auth_raw = fs::read_to_string(&auth_path)?;
        let meta = extract_codex_metadata(&auth_raw);
        let slot_id = make_unique_slot_id(&state.accounts, Provider::Codex, &label);
        let vault_service = vault_keychain_service(Provider::Codex, &slot_id);
        keychain.set_generic(&vault_service, "auth_json", &auth_raw)?;

        let mut windows = Vec::new();
        if let Some(last) = &acct.last_usage {
            if let Some(p) = &last.primary
                && let Some(used) = p.used_percent
            {
                windows.push(QuotaWindow {
                    id: "codex-5h".to_owned(),
                    label: "5-hour".to_owned(),
                    kind: if p.window_minutes.unwrap_or(300) <= 360 {
                        QuotaWindowKind::FiveHour
                    } else {
                        QuotaWindowKind::Weekly
                    },
                    remaining_percent: (100.0 - used).clamp(0.0, 100.0),
                    resets_at_iso: p
                        .resets_at
                        .and_then(|ts| Timestamp::from_second(ts).ok())
                        .map(|t| t.to_string()),
                });
            }
            if let Some(s) = &last.secondary
                && let Some(used) = s.used_percent
            {
                windows.push(QuotaWindow {
                    id: "codex-weekly".to_owned(),
                    label: "Weekly".to_owned(),
                    kind: QuotaWindowKind::Weekly,
                    remaining_percent: (100.0 - used).clamp(0.0, 100.0),
                    resets_at_iso: s
                        .resets_at
                        .and_then(|ts| Timestamp::from_second(ts).ok())
                        .map(|t| t.to_string()),
                });
            }
        }

        let tightest = tightest_remaining(&windows);
        let next_reset = next_reset_iso(&windows, None);
        let usage = if windows.is_empty() {
            UsageSnapshot::default()
        } else {
            UsageSnapshot {
                status: UsageStatus::Cached,
                windows,
                tightest_remaining_percent: tightest,
                next_reset_at_iso: next_reset,
                fetched_at_iso: acct
                    .last_usage_at
                    .and_then(|ts| Timestamp::from_second(ts).ok())
                    .map(|t| t.to_string()),
                plan_name: acct
                    .last_usage
                    .as_ref()
                    .and_then(|u| u.plan_type.clone())
                    .or_else(|| acct.plan.clone()),
                error_message: None,
                backoff_until_iso: None,
                available_resets_count: 0,
                reset_credits: Vec::new(),
            }
        };

        if is_active {
            for existing in state
                .accounts
                .iter_mut()
                .filter(|a| a.provider == Provider::Codex)
            {
                existing.is_active = false;
            }
        }

        state.accounts.push(AccountRecord {
            id: slot_id,
            provider: Provider::Codex,
            label,
            email: acct.email.or(meta.email),
            external_account_id: acct.chatgpt_account_id.or(meta.external_account_id),
            plan_name: acct.plan.or(meta.plan_name),
            reserve_floor_percent: 0,
            manual_reset_at_iso: None,
            is_active,
            captured_at_iso: now_iso(),
            last_used_at_iso: is_active.then(now_iso),
            usage,
            last_notified_reset_key: None,
            alert_armed: true,
        });
        report.codex_imported += 1;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryKeychain;

    #[test]
    fn imports_cswap_cdswap_and_codex_auth_idempotently() -> CoreResult<()> {
        let tmp = tempfile::tempdir()?;
        let paths = StorePaths::new(tmp.path().join("data"), tmp.path().join("home"));
        paths.ensure_layout()?;
        let kc = MemoryKeychain::default();

        // Seed cswap
        let cswap_dir = paths.home_dir.join(".claude-swap-backup");
        fs::create_dir_all(cswap_dir.join("configs"))?;
        fs::create_dir_all(cswap_dir.join("credentials"))?;
        atomic_write_bytes(
            &cswap_dir.join("sequence.json"),
            br#"{"activeAccountNumber":1,"accounts":{"1":{"email":"me@example.com","uuid":"uuid-1","organizationName":"Personal Max"}}}"#,
            0o600,
        )?;
        atomic_write_bytes(
            &cswap_dir.join("configs/.claude-config-1-me@example.com.json"),
            br#"{"oauthAccount":{"emailAddress":"me@example.com","accountUuid":"uuid-1"}}"#,
            0o600,
        )?;
        kc.set_generic(
            "Claude Code-credentials",
            &current_username(),
            r#"{"claudeAiOauth":{"accessToken":"tok"}}"#,
        )?;

        // Seed cdswap matching uuid-1
        let desktop_login_dir = paths.home_dir.join(".local/state/cdswap/logins/uuid-1");
        fs::create_dir_all(&desktop_login_dir)?;
        atomic_write_bytes(&desktop_login_dir.join("Cookies"), b"cookie-1", 0o600)?;

        // Seed codex-auth
        let codex_dir = paths.home_dir.join(".codex/accounts");
        fs::create_dir_all(&codex_dir)?;
        let key = "acct-1";
        let key_b64 = URL_SAFE_NO_PAD.encode(key.as_bytes());
        atomic_write_bytes(
            &codex_dir.join("registry.json"),
            br#"{"active_account_key":"acct-1","accounts":[{"account_key":"acct-1","chatgpt_account_id":"cgpt-1","email":"codex@example.com","alias":"Personal Codex","plan":"plus"}]}"#,
            0o600,
        )?;
        atomic_write_bytes(
            &codex_dir.join(format!("{key_b64}.auth.json")),
            br#"{"auth_mode":"chatgpt","tokens":{"access_token":"t","account_id":"cgpt-1"}}"#,
            0o600,
        )?;

        let mut state = PersistedState::default();
        let first_report = run_all_importers(&paths, &kc, &mut state)?;
        assert_eq!(first_report.claude_cli_imported, 1);
        assert_eq!(first_report.claude_desktop_imported, 1);
        assert_eq!(first_report.codex_imported, 1);
        assert_eq!(state.accounts.len(), 2);

        // Second run must be idempotent.
        let second_report = run_all_importers(&paths, &kc, &mut state)?;
        assert_eq!(second_report.claude_cli_imported, 0);
        assert_eq!(second_report.claude_desktop_imported, 0);
        assert_eq!(second_report.codex_imported, 0);
        assert!(second_report.skipped_existing >= 3);
        assert_eq!(state.accounts.len(), 2);

        Ok(())
    }
}
