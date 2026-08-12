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

pub struct AnthropicCostAdapter {
    client: reqwest::Client,
}

impl AnthropicCostAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for AnthropicCostAdapter {
    fn strategy_id(&self) -> &'static str {
        "anthropic.organization.costs"
    }

    fn strategy_kind(&self) -> &'static str {
        "official_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Anthropic && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let key = raw_or_access_token(&credential.secret)?;
        let now = Utc::now();
        let start = Utc
            .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
            .single()
            .ok_or_else(|| invalid("Could not calculate the Anthropic billing-period start"))?;
        let response = checked(
            self.client
                .get("https://api.anthropic.com/v1/organizations/cost_report")
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .query(&[
                    ("starting_at", start.to_rfc3339()),
                    ("ending_at", now.to_rfc3339()),
                    ("bucket_width", "1d".to_string()),
                ])
                .send()
                .await,
            "Anthropic organization billing",
        )
        .await?;
        let payload = json(response, "Anthropic organization billing").await?;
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
            source_label: "Anthropic organization cost report API".into(),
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
        .ok_or_else(|| invalid("Anthropic did not return organization cost buckets"))?;
    let mut total = 0.0;
    let mut observed_amount = false;
    let mut currency: Option<String> = None;
    for result in buckets
        .iter()
        .filter_map(|bucket| bucket.get("results").and_then(Value::as_array))
        .flatten()
    {
        let amount = result
            .get("amount")
            .and_then(number)
            .or_else(|| result.pointer("/amount/value").and_then(number))
            .or_else(|| result.get("cost").and_then(number));
        let Some(amount) = amount else {
            continue;
        };
        let item_currency = result
            .get("currency")
            .or_else(|| result.pointer("/amount/currency"))
            .and_then(Value::as_str)
            .map(|value| value.to_ascii_uppercase());
        if let (Some(existing), Some(candidate)) = (&currency, &item_currency) {
            if existing != candidate {
                return Err(invalid("Anthropic returned costs in multiple currencies"));
            }
        }
        if currency.is_none() {
            currency = item_currency;
        }
        observed_amount = true;
        total += amount;
    }
    if !observed_amount && !buckets.is_empty() {
        return Err(invalid(
            "Anthropic cost buckets contained no readable amounts",
        ));
    }
    Ok((total, currency))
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
    fn sums_daily_cost_buckets_into_cycle_spend() {
        let payload = json!({"data": [
            {"results": [{"amount": {"value": 1.50, "currency": "usd"}}]},
            {"results": [{"amount": {"value": 2.25, "currency": "USD"}}]},
        ]});
        let (total, currency) = aggregate_cost_buckets(&payload).unwrap();
        assert!((total - 3.75).abs() < 1e-9);
        assert_eq!(currency.as_deref(), Some("USD"));
    }

    #[test]
    fn accepts_flat_amount_and_cost_fields() {
        let payload = json!({"data": [
            {"results": [{"amount": 1.0, "currency": "USD"}]},
            {"results": [{"cost": 2.0}]},
        ]});
        let (total, _) = aggregate_cost_buckets(&payload).unwrap();
        assert!((total - 3.0).abs() < 1e-9);
    }

    #[test]
    fn empty_bucket_list_yields_zero_spend() {
        let payload = json!({"data": []});
        let (total, currency) = aggregate_cost_buckets(&payload).unwrap();
        assert_eq!(total, 0.0);
        assert_eq!(currency, None);
    }

    #[test]
    fn buckets_without_amounts_are_invalid_data() {
        let payload = json!({"data": [{"results": [{"description": "no amount"}]}]});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn mixed_currencies_are_rejected() {
        let payload = json!({"data": [
            {"results": [{"amount": 1.0, "currency": "USD"}]},
            {"results": [{"amount": 1.0, "currency": "EUR"}]},
        ]});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
        assert!(err.message.contains("multiple currencies"));
    }

    #[test]
    fn missing_data_field_is_invalid_data() {
        let payload = json!({});
        let err = aggregate_cost_buckets(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }
}
