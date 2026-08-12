use async_trait::async_trait;
use chrono::DateTime;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{
    helpers::{checked, json, number, raw_or_access_token, safe_percent, string_at},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct GlmCodingAdapter {
    client: reqwest::Client,
}

impl GlmCodingAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for GlmCodingAdapter {
    fn strategy_id(&self) -> &'static str {
        "zhipu.glm.coding_usage"
    }

    fn strategy_kind(&self) -> &'static str {
        "api_token"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Zhipu && monitor.monitor_type == MonitorType::Coding
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let (url, authorization) =
            if ["access_token", "session"].contains(&credential.kind.as_str()) {
                (
                    "https://api.z.ai/api/monitor/usage/quota/limit",
                    format!("Bearer {token}"),
                )
            } else {
                (
                    "https://open.bigmodel.cn/api/monitor/usage/quota/limit",
                    token,
                )
            };
        let response = checked(
            self.client
                .get(url)
                .query(&[("type", "1")])
                .header("Authorization", authorization)
                .header("Accept", "application/json")
                .send()
                .await,
            "GLM Coding Plan",
        )
        .await?;
        let payload = json(response, "GLM Coding Plan").await?;
        let code_ok = payload
            .get("code")
            .and_then(number)
            .map(|code| code == 200.0)
            .unwrap_or_else(|| {
                payload
                    .get("success")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
        if !code_ok {
            return Err(AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "GLM Coding Plan rejected the usage query".into(),
                retry_after_seconds: None,
            });
        }
        let limits = payload
            .pointer("/data/limits")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("GLM Coding Plan returned no usage limits"))?;
        let mut windows: Vec<UsageWindow> = limits
            .iter()
            .enumerate()
            .filter_map(|(index, value)| parse_limit(value, index))
            .collect();
        windows.sort_by_key(window_rank);
        if windows.is_empty() {
            return Err(invalid(
                "GLM Coding Plan returned no readable quota windows",
            ));
        }
        let level = string_at(
            &payload,
            &["/data/level", "/data/planName", "/data/plan_name"],
        )
        .map(|level| match level.as_str() {
            "lite" => "Lite".into(),
            "pro" => "Pro".into(),
            "max" => "Max".into(),
            _ => level,
        });

        Ok(AdapterSnapshot {
            provider_identity: None,
            plan_tier: level,
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Internal,
            source_label: "GLM Coding Plan monitor endpoint".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}

fn window_rank(window: &UsageWindow) -> u8 {
    if window.label == "5-hour limit" {
        0
    } else if window.label == "Weekly limit" {
        1
    } else {
        2
    }
}

fn parse_limit(value: &Value, index: usize) -> Option<UsageWindow> {
    let limit_type = value.get("type").and_then(Value::as_str)?;
    let unit_code = value.get("unit").and_then(number).map(|unit| unit as i64);
    let label = match (limit_type, unit_code) {
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(3)) => "5-hour limit",
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", Some(6)) => "Weekly limit",
        ("TOKENS_LIMIT" | "CREDIT_LIMIT", _) => "Coding Plan limit",
        ("TIME_LIMIT", Some(5)) => "Monthly MCP tools limit",
        ("TIME_LIMIT", _) => "MCP tools limit",
        _ => return None,
    };
    let total = value.get("usage").and_then(number);
    let used = value.get("currentValue").and_then(number);
    let remaining = value
        .get("remaining")
        .and_then(number)
        .or_else(|| match (total, used) {
            (Some(total), Some(used)) => Some((total - used).max(0.0)),
            _ => None,
        });
    let used_percent = value
        .get("percentage")
        .and_then(number)
        .map(safe_percent)
        .or_else(|| match (used, total) {
            (Some(used), Some(total)) if total > 0.0 => Some(safe_percent(used / total * 100.0)),
            _ => None,
        });
    if used_percent.is_none() && total.is_none() && used.is_none() && remaining.is_none() {
        return None;
    }
    let remaining_percent =
        used_percent
            .map(|used| 100.0 - used)
            .or_else(|| match (remaining, total) {
                (Some(remaining), Some(total)) if total > 0.0 => {
                    Some(safe_percent(remaining / total * 100.0))
                }
                _ => None,
            });
    let reset_at = value.get("nextResetTime").and_then(parse_reset_time);
    let unit = match limit_type {
        "CREDIT_LIMIT" => Some("credits".into()),
        "TIME_LIMIT" => Some("calls".into()),
        _ => Some("tokens".into()),
    };
    Some(UsageWindow {
        id: format!("glm-window-{index}"),
        label: label.into(),
        remaining_percent,
        used_percent: used_percent.or_else(|| remaining_percent.map(|remaining| 100.0 - remaining)),
        remaining,
        used,
        total,
        unit,
        reset_at,
        estimated_reset: Some(false),
        window_duration_seconds: match unit_code {
            Some(3) => Some(5 * 60 * 60),
            Some(6) => Some(7 * 24 * 60 * 60),
            _ => None,
        },
    })
}

fn parse_reset_time(value: &Value) -> Option<String> {
    if let Some(timestamp) = number(value) {
        let timestamp = timestamp as i64;
        let date = if timestamp.abs() >= 100_000_000_000 {
            DateTime::from_timestamp_millis(timestamp)
        } else {
            DateTime::from_timestamp(timestamp, 0)
        }?;
        return Some(date.to_rfc3339());
    }
    value
        .as_str()
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|date| date.to_rfc3339())
}

