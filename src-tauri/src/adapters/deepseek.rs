use async_trait::async_trait;
use serde_json::Value;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, BillingMode, Monitor, MonitorType, ProviderId, SourceKind},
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

        Ok(AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency,
            balance: Some(balance),
            cycle_spend: None,
            budget: None,
            usage_windows: Vec::new(),
            source_kind: SourceKind::Official,
            source_label: "DeepSeek official balance API".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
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
