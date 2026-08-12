use async_trait::async_trait;
use chrono::{DateTime, Utc};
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
    fn strategy_id(&self) -> &'static str {
        "google.gemini.code_assist"
    }

    fn strategy_kind(&self) -> &'static str {
        "oauth_api"
    }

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
        parse_snapshot(&load, &quota, project)
    }
}

/// Parse the official Gemini CLI loadCodeAssist + retrieveUserQuota contract.
/// Kept pure so sanitized fixtures can guard the read-only adapter shape.
fn parse_snapshot(
    load: &Value,
    quota: &Value,
    project: String,
) -> Result<AdapterSnapshot, AdapterError> {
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
                .filter(|value| DateTime::parse_from_rfc3339(value).is_ok())
                .map(str::to_owned),
            estimated_reset: Some(false),
            window_duration_seconds: None,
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
        balance_breakdown: None,
        cycle_spend: None,
        budget: None,
        usage_windows: windows,
        source_kind: SourceKind::Internal,
        source_label: "Gemini CLI · Code Assist internal quota".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
    })
}

impl GeminiCodeAssistAdapter {
    /// Resolve an access token from the Gemini CLI credential file.
    ///
    /// Security boundary: we never use the file's `refresh_token` and never
    /// perform an OAuth token exchange ourselves. If the access token has
    /// expired, the user must refresh or re-login through the official Gemini
    /// CLI — this app only reads the credential, it never writes or rotates it.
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
        // Access token expired (or missing). Do NOT touch the refresh token —
        // ask the user to re-run the official CLI login instead.
        Err(auth(
            "Gemini CLI access token has expired; run `gemini` to refresh the login, then retry",
        ))
    }
}

fn auth(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::AuthRequired,
        message: message.into(),
        retry_after_seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adapter() -> GeminiCodeAssistAdapter {
        GeminiCodeAssistAdapter::new(reqwest::Client::new())
    }

    #[tokio::test]
    async fn valid_access_token_is_used_without_refresh() {
        // Build a payload whose expiry_date is far in the future and which
        // also carries a refresh_token. The adapter must return the access
        // token directly and never touch the refresh token.
        let future_ms = (Utc::now().timestamp_millis() + 3_600_000) as f64;
        let payload = json!({
            "access_token": "ya29.valid-token",
            "expiry_date": future_ms,
            "refresh_token": "should-never-be-used",
        });
        let token = adapter()
            .resolve_access_token(&payload.to_string())
            .await
            .unwrap();
        assert_eq!(token, "ya29.valid-token");
    }

    #[tokio::test]
    async fn expired_access_token_returns_auth_required_without_refresh_exchange() {
        // Expired access token + a refresh_token present. The adapter must
        // refuse to perform a token exchange and return AuthRequired instead.
        let past_ms = (Utc::now().timestamp_millis() - 3_600_000) as f64;
        let payload = json!({
            "access_token": "ya29.expired-token",
            "expiry_date": past_ms,
            "refresh_token": "must-not-be-used",
        });
        let err = adapter()
            .resolve_access_token(&payload.to_string())
            .await
            .unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::AuthRequired);
        assert!(err.message.contains("gemini"));
    }

    #[tokio::test]
    async fn missing_expiry_treats_token_as_still_valid() {
        let payload = json!({
            "access_token": "ya29.no-expiry",
            "refresh_token": "must-not-be-used",
        });
        let token = adapter()
            .resolve_access_token(&payload.to_string())
            .await
            .unwrap();
        assert_eq!(token, "ya29.no-expiry");
    }

    #[tokio::test]
    async fn non_json_secret_is_treated_as_raw_token() {
        let token = adapter()
            .resolve_access_token("raw-access-token")
            .await
            .unwrap();
        assert_eq!(token, "raw-access-token");
    }

    #[tokio::test]
    async fn empty_secret_is_auth_error() {
        let err = adapter().resolve_access_token("   ").await.unwrap_err();
        assert_eq!(err.kind, AdapterErrorKind::AuthRequired);
    }

    #[test]
    fn parses_current_official_cli_quota_contract() {
        let snapshot = parse_snapshot(
            &json!({"paidTier": {"name": "Google AI Pro"}}),
            &json!({"buckets": [
                {
                    "modelId": "gemini-2.5-pro",
                    "tokenType": "requests",
                    "remainingFraction": 0.65,
                    "remainingAmount": "65",
                    "resetTime": "2026-08-10T00:00:00Z"
                }
            ]}),
            "project-1".into(),
        )
        .unwrap();
        assert_eq!(snapshot.provider_identity.as_deref(), Some("project-1"));
        assert_eq!(snapshot.plan_tier.as_deref(), Some("Google AI Pro"));
        let window = &snapshot.usage_windows[0];
        assert_eq!(window.remaining_percent, Some(65.0));
        assert_eq!(window.used_percent, Some(35.0));
        assert_eq!(window.total, Some(100.0));
    }

    #[test]
    fn invalid_reset_time_is_dropped_without_losing_quota() {
        let snapshot = parse_snapshot(
            &json!({"currentTier": {"id": "standard-tier"}}),
            &json!({"buckets": [{"modelId": "gemini", "remainingFraction": 0.2, "resetTime": "bad"}]}),
            "project-1".into(),
        )
        .unwrap();
        assert_eq!(snapshot.usage_windows[0].remaining_percent, Some(20.0));
        assert_eq!(snapshot.usage_windows[0].reset_at, None);
    }

    #[test]
    fn unreadable_quota_is_invalid_not_zero() {
        let error = parse_snapshot(
            &json!({}),
            &json!({"buckets": [{"modelId": "gemini"}]}),
            "project-1".into(),
        )
        .unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn no_google_oauth_constants_remain() {
        // Regression guard: the Gemini CLI OAuth client identity and the
        // token endpoint must not be reintroduced into this adapter. Patterns
        // are built by concatenation so this test's own source does not match.
        let source = include_str!("gemini.rs");
        let forbidden = [
            concat!("GOCS", "PX-"),
            concat!("apps.", "googleusercontent.com"),
            concat!("oauth2.googleapis.com/", "token"),
            concat!("grant", "_type"),
            concat!("client", "_secret"),
        ];
        for needle in forbidden {
            assert!(
                !source.contains(needle),
                "forbidden OAuth artifact present: {needle}"
            );
        }
    }
}
