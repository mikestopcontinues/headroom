#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use fs_err as fs;
use jiff::Timestamp;
use reqwest::blocking::Client;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::{CoreError, CoreResult};
use crate::model::{AccountRecord, Provider, ResetCredit, ResetOutcome};
use crate::providers::claude::{claude_config_path, claude_keychain_service};
use crate::providers::codex::codex_auth_path;
use crate::providers::grok_build::grok_auth_path;
use crate::store::{KeychainStore, StorePaths, current_username, vault_keychain_service};

pub const CLAUDE_CODE_USER_AGENT: &str = "claude-code/2.1.322";

/// Parses Claude's `cedar_ember` and `juniper_tide` reset grants from `/api/oauth/usage`.
pub fn parse_claude_reset_credits(json: &Value) -> (u32, Vec<ResetCredit>) {
    let mut credits = Vec::new();
    let mut total: u32 = 0;

    for program in ["cedar_ember", "juniper_tide"] {
        let Some(prog) = json.get(program).and_then(Value::as_object) else {
            continue;
        };
        let Some(grants) = prog.get("grants").and_then(Value::as_array) else {
            continue;
        };
        for grant in grants {
            let Some(id) = grant.get("id").and_then(Value::as_str) else {
                continue;
            };
            let paused = grant
                .get("paused")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let resets_left = grant
                .get("resets_left")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            if paused || resets_left == 0 {
                continue;
            }

            let usable_now = grant
                .get("usable_now")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let clears: Vec<&str> = grant
                .get("clears")
                .and_then(Value::as_array)
                .map_or_default(|arr| arr.iter().filter_map(Value::as_str).collect());

            let title = if clears.contains(&"seven_day") {
                "Full reset (Weekly + 5h)".to_owned()
            } else if clears.iter().any(|c| c.contains("overage")) {
                "Model / Overage reset".to_owned()
            } else if clears.contains(&"five_hour") || program == "juniper_tide" {
                "5-hour session reset".to_owned()
            } else if let Some(kind) = grant.get("type").and_then(Value::as_str) {
                format!("{kind} reset")
            } else {
                "Usage limit reset".to_owned()
            };

            let description = grant
                .get("unavailable_reason")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let expires_at_iso = grant
                .get("ends_at")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            total = total.saturating_add(resets_left);
            credits.push(ResetCredit {
                id: id.to_owned(),
                program: Some(program.to_owned()),
                title,
                description,
                expires_at_iso,
                resets_left,
                usable_now,
            });
        }
    }

    (total, credits)
}

/// Parses Codex `/backend-api/wham/rate-limit-reset-credits` details and merges with summary count.
pub fn parse_codex_reset_credits(
    usage_json: &Value,
    details_json: Option<&Value>,
) -> (u32, Vec<ResetCredit>) {
    let summary_count = usage_json
        .get("rate_limit_reset_credits")
        .and_then(|r| r.get("available_count"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);

    let mut credits = Vec::new();
    let mut details_count = 0_u32;

    if let Some(details) = details_json {
        details_count = details
            .get("available_count")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);

        if let Some(arr) = details.get("credits").and_then(Value::as_array) {
            for item in arr {
                let status = item
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("available");
                if status != "available" {
                    continue;
                }
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Full reset (Weekly + 5 hr)")
                    .to_owned();
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let expires_at_iso = item
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let program = item
                    .get("reset_type")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);

                credits.push(ResetCredit {
                    id: id.to_owned(),
                    program,
                    title,
                    description,
                    expires_at_iso,
                    resets_left: 1,
                    usable_now: true,
                });
            }
        }
    }

    let total = summary_count
        .max(details_count)
        .max(u32::try_from(credits.len()).unwrap_or(u32::MAX));
    (total, credits)
}

/// Fetches detailed Codex reset credit inventory (best-effort).
pub fn fetch_codex_reset_credits(
    client: &Client,
    bearer_token: &str,
    account_id: Option<&str>,
) -> Option<Value> {
    let mut req = client
        .get("https://chatgpt.com/backend-api/wham/rate-limit-reset-credits")
        .bearer_auth(bearer_token);
    if let Some(acct_id) = account_id {
        req = req.header("ChatGPT-Account-Id", acct_id);
    }
    let resp = req.send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().ok()
}

