use async_trait::async_trait;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{
    helpers::{checked, json, number, raw_or_access_token, safe_percent, string_at},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct ClaudeUsageAdapter {
    client: reqwest::Client,
}

impl ClaudeUsageAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for ClaudeUsageAdapter {
    fn strategy_id(&self) -> &'static str {
        "anthropic.claude.usage"
    }

    fn strategy_kind(&self) -> &'static str {
        "oauth_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Anthropic && monitor.monitor_type == MonitorType::Coding
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let response = checked(
            self.client
                .get("https://api.anthropic.com/api/oauth/usage")
                .bearer_auth(token)
                .header("anthropic-beta", "oauth-2025-04-20")
                .header("anthropic-version", "2023-06-01")
                .send()
                .await,
            "Claude Code",
        )
        .await?;
        let payload = json(response, "Claude Code").await?;
        parse_snapshot(&payload)
    }
}

/// Parse the Claude Code OAuth usage payload into a snapshot. Kept pure (no
/// network) so it can be exercised against sanitized fixtures.
fn parse_snapshot(payload: &Value) -> Result<AdapterSnapshot, AdapterError> {
    let candidates = [
        ("five_hour", "5-hour limit"),
        ("seven_day", "Weekly limit"),
        ("seven_day_sonnet", "Weekly Sonnet limit"),
        ("seven_day_opus", "Weekly Opus limit"),
    ];
    let mut windows = Vec::new();
    for (key, label) in candidates {
        if let Some(data) = payload.get(key).filter(|value| value.is_object()) {
            if let Some(window) = parse_window(data, label, key) {
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        return Err(AdapterError {
            kind: AdapterErrorKind::InvalidData,
            message: "Claude Code returned no readable usage windows".into(),
            retry_after_seconds: None,
        });
    }

    Ok(AdapterSnapshot {
        provider_identity: string_at(payload, &["/email", "/account/email"]),
        plan_tier: string_at(
            payload,
            &["/subscription_type", "/subscriptionType", "/plan", "/tier"],
        ),
        billing_mode: None,
        currency: None,
        balance: None,
        balance_breakdown: None,
        cycle_spend: None,
        budget: None,
        usage_windows: windows,
        source_kind: SourceKind::Internal,
        source_label: "Claude Code OAuth usage endpoint".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
    })
}

fn parse_window(data: &Value, fallback: &str, key: &str) -> Option<UsageWindow> {
    let used_percent = data
        .get("utilization")
        .or_else(|| data.get("used_percent"))
        .and_then(number)
        .map(safe_percent)?;
    let reset_at = data
        .get("resets_at")
        .or_else(|| data.get("reset_at"))
        .or_else(|| data.get("resetAt"))
        .and_then(Value::as_str)
        .filter(|text| chrono::DateTime::parse_from_rfc3339(text).is_ok())
        .map(str::to_owned);
    let label = data
        .get("name")
        .or_else(|| data.get("label"))
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_string();
    Some(UsageWindow {
        id: format!("claude-{key}"),
        label,
        remaining_percent: Some(100.0 - used_percent),
        used_percent: Some(used_percent),
        remaining: None,
        used: None,
        total: None,
        unit: None,
        reset_at,
        estimated_reset: Some(false),
        window_duration_seconds: match fallback {
            "5-hour limit" => Some(5 * 60 * 60),
            "Weekly limit"
            | "Weekly all-model limit"
            | "Weekly Sonnet limit"
            | "Weekly Opus limit" => Some(7 * 24 * 60 * 60),
            _ => None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn semantic_ids_survive_absent_earlier_windows() {
        let full = parse_snapshot(&json!({"five_hour":{"utilization":80}, "seven_day":{"utilization":12}, "seven_day_sonnet":{"utilization":77}})).unwrap();
        let partial = parse_snapshot(&json!({"seven_day":{"utilization":12}})).unwrap();
        assert_eq!(full.usage_windows[1].id, partial.usage_windows[0].id);
        assert_eq!(partial.usage_windows[0].id, "claude-seven_day");
        assert_ne!(full.usage_windows[1].id, full.usage_windows[2].id);
    }

    #[test]
    fn parses_full_usage_payload_with_multiple_windows() {
        let payload = json!({
            "email": "user@example.com",
            "subscription_type": "claude_pro",
            "five_hour": {"utilization": 40.0, "resets_at": "2026-08-08T15:00:00Z"},
            "seven_day": {"utilization": 12.5, "resets_at": "2026-08-15T00:00:00Z"},
            "seven_day_sonnet": {"utilization": 0.0, "resets_at": "2026-08-15T00:00:00Z"},
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(
            snapshot.provider_identity.as_deref(),
            Some("user@example.com")
        );
        assert_eq!(snapshot.plan_tier.as_deref(), Some("claude_pro"));
        assert_eq!(snapshot.usage_windows.len(), 3);
        let five = &snapshot.usage_windows[0];
        assert_eq!(five.label, "5-hour limit");
        assert_eq!(five.used_percent, Some(40.0));
        assert_eq!(five.remaining_percent, Some(60.0));
        assert_eq!(five.window_duration_seconds, Some(5 * 60 * 60));
        assert_eq!(five.reset_at.as_deref(), Some("2026-08-08T15:00:00Z"));
    }

    #[test]
    fn window_without_utilization_is_skipped_not_zeroed() {
        // A window object missing utilization yields no UsageWindow at all; if
        // every window is missing it, the whole snapshot is an InvalidData error
        // rather than a fabricated 0%.
        let payload = json!({
            "five_hour": {"resets_at": "2026-08-08T15:00:00Z"},
        });
        let err = parse_snapshot(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn invalid_reset_time_is_dropped_not_fatal() {
        let payload = json!({
            "five_hour": {"utilization": 25.0, "resets_at": "not-a-date"},
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        let window = &snapshot.usage_windows[0];
        assert_eq!(window.used_percent, Some(25.0));
        assert_eq!(window.reset_at, None);
    }

    #[test]
    fn non_object_windows_are_ignored() {
        let payload = json!({
            "five_hour": "unavailable",
            "seven_day": {"used_percent": 55.0},
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.usage_windows.len(), 1);
        assert_eq!(snapshot.usage_windows[0].label, "Weekly limit");
        assert_eq!(snapshot.usage_windows[0].used_percent, Some(55.0));
    }

    #[test]
    fn utilization_is_clamped_into_a_valid_percent() {
        let payload = json!({"five_hour": {"utilization": 140.0}});
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.usage_windows[0].used_percent, Some(100.0));
        assert_eq!(snapshot.usage_windows[0].remaining_percent, Some(0.0));
    }
}
