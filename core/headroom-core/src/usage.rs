#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use std::process::Command;
use std::sync::Once;
use std::time::Duration;

use fs_err as fs;
use jiff::{Span, Timestamp};
use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::Value;

use crate::error::CoreResult;
use crate::model::{
    AccountRecord, Provider, QuotaWindow, QuotaWindowKind, ResetOutcome, UsageSnapshot, UsageStatus,
};
use crate::process::resolve_cli_binary;
use crate::providers::claude::claude_keychain_service;
use crate::providers::codex::codex_auth_path;
use crate::providers::grok_build::grok_auth_path;
use crate::reserve::{next_reset_iso, tightest_remaining};
use crate::resets::{
    CLAUDE_CODE_USER_AGENT, fetch_codex_reset_credits, fetch_grok_reset_credits,
    parse_claude_reset_credits, parse_codex_reset_credits, redeem_reset_for_account,
};
use crate::store::{
    KeychainStore, StorePaths, atomic_write_bytes, current_username, vault_keychain_service,
};

const HTTP_TIMEOUT: Duration = Duration::from_secs(12);
const RATE_LIMIT_BACKOFF_MINUTES: i64 = 15;

static TLS_PROVIDER_INIT: Once = Once::new();

fn ensure_tls_crypto_provider() {
    TLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

pub trait UsageFetcher: Send + Sync {
    fn fetch_account_usage(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        force: bool,
        max_age_seconds: u32,
    ) -> UsageSnapshot;

    fn redeem_reset(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        credit_id: Option<&str>,
    ) -> CoreResult<ResetOutcome>;
}

#[derive(Debug)]
pub struct LiveUsageFetcher {
    client: Client,
}

impl Default for LiveUsageFetcher {
    fn default() -> Self {
        ensure_tls_crypto_provider();
        let client = Client::builder()
            .timeout(HTTP_TIMEOUT)
            .user_agent("headroom/0.1.0")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }
}

impl LiveUsageFetcher {
    fn is_in_backoff(snapshot: &UsageSnapshot, now: Timestamp) -> bool {
        snapshot
            .backoff_until_iso
            .as_deref()
            .and_then(|s| s.parse::<Timestamp>().ok())
            .is_some_and(|until| now < until)
    }

    fn is_fresh(snapshot: &UsageSnapshot, now: Timestamp, max_age_seconds: u32) -> bool {
        if snapshot.status != UsageStatus::Ok {
            return false;
        }
        let Some(fetched) = snapshot
            .fetched_at_iso
            .as_deref()
            .and_then(|s| s.parse::<Timestamp>().ok())
        else {
            return false;
        };
        let elapsed_secs = now.as_second().saturating_sub(fetched.as_second());
        elapsed_secs < i64::from(max_age_seconds)
    }

    fn preserve_with_error(
        previous: &UsageSnapshot,
        status: UsageStatus,
        message: String,
        backoff_until: Option<String>,
        manual_reset: Option<&str>,
    ) -> UsageSnapshot {
        let windows = previous.windows.clone();
        let tightest = tightest_remaining(&windows).or(previous.tightest_remaining_percent);
        let next_reset = next_reset_iso(&windows, manual_reset);
        UsageSnapshot {
            status: if status == UsageStatus::Unavailable && !windows.is_empty() {
                UsageStatus::Cached
            } else {
                status
            },
            windows,
            tightest_remaining_percent: tightest,
            next_reset_at_iso: next_reset,
            fetched_at_iso: previous.fetched_at_iso.clone(),
            plan_name: previous.plan_name.clone(),
            error_message: Some(message),
            backoff_until_iso: backoff_until,
            available_resets_count: previous.available_resets_count,
            reset_credits: previous.reset_credits.clone(),
        }
    }

    fn fetch_claude(
        &self,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        now: Timestamp,
    ) -> UsageSnapshot {
        let vault_service = vault_keychain_service(Provider::Claude, &account.id);
        let live_secret = if account.is_active {
            keychain
                .get_generic(&claude_keychain_service(), &current_username())
                .ok()
                .flatten()
        } else {
            None
        };
        let secret = live_secret.or_else(|| {
            keychain
                .get_generic(&vault_service, "oauth_credentials")
                .ok()
                .flatten()
        });

        let Some(raw) = secret else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "No Claude OAuth token stored in vault".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let Some(access_token) = extract_claude_access_token(&raw) else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "Claude Keychain entry missing claudeAiOauth access token".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let resp = self
            .client
            .get("https://api.anthropic.com/api/oauth/usage?cedar_ember=1&at_wall=1&skip_spend=1")
            .bearer_auth(access_token)
            .header("anthropic-beta", "oauth-2025-04-20")
            .header("User-Agent", CLAUDE_CODE_USER_AGENT)
            .send();

        match resp {
            Ok(r) if r.status().as_u16() == 429 => {
                let until = now
                    .checked_add(Span::new().minutes(RATE_LIMIT_BACKOFF_MINUTES))
                    .ok()
                    .map(|t| t.to_string());
                Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::RateLimited,
                    "Claude usage endpoint rate-limited (HTTP 429); backing off 15m".to_owned(),
                    until,
                    account.manual_reset_at_iso.as_deref(),
                )
            }
            Ok(r) if r.status().is_success() => match r.json::<Value>() {
                Ok(json) => {
                    parse_claude_usage_json(&json, now, account.manual_reset_at_iso.as_deref())
                }
                Err(err) => Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::Unavailable,
                    format!("Failed to parse Claude usage JSON: {err}"),
                    None,
                    account.manual_reset_at_iso.as_deref(),
                ),
            },
            Ok(r) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!(
                    "Claude usage endpoint returned HTTP {}",
                    r.status().as_u16()
                ),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
            Err(err) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!("Claude usage request failed: {err}"),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
        }
    }

    fn fetch_codex(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        now: Timestamp,
    ) -> UsageSnapshot {
        let vault_service = vault_keychain_service(Provider::Codex, &account.id);
        let live_secret = if account.is_active {
            fs::read_to_string(codex_auth_path(paths)).ok()
        } else {
            None
        };
        let secret = live_secret.or_else(|| {
            keychain
                .get_generic(&vault_service, "auth_json")
                .ok()
                .flatten()
        });

        let Some(raw) = secret else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "No Codex auth.json stored in vault".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "Invalid Codex auth JSON".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let Some(token) = val
            .get("tokens")
            .and_then(|t| t.get("access_token"))
            .and_then(Value::as_str)
        else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "Codex auth JSON missing access_token".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let acct_id = val
            .get("tokens")
            .and_then(|t| t.get("account_id"))
            .and_then(Value::as_str);
        let mut req = self
            .client
            .get("https://chatgpt.com/backend-api/wham/usage")
            .bearer_auth(token);
        if let Some(id) = acct_id {
            req = req.header("ChatGPT-Account-Id", id);
        }

        match req.send() {
            Ok(r) if r.status().as_u16() == 429 => {
                let until = now
                    .checked_add(Span::new().minutes(RATE_LIMIT_BACKOFF_MINUTES))
                    .ok()
                    .map(|t| t.to_string());
                Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::RateLimited,
                    "Codex usage endpoint rate-limited (HTTP 429); backing off 15m".to_owned(),
                    until,
                    account.manual_reset_at_iso.as_deref(),
                )
            }
            Ok(r) if r.status().is_success() => match r.json::<Value>() {
                Ok(json) => {
                    let details = fetch_codex_reset_credits(&self.client, token, acct_id);
                    let mut snap =
                        parse_codex_usage_json(&json, now, account.manual_reset_at_iso.as_deref());
                    let (count, credits) = parse_codex_reset_credits(&json, details.as_ref());
                    snap.available_resets_count = count;
                    snap.reset_credits = credits;
                    snap
                }
                Err(err) => Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::Unavailable,
                    format!("Failed to parse Codex usage JSON: {err}"),
                    None,
                    account.manual_reset_at_iso.as_deref(),
                ),
            },
            Ok(r) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!("Codex usage endpoint returned HTTP {}", r.status().as_u16()),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
            Err(err) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!("Codex usage request failed: {err}"),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
        }
    }

    fn fetch_antigravity(account: &AccountRecord, now: Timestamp) -> UsageSnapshot {
        if !account.is_active {
            // Antigravity CLI queries the active desktop/CLI session; parked slots preserve cached telemetry.
            return Self::preserve_with_error(
                &account.usage,
                if account.usage.windows.is_empty() {
                    UsageStatus::Unavailable
                } else {
                    UsageStatus::Cached
                },
                "Parked Antigravity account shows last cached usage".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        }

        let Some(agy_bin) = resolve_cli_binary("agy") else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "agy CLI not found on PATH".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let output = Command::new(agy_bin).args(["usage", "--json"]).output();
        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                match parse_agy_usage_json(&stdout, now, account.manual_reset_at_iso.as_deref()) {
                    Ok(snap) => snap,
                    Err(msg) => Self::preserve_with_error(
                        &account.usage,
                        UsageStatus::Unavailable,
                        msg,
                        None,
                        account.manual_reset_at_iso.as_deref(),
                    ),
                }
            }
            Ok(out) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!(
                    "agy usage --json failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
            Err(err) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!("Failed to execute agy usage --json: {err}"),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
        }
    }

    fn fetch_grok_build(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        now: Timestamp,
    ) -> UsageSnapshot {
        let vault_service = vault_keychain_service(Provider::GrokBuild, &account.id);
        let live_secret = if account.is_active {
            fs::read_to_string(grok_auth_path(paths)).ok()
        } else {
            None
        };
        let secret = live_secret.or_else(|| {
            keychain
                .get_generic(&vault_service, "auth_json")
                .ok()
                .flatten()
        });

        let Some(raw) = secret else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "No ~/.grok/auth.json stored in vault".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        let Some(mut token) = extract_grok_access_token(&raw) else {
            return Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                "Grok auth.json missing access token".to_owned(),
                None,
                account.manual_reset_at_iso.as_deref(),
            );
        };

        // Proactively refresh if expires_at has passed.
        if grok_token_is_expired(&raw, now)
            && let Some((fresh_token, updated_raw)) =
                refresh_grok_oidc_token(&self.client, &raw, now)
        {
            token = fresh_token;
            let _ = keychain.set_generic(&vault_service, "auth_json", &updated_raw);
            if account.is_active {
                let _ = atomic_write_bytes(&grok_auth_path(paths), updated_raw.as_bytes(), 0o600);
            }
        }

        let mut credits_resp = self
            .client
            .get("https://cli-chat-proxy.grok.com/v1/billing?format=credits")
            .bearer_auth(&token)
            .send();

        // Retry once with refreshed OIDC token on HTTP 401.
        if let Ok(ref r) = credits_resp
            && r.status().as_u16() == 401
            && let Some((fresh_token, updated_raw)) =
                refresh_grok_oidc_token(&self.client, &raw, now)
        {
            token = fresh_token;
            let _ = keychain.set_generic(&vault_service, "auth_json", &updated_raw);
            if account.is_active {
                let _ = atomic_write_bytes(&grok_auth_path(paths), updated_raw.as_bytes(), 0o600);
            }
            credits_resp = self
                .client
                .get("https://cli-chat-proxy.grok.com/v1/billing?format=credits")
                .bearer_auth(&token)
                .send();
        }

        match credits_resp {
            Ok(r) if r.status().as_u16() == 429 => {
                let until = now
                    .checked_add(Span::new().minutes(RATE_LIMIT_BACKOFF_MINUTES))
                    .ok()
                    .map(|t| t.to_string());
                Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::RateLimited,
                    "Grok billing endpoint rate-limited (HTTP 429); backing off 15m".to_owned(),
                    until,
                    account.manual_reset_at_iso.as_deref(),
                )
            }
            Ok(r) if r.status().is_success() => match r.json::<Value>() {
                Ok(credits_json) => {
                    let monthly_json = self
                        .client
                        .get("https://cli-chat-proxy.grok.com/v1/billing")
                        .bearer_auth(&token)
                        .send()
                        .ok()
                        .filter(|mr| mr.status().is_success())
                        .and_then(|mr| mr.json::<Value>().ok());

                    let mut snap = parse_grok_usage_json(
                        &credits_json,
                        monthly_json.as_ref(),
                        now,
                        account.manual_reset_at_iso.as_deref(),
                    );
                    let (resets_count, reset_credits) =
                        fetch_grok_reset_credits(&self.client, &token);
                    snap.available_resets_count = resets_count;
                    snap.reset_credits = reset_credits;
                    snap
                }
                Err(err) => Self::preserve_with_error(
                    &account.usage,
                    UsageStatus::Unavailable,
                    format!("Failed to parse Grok billing JSON: {err}"),
                    None,
                    account.manual_reset_at_iso.as_deref(),
                ),
            },
            Ok(r) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!(
                    "Grok billing endpoint returned HTTP {}",
                    r.status().as_u16()
                ),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
            Err(err) => Self::preserve_with_error(
                &account.usage,
                UsageStatus::Unavailable,
                format!("Grok billing request failed: {err}"),
                None,
                account.manual_reset_at_iso.as_deref(),
            ),
        }
    }
}