/// Fetches available Grok weekly reset tokens via gRPC-Web (best-effort; degrades cleanly on Cloudflare).
pub fn fetch_grok_reset_credits(client: &Client, bearer_token: &str) -> (u32, Vec<ResetCredit>) {
    let empty_frame = [0_u8, 0, 0, 0, 0];
    let Ok(resp) = client
        .post("https://grok.com/prod_mc_billing.ConsumerUiSvc/GetRemainingResets")
        .bearer_auth(bearer_token)
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header("Content-Type", "application/grpc-web+proto")
        .header("x-grpc-web", "1")
        .body(empty_frame.to_vec())
        .send()
    else {
        return (0, Vec::new());
    };

    if !resp.status().is_success() || resp.headers().get("cf-mitigated").is_some() {
        return (0, Vec::new());
    }
    let header_status = resp
        .headers()
        .get("grpc-status")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let Ok(bytes) = resp.bytes() else {
        return (0, Vec::new());
    };

    let Ok((payload, trailer_status)) = decode_grpc_web_frames(&bytes) else {
        return (0, Vec::new());
    };
    let effective_status = trailer_status.or(header_status);
    if effective_status.as_deref().is_some_and(|s| s != "0") {
        return (0, Vec::new());
    }

    let credits = parse_grok_resets_protobuf(&payload);
    let count = u32::try_from(credits.len()).unwrap_or(u32::MAX);
    (count, credits)
}

/// Redeems a banked rate-limit reset credit for the specified account.
pub fn redeem_reset_for_account(
    client: &Client,
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    account: &AccountRecord,
    credit_id: Option<&str>,
) -> CoreResult<ResetOutcome> {
    match account.provider {
        Provider::Codex => redeem_codex_reset(client, paths, keychain, account, credit_id),
        Provider::Claude => redeem_claude_reset(client, paths, keychain, account, credit_id),
        Provider::GrokBuild => redeem_grok_reset(client, paths, keychain, account, credit_id),
        Provider::Antigravity => Err(CoreError::Usage {
            message: "Antigravity does not currently expose a banked rate-limit reset API."
                .to_owned(),
        }),
    }
}

