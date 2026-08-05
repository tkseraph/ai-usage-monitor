use async_trait::async_trait;
use chrono::DateTime;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{
    helpers::{
        checked, credential_json, json, number, raw_or_access_token, safe_percent, string_at,
    },
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct CodexUsageAdapter {
    client: reqwest::Client,
}

impl CodexUsageAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for CodexUsageAdapter {
    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Openai && monitor.monitor_type == MonitorType::Coding
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let credential_json = credential_json(&credential.secret);
        let account_id = credential_json.as_ref().and_then(|value| {
            string_at(
                value,
                &[
                    "/tokens/account_id",
                    "/tokens/accountId",
                    "/account_id",
                    "/accountId",
                ],
            )
        });
        let mut request = self
            .client
            .get("https://chatgpt.com/backend-api/wham/usage")
            .bearer_auth(token);
        if let Some(account_id) = &account_id {
            request = request.header("ChatGPT-Account-Id", account_id);
        }
        let response = checked(request.send().await, "OpenAI Codex").await?;
        let payload = json(response, "OpenAI Codex").await?;
        let mut windows = Vec::new();
        for (key, fallback) in [
            ("primary_window", "Primary limit"),
            ("secondary_window", "Secondary limit"),
        ] {
            let value = payload
                .pointer(&format!("/rate_limit/{key}"))
                .or_else(|| payload.get(key));
            if let Some(value) = value {
                if let Some(window) = parse_window(value, fallback, windows.len()) {
                    windows.push(window);
                }
            }
        }
        if windows.is_empty() {
            return Err(AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "OpenAI Codex returned no readable usage windows".into(),
                retry_after_seconds: None,
            });
        }

        Ok(AdapterSnapshot {
            provider_identity: account_id,
            plan_tier: string_at(&payload, &["/plan_type", "/planType", "/plan/name"]),
            billing_mode: None,
            currency: None,
            balance: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Internal,
            source_label: "Codex CLI · ChatGPT internal usage".into(),
        })
    }
}

fn parse_window(value: &Value, fallback: &str, index: usize) -> Option<UsageWindow> {
    let used_percent = value
        .get("used_percent")
        .or_else(|| value.get("usedPercent"))
        .and_then(number)
        .map(safe_percent);
    let remaining_percent = used_percent.map(|used| 100.0 - used);
    if used_percent.is_none() {
        return None;
    }
    let seconds = value
        .get("limit_window_seconds")
        .or_else(|| value.get("limitWindowSeconds"))
        .and_then(number);
    let label = value
        .get("name")
        .or_else(|| value.get("label"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| match seconds.map(|value| value.round() as u64) {
            Some(18_000) => "5-hour limit".into(),
            Some(604_800) => "Weekly limit".into(),
            Some(seconds) if seconds % 86_400 == 0 => format!("{}-day limit", seconds / 86_400),
            Some(seconds) if seconds % 3_600 == 0 => format!("{}-hour limit", seconds / 3_600),
            _ => fallback.into(),
        });
    let reset_at = value
        .get("reset_at")
        .or_else(|| value.get("resetAt"))
        .and_then(|raw| {
            raw.as_i64()
                .and_then(|epoch| DateTime::from_timestamp(epoch, 0).map(|date| date.to_rfc3339()))
                .or_else(|| raw.as_str().map(str::to_owned))
        });
    Some(UsageWindow {
        id: format!("codex-window-{index}"),
        label,
        remaining_percent,
        used_percent,
        remaining: None,
        used: None,
        total: None,
        unit: None,
        reset_at,
        estimated_reset: Some(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn labels_known_codex_windows_and_calculates_remaining() {
        let data =
            json!({"used_percent": 24.5, "limit_window_seconds": 18000, "reset_at": 1785900000});
        let window = parse_window(&data, "Primary", 0).unwrap();
        assert_eq!(window.label, "5-hour limit");
        assert_eq!(window.remaining_percent, Some(75.5));
        assert!(window.reset_at.is_some());
    }
}