impl UsageFetcher for LiveUsageFetcher {
    fn fetch_account_usage(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        force: bool,
        max_age_seconds: u32,
    ) -> UsageSnapshot {
        let now = Timestamp::now();
        if !force {
            if Self::is_in_backoff(&account.usage, now) {
                return account.usage.clone();
            }
            if Self::is_fresh(&account.usage, now, max_age_seconds) {
                return account.usage.clone();
            }
        }

        match account.provider {
            Provider::Claude => self.fetch_claude(keychain, account, now),
            Provider::Codex => self.fetch_codex(paths, keychain, account, now),
            Provider::Antigravity => Self::fetch_antigravity(account, now),
            Provider::GrokBuild => self.fetch_grok_build(paths, keychain, account, now),
        }
    }

    fn redeem_reset(
        &self,
        paths: &StorePaths,
        keychain: &dyn KeychainStore,
        account: &AccountRecord,
        credit_id: Option<&str>,
    ) -> CoreResult<ResetOutcome> {
        redeem_reset_for_account(&self.client, paths, keychain, account, credit_id)
    }
}

fn extract_claude_access_token(raw: &str) -> Option<String> {
    let val: Value = serde_json::from_str(raw).ok()?;
    val.get("claudeAiOauth")
        .and_then(|o| o.get("accessToken"))
        .and_then(Value::as_str)
        .or_else(|| val.get("accessToken").and_then(Value::as_str))
        .map(ToOwned::to_owned)
}

