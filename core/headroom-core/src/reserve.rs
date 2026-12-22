#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use jiff::Timestamp;

use crate::model::{AccountRecord, QuotaWindow, ReserveAlert, ReserveHealth};

pub const APPROACHING_MARGIN_PERCENT: f64 = 20.0;
pub const REARM_HYSTERESIS_PERCENT: f64 = 5.0;

/// Returns the smallest `remaining_percent` across all active quota windows, clamped to `0..=100`.
pub fn tightest_remaining(windows: &[QuotaWindow]) -> Option<f64> {
    windows
        .iter()
        .map(|w| w.remaining_percent.clamp(0.0, 100.0))
        .min_by(f64::total_cmp)
}

/// Returns the reset timestamp of the tightest window (or earliest known reset), falling back
/// to the user's optional manual reset date.
pub fn next_reset_iso(
    windows: &[QuotaWindow],
    manual_reset_at_iso: Option<&str>,
) -> Option<String> {
    let tightest_with_reset = windows
        .iter()
        .filter(|w| w.resets_at_iso.is_some())
        .min_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent))
        .and_then(|w| w.resets_at_iso.clone());

    tightest_with_reset.or_else(|| {
        manual_reset_at_iso
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    })
}

/// Evaluates reserve health for an account given its tightest remaining percentage and single floor.
/// Amber spans `(floor, floor + 20%]` (so `>0%..=20%` when floor is `0%`), and `<= floor` is red.
pub fn evaluate_health(tightest_remaining: Option<f64>, floor_percent: u8) -> ReserveHealth {
    let Some(remaining) = tightest_remaining else {
        return ReserveHealth::Unknown;
    };
    let floor = f64::from(floor_percent);
    if remaining <= floor {
        ReserveHealth::Breached
    } else if remaining <= floor + APPROACHING_MARGIN_PERCENT {
        ReserveHealth::Approaching
    } else {
        ReserveHealth::Healthy
    }
}

/// Picks the best fallback account for a provider (highest tightest remaining % that is still
/// above its own reserve floor, excluding the currently active account).
pub fn best_fallback_account<'a>(
    accounts: &'a [AccountRecord],
    exclude_account_id: &str,
) -> Option<&'a AccountRecord> {
    accounts
        .iter()
        .filter(|a| a.id != exclude_account_id)
        .filter(|a| {
            let rem = tightest_remaining(&a.usage.windows).or(a.usage.tightest_remaining_percent);
            match evaluate_health(rem, a.reserve_floor_percent) {
                ReserveHealth::Healthy | ReserveHealth::Approaching | ReserveHealth::Unknown => {
                    true
                }
                ReserveHealth::Breached => false,
            }
        })
        .max_by(|a, b| {
            let rem_a = tightest_remaining(&a.usage.windows)
                .or(a.usage.tightest_remaining_percent)
                .unwrap_or(-1.0);
            let rem_b = tightest_remaining(&b.usage.windows)
                .or(b.usage.tightest_remaining_percent)
                .unwrap_or(-1.0);
            rem_a.total_cmp(&rem_b)
        })
}

