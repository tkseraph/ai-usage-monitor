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
        let balance = number_at(
            &payload,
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
        let currency = string_at(&payload, &["/data/currency", "/currency"]);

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
            source_label: "Moonshot official balance API".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}