fn extract_grok_access_token(raw: &str) -> Option<String> {
    let Value::Object(map) = serde_json::from_str::<Value>(raw).ok()? else {
        return None;
    };
    for entry in map.values() {
        if let Some(tok) = entry
            .get("key")
            .or_else(|| entry.get("access_token"))
            .or_else(|| entry.get("accessToken"))
            .or_else(|| entry.get("token"))
            .and_then(Value::as_str)
        {
            return Some(tok.to_owned());
        }
    }
    None
}

fn grok_token_is_expired(raw: &str, now: Timestamp) -> bool {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    for entry in map.values() {
        if let Some(exp_str) = entry.get("expires_at").and_then(Value::as_str)
            && let Ok(exp_ts) = exp_str.parse::<Timestamp>()
        {
            return now.as_second() + 300 >= exp_ts.as_second();
        }
    }
    false
}

fn refresh_grok_oidc_token(client: &Client, raw: &str, now: Timestamp) -> Option<(String, String)> {
    let mut root: Value = serde_json::from_str(raw).ok()?;
    let map = root.as_object_mut()?;
    let (_k, entry) = map.iter_mut().next()?;
    let obj = entry.as_object_mut()?;

    let refresh_token = obj
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())?
        .to_owned();
    let issuer = obj
        .get("oidc_issuer")
        .and_then(Value::as_str)
        .unwrap_or("https://auth.x.ai")
        .trim_end_matches('/')
        .to_owned();
    let client_id = obj
        .get("oidc_client_id")
        .and_then(Value::as_str)
        .unwrap_or("b1a00492-073a-47ea-816f-4c329264a828")
        .to_owned();

    let token_url = format!("{issuer}/oauth2/token");
    let resp = client
        .post(&token_url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id.as_str()),
            ("refresh_token", refresh_token.as_str()),
        ])
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().ok()?;
    let new_access = body.get("access_token").and_then(Value::as_str)?.to_owned();
    let new_refresh = body
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let expires_in = body
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600);

    obj.insert("key".to_owned(), Value::String(new_access.clone()));
    if let Some(rt) = new_refresh {
        obj.insert("refresh_token".to_owned(), Value::String(rt));
    }
    if let Ok(new_exp) = now.checked_add(Span::new().seconds(expires_in)) {
        obj.insert("expires_at".to_owned(), Value::String(new_exp.to_string()));
    }

    let updated_raw = serde_json::to_string_pretty(&root).ok()?;
    Some((new_access, updated_raw))
}