fn generate_idempotency_key(
    provider: Provider,
    account_id: &str,
    credit_id: Option<&str>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(provider.slug().as_bytes());
    hasher.update(b":");
    hasher.update(account_id.as_bytes());
    hasher.update(b":");
    hasher.update(credit_id.unwrap_or("next").as_bytes());
    hasher.update(b":");
    hasher.update(Timestamp::now().as_nanosecond().to_le_bytes());
    let h = hex::encode(hasher.finalize());
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

fn redeem_codex_reset(
    client: &Client,
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    account: &AccountRecord,
    credit_id: Option<&str>,
) -> CoreResult<ResetOutcome> {
    let vault_service = vault_keychain_service(Provider::Codex, &account.id);
    let live_secret = if account.is_active {
        fs::read_to_string(codex_auth_path(paths)).ok()
    } else {
        None
    };
    let raw = live_secret
        .or_else(|| {
            keychain
                .get_generic(&vault_service, "auth_json")
                .ok()
                .flatten()
        })
        .ok_or_else(|| CoreError::Usage {
            message: "No Codex OAuth credentials available to redeem reset".to_owned(),
        })?;
    let val: Value = serde_json::from_str(&raw)?;
    let token = val
        .get("tokens")
        .and_then(|t| t.get("access_token"))
        .and_then(Value::as_str)
        .ok_or_else(|| CoreError::Usage {
            message: "Codex auth.json missing access_token".to_owned(),
        })?;
    let acct_id = val
        .get("tokens")
        .and_then(|t| t.get("account_id"))
        .and_then(Value::as_str);

    let req_id = generate_idempotency_key(Provider::Codex, &account.id, credit_id);
    let mut body = serde_json::Map::new();
    body.insert("redeem_request_id".to_owned(), Value::String(req_id));
    if let Some(cid) = credit_id.filter(|s| !s.trim().is_empty()) {
        body.insert("credit_id".to_owned(), Value::String(cid.to_owned()));
    }

    let mut req = client
        .post("https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume")
        .bearer_auth(token)
        .json(&Value::Object(body));
    if let Some(aid) = acct_id {
        req = req.header("ChatGPT-Account-Id", aid);
    }

    let resp = req.send().map_err(|err| CoreError::Usage {
        message: format!("Codex reset request failed: {err}"),
    })?;
    if !resp.status().is_success() {
        return Err(CoreError::Usage {
            message: format!(
                "Codex reset endpoint returned HTTP {}",
                resp.status().as_u16()
            ),
        });
    }
    let json: Value = resp.json().map_err(|err| CoreError::Usage {
        message: format!("Failed to parse Codex reset response: {err}"),
    })?;
    let code = json
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    let windows_reset = json
        .get("windows_reset")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let message = match code.as_str() {
        "reset" => format!("Reset applied ({windows_reset} window(s) cleared)"),
        "nothing_to_reset" => "No exhausted Codex rate-limit windows to reset right now".to_owned(),
        "no_credit" => "No available Codex reset credits left".to_owned(),
        "already_redeemed" => "That reset credit was already redeemed".to_owned(),
        _ => format!("Codex reset returned '{code}'"),
    };

    Ok(ResetOutcome {
        provider: Provider::Codex,
        account_id: account.id.clone(),
        account_label: account.label.clone(),
        code,
        message,
        remaining_resets_count: None,
    })
}

fn redeem_claude_reset(
    client: &Client,
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    account: &AccountRecord,
    credit_id: Option<&str>,
) -> CoreResult<ResetOutcome> {
    let vault_service = vault_keychain_service(Provider::Claude, &account.id);
    let live_secret = if account.is_active {
        keychain
            .get_generic(&claude_keychain_service(), &current_username())
            .ok()
            .flatten()
    } else {
        None
    };
    let raw = live_secret
        .or_else(|| {
            keychain
                .get_generic(&vault_service, "oauth_credentials")
                .ok()
                .flatten()
        })
        .ok_or_else(|| CoreError::Usage {
            message: "No Claude OAuth credentials available to redeem reset".to_owned(),
        })?;
    let token_val: Value = serde_json::from_str(&raw)?;
    let token = token_val
        .get("claudeAiOauth")
        .and_then(|o| o.get("accessToken"))
        .and_then(Value::as_str)
        .or_else(|| token_val.get("accessToken").and_then(Value::as_str))
        .ok_or_else(|| CoreError::Usage {
            message: "Claude credentials missing accessToken".to_owned(),
        })?;

    // Resolve organizationUuid from slot's oauth-account.json or live ~/.claude.json.
    let slot_oauth = paths
        .slot_vault_dir(Provider::Claude, &account.id)
        .join("oauth-account.json");
    let org_uuid = fs::read(&slot_oauth)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| {
            v.get("organizationUuid")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .or_else(|| {
            if account.is_active {
                fs::read(claude_config_path(paths))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    .and_then(|v| {
                        v.get("oauthAccount")
                            .and_then(|o| o.get("organizationUuid"))
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
            } else {
                None
            }
        })
        .ok_or_else(|| CoreError::Usage {
            message: "Missing Claude organizationUuid for reset redemption (recapture slot)"
                .to_owned(),
        })?;

    let chosen = credit_id
        .and_then(|cid| account.usage.reset_credits.iter().find(|c| c.id == cid))
        .or_else(|| account.usage.reset_credits.first())
        .ok_or_else(|| CoreError::Usage {
            message: "No Claude reset grant available to redeem".to_owned(),
        })?;

    let program = chosen.program.as_deref().unwrap_or("cedar_ember");
    let req_id = generate_idempotency_key(Provider::Claude, &account.id, Some(&chosen.id));

    let url = format!("https://api.anthropic.com/api/organizations/{org_uuid}/reset_rate_limits");
    let resp = client
        .post(url)
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("User-Agent", CLAUDE_CODE_USER_AGENT)
        .json(&json!({
            "program": program,
            "grant_id": chosen.id,
            "request_id": req_id,
        }))
        .send()
        .map_err(|err| CoreError::Usage {
            message: format!("Claude reset request failed: {err}"),
        })?;

    if !resp.status().is_success() {
        return Err(CoreError::Usage {
            message: format!(
                "Claude reset endpoint returned HTTP {}",
                resp.status().as_u16()
            ),
        });
    }
    let body: Value = resp.json().map_err(|err| CoreError::Usage {
        message: format!("Failed to parse Claude reset response: {err}"),
    })?;
    let code = body
        .get("outcome")
        .or_else(|| body.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("reset")
        .to_owned();
    let remaining = body
        .get("resets_left")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let reason = body.get("reason").and_then(Value::as_str);

    let message = match code.as_str() {
        "reset" => "Claude rate-limit reset applied".to_owned(),
        "not_limited" => "Claude account is not currently at its limit".to_owned(),
        "already_used" => "That Claude reset grant was already used".to_owned(),
        "cooldown" => "Claude reset is currently on cooldown".to_owned(),
        _ => reason.map_or_else(
            || format!("Claude reset returned '{code}'"),
            |r| format!("Claude reset returned '{code}': {r}"),
        ),
    };

    Ok(ResetOutcome {
        provider: Provider::Claude,
        account_id: account.id.clone(),
        account_label: account.label.clone(),
        code,
        message,
        remaining_resets_count: remaining,
    })
}

fn redeem_grok_reset(
    client: &Client,
    paths: &StorePaths,
    keychain: &dyn KeychainStore,
    account: &AccountRecord,
    credit_id: Option<&str>,
) -> CoreResult<ResetOutcome> {
    let vault_service = vault_keychain_service(Provider::GrokBuild, &account.id);
    let live_secret = if account.is_active {
        fs::read_to_string(grok_auth_path(paths)).ok()
    } else {
        None
    };
    let raw = live_secret
        .or_else(|| {
            keychain
                .get_generic(&vault_service, "auth_json")
                .ok()
                .flatten()
        })
        .ok_or_else(|| CoreError::Usage {
            message: "No Grok credentials available to redeem reset".to_owned(),
        })?;
    let val: Value = serde_json::from_str(&raw)?;
    let token = val
        .as_object()
        .and_then(|map| {
            map.values().find_map(|entry| {
                entry
                    .get("key")
                    .or_else(|| entry.get("access_token"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
        })
        .ok_or_else(|| CoreError::Usage {
            message: "Grok auth.json missing bearer token".to_owned(),
        })?;

    let chosen_id = credit_id
        .map(ToOwned::to_owned)
        .or_else(|| account.usage.reset_credits.first().map(|c| c.id.clone()))
        .ok_or_else(|| CoreError::Usage {
            message: "No Grok reset token available to redeem".to_owned(),
        })?;

    let body = encode_grok_redeem_grpc_web(&chosen_id);
    let resp = client
        .post("https://grok.com/prod_mc_billing.ConsumerUiSvc/RedeemReset")
        .bearer_auth(token)
        .header("X-XAI-Token-Auth", "xai-grok-cli")
        .header("Content-Type", "application/grpc-web+proto")
        .header("x-grpc-web", "1")
        .body(body)
        .send()
        .map_err(|err| CoreError::Usage {
            message: format!("Grok reset request failed: {err}"),
        })?;

    if resp.headers().get("cf-mitigated").is_some() {
        return Ok(ResetOutcome {
            provider: Provider::GrokBuild,
            account_id: account.id.clone(),
            account_label: account.label.clone(),
            code: "cloudflare_challenge".to_owned(),
            message: "Grok blocked the direct reset call with a Cloudflare challenge; redeem in grok.com Settings -> Usage".to_owned(),
            remaining_resets_count: None,
        });
    }
    if !resp.status().is_success() {
        return Err(CoreError::Usage {
            message: format!(
                "Grok reset endpoint returned HTTP {}",
                resp.status().as_u16()
            ),
        });
    }

    let header_status = resp
        .headers()
        .get("grpc-status")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let bytes = resp.bytes().map_err(|err| CoreError::Usage {
        message: format!("Failed to read Grok reset response: {err}"),
    })?;
    let (_, trailer_status) = decode_grpc_web_frames(&bytes).unwrap_or((Vec::new(), None));
    let grpc_status = trailer_status
        .or(header_status)
        .unwrap_or_else(|| "0".to_owned());

    let (code, message) = match grpc_status.as_str() {
        "0" => (
            "reset".to_owned(),
            "Grok weekly usage pool reset".to_owned(),
        ),
        "9" => (
            "already_redeemed".to_owned(),
            "Grok reset token is unavailable or already redeemed".to_owned(),
        ),
        "3" => (
            "no_credit".to_owned(),
            "Grok reset token was not recognized or already spent".to_owned(),
        ),
        other => (
            format!("grpc_{other}"),
            format!("Grok reset failed (gRPC status {other})"),
        ),
    };

    Ok(ResetOutcome {
        provider: Provider::GrokBuild,
        account_id: account.id.clone(),
        account_label: account.label.clone(),
        code,
        message,
        remaining_resets_count: None,
    })
}

fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn encode_grok_redeem_grpc_web(token_id: &str) -> Vec<u8> {
    let mut proto = Vec::new();
    // Field 10, wire type 2 (length-delimited): (10 << 3) | 2 = 0x52
    proto.push(0x52);
    encode_varint(token_id.len() as u64, &mut proto);
    proto.extend_from_slice(token_id.as_bytes());

    let len = u32::try_from(proto.len()).unwrap_or(0);
    let mut framed = Vec::with_capacity(5 + proto.len());
    framed.push(0x00);
    framed.extend_from_slice(&len.to_be_bytes());
    framed.extend_from_slice(&proto);
    framed
}

fn decode_grpc_web_frames(bytes: &[u8]) -> Result<(Vec<u8>, Option<String>), ()> {
    let mut pos = 0;
    let mut data = Vec::new();
    let mut grpc_status = None;

    while pos + 5 <= bytes.len() {
        let flags = bytes[pos];
        let len = u32::from_be_bytes([
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
            bytes[pos + 4],
        ]) as usize;
        pos += 5;
        if pos + len > bytes.len() {
            return Err(());
        }
        let slice = &bytes[pos..pos + len];
        pos += len;

        if flags & 0x80 != 0 {
            let trailers = String::from_utf8_lossy(slice);
            for line in trailers.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("grpc-status")
                {
                    grpc_status = Some(v.trim().to_owned());
                }
            }
        } else {
            data.extend_from_slice(slice);
        }
    }

    Ok((data, grpc_status))
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn skip_field(buf: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(buf, pos)?;
            Some(())
        }
        1 => {
            if *pos + 8 > buf.len() {
                return None;
            }
            *pos += 8;
            Some(())
        }
        2 => {
            let len = usize::try_from(read_varint(buf, pos)?).ok()?;
            if *pos + len > buf.len() {
                return None;
            }
            *pos += len;
            Some(())
        }
        5 => {
            if *pos + 4 > buf.len() {
                return None;
            }
            *pos += 4;
            Some(())
        }
        _ => None,
    }
}

fn parse_protobuf_timestamp(buf: &[u8]) -> Option<String> {
    let mut pos = 0;
    let mut seconds: Option<i64> = None;
    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 1 && wire_type == 0 {
            let v = read_varint(buf, &mut pos)?;
            seconds = i64::try_from(v).ok();
        } else {
            skip_field(buf, &mut pos, wire_type)?;
        }
    }
    seconds
        .and_then(|s| Timestamp::from_second(s).ok())
        .map(|t| t.to_string())
}

pub fn parse_grok_resets_protobuf(buf: &[u8]) -> Vec<ResetCredit> {
    let mut credits = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let Some(tag) = read_varint(buf, &mut pos) else {
            break;
        };
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 10 && wire_type == 2 {
            let Some(len) = read_varint(buf, &mut pos).and_then(|v| usize::try_from(v).ok()) else {
                break;
            };
            if pos + len > buf.len() {
                break;
            }
            let msg = &buf[pos..pos + len];
            pos += len;
            if let Some(credit) = parse_grok_token_msg(msg) {
                credits.push(credit);
            }
        } else if skip_field(buf, &mut pos, wire_type).is_none() {
            break;
        }
    }
    credits
}

fn parse_grok_token_msg(buf: &[u8]) -> Option<ResetCredit> {
    let mut pos = 0;
    let mut token_id: Option<String> = None;
    let mut expires_at_iso: Option<String> = None;

    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 10 && wire_type == 2 {
            let len = usize::try_from(read_varint(buf, &mut pos)?).ok()?;
            if pos + len > buf.len() {
                return None;
            }
            token_id = std::str::from_utf8(&buf[pos..pos + len])
                .ok()
                .map(ToOwned::to_owned);
            pos += len;
        } else if field_num == 30 && wire_type == 2 {
            let len = usize::try_from(read_varint(buf, &mut pos)?).ok()?;
            if pos + len > buf.len() {
                return None;
            }
            expires_at_iso = parse_protobuf_timestamp(&buf[pos..pos + len]);
            pos += len;
        } else {
            skip_field(buf, &mut pos, wire_type)?;
        }
    }

    let id = token_id?;
    Some(ResetCredit {
        id,
        program: Some("grok_weekly".to_owned()),
        title: "Weekly pool reset".to_owned(),
        description: None,
        expires_at_iso,
        resets_left: 1,
        usable_now: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codex_and_claude_reset_credits() {
        let codex_usage = json!({
            "rate_limit_reset_credits": { "available_count": 3 }
        });
        let codex_details = json!({
            "available_count": 3,
            "credits": [
                {
                    "id": "cred-1",
                    "reset_type": "codex_rate_limits",
                    "status": "available",
                    "expires_at": "2027-01-17T00:00:00Z",
                    "title": "Full reset (Weekly + 5 hr)"
                },
                {
                    "id": "cred-used",
                    "status": "redeemed",
                    "title": "Already used"
                }
            ]
        });
        let (count, credits) = parse_codex_reset_credits(&codex_usage, Some(&codex_details));
        assert_eq!(count, 3);
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0].id, "cred-1");

        let claude_usage = json!({
            "cedar_ember": {
                "eligible": true,
                "grants": [
                    {
                        "id": "g-full",
                        "resets_left": 2,
                        "clears": ["seven_day", "five_hour"],
                        "ends_at": "2027-01-01T00:00:00Z",
                        "paused": false,
                        "usable_now": true
                    }
                ]
            },
            "juniper_tide": {
                "grants": [
                    {
                        "id": "g-5h",
                        "resets_left": 1,
                        "clears": ["five_hour"],
                        "paused": false,
                        "usable_now": true
                    }
                ]
            }
        });
        let (c_count, c_credits) = parse_claude_reset_credits(&claude_usage);
        assert_eq!(c_count, 3);
        assert_eq!(c_credits.len(), 2);
    }

    #[test]
    fn decodes_grok_resets_grpc_web_protobuf() {
        // Build inner token message: field 10 ("tok-abc"), field 30 (Timestamp{seconds: 1_800_000_000})
        let mut ts = Vec::new();
        ts.push(0x08); // field 1, varint
        encode_varint(1_800_000_000, &mut ts);

        let mut token_msg = Vec::new();
        token_msg.push(0x52); // field 10, len-delim
        encode_varint(7, &mut token_msg);
        token_msg.extend_from_slice(b"tok-abc");
        // field 30, len-delim: (30 << 3) | 2 = 242 = 0xf2 0x01
        encode_varint((30 << 3) | 2, &mut token_msg);
        encode_varint(ts.len() as u64, &mut token_msg);
        token_msg.extend_from_slice(&ts);

        let mut outer = Vec::new();
        outer.push(0x52); // field 10, len-delim
        encode_varint(token_msg.len() as u64, &mut outer);
        outer.extend_from_slice(&token_msg);

        let credits = parse_grok_resets_protobuf(&outer);
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0].id, "tok-abc");
        assert!(credits[0].expires_at_iso.is_some());
    }
}
