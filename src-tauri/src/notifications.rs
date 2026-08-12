use tauri_plugin_notification::NotificationExt;

use crate::{
    models::{Monitor, MonitorStatus, UsageWindow},
    state::AppState,
};

pub fn after_success(state: &AppState, monitor: &Monitor, now: &str) {
    let _ = state.db.clear_failure_notifications(&monitor.id);
    let Ok(settings) = state.db.get_settings() else {
        return;
    };
    let notifications_active = notifications_active(settings.notifications_enabled, monitor);

    for window in &monitor.usage_windows {
        let Some(remaining) = remaining_percent(window) else {
            continue;
        };
        for threshold in [
            monitor.alert_rule.quota_warning_percent,
            monitor.alert_rule.quota_critical_percent,
        ] {
            if remaining > threshold {
                let _ = state
                    .db
                    .release_notification(&low_quota_dedupe_key(monitor, window, threshold));
            }
        }
        let Some(threshold) = low_quota_threshold(
            remaining,
            monitor.alert_rule.quota_warning_percent,
            monitor.alert_rule.quota_critical_percent,
        ) else {
            continue;
        };
        if !notifications_active {
            continue;
        }
        let key = low_quota_dedupe_key(monitor, window, threshold);
        let Ok(claimed) = state.db.claim_notification(&key, &monitor.id, now) else {
            continue;
        };
        if !claimed {
            continue;
        }
        let (title, body) = if settings.language == "zh-CN" {
            (
                format!("{} 额度偏低", monitor.account_name),
                format!(
                    "{} 剩余 {:.0}%（阈值 {}%）",
                    window.label,
                    remaining,
                    format_threshold(threshold)
                ),
            )
        } else {
            (
                format!("Low quota for {}", monitor.account_name),
                format!(
                    "{} has {:.0}% remaining ({}% threshold)",
                    window.label,
                    remaining,
                    format_threshold(threshold)
                ),
            )
        };
        let _ = state
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }

    let (Some(threshold), Some(balance)) = (
        monitor.alert_rule.api_balance_threshold,
        monitor.balance.filter(|value| value.is_finite()),
    ) else {
        return;
    };
    let key = api_balance_dedupe_key(monitor, threshold);
    if balance > threshold {
        let _ = state.db.release_notification(&key);
        return;
    }
    if !notifications_active {
        return;
    }
    let Ok(true) = state.db.claim_notification(&key, &monitor.id, now) else {
        return;
    };
    let amount = format_amount(balance, monitor.currency.as_deref());
    let threshold_amount = format_amount(threshold, monitor.currency.as_deref());
    let (title, body) = if settings.language == "zh-CN" {
        (
            format!("{} API 余额偏低", monitor.account_name),
            format!("当前余额 {amount}，提醒阈值 {threshold_amount}。"),
        )
    } else {
        (
            format!("Low API balance for {}", monitor.account_name),
            format!("Current balance is {amount}; alert threshold is {threshold_amount}."),
        )
    };
    let _ = state
        .app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show();
}

pub fn after_failure(state: &AppState, before: &Monitor, after: &Monitor, now: &str) {
    let Ok(settings) = state.db.get_settings() else {
        return;
    };
    if !notifications_active(settings.notifications_enabled, after) {
        return;
    }
    if !should_notify_failure(before, after) {
        return;
    }
    let key = failure_dedupe_key(after);
    let Ok(true) = state.db.claim_notification(&key, &after.id, now) else {
        return;
    };
    let (title, body) = if settings.language == "zh-CN" {
        (
            format!("{} 刷新失败", after.account_name),
            failure_message(after.status, true),
        )
    } else {
        (
            format!("Refresh failed for {}", after.account_name),
            failure_message(after.status, false),
        )
    };
    let _ = state
        .app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show();
}

fn notifications_active(global_enabled: bool, monitor: &Monitor) -> bool {
    global_enabled && monitor.alert_rule.enabled && !monitor.archived
}

fn remaining_percent(window: &UsageWindow) -> Option<f64> {
    let percentage =
        window
            .remaining_percent
            .or_else(|| match (window.remaining, window.total) {
                (Some(remaining), Some(total)) if total > 0.0 => Some(remaining / total * 100.0),
                _ => None,
            })?;
    percentage.is_finite().then(|| percentage.clamp(0.0, 100.0))
}

fn low_quota_threshold(remaining: f64, warning: f64, critical: f64) -> Option<f64> {
    if remaining <= critical {
        Some(critical)
    } else if remaining <= warning {
        Some(warning)
    } else {
        None
    }
}