pub fn parse_claude_usage_json(
    json: &Value,
    now: Timestamp,
    manual_reset: Option<&str>,
) -> UsageSnapshot {
    let mut windows = Vec::new();
    let specs = [
        ("five_hour", "5-hour", QuotaWindowKind::FiveHour),
        ("seven_day", "Weekly", QuotaWindowKind::Weekly),
        (
            "seven_day_sonnet",
            "Weekly (Sonnet)",
            QuotaWindowKind::Weekly,
        ),
        ("seven_day_opus", "Weekly (Opus)", QuotaWindowKind::Weekly),
    ];

    for (key, label, kind) in specs {
        if let Some(obj) = json.get(key).and_then(Value::as_object)
            && let Some(util) = obj.get("utilization").and_then(Value::as_f64)
        {
            let resets_at = obj
                .get("resets_at")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            windows.push(QuotaWindow {
                id: format!("claude-{key}"),
                label: label.to_owned(),
                kind,
                remaining_percent: (100.0 - util).clamp(0.0, 100.0),
                resets_at_iso: resets_at,
            });
        }
    }

    let tightest = tightest_remaining(&windows);
    let next_reset = next_reset_iso(&windows, manual_reset);
    let (available_resets_count, reset_credits) = parse_claude_reset_credits(json);
    UsageSnapshot {
        status: if windows.is_empty() {
            UsageStatus::Unavailable
        } else {
            UsageStatus::Ok
        },
        windows,
        tightest_remaining_percent: tightest,
        next_reset_at_iso: next_reset,
        fetched_at_iso: Some(now.to_string()),
        plan_name: None,
        error_message: None,
        backoff_until_iso: None,
        available_resets_count,
        reset_credits,
    }
}

