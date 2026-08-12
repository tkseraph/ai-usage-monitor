use async_trait::async_trait;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, BillingMode, Monitor, MonitorType, ProviderId, SourceKind},
};

use super::{
    helpers::{checked, json, number_at, raw_or_access_token, string_at},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct MoonshotBalanceAdapter {
    client: reqwest::Client,
}

impl MoonshotBalanceAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for MoonshotBalanceAdapter {
    fn strategy_id(&self) -> &'static str {
        "moonshot.api.balance"
    }

    fn strategy_kind(&self) -> &'static str {
        "official_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Moonshot && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let response = checked(
            self.client
                .get("https://api.moonshot.cn/v1/users/me/balance")
                .bearer_auth(token)
                .send()
                .await,
            "Moonshot",
        )
        .await?;
        let payload = json(response, "Moonshot").await?;
        parse_snapshot(&payload)
    }
}

/// Parse the Moonshot balance payload. Pure and fixture-testable.
fn parse_snapshot(payload: &serde_json::Value) -> Result<AdapterSnapshot, AdapterError> {
    let balance = number_at(
        payload,
        &[
            "/data/available_balance",
            "/data/availableBalance",
            "/available_balance",
            "/availableBalance",
            "/data/balance",
            "/balance",
        ],
    )
    .ok_or_else(|| AdapterError {
        kind: AdapterErrorKind::InvalidData,
        message: "Moonshot did not return a numeric available balance".into(),
        retry_after_seconds: None,
    })?;
    let currency = string_at(payload, &["/data/currency", "/currency"]);

    Ok(AdapterSnapshot {
        provider_identity: None,
        plan_tier: None,
        billing_mode: Some(BillingMode::Prepaid),
        currency,
        balance: Some(balance),
        balance_breakdown: None,
        cycle_spend: None,
        budget: None,
        usage_windows: Vec::new(),
        source_kind: SourceKind::Official,
        source_label: "Moonshot official balance API".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_nested_available_balance_and_currency() {
        let payload = json!({"data": {"available_balance": 88.10, "currency": "CNY"}});
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(88.10));
        assert_eq!(snapshot.currency.as_deref(), Some("CNY"));
        assert_eq!(snapshot.billing_mode, Some(BillingMode::Prepaid));
    }

    #[test]
    fn accepts_alternate_field_shapes() {
        for payload in [
            json!({"available_balance": 12.0}),
            json!({"data": {"availableBalance": 12.0}}),
            json!({"balance": 12.0}),
            json!({"data": {"balance": 12.0}}),
        ] {
            let snapshot = parse_snapshot(&payload).unwrap();
            assert_eq!(snapshot.balance, Some(12.0));
        }
    }

    #[test]
    fn string_numeric_balance_is_accepted() {
        let payload = json!({"data": {"available_balance": "33.25"}});
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(33.25));
    }

    #[test]
    fn missing_balance_is_invalid_data_not_zero() {
        let payload = json!({"data": {"currency": "CNY"}});
        let err = parse_snapshot(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }
}
