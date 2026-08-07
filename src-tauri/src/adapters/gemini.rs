use async_trait::async_trait;
use chrono::Utc;
use serde_json::{json, Map, Value};

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{
    helpers::{checked, credential_json, json as response_json, number, safe_percent},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

const CODE_ASSIST_BASE: &str = "https://cloudcode-pa.googleapis.com/v1internal";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
// Public installed-application OAuth client metadata used by the upstream Gemini CLI.
const GEMINI_CLIENT_ID: &str =
    "REMOVED_GOOGLE_OAUTH_CLIENT_ID";
const GEMINI_CLIENT_SECRET: &str = "REMOVED_GOOGLE_OAUTH_CLIENT_SECRET";

pub struct GeminiCodeAssistAdapter {
    client: reqwest::Client,
}

impl GeminiCodeAssistAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for GeminiCodeAssistAdapter {
    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Google && monitor.monitor_type == MonitorType::Coding
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let token = self.resolve_access_token(&credential.secret).await?;
        let configured_project = std::env::var("GOOGLE_CLOUD_PROJECT")
            .ok()
            .or_else(|| std::env::var("GCLOUD_PROJECT").ok());
        let mut request = Map::new();
        let mut metadata = Map::new();
        metadata.insert("ideType".into(), Value::String("IDE_UNSPECIFIED".into()));
        metadata.insert(
            "platform".into(),
            Value::String("PLATFORM_UNSPECIFIED".into()),
        );
        metadata.insert("pluginType".into(), Value::String("GEMINI".into()));
        if let Some(project) = &configured_project {
            request.insert(
                "cloudaicompanionProject".into(),
                Value::String(project.clone()),
            );
            metadata.insert("duetProject".into(), Value::String(project.clone()));
        }
        request.insert("metadata".into(), Value::Object(metadata));

        let load_response = checked(
            self.client
                .post(format!("{CODE_ASSIST_BASE}:loadCodeAssist"))
                .bearer_auth(&token)
                .json(&Value::Object(request))
                .send()
                .await,
            "Gemini Code Assist",
        )
        .await?;
        let load = response_json(load_response, "Gemini Code Assist").await?;
        let project = load.get("cloudaicompanionProject").and_then(Value::as_str).map(str::to_owned)
            .or(configured_project)
            .ok_or_else(|| AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "Gemini Code Assist did not return a queryable Cloud project; finish Gemini CLI onboarding first".into(),
                retry_after_seconds: None,
            })?;

        let quota_response = checked(
            self.client
                .post(format!("{CODE_ASSIST_BASE}:retrieveUserQuota"))
                .bearer_auth(&token)
                .json(&json!({ "project": &project }))
                .send()
                .await,
            "Gemini Code Assist",
        )
        .await?;
        let quota = response_json(quota_response, "Gemini Code Assist").await?;
        let buckets = quota
            .get("buckets")
            .and_then(Value::as_array)
            .ok_or_else(|| AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "Gemini Code Assist returned no quota buckets".into(),
                retry_after_seconds: None,
            })?;
        let mut windows = Vec::new();
        for (index, bucket) in buckets.iter().enumerate() {
            let fraction = bucket.get("remainingFraction").and_then(number);
            let remaining = bucket.get("remainingAmount").and_then(number);
            if fraction.is_none() && remaining.is_none() {
                continue;
            }
            let remaining_percent = fraction.map(|value| safe_percent(value * 100.0));
            let total = match (remaining, fraction) {
                (Some(remaining), Some(fraction)) if fraction > 0.0 => Some(remaining / fraction),
                _ => None,
            };
            let used = match (total, remaining) {
                (Some(total), Some(remaining)) => Some((total - remaining).max(0.0)),
                _ => None,
            };
            let model = bucket.get("modelId").and_then(Value::as_str);
            let token_type = bucket.get("tokenType").and_then(Value::as_str);
            let label = match (model, token_type) {
                (Some(model), Some(token_type)) => format!("{model} · {token_type}"),
                (Some(model), None) => model.to_string(),
                (None, Some(token_type)) => token_type.to_string(),
                (None, None) => format!("Quota #{}", index + 1),
            };
            windows.push(UsageWindow {
                id: format!("gemini-bucket-{index}"),
                label,
                remaining_percent,
                used_percent: remaining_percent.map(|value| 100.0 - value),
                remaining,
                used,
                total,
                unit: token_type.map(str::to_owned),
                reset_at: bucket
                    .get("resetTime")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                estimated_reset: Some(false),
            });
        }
        if windows.is_empty() {
            return Err(AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "Gemini Code Assist returned no readable quota values".into(),
                retry_after_seconds: None,
            });
        }
        let tier = load
            .pointer("/paidTier/name")
            .or_else(|| load.pointer("/currentTier/name"))
            .or_else(|| load.pointer("/paidTier/id"))
            .or_else(|| load.pointer("/currentTier/id"))
            .and_then(Value::as_str)
            .map(str::to_owned);

        Ok(AdapterSnapshot {
            provider_identity: Some(project),
            plan_tier: tier,
            billing_mode: None,
            currency: None,
            balance: None,
            cycle_spend: None,
            budget: None,
            usage_windows: windows,
            source_kind: SourceKind::Internal,
            source_label: "Gemini CLI · Code Assist internal quota".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        })
    }
}

impl GeminiCodeAssistAdapter {
    async fn resolve_access_token(&self, secret: &str) -> Result<String, AdapterError> {
        if !secret.trim_start().starts_with('{') {
            if secret.trim().is_empty() {
                return Err(auth("The Google credential is empty"));
            }
            return Ok(secret.trim().to_string());
        }
        let payload = credential_json(secret)
            .ok_or_else(|| auth("The Gemini CLI credential file is not valid JSON"))?;
        let access_token = payload
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let expiry_ms = payload.get("expiry_date").and_then(number);
        let still_valid = expiry_ms
            .map(|expiry| expiry > (Utc::now().timestamp_millis() + 60_000) as f64)
            .unwrap_or(true);
        if still_valid {
            if let Some(token) = access_token {
                return Ok(token);
            }
        }
        let refresh_token = payload
            .get("refresh_token")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                auth("Gemini CLI must refresh its OAuth login before usage can be queried")
            })?;
        let response = checked(
            self.client
                .post(GOOGLE_TOKEN_URL)
                .form(&[
                    ("client_id", GEMINI_CLIENT_ID),
                    ("client_secret", GEMINI_CLIENT_SECRET),
                    ("refresh_token", refresh_token),
                    ("grant_type", "refresh_token"),
                ])
                .send()
                .await,
            "Google OAuth",
        )
        .await?;
        let refreshed = response_json(response, "Google OAuth").await?;
        refreshed
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| auth("Google OAuth did not return a refreshed access token"))
    }
}

fn auth(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::AuthRequired,
        message: message.into(),
        retry_after_seconds: None,
    }
}