pub fn parse_codex_usage_json(
    json: &Value,
    now: Timestamp,
    manual_reset: Option<&str>,
) -> UsageSnapshot {
    let mut windows = Vec::new();
    let rate_limit = json.get("rate_limit").unwrap_or(json);

    let parse_window =
        |obj: &Value, id: &str, default_label: &str, default_kind: QuotaWindowKind| {
            let used = obj.get("used_percent").and_then(Value::as_f64)?;
            let reset_iso = obj
                .get("reset_at")
                .and_then(Value::as_i64)
                .and_then(|s| Timestamp::from_second(s).ok())
                .map(|t| t.to_string())
                .or_else(|| {
                    obj.get("reset_after_seconds")
                        .and_then(Value::as_i64)
                        .and_then(|secs| now.checked_add(Span::new().seconds(secs)).ok())
                        .and_then(|t| {
                            // Bucket fallback timestamps to 5-minute boundaries so polling jitter
                            // does not churn reserve-alert reset keys.
                            let bucketed = (t.as_second() / 300) * 300;
                            Timestamp::from_second(bucketed).ok()
                        })
                        .map(|t| t.to_string())
                });
            let kind = match obj.get("limit_window_seconds").and_then(Value::as_u64) {
                Some(s) if s <= 21_600 => QuotaWindowKind::FiveHour,
                Some(s) if s >= 500_000 => QuotaWindowKind::Weekly,
                _ => default_kind,
            };
            let label = match kind {
                QuotaWindowKind::FiveHour => "5-hour",
                QuotaWindowKind::Weekly => "Weekly",
                QuotaWindowKind::Monthly => "Monthly",
                QuotaWindowKind::Custom => default_label,
            };
            Some(QuotaWindow {
                id: id.to_owned(),
                label: label.to_owned(),
                kind,
                remaining_percent: (100.0 - used).clamp(0.0, 100.0),
                resets_at_iso: reset_iso,
            })
        };

    if let Some(primary) = rate_limit.get("primary_window")
        && let Some(w) = parse_window(
            primary,
            "codex-primary",
            "5-hour",
            QuotaWindowKind::FiveHour,
        )
    {
        windows.push(w);
    }
    if let Some(secondary) = rate_limit.get("secondary_window")
        && let Some(w) = parse_window(
            secondary,
            "codex-secondary",
            "Weekly",
            QuotaWindowKind::Weekly,
        )
    {
        windows.push(w);
    }

    let plan_name = json
        .get("plan_type")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let tightest = tightest_remaining(&windows);
    let next_reset = next_reset_iso(&windows, manual_reset);
    let (available_resets_count, reset_credits) = parse_codex_reset_credits(json, None);
    UsageSnapshot {
        status: if windows.is_empty() {
            UsageStatus::Unavailable
        } else {
            UsageStatus::Ok
        },
        windows,
        tightest_remaining_percent: tightest,
        next_reset_at_iso: next_reset,
        fetched_at_iso: Some(now.to_string()),
        plan_name,
        error_message: None,
        backoff_until_iso: None,
        available_resets_count,
        reset_credits,
    }
}

