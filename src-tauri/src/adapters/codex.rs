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

    async fn fetch_reset_credits(
        &self,
        token: &str,
        account_id: Option<&str>,
    ) -> Result<(Option<u32>, Option<Vec<String>>), AdapterError> {
        let mut request = self
            .client
            .get("https://chatgpt.com/backend-api/wham/rate-limit-reset-credits")
            .bearer_auth(token)
            .header("Accept", "application/json");
        if let Some(account_id) = account_id {
            request = request.header("ChatGPT-Account-Id", account_id);
        }
        let response = checked(request.send().await, "OpenAI Codex reset credits").await?;
        let payload = json(response, "OpenAI Codex reset credits").await?;
        Ok(parse_reset_credits(&payload))
    }
}

#[async_trait]
impl ProviderAdapter for CodexUsageAdapter {
    fn strategy_id(&self) -> &'static str {
        "openai.codex.oauth_usage"
    }

    fn strategy_kind(&self) -> &'static str {
        "oauth_api"
    }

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
        let provider_identity = credential_json
            .as_ref()
            .and_then(|value| string_at(value, &["/tokens/email", "/email"]))
            .or_else(|| account_id.clone());
        let mut request = self
            .client
            .get("https://chatgpt.com/backend-api/wham/usage")
            .bearer_auth(&token);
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
                if let Some(window) = parse_window(value, fallback, key) {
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

        // The reset-credits endpoint is best-effort: a Codex plan without banked reset
        // credits (or a plan that predates the program) can legitimately return an
        // empty payload or a 4xx, and neither should fail the whole refresh.
        let (reset_credit_count, reset_credit_expiries) = self
            .fetch_reset_credits(&token, account_id.as_deref())
            .await
            .unwrap_or_default();

        Ok(AdapterSnapshot {
            provider_identity,
            plan_tier: string_at(&payload, &["/plan_type", "/planType", "/plan/name"]),
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Internal,
            source_label: if credential.kind == "cliproxyapi_codex_oauth" {
                "CLIProxyAPI OAuth file (read-only) · ChatGPT internal usage".into()
            } else {
                "Codex CLI · ChatGPT internal usage".into()
            },
            reset_credit_count,
            reset_credit_expiries,
        })
    }
}

fn parse_window(value: &Value, fallback: &str, key: &str) -> Option<UsageWindow> {
    let used_percent = value
        .get("used_percent")
        .or_else(|| value.get("usedPercent"))
        .and_then(number)
        .map(safe_percent)?;
    let remaining_percent = Some(100.0 - used_percent);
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
        id: format!("codex-{key}"),
        label,
        remaining_percent,
        used_percent: Some(used_percent),
        remaining: None,
        used: None,
        total: None,
        unit: None,
        reset_at,
        estimated_reset: Some(false),
        window_duration_seconds: seconds
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(|value| value.round() as u64),
    })
}

fn parse_reset_credits(payload: &Value) -> (Option<u32>, Option<Vec<String>>) {
    let count = payload
        .get("available_count")
        .or_else(|| payload.get("availableCount"))
        .and_then(number)
        .filter(|value| *value >= 0.0)
        .map(|value| value.round() as u32);
    let credits = payload.get("credits").and_then(Value::as_array);
    let mut expiries: Vec<String> = credits
        .map(|entries| {
            entries
                .iter()
                .filter(|credit| {
                    credit
                        .get("reset_type")
                        .or_else(|| credit.get("resetType"))
                        .and_then(Value::as_str)
                        .map(|kind| kind == "codex_rate_limits")
                        .unwrap_or(false)
                        && credit
                            .get("status")
                            .and_then(Value::as_str)
                            .map(|status| status == "available")
                            .unwrap_or(false)
                })
                .filter_map(|credit| {
                    credit
                        .get("expires_at")
                        .or_else(|| credit.get("expiresAt"))
                        .and_then(|raw| {
                            raw.as_str().map(str::to_owned).or_else(|| {
                                raw.as_i64()
                                    .and_then(|epoch| DateTime::from_timestamp(epoch, 0))
                                    .map(|date| date.to_rfc3339())
                            })
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    expiries.sort();
    expiries.dedup();
    (
        count,
        if expiries.is_empty() {
            None
        } else {
            Some(expiries)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_keys_not_array_positions_identify_windows() {
        let value = json!({"used_percent":12, "limit_window_seconds":604800});
        assert_eq!(
            parse_window(&value, "Secondary limit", "secondary_window")
                .unwrap()
                .id,
            "codex-secondary_window"
        );
        assert_ne!(
            parse_window(&value, "Primary limit", "primary_window")
                .unwrap()
                .id,
            "codex-secondary_window"
        );
    }

    #[test]
    fn labels_known_codex_windows_and_calculates_remaining() {
        let data =
            json!({"used_percent": 24.5, "limit_window_seconds": 18000, "reset_at": 1785900000});
        let window = parse_window(&data, "Primary", "primary_window").unwrap();
        assert_eq!(window.label, "5-hour limit");
        assert_eq!(window.remaining_percent, Some(75.5));
        assert_eq!(window.window_duration_seconds, Some(18_000));
        assert!(window.reset_at.is_some());
    }

    #[test]
    fn parses_reset_credits_and_keeps_only_available_codex_entries() {
        let payload = json!({
            "available_count": 2,
            "credits": [
                {
                    "reset_type": "codex_rate_limits",
                    "status": "available",
                    "expires_at": "2026-08-12T05:10:00Z"
                },
                {
                    "reset_type": "codex_rate_limits",
                    "status": "consumed",
                    "expires_at": "2026-08-13T05:10:00Z"
                },
                {
                    "reset_type": "monthly_plan",
                    "status": "available",
                    "expires_at": "2026-09-01T00:00:00Z"
                },
                {
                    "reset_type": "codex_rate_limits",
                    "status": "available",
                    "expires_at": 1786400000
                }
            ]
        });
        let (count, expiries) = parse_reset_credits(&payload);
        assert_eq!(count, Some(2));
        let expiries = expiries.expect("two available codex expiries");
        assert_eq!(expiries.len(), 2);
        assert_eq!(expiries[0], "2026-08-10T22:13:20+00:00");
        assert_eq!(expiries[1], "2026-08-12T05:10:00Z");
    }

    #[test]
    fn parses_camel_case_reset_credit_fields() {
        let payload = json!({
            "availableCount": 1,
            "credits": [
                {
                    "resetType": "codex_rate_limits",
                    "status": "available",
                    "expiresAt": "2026-08-12T05:10:00Z"
                }
            ]
        });
        let (count, expiries) = parse_reset_credits(&payload);
        assert_eq!(count, Some(1));
        assert_eq!(expiries, Some(vec!["2026-08-12T05:10:00Z".to_string()]));
    }

    #[test]
    fn omits_reset_credits_when_plan_has_none_banked() {
        let (count, expiries) = parse_reset_credits(&json!({"available_count": 0, "credits": []}));
        assert_eq!(count, Some(0));
        assert_eq!(expiries, None);

        let (count, expiries) = parse_reset_credits(&json!({}));
        assert_eq!(count, None);
        assert_eq!(expiries, None);
    }
}
