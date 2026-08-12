use async_trait::async_trait;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{
        AdapterSnapshot, BalanceBreakdown, BillingMode, Monitor, MonitorType, ProviderId,
        SourceKind,
    },
};

use super::{
    helpers::{checked, json, number, raw_or_access_token},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

pub struct DeepSeekBalanceAdapter {
    client: reqwest::Client,
}

impl DeepSeekBalanceAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for DeepSeekBalanceAdapter {
    fn strategy_id(&self) -> &'static str {
        "deepseek.api.balance"
    }

    fn strategy_kind(&self) -> &'static str {
        "official_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Deepseek && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = raw_or_access_token(&credential.secret)?;
        let response = checked(
            self.client
                .get("https://api.deepseek.com/user/balance")
                .bearer_auth(token)
                .send()
                .await,
            "DeepSeek",
        )
        .await?;
        let payload = json(response, "DeepSeek").await?;
        parse_snapshot(&payload)
    }
}

/// Parse the DeepSeek balance payload. Pure and fixture-testable.
fn parse_snapshot(payload: &Value) -> Result<AdapterSnapshot, AdapterError> {
    let balances = payload
        .get("balance_infos")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("DeepSeek did not return account balance information"))?;
    let selected = balances
        .iter()
        .find(|item| item.get("total_balance").and_then(number).is_some())
        .ok_or_else(|| invalid("DeepSeek did not return a numeric account balance"))?;
    let balance = selected
        .get("total_balance")
        .and_then(number)
        .ok_or_else(|| invalid("DeepSeek did not return a numeric account balance"))?;
    let currency = selected
        .get("currency")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let balance_breakdown = BalanceBreakdown {
        paid: selected.get("topped_up_balance").and_then(number),
        granted: selected.get("granted_balance").and_then(number),
    };
    let balance_breakdown = balance_breakdown.has_values().then_some(balance_breakdown);

    Ok(AdapterSnapshot {
        provider_identity: None,
        plan_tier: None,
        billing_mode: Some(BillingMode::Prepaid),
        currency,
        balance: Some(balance),
        balance_breakdown,
        cycle_spend: None,
        budget: None,
        usage_windows: Vec::new(),
        source_kind: SourceKind::Official,
        source_label: "DeepSeek official balance API".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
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
    use serde_json::json;

    #[test]
    fn parses_balance_and_currency() {
        let payload = json!({
            "balance_infos": [
                {
                    "currency": "CNY",
                    "total_balance": "48.50",
                    "topped_up_balance": "40.00",
                    "granted_balance": "8.50"
                }
            ]
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(48.50));
        assert_eq!(snapshot.currency.as_deref(), Some("CNY"));
        assert_eq!(snapshot.billing_mode, Some(BillingMode::Prepaid));
        assert_eq!(
            snapshot.balance_breakdown,
            Some(BalanceBreakdown {
                paid: Some(40.0),
                granted: Some(8.5),
            })
        );
    }

    #[test]
    fn picks_first_numeric_balance_when_multiple_present() {
        let payload = json!({
            "balance_infos": [
                {"currency": "CNY", "total_balance": null},
                {"currency": "CNY", "total_balance": 10.0}
            ]
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(10.0));
    }

    #[test]
    fn missing_balance_infos_is_invalid_data_not_zero() {
        let payload = json!({});
        let err = parse_snapshot(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn non_numeric_balance_is_invalid_data_not_zero() {
        let payload =
            json!({"balance_infos": [{"currency": "CNY", "total_balance": "unavailable"}]});
        let err = parse_snapshot(&payload).unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn missing_or_invalid_breakdown_components_stay_unknown() {
        let payload = json!({
            "balance_infos": [{
                "currency": "USD",
                "total_balance": "12.00",
                "topped_up_balance": "unavailable"
            }]
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(12.0));
        assert_eq!(snapshot.balance_breakdown, None);
    }

    #[test]
    fn partial_breakdown_does_not_invent_the_missing_component() {
        let payload = json!({
            "balance_infos": [{
                "currency": "USD",
                "total_balance": "12.00",
                "granted_balance": "2.00"
            }]
        });
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(
            snapshot.balance_breakdown,
            Some(BalanceBreakdown {
                paid: None,
                granted: Some(2.0),
            })
        );
    }

    #[test]
    fn missing_currency_is_allowed() {
        let payload = json!({"balance_infos": [{"total_balance": 5.0}]});
        let snapshot = parse_snapshot(&payload).unwrap();
        assert_eq!(snapshot.balance, Some(5.0));
        assert_eq!(snapshot.currency, None);
    }
}
