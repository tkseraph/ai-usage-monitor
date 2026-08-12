use async_trait::async_trait;
use chrono::{Datelike, TimeZone, Utc};
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, BillingMode, Monitor, MonitorType, ProviderId, SourceKind},
};

use super::{
    helpers::{checked, json, number, raw_or_access_token},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct OpenAICostAdapter {
    client: reqwest::Client,
}

impl OpenAICostAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for OpenAICostAdapter {
    fn strategy_id(&self) -> &'static str {
        "openai.organization.costs"
    }

    fn strategy_kind(&self) -> &'static str {
        "official_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Openai && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = require_admin_api_key(&credential.secret)?;
        let now = Utc::now();
        let start = Utc
            .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
            .single()
            .ok_or_else(|| invalid("Could not calculate the OpenAI billing-period start"))?;
        let response = checked(
            self.client
                .get("https://api.openai.com/v1/organization/costs")
                .bearer_auth(token)
                .query(&[
                    ("start_time", start.timestamp().to_string()),
                    ("end_time", now.timestamp().to_string()),
                    ("bucket_width", "1d".to_string()),
                    ("limit", "31".to_string()),
                ])
                .send()
                .await,
            "OpenAI organization billing",
        )
        .await?;
        let payload = json(response, "OpenAI organization billing").await?;
        let (total, currency) = aggregate_cost_buckets(&payload)?;
        Ok(AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Postpaid),
            currency,
            balance: None,
            balance_breakdown: None,
            cycle_spend: Some(total),
            budget: None,
            usage_windows: Vec::new(),
            source_kind: SourceKind::Official,
            source_label: "OpenAI organization costs API".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}

/// Sum the daily cost buckets into a single cycle spend, preserving the
/// original currency. Pure and fixture-testable.
fn aggregate_cost_buckets(payload: &Value) -> Result<(f64, Option<String>), AdapterError> {
    let buckets = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("OpenAI did not return organization cost buckets"))?;
    let mut total = 0.0;
    let mut observed_amount = false;
    let mut currency: Option<String> = None;
    for result in buckets
        .iter()
        .filter_map(|bucket| bucket.get("results").and_then(Value::as_array))
        .flatten()
    {
        let amount = result
            .pointer("/amount/value")
            .and_then(number)
            .or_else(|| result.get("amount").and_then(number));
        let Some(amount) = amount else {
            continue;
        };
        let item_currency = result
            .pointer("/amount/currency")
            .or_else(|| result.get("currency"))
            .and_then(Value::as_str)
            .map(|value| value.to_ascii_uppercase());
        if let (Some(existing), Some(candidate)) = (&currency, &item_currency) {
            if existing != candidate {
                return Err(invalid("OpenAI returned costs in multiple currencies"));
            }
        }
        if currency.is_none() {
            currency = item_currency;
        }
        observed_amount = true;
        total += amount;
    }
    if !observed_amount && !buckets.is_empty() {
        return Err(invalid("OpenAI cost buckets contained no readable amounts"));
    }
    Ok((total, currency))
}

fn require_admin_api_key(secret: &str) -> Result<String, AdapterError> {
    let token = raw_or_access_token(secret)?;
    if token.starts_with("sk-admin-") {
        return Ok(token);
    }
    Err(AdapterError {
        kind: AdapterErrorKind::PermissionDenied,
        message: if token.starts_with("sk-proj-") {
            "OpenAI project API keys (sk-proj-…) can call models but cannot read organization costs. Reconnect with an organization Admin API key (sk-admin-…) created by an organization owner."
                .into()
        } else {
            "OpenAI organization cost monitoring requires an Admin API key (sk-admin-…) created by an organization owner."
                .into()
        },
        retry_after_seconds: None,
    })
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

    #[test]
    fn requires_an_organization_admin_key_before_requesting_costs() {
        let project = require_admin_api_key("sk-proj-example").unwrap_err();
        assert_eq!(project.kind, AdapterErrorKind::PermissionDenied);
        assert!(project.message.contains("project API keys"));
        assert!(project.message.contains("sk-admin-"));

        let generic = require_admin_api_key("sk-example").unwrap_err();
        assert_eq!(generic.kind, AdapterErrorKind::PermissionDenied);
        assert!(generic.message.contains("Admin API key"));

        assert_eq!(
            require_admin_api_key("  sk-admin-example  ").unwrap(),
            "sk-admin-example"
        );
    }

    #[test]
    fn sums_daily_cost_buckets_into_cycle_spend() {
        let payload = serde_json::json!({"data": [
            {"results": [{"amount": {"value": 3.00, "currency": "usd"}}]},
            {"results": [{"amount": {"value": 1.75, "currency": "USD"}}]},
        ]});
        let (total, currency) = aggregate_cost_buckets(&payload).unwrap();
        assert!((total - 4.75).abs() < 1e-9);
        assert_eq!(currency.as_deref(), Some("USD"));
    }

    #[test]
    fn accepts_flat_amount_field() {
        let payload = serde_json::json!({"data": [
            {"results": [{"amount": 2.50, "currency": "USD"}]},
        ]});
        let (total, _) = aggregate_cost_buckets(&payload).unwrap();
        assert!((total - 2.50).abs() < 1e-9);
    }

    #[test]
    fn empty_bucket_list_yields_zero_spend() {
        let payload = serde_json::json!({"data": []});
        let (total, currency) = aggregate_cost_buckets(&payload).unwrap();
        assert_eq!(total, 0.0);
        assert_eq!(currency, None);
    }

    #[test]
    fn buckets_without_amounts_are_invalid_data() {
        let payload = serde_json::json!({"data": [{"results": [{"line_item": "x"}]}]});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn mixed_currencies_are_rejected() {
        let payload = serde_json::json!({"data": [
            {"results": [{"amount": {"value": 1.0}, "currency": "USD"}]},
            {"results": [{"amount": {"value": 1.0}, "currency": "JPY"}]},
        ]});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn missing_data_field_is_invalid_data() {
        let payload = serde_json::json!({});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }
}
