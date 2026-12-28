#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::wildcard_enum_match_arm
)]

use jiff::Timestamp;

use crate::model::{QuotaWindow, UsageLevel};

pub const DEFAULT_CAUTION_THRESHOLD_PERCENT: u8 = 40;
pub const DEFAULT_LOW_THRESHOLD_PERCENT: u8 = 20;

/// Clamps and enforces `1 <= low < caution <= 95` so the yellow (`Caution`) band always sits
/// strictly above the orange (`Low`) band and both remain above `0%` (`Out`).
pub fn normalize_thresholds(caution: u8, low: u8) -> (u8, u8) {
    let clamped_caution = caution.clamp(2, 95);
    let clamped_low = low.clamp(1, clamped_caution - 1);
    (clamped_caution, clamped_low)
}

/// Parses an RFC3339 timestamp or `YYYY-MM-DD` date string into a `Timestamp`.
pub fn parse_reset_timestamp(raw: &str) -> Option<Timestamp> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(ts) = trimmed.parse::<Timestamp>() {
        return Some(ts);
    }
    if let Ok(date) = trimmed.parse::<jiff::civil::Date>() {
        return date.at(0, 0, 0, 0).in_tz("UTC").ok().map(|z| z.timestamp());
    }
    None
}

/// Returns true when the window carries a reset timestamp at or before `now`, meaning that
/// recorded quota period has already rolled over.
pub fn window_has_reset(window: &QuotaWindow, now: Timestamp) -> bool {
    window
        .resets_at_iso
        .as_deref()
        .and_then(parse_reset_timestamp)
        .is_some_and(|reset_ts| reset_ts <= now)
}

/// Returns the effective remaining percentage for a window at `now`: once a cached window's reset
/// timestamp has passed, the expired period is treated as reset (`100%`) until fresh usage arrives.
pub fn effective_remaining_percent(window: &QuotaWindow, now: Timestamp) -> f64 {
    if window_has_reset(window, now) {
        100.0
    } else {
        window.remaining_percent.clamp(0.0, 100.0)
    }
}

/// Returns the smallest effective `remaining_percent` across all quota windows at `now`.
pub fn tightest_remaining_at(windows: &[QuotaWindow], now: Timestamp) -> Option<f64> {
    windows
        .iter()
        .map(|w| effective_remaining_percent(w, now))
        .min_by(f64::total_cmp)
}

/// Returns the reset timestamp of the tightest window (preferring windows whose reset has not
/// already elapsed), falling back to the user's optional manual reset date.
pub fn next_reset_iso_at(
    windows: &[QuotaWindow],
    manual_reset_at_iso: Option<&str>,
    now: Timestamp,
) -> Option<String> {
    let tightest_future = windows
        .iter()
        .filter(|w| w.resets_at_iso.is_some() && !window_has_reset(w, now))
        .min_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent))
        .and_then(|w| w.resets_at_iso.clone());

    tightest_future
        .or_else(|| {
            windows
                .iter()
                .filter(|w| w.resets_at_iso.is_some())
                .min_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent))
                .and_then(|w| w.resets_at_iso.clone())
        })
        .or_else(|| {
            manual_reset_at_iso
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        })
}

/// Evaluates a usage meter's 4-tier level against the global `Caution` (yellow) and `Low` (orange)
/// thresholds, with `Out` (red) reserved for `0%` remaining.
pub fn evaluate_usage_level(
    tightest_remaining: Option<f64>,
    caution_threshold: u8,
    low_threshold: u8,
) -> UsageLevel {
    let Some(remaining) = tightest_remaining else {
        return UsageLevel::Unknown;
    };
    let (caution, low) = normalize_thresholds(caution_threshold, low_threshold);
    if remaining <= 0.0 {
        UsageLevel::Out
    } else if remaining <= f64::from(low) {
        UsageLevel::Low
    } else if remaining <= f64::from(caution) {
        UsageLevel::Caution
    } else {
        UsageLevel::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::QuotaWindowKind;

    #[test]
    fn usage_levels_follow_caution_low_and_out_boundaries() {
        assert_eq!(evaluate_usage_level(None, 40, 20), UsageLevel::Unknown);
        assert_eq!(
            evaluate_usage_level(Some(100.0), 40, 20),
            UsageLevel::Healthy
        );
        assert_eq!(
            evaluate_usage_level(Some(40.1), 40, 20),
            UsageLevel::Healthy
        );
        assert_eq!(
            evaluate_usage_level(Some(40.0), 40, 20),
            UsageLevel::Caution
        );
        assert_eq!(
            evaluate_usage_level(Some(20.1), 40, 20),
            UsageLevel::Caution
        );
        assert_eq!(evaluate_usage_level(Some(20.0), 40, 20), UsageLevel::Low);
        assert_eq!(evaluate_usage_level(Some(0.1), 40, 20), UsageLevel::Low);
        assert_eq!(evaluate_usage_level(Some(0.0), 40, 20), UsageLevel::Out);
        assert_eq!(evaluate_usage_level(Some(-1.0), 40, 20), UsageLevel::Out);
    }

    #[test]
    fn normalize_thresholds_enforces_strict_ordering() {
        assert_eq!(normalize_thresholds(40, 20), (40, 20));
        assert_eq!(normalize_thresholds(20, 20), (20, 19));
        assert_eq!(normalize_thresholds(15, 50), (15, 14));
        assert_eq!(normalize_thresholds(1, 0), (2, 1));
        assert_eq!(normalize_thresholds(100, 99), (95, 94));
    }

    #[test]
    fn expired_reset_windows_roll_over_to_full_capacity() {
        let now = parse_reset_timestamp("2026-12-28T12:00:00Z");
        assert!(now.is_some());
        let Some(now) = now else { return };

        let expired = QuotaWindow {
            id: "w1".to_owned(),
            label: "Weekly".to_owned(),
            kind: QuotaWindowKind::Weekly,
            remaining_percent: 1.0,
            resets_at_iso: Some("2026-12-26T12:00:00Z".to_owned()),
        };
        let active = QuotaWindow {
            id: "w2".to_owned(),
            label: "5-hour".to_owned(),
            kind: QuotaWindowKind::FiveHour,
            remaining_percent: 65.0,
            resets_at_iso: Some("2026-12-28T15:00:00Z".to_owned()),
        };

        assert!(window_has_reset(&expired, now));
        assert!(!window_has_reset(&active, now));
        assert_eq!(effective_remaining_percent(&expired, now), 100.0);
        assert_eq!(effective_remaining_percent(&active, now), 65.0);
        assert_eq!(
            tightest_remaining_at(std::slice::from_ref(&expired), now),
            Some(100.0)
        );
        assert_eq!(tightest_remaining_at(&[expired, active], now), Some(65.0));
    }
}
