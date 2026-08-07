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
        let candidates = [
            ("five_hour", "5-hour limit"),
            ("seven_day", "Weekly limit"),
            ("seven_day_sonnet", "Weekly Sonnet limit"),
            ("seven_day_opus", "Weekly Opus limit"),
        ];
        let mut windows = Vec::new();
        for (key, label) in candidates {
            if let Some(data) = payload.get(key).filter(|value| value.is_object()) {
                if let Some(window) = parse_window(data, label, windows.len()) {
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
            provider_identity: string_at(&payload, &["/email", "/account/email"]),
            plan_tier: string_at(
                &payload,
                &["/subscription_type", "/subscriptionType", "/plan", "/tier"],
            ),
            billing_mode: None,
            currency: None,
            balance: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Internal,
            source_label: "Claude Code OAuth usage endpoint".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}

fn parse_window(data: &Value, fallback: &str, index: usize) -> Option<UsageWindow> {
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
        .map(str::to_owned);
    let label = data
        .get("name")
        .or_else(|| data.get("label"))
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_string();
    Some(UsageWindow {
        id: format!("claude-window-{index}"),
        label,
        remaining_percent: Some(100.0 - used_percent),
        used_percent: Some(used_percent),
        remaining: None,
        used: None,
        total: None,
        unit: None,
        reset_at,
        estimated_reset: Some(false),
    })
}
