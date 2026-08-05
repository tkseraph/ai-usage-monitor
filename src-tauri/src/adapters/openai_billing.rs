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
    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Openai && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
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

        Ok(AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Postpaid),
            currency,
            balance: None,
            cycle_spend: Some(total),
            budget: None,
            usage_windows: Vec::new(),
            source_kind: SourceKind::Official,
            source_label: "OpenAI organization costs API".into(),
        })
    }
}

fn invalid(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::InvalidData,
        message: message.into(),
        retry_after_seconds: None,
    }
}