fn invalid(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::InvalidData,
        message: message.into(),
        retry_after_seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_current_credit_based_glm_coding_plan_limits() {
        let credit = json!({
            "type": "CREDIT_LIMIT",
            "unit": 3,
            "percentage": "37.5",
            "usage": "100000",
            "currentValue": "37500",
            "nextResetTime": 1786518556982_i64
        });
        let window = parse_limit(&credit, 0).unwrap();
        assert_eq!(window.label, "5-hour limit");
        assert_eq!(window.unit.as_deref(), Some("credits"));
        assert_eq!(window.used_percent, Some(37.5));
        assert_eq!(window.remaining_percent, Some(62.5));
        assert_eq!(window.remaining, Some(62_500.0));
        assert_eq!(window.window_duration_seconds, Some(5 * 60 * 60));
        assert!(window.reset_at.is_some());
    }

    #[test]
    fn accepts_seconds_and_rfc3339_glm_reset_times() {
        assert_eq!(
            parse_reset_time(&json!(1_786_518_556_i64)),
            DateTime::from_timestamp(1_786_518_556, 0).map(|date| date.to_rfc3339())
        );
        assert_eq!(
            parse_reset_time(&json!("2026-08-12T10:00:00+08:00")),
            Some("2026-08-12T10:00:00+08:00".into())
        );
    }

    #[test]
    fn parses_token_and_absolute_glm_limits() {
        let five = json!({"type":"TOKENS_LIMIT","unit":3,"percentage":12});
        let window = parse_limit(&five, 0).unwrap();
        assert_eq!(window.label, "5-hour limit");
        assert_eq!(window.remaining_percent, Some(88.0));

        let mcp = json!({"type":"TIME_LIMIT","usage":1000,"currentValue":340,"remaining":660,"percentage":34,"nextResetTime":1786518556982_i64});
        let window = parse_limit(&mcp, 1).unwrap();
        assert_eq!(window.remaining, Some(660.0));
        assert_eq!(window.total, Some(1000.0));
        assert!(window.reset_at.is_some());
    }

    #[test]
    fn ranks_shorter_windows_before_longer_periods() {
        let weekly =
            parse_limit(&json!({"type":"TOKENS_LIMIT","unit":6,"percentage":50}), 0).unwrap();
        let five_hour =
            parse_limit(&json!({"type":"TOKENS_LIMIT","unit":3,"percentage":50}), 1).unwrap();
        let mcp = parse_limit(
            &json!({"type":"TIME_LIMIT","usage":10,"currentValue":5,"remaining":5,"percentage":50}),
            2,
        )
        .unwrap();
        let mut windows = [weekly, five_hour, mcp];
        windows.sort_by_key(window_rank);
        let labels: Vec<&str> = windows.iter().map(|window| window.label.as_str()).collect();
        assert_eq!(labels, ["5-hour limit", "Weekly limit", "MCP tools limit"]);
    }
}
