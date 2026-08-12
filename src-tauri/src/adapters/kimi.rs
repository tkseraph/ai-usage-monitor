use async_trait::async_trait;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{
    helpers::{checked, json, number, raw_or_access_token, reset_at, safe_percent, string_at},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct KimiCodingAdapter {
    client: reqwest::Client,
}

impl KimiCodingAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for KimiCodingAdapter {
    fn strategy_id(&self) -> &'static str {
        "moonshot.kimi.coding_usage"
    }

    fn strategy_kind(&self) -> &'static str {
        "access_token_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Moonshot && monitor.monitor_type == MonitorType::Coding
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let response = checked(
            self.client
                .get("https://api.kimi.com/coding/v1/usages")
                .bearer_auth(token)
                .send()
                .await,
            "Kimi Coding",
        )
        .await?;
        let payload = json(response, "Kimi Coding").await?;
        let mut windows = Vec::new();
        if let Some(limits) = payload.get("limits").and_then(Value::as_array) {
            for item in limits {
                if !item.is_object() {
                    continue;
                }
                let detail = item
                    .get("detail")
                    .filter(|value| value.is_object())
                    .unwrap_or(item);
                let label = limit_label(item, detail, item.get("window"), windows.len());
                if let Some(window) =
                    parse_window(detail, item, Some(label), "Usage limit", windows.len())
                {
                    windows.push(window);
                }
            }
        }
        if let Some(usage) = payload.get("usage").filter(|value| value.is_object()) {
            if let Some(window) = parse_window(usage, usage, None, "Weekly limit", windows.len()) {
                windows.push(window);
            }
        }
        if windows.is_empty() {
            return Err(AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "Kimi Coding returned no queryable usage windows".into(),
                retry_after_seconds: None,
            });
        }

        Ok(AdapterSnapshot {
            provider_identity: string_at(&payload, &["/email", "/user/email", "/account/email"]),
            plan_tier: kimi_plan_tier(&payload),
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Official,
            source_label: "Kimi Coding usage API".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}

fn kimi_plan_tier(payload: &Value) -> Option<String> {
    if let Some(name) = string_at(
        payload,
        &[
            "/plan_name",
            "/planName",
            "/plan/name",
            "/tier",
            "/user/membership/name",
            "/user/membership/title",
        ],
    )
    .filter(|value| !value.trim().is_empty())
    {
        return Some(name.trim().to_string());
    }

    let level = payload
        .pointer("/user/membership/level")
        .and_then(Value::as_str)?
        .trim();
    if level.is_empty() || level.eq_ignore_ascii_case("LEVEL_UNSPECIFIED") {
        return None;
    }

    // Kimi's public GoodsService plan catalog pairs these internal levels with
    // the customer-facing tempo names. Unknown future levels remain verbatim
    // rather than being guessed as an existing subscription tier.
    Some(
        match level.to_ascii_uppercase().as_str() {
            "LEVEL_FREE" => "Adagio",
            "LEVEL_BASIC" => "Moderato",
            "LEVEL_INTERMEDIATE" => "Allegretto",
            "LEVEL_ADVANCED" => "Allegro",
            "LEVEL_STANDARD" => "Vivace",
            _ => level,
        }
        .to_string(),
    )
}

fn parse_window(
    data: &Value,
    container: &Value,
    label: Option<String>,
    fallback: &str,
    index: usize,
) -> Option<UsageWindow> {
    let total = data.get("limit").and_then(number);
    let mut used = data.get("used").and_then(number);
    let mut remaining = data.get("remaining").and_then(number);
    if used.is_none() {
        if let (Some(total), Some(remaining)) = (total, remaining) {
            used = Some((total - remaining).max(0.0));
        }
    }
    if remaining.is_none() {
        if let (Some(total), Some(used)) = (total, used) {
            remaining = Some((total - used).max(0.0));
        }
    }
    if total.is_none() && used.is_none() && remaining.is_none() {
        return None;
    }
    let remaining_percent = match (remaining, total) {
        (Some(remaining), Some(total)) if total > 0.0 => {
            Some(safe_percent(remaining / total * 100.0))
        }
        _ => None,
    };
    let used_percent = match (used, total) {
        (Some(used), Some(total)) if total > 0.0 => Some(safe_percent(used / total * 100.0)),
        _ => remaining_percent.map(|remaining| 100.0 - remaining),
    };
    let (mut reset, mut estimated) = reset_at(data);
    if reset.is_none() {
        (reset, estimated) = reset_at(container);
    }
    let label = data
        .get("name")
        .or_else(|| data.get("title"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or(label)
        .unwrap_or_else(|| fallback.into());
    Some(UsageWindow {
        id: format!("kimi-window-{index}"),
        label,
        remaining_percent,
        used_percent,
        remaining,
        used,
        total,
        unit: data.get("unit").and_then(Value::as_str).map(str::to_owned),
        reset_at: reset,
        estimated_reset: estimated,
        window_duration_seconds: parse_window_duration_seconds(data, container),
    })
}

fn parse_window_duration_seconds(data: &Value, container: &Value) -> Option<u64> {
    let nested = container.get("window").filter(|value| value.is_object());
    let duration = nested
        .and_then(|value| value.get("duration").and_then(number))
        .or_else(|| data.get("duration").and_then(number))
        .or_else(|| container.get("duration").and_then(number))?;
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let unit = nested
        .and_then(|value| value.get("timeUnit").or_else(|| value.get("time_unit")))
        .or_else(|| data.get("timeUnit"))
        .or_else(|| data.get("time_unit"))
        .or_else(|| container.get("timeUnit"))
        .or_else(|| container.get("time_unit"))
        .and_then(Value::as_str)?
        .to_ascii_uppercase();
    let multiplier = if unit.contains("SECOND") {
        1.0
    } else if unit.contains("MINUTE") {
        60.0
    } else if unit.contains("HOUR") {
        60.0 * 60.0
    } else if unit.contains("DAY") {
        24.0 * 60.0 * 60.0
    } else {
        return None;
    };
    let seconds = duration * multiplier;
    (seconds.is_finite() && seconds > 0.0 && seconds <= u64::MAX as f64)
        .then_some(seconds.round() as u64)
}

fn limit_label(item: &Value, detail: &Value, window: Option<&Value>, index: usize) -> String {
    for key in ["name", "title", "scope"] {
        if let Some(value) = item
            .get(key)
            .or_else(|| detail.get(key))
            .and_then(Value::as_str)
        {
            return value.to_string();
        }
    }
    let duration = window
        .and_then(|value| value.get("duration").and_then(number))
        .or_else(|| item.get("duration").and_then(number))
        .or_else(|| detail.get("duration").and_then(number));
    let unit = window
        .and_then(|value| value.get("timeUnit").and_then(Value::as_str))
        .or_else(|| item.get("timeUnit").and_then(Value::as_str))
        .or_else(|| detail.get("timeUnit").and_then(Value::as_str))
        .unwrap_or("");
    if let Some(duration) = duration {
        let duration = duration as u64;
        if unit.contains("MINUTE") && duration >= 60 && duration % 60 == 0 {
            return format!("{}-hour limit", duration / 60);
        }
        if unit.contains("MINUTE") {
            return format!("{duration}-minute limit");
        }
        if unit.contains("HOUR") {
            return format!("{duration}-hour limit");
        }
        if unit.contains("DAY") {
            return format!("{duration}-day limit");
        }
    }
    format!("Limit #{}", index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_kimi_membership_levels_to_customer_facing_plan_names() {
        let tiers = [
            ("LEVEL_FREE", "Adagio"),
            ("LEVEL_BASIC", "Moderato"),
            ("LEVEL_INTERMEDIATE", "Allegretto"),
            ("LEVEL_ADVANCED", "Allegro"),
            ("LEVEL_STANDARD", "Vivace"),
        ];
        for (level, expected) in tiers {
            let payload = json!({"user": {"membership": {"level": level}}});
            assert_eq!(kimi_plan_tier(&payload).as_deref(), Some(expected));
        }
    }

    #[test]
    fn keeps_unknown_kimi_levels_truthful_and_ignores_unspecified_levels() {
        let future = json!({"user": {"membership": {"level": "LEVEL_FUTURE"}}});
        assert_eq!(kimi_plan_tier(&future).as_deref(), Some("LEVEL_FUTURE"));

        let unspecified = json!({"user": {"membership": {"level": "LEVEL_UNSPECIFIED"}}});
        assert_eq!(kimi_plan_tier(&unspecified), None);

        let named = json!({
            "plan_name": "  Custom Provider Plan  ",
            "user": {"membership": {"level": "LEVEL_INTERMEDIATE"}}
        });
        assert_eq!(
            kimi_plan_tier(&named).as_deref(),
            Some("Custom Provider Plan")
        );
    }

    #[test]
    fn derives_used_values_without_fabricating_missing_totals() {
        let complete = json!({"limit": 100, "remaining": 72, "reset_in": 60});
        let window = parse_window(&complete, &complete, None, "Limit", 0).unwrap();
        assert_eq!(window.used, Some(28.0));
        assert_eq!(window.remaining_percent, Some(72.0));
        assert_eq!(window.estimated_reset, Some(true));

        let partial = json!({"used": 12});
        let window = parse_window(&partial, &partial, None, "Limit", 1).unwrap();
        assert_eq!(window.total, None);
        assert_eq!(window.remaining, None);
        assert_eq!(window.remaining_percent, None);
    }

    #[test]
    fn labels_duration_windows_with_verbose_units() {
        let hourly_minutes = json!({"window": {"duration": 300, "timeUnit": "TIME_UNIT_MINUTES"}});
        assert_eq!(
            limit_label(
                &hourly_minutes,
                &hourly_minutes,
                hourly_minutes.get("window"),
                0
            ),
            "5-hour limit"
        );

        let sub_hour = json!({"window": {"duration": 30, "timeUnit": "TIME_UNIT_MINUTES"}});
        assert_eq!(
            limit_label(&sub_hour, &sub_hour, sub_hour.get("window"), 0),
            "30-minute limit"
        );

        let hourly = json!({"window": {"duration": 5, "timeUnit": "TIME_UNIT_HOURS"}});
        assert_eq!(
            limit_label(&hourly, &hourly, hourly.get("window"), 0),
            "5-hour limit"
        );

        let daily = json!({"window": {"duration": 7, "timeUnit": "TIME_UNIT_DAYS"}});
        assert_eq!(
            limit_label(&daily, &daily, daily.get("window"), 0),
            "7-day limit"
        );
        assert_eq!(
            parse_window_duration_seconds(&daily, &daily),
            Some(7 * 24 * 60 * 60)
        );
    }
}