fn low_quota_dedupe_key(monitor: &Monitor, window: &UsageWindow, threshold: f64) -> String {
    let cycle = window.reset_at.as_deref().unwrap_or("current");
    format!(
        "low:{}:{}:{}:{}",
        monitor.id,
        window.id,
        cycle,
        format_threshold(threshold)
    )
}

fn api_balance_dedupe_key(monitor: &Monitor, threshold: f64) -> String {
    format!("balance:{}:{}", monitor.id, format_threshold(threshold))
}

fn format_threshold(value: f64) -> String {
    let formatted = format!("{value:.2}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn format_amount(value: f64, currency: Option<&str>) -> String {
    match currency.filter(|value| !value.is_empty()) {
        Some(currency) => format!("{value:.2} {currency}"),
        None => format!("{value:.2}"),
    }
}

fn should_notify_failure(before: &Monitor, after: &Monitor) -> bool {
    match after.status {
        MonitorStatus::AuthRequired => {
            after.alert_rule.notify_auth_failure && before.status != MonitorStatus::AuthRequired
        }
        MonitorStatus::RateLimited | MonitorStatus::Error | MonitorStatus::Stale => {
            after.consecutive_failures >= after.alert_rule.consecutive_failure_threshold
                && (before.consecutive_failures < after.alert_rule.consecutive_failure_threshold
                    || before.status != after.status)
        }
        MonitorStatus::Healthy | MonitorStatus::Refreshing => false,
    }
}

fn failure_dedupe_key(monitor: &Monitor) -> String {
    let cycle = monitor.last_success_at.as_deref().unwrap_or("never");
    format!(
        "failure:{}:{}:{}",
        monitor.id,
        monitor.status.as_str(),
        cycle
    )
}

fn failure_message(status: MonitorStatus, chinese: bool) -> String {
    match (status, chinese) {
        (MonitorStatus::AuthRequired, true) => "凭证需要重新连接或由原 CLI 刷新。".into(),
        (MonitorStatus::RateLimited, true) => {
            "Provider 暂时限制了用量查询，应用会稍后重试。".into()
        }
        (_, true) => "已保留最后一次成功数据，应用会按退避策略重试。".into(),
        (MonitorStatus::AuthRequired, false) => {
            "Reconnect the credential or refresh it using the original CLI.".into()
        }
        (MonitorStatus::RateLimited, false) => {
            "The provider rate-limited usage checks; the app will retry later.".into()
        }
        (_, false) => {
            "The last successful data was preserved; the app will retry with backoff.".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{MonitorType, ProviderId, SourceKind};

    fn window(remaining_percent: Option<f64>, reset_at: Option<&str>) -> UsageWindow {
        UsageWindow {
            id: "five-hour".into(),
            label: "5-hour limit".into(),
            remaining_percent,
            used_percent: None,
            remaining: None,
            used: None,
            total: None,
            unit: None,
            reset_at: reset_at.map(str::to_string),
            estimated_reset: None,
            window_duration_seconds: None,
        }
    }

    fn monitor(status: MonitorStatus, consecutive_failures: u32) -> Monitor {
        Monitor {
            id: "monitor-1".into(),
            provider: ProviderId::Openai,
            product: "Codex".into(),
            account_name: "Test".into(),
            provider_identity: None,
            monitor_type: MonitorType::Coding,
            capability_id: None,
            plan_tier: None,
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            alert_rule: crate::models::AlertRule::default(),
            status,
            source_kind: SourceKind::Internal,
            source_label: "Internal".into(),
            source_attempts: Vec::new(),
            last_success_at: Some("2026-08-05T00:00:00Z".into()),
            last_attempt_at: None,
            next_retry_at: None,
            error_message: None,
            consecutive_failures,
            failure_category: None,
            auto_refresh: true,
            archived: false,
            connection_id: Some("connection-1".into()),
            credential_source: None,
            reset_credit_count: None,
            reset_credit_expiries: None,
        }
    }

    #[test]
    fn selects_configured_quota_thresholds() {
        assert_eq!(low_quota_threshold(20.0, 20.0, 10.0), Some(20.0));
        assert_eq!(low_quota_threshold(10.01, 20.0, 10.0), Some(20.0));
        assert_eq!(low_quota_threshold(10.0, 20.0, 10.0), Some(10.0));
        assert_eq!(low_quota_threshold(0.0, 20.0, 10.0), Some(10.0));
        assert_eq!(low_quota_threshold(20.01, 20.0, 10.0), None);
        assert_eq!(low_quota_threshold(14.0, 15.0, 5.0), Some(15.0));
    }

    #[test]
    fn balance_keys_preserve_original_threshold_without_account_values() {
        let monitor = monitor(MonitorStatus::Healthy, 0);
        assert_eq!(
            api_balance_dedupe_key(&monitor, 25.5),
            "balance:monitor-1:25.5"
        );
        assert_eq!(format_amount(12.5, Some("CNY")), "12.50 CNY");
    }

    #[test]
    fn derives_remaining_percent_without_fabricating_missing_values() {
        let mut value = window(None, None);
        value.remaining = Some(25.0);
        value.total = Some(100.0);
        assert_eq!(remaining_percent(&value), Some(25.0));

        value.total = None;
        assert_eq!(remaining_percent(&value), None);

        value.remaining_percent = Some(f64::NAN);
        assert_eq!(remaining_percent(&value), None);

        value.remaining_percent = Some(-5.0);
        assert_eq!(remaining_percent(&value), Some(0.0));
    }

    #[test]
    fn reset_cycle_and_threshold_are_part_of_low_quota_dedupe_key() {
        let monitor = monitor(MonitorStatus::Healthy, 0);
        let first = window(Some(18.0), Some("2026-08-05T05:00:00Z"));
        let next = window(Some(18.0), Some("2026-08-05T10:00:00Z"));

        assert_ne!(
            low_quota_dedupe_key(&monitor, &first, 20.0),
            low_quota_dedupe_key(&monitor, &next, 20.0)
        );
        assert_ne!(
            low_quota_dedupe_key(&monitor, &first, 20.0),
            low_quota_dedupe_key(&monitor, &first, 10.0)
        );
    }

    #[test]
    fn waits_for_three_failures_and_suppresses_unchanged_repeats() {
        let healthy = monitor(MonitorStatus::Healthy, 0);
        let first_failure = monitor(MonitorStatus::Stale, 1);
        assert!(!should_notify_failure(&healthy, &first_failure));

        let second_failure = monitor(MonitorStatus::Stale, 2);
        assert!(!should_notify_failure(&first_failure, &second_failure));

        let third_failure = monitor(MonitorStatus::Stale, 3);
        assert!(should_notify_failure(&second_failure, &third_failure));

        let repeated_failure = monitor(MonitorStatus::Stale, 4);
        assert!(!should_notify_failure(&third_failure, &repeated_failure));

        let changed_failure = monitor(MonitorStatus::RateLimited, 5);
        assert!(should_notify_failure(&repeated_failure, &changed_failure));

        let recovered = monitor(MonitorStatus::Healthy, 0);
        assert!(!should_notify_failure(&changed_failure, &recovered));
    }

    #[test]
    fn notifies_authorization_failures_immediately_once_per_transition() {
        let healthy = monitor(MonitorStatus::Healthy, 0);
        let auth_failure = monitor(MonitorStatus::AuthRequired, 1);
        assert!(should_notify_failure(&healthy, &auth_failure));

        let repeated_auth_failure = monitor(MonitorStatus::AuthRequired, 2);
        assert!(!should_notify_failure(
            &auth_failure,
            &repeated_auth_failure
        ));

        let recovered = monitor(MonitorStatus::Healthy, 0);
        let auth_failure_after_recovery = monitor(MonitorStatus::AuthRequired, 1);
        assert!(should_notify_failure(
            &recovered,
            &auth_failure_after_recovery
        ));
    }

    #[test]
    fn global_per_monitor_and_archive_gates_all_notifications() {
        let monitor = monitor(MonitorStatus::Healthy, 0);
        assert!(notifications_active(true, &monitor));
        assert!(!notifications_active(false, &monitor));

        let mut disabled = monitor.clone();
        disabled.alert_rule.enabled = false;
        assert!(!notifications_active(true, &disabled));

        let mut archived = monitor;
        archived.archived = true;
        assert!(!notifications_active(true, &archived));
    }

    #[test]
    fn honors_per_monitor_failure_and_authorization_overrides() {
        let before = monitor(MonitorStatus::Stale, 3);
        let mut after = monitor(MonitorStatus::Stale, 4);
        after.alert_rule.consecutive_failure_threshold = 5;
        assert!(!should_notify_failure(&before, &after));

        let before_threshold = monitor(MonitorStatus::Stale, 4);
        after.consecutive_failures = 5;
        assert!(should_notify_failure(&before_threshold, &after));

        let healthy = monitor(MonitorStatus::Healthy, 0);
        let mut auth_failure = monitor(MonitorStatus::AuthRequired, 1);
        auth_failure.alert_rule.notify_auth_failure = false;
        assert!(!should_notify_failure(&healthy, &auth_failure));
    }
}