/// Evaluates alert hysteresis for an account and returns a `ReserveAlert` at most once per
/// reset window when remaining capacity crosses to or below the configured floor.
pub fn evaluate_alert_transition(
    account: &mut AccountRecord,
    fallback: Option<(&str, &str)>,
) -> Option<ReserveAlert> {
    if account.reserve_floor_percent == 0 {
        account.alert_armed = true;
        return None;
    }

    let rem =
        tightest_remaining(&account.usage.windows).or(account.usage.tightest_remaining_percent)?;
    let reset_iso = next_reset_iso(
        &account.usage.windows,
        account.manual_reset_at_iso.as_deref(),
    );
    let reset_key = reset_iso
        .clone()
        .or_else(|| Some(format!("no-reset-{}", account.provider.slug())));

    let floor = f64::from(account.reserve_floor_percent);

    // Re-arm when headroom recovers with hysteresis, or when the previously notified reset
    // timestamp has actually advanced forward (not when a shorter window temporarily becomes tightest).
    let reset_advanced = match (
        account.last_notified_reset_key.as_deref(),
        reset_key.as_deref(),
    ) {
        (Some(prev), Some(curr)) if prev != curr => {
            match (prev.parse::<Timestamp>(), curr.parse::<Timestamp>()) {
                (Ok(prev_ts), Ok(curr_ts)) => curr_ts > prev_ts || Timestamp::now() >= prev_ts,
                _ => true,
            }
        }
        (None, Some(_)) => true,
        _ => false,
    };

    if reset_advanced || rem >= floor + REARM_HYSTERESIS_PERCENT {
        account.alert_armed = true;
    }

    if rem <= floor && account.alert_armed {
        account.alert_armed = false;
        account.last_notified_reset_key = reset_key;
        return Some(ReserveAlert {
            provider: account.provider,
            account_id: account.id.clone(),
            account_label: account.label.clone(),
            remaining_percent: rem,
            reserve_floor_percent: account.reserve_floor_percent,
            reset_at_iso: reset_iso,
            fallback_account_id: fallback.map(|(id, _)| id.to_owned()),
            fallback_account_label: fallback.map(|(_, label)| label.to_owned()),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Provider, QuotaWindowKind, UsageSnapshot, UsageStatus};

    fn sample_account(
        floor: u8,
        five_hour_rem: f64,
        weekly_rem: f64,
        reset_7d: &str,
    ) -> AccountRecord {
        AccountRecord {
            id: "acc-1".to_owned(),
            provider: Provider::Claude,
            label: "Personal".to_owned(),
            email: Some("me@example.com".to_owned()),
            external_account_id: None,
            plan_name: Some("Max".to_owned()),
            reserve_floor_percent: floor,
            manual_reset_at_iso: None,
            is_active: true,
            captured_at_iso: "2026-12-19T12:00:00Z".to_owned(),
            last_used_at_iso: None,
            usage: UsageSnapshot {
                status: UsageStatus::Ok,
                windows: vec![
                    QuotaWindow {
                        id: "5h".to_owned(),
                        label: "5-hour".to_owned(),
                        kind: QuotaWindowKind::FiveHour,
                        remaining_percent: five_hour_rem,
                        resets_at_iso: Some("2026-12-19T17:00:00Z".to_owned()),
                    },
                    QuotaWindow {
                        id: "7d".to_owned(),
                        label: "Weekly".to_owned(),
                        kind: QuotaWindowKind::Weekly,
                        remaining_percent: weekly_rem,
                        resets_at_iso: Some(reset_7d.to_owned()),
                    },
                ],
                tightest_remaining_percent: Some(five_hour_rem.min(weekly_rem)),
                next_reset_at_iso: Some(reset_7d.to_owned()),
                fetched_at_iso: Some("2026-12-19T12:00:00Z".to_owned()),
                plan_name: Some("Max".to_owned()),
                error_message: None,
                backoff_until_iso: None,
                available_resets_count: 0,
                reset_credits: Vec::new(),
            },
            last_notified_reset_key: None,
            alert_armed: true,
        }
    }

    #[test]
    fn health_bands_follow_floor_and_twenty_percent_margin() {
        assert_eq!(evaluate_health(None, 25), ReserveHealth::Unknown);
        assert_eq!(evaluate_health(Some(20.1), 0), ReserveHealth::Healthy);
        assert_eq!(evaluate_health(Some(20.0), 0), ReserveHealth::Approaching);
        assert_eq!(evaluate_health(Some(5.0), 0), ReserveHealth::Approaching);
        assert_eq!(evaluate_health(Some(0.0), 0), ReserveHealth::Breached);
        assert_eq!(evaluate_health(Some(45.1), 25), ReserveHealth::Healthy);
        assert_eq!(evaluate_health(Some(45.0), 25), ReserveHealth::Approaching);
        assert_eq!(evaluate_health(Some(25.1), 25), ReserveHealth::Approaching);
        assert_eq!(evaluate_health(Some(25.0), 25), ReserveHealth::Breached);
        assert_eq!(evaluate_health(Some(10.0), 25), ReserveHealth::Breached);
    }

    #[test]
    fn alert_fires_once_per_reset_window_and_rearms_on_reset_or_recovery() {
        let mut acc = sample_account(25, 80.0, 24.0, "2026-12-26T00:00:00Z");

        // First crossing fires alert.
        let alert = evaluate_alert_transition(&mut acc, Some(("acc-2", "Work")));
        assert!(alert.is_some());
        if let Some(a) = alert {
            assert_eq!(a.fallback_account_label.as_deref(), Some("Work"));
            assert_eq!(a.reserve_floor_percent, 25);
        }

        // Repeat poll in the same window stays silent.
        assert!(evaluate_alert_transition(&mut acc, Some(("acc-2", "Work"))).is_none());

        // Minor bounce (+3%) stays disarmed.
        acc.usage.windows[1].remaining_percent = 28.0;
        assert!(evaluate_alert_transition(&mut acc, None).is_none());
        acc.usage.windows[1].remaining_percent = 23.0;
        assert!(evaluate_alert_transition(&mut acc, None).is_none());

        // Recovery >= floor + 5% (30%) re-arms, so subsequent dip fires again.
        acc.usage.windows[1].remaining_percent = 30.0;
        assert!(evaluate_alert_transition(&mut acc, None).is_none());
        assert!(acc.alert_armed);
        acc.usage.windows[1].remaining_percent = 24.0;
        assert!(evaluate_alert_transition(&mut acc, None).is_some());

        // Advancing reset window re-arms even if still below floor.
        acc.usage.windows[1].resets_at_iso = Some("2027-01-02T00:00:00Z".to_owned());
        assert!(evaluate_alert_transition(&mut acc, None).is_some());
    }
}