#[derive(Debug, Deserialize)]
struct AgyUsageRoot {
    command: Option<AgyCommand>,
}

#[derive(Debug, Deserialize)]
struct AgyCommand {
    data: Option<AgyUsageData>,
}

#[derive(Debug, Deserialize)]
struct AgyUsageData {
    #[serde(default)]
    groups: Vec<AgyUsageGroup>,
}

#[derive(Debug, Deserialize)]
struct AgyUsageGroup {
    name: String,
    #[serde(default)]
    buckets: Vec<AgyUsageBucket>,
}

#[derive(Debug, Deserialize)]
struct AgyUsageBucket {
    id: String,
    window: String,
    remaining_fraction: f64,
    reset_time: Option<String>,
}

pub fn parse_agy_usage_json(
    raw: &str,
    now: Timestamp,
    manual_reset: Option<&str>,
) -> Result<UsageSnapshot, String> {
    let parsed: AgyUsageRoot = serde_json::from_str(raw)
        .map_err(|err| format!("Failed to parse agy usage JSON: {err}"))?;
    let groups = parsed
        .command
        .and_then(|c| c.data)
        .map_or_default(|d| d.groups);

    let mut windows = Vec::new();
    for group in groups {
        let short_group = if group.name.contains("Gemini") {
            "Gemini"
        } else if group.name.contains("Claude") {
            "Claude/GPT"
        } else {
            group.name.as_str()
        };
        for bucket in group.buckets {
            let kind = match bucket.window.to_ascii_lowercase().as_str() {
                "5h" | "five_hour" => QuotaWindowKind::FiveHour,
                "weekly" | "7d" => QuotaWindowKind::Weekly,
                "monthly" => QuotaWindowKind::Monthly,
                _ => QuotaWindowKind::Custom,
            };
            let window_suffix = match kind {
                QuotaWindowKind::FiveHour => "5h",
                QuotaWindowKind::Weekly => "Weekly",
                QuotaWindowKind::Monthly => "Monthly",
                QuotaWindowKind::Custom => bucket.window.as_str(),
            };
            windows.push(QuotaWindow {
                id: bucket.id,
                label: format!("{short_group} {window_suffix}"),
                kind,
                remaining_percent: (bucket.remaining_fraction * 100.0).clamp(0.0, 100.0),
                resets_at_iso: bucket.reset_time,
            });
        }
    }

    let tightest = tightest_remaining(&windows);
    let next_reset = next_reset_iso(&windows, manual_reset);
    Ok(UsageSnapshot {
        status: if windows.is_empty() {
            UsageStatus::Unavailable
        } else {
            UsageStatus::Ok
        },
        windows,
        tightest_remaining_percent: tightest,
        next_reset_at_iso: next_reset,
        fetched_at_iso: Some(now.to_string()),
        plan_name: None,
        error_message: None,
        backoff_until_iso: None,
        available_resets_count: 0,
        reset_credits: Vec::new(),
    })
}

fn moneyish_val(v: Option<&Value>) -> Option<f64> {
    let val = v?;
    val.as_f64()
        .or_else(|| val.get("val").and_then(Value::as_f64))
}

pub fn parse_grok_usage_json(
    credits_json: &Value,
    monthly_json: Option<&Value>,
    now: Timestamp,
    manual_reset: Option<&str>,
) -> UsageSnapshot {
    let mut windows = Vec::new();
    let credits_cfg = credits_json.get("config").unwrap_or(credits_json);

    if let Some(used_pct) = credits_cfg
        .get("creditUsagePercent")
        .or_else(|| credits_cfg.get("usedPercent"))
        .and_then(Value::as_f64)
    {
        let reset = credits_cfg
            .get("currentPeriod")
            .and_then(|p| p.get("end"))
            .or_else(|| credits_cfg.get("billingPeriodEnd"))
            .or_else(|| credits_cfg.get("resetsAt"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        windows.push(QuotaWindow {
            id: "grok-weekly".to_owned(),
            label: "Weekly Credits".to_owned(),
            kind: QuotaWindowKind::Weekly,
            remaining_percent: (100.0 - used_pct).clamp(0.0, 100.0),
            resets_at_iso: reset,
        });
    }

    if let Some(monthly_root) = monthly_json {
        let monthly = monthly_root.get("config").unwrap_or(monthly_root);
        if let (Some(limit), Some(used)) = (
            moneyish_val(monthly.get("monthlyLimit")),
            moneyish_val(monthly.get("used")),
        ) && limit > 0.0
        {
            let remaining_pct = (((limit - used) / limit) * 100.0).clamp(0.0, 100.0);
            let reset = monthly
                .get("billingPeriodEnd")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            windows.push(QuotaWindow {
                id: "grok-monthly".to_owned(),
                label: "Monthly Pool".to_owned(),
                kind: QuotaWindowKind::Monthly,
                remaining_percent: remaining_pct,
                resets_at_iso: reset,
            });
        }
    }

    let tightest = tightest_remaining(&windows);
    let next_reset = next_reset_iso(&windows, manual_reset);
    UsageSnapshot {
        status: if windows.is_empty() {
            UsageStatus::Unavailable
        } else {
            UsageStatus::Ok
        },
        windows,
        tightest_remaining_percent: tightest,
        next_reset_at_iso: next_reset,
        fetched_at_iso: Some(now.to_string()),
        plan_name: credits_cfg
            .get("plan")
            .or_else(|| credits_cfg.get("tier"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        error_message: None,
        backoff_until_iso: None,
        available_resets_count: 0,
        reset_credits: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_agy_usage_json_shape() {
        let sample = r#"{
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.98, "reset_time": "2026-12-26T18:01:36Z"},
                                {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.95, "reset_time": "2026-12-19T23:01:36Z"}
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 1.0}
                            ]
                        }
                    ]
                }
            }
        }"#;

        let now = Timestamp::now();
        let snap = parse_agy_usage_json(sample, now, None);
        assert!(snap.is_ok());
        if let Ok(s) = snap {
            assert_eq!(s.status, UsageStatus::Ok);
            assert_eq!(s.windows.len(), 3);
            assert_eq!(s.tightest_remaining_percent, Some(95.0));
            assert_eq!(s.next_reset_at_iso.as_deref(), Some("2026-12-19T23:01:36Z"));
        }
    }

    #[test]
    fn parses_claude_and_codex_and_grok_usage_payloads() {
        let now = Timestamp::now();

        let claude = serde_json::json!({
            "five_hour": { "utilization": 22.0, "resets_at": "2026-12-19T22:00:00Z" },
            "seven_day": { "utilization": 65.0, "resets_at": "2026-12-25T00:00:00Z" }
        });
        let c_snap = parse_claude_usage_json(&claude, now, None);
        assert_eq!(c_snap.tightest_remaining_percent, Some(35.0));

        let codex = serde_json::json!({
            "plan_type": "plus",
            "rate_limit": {
                "primary_window": { "used_percent": 10.0, "limit_window_seconds": 18_000, "reset_at": 1_797_720_000 },
                "secondary_window": { "used_percent": 40.0, "limit_window_seconds": 604_800, "reset_at": 1_798_300_000 }
            }
        });
        let o_snap = parse_codex_usage_json(&codex, now, None);
        assert_eq!(o_snap.tightest_remaining_percent, Some(60.0));
        assert_eq!(o_snap.plan_name.as_deref(), Some("plus"));

        let grok = serde_json::json!({
            "creditUsagePercent": 30.0,
            "billingPeriodEnd": "2026-12-26T00:00:00Z"
        });
        let g_snap = parse_grok_usage_json(&grok, None, now, None);
        assert_eq!(g_snap.tightest_remaining_percent, Some(70.0));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn installs_post_quantum_tls_crypto_provider() {
        let _fetcher = LiveUsageFetcher::default();
        let _fetcher_again = LiveUsageFetcher::default();

        assert_eq!(
            rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .kx_groups[0]
                .name(),
            rustls::NamedGroup::X25519MLKEM768
        );
    }
}
