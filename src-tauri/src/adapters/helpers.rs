use chrono::{DateTime, Duration, Utc};
use reqwest::{Response, StatusCode};
use serde_json::Value;

use super::{AdapterError, AdapterErrorKind};

pub async fn checked(
    response: Result<Response, reqwest::Error>,
    provider: &str,
) -> Result<Response, AdapterError> {
    let response = response.map_err(|error| AdapterError {
        kind: AdapterErrorKind::Temporary,
        message: if error.is_timeout() {
            format!("{provider} did not respond before the request timeout")
        } else {
            format!("Could not reach the {provider} usage service")
        },
        retry_after_seconds: None,
    })?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let retry_after_seconds = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let (kind, message) = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => (
            AdapterErrorKind::AuthRequired,
            format!(
                "{provider} rejected the credential; reconnect or refresh the original CLI login"
            ),
        ),
        StatusCode::TOO_MANY_REQUESTS => (
            AdapterErrorKind::RateLimited,
            format!("{provider} temporarily rate-limited usage checks"),
        ),
        _ if status.is_server_error() => (
            AdapterErrorKind::Temporary,
            format!("{provider} usage service is temporarily unavailable ({status})"),
        ),
        _ => (
            AdapterErrorKind::InvalidData,
            format!("{provider} usage request failed ({status})"),
        ),
    };
    Err(AdapterError {
        kind,
        message,
        retry_after_seconds,
    })
}

pub async fn json(response: Response, provider: &str) -> Result<Value, AdapterError> {
    response.json::<Value>().await.map_err(|_| AdapterError {
        kind: AdapterErrorKind::InvalidData,
        message: format!("{provider} returned an unreadable usage response"),
        retry_after_seconds: None,
    })
}

pub fn credential_json(secret: &str) -> Option<Value> {
    serde_json::from_str::<Value>(secret).ok()
}

pub fn access_token(secret: &str) -> Option<String> {
    let value = credential_json(secret)?;
    value
        .pointer("/access_token")
        .or_else(|| value.pointer("/accessToken"))
        .or_else(|| value.pointer("/token"))
        .or_else(|| value.pointer("/tokens/access_token"))
        .or_else(|| value.pointer("/claudeAiOauth/accessToken"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub fn raw_or_access_token(secret: &str) -> Result<String, AdapterError> {
    if secret.trim_start().starts_with('{') {
        access_token(secret).ok_or_else(|| AdapterError {
            kind: AdapterErrorKind::AuthRequired,
            message: "The credential file does not contain a usable access token".into(),
            retry_after_seconds: None,
        })
    } else if secret.trim().is_empty() {
        Err(AdapterError {
            kind: AdapterErrorKind::AuthRequired,
            message: "The credential is empty".into(),
            retry_after_seconds: None,
        })
    } else {
        Ok(secret.trim().to_string())
    }
}

pub fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

pub fn number_at(value: &Value, pointers: &[&str]) -> Option<f64> {
    pointers
        .iter()
        .find_map(|pointer| value.pointer(pointer).and_then(number))
}

pub fn string_at(value: &Value, pointers: &[&str]) -> Option<String> {
    pointers.iter().find_map(|pointer| {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(str::to_owned)
    })
}

pub fn reset_at(data: &Value) -> (Option<String>, Option<bool>) {
    for field in [
        "reset_at",
        "resetAt",
        "reset_time",
        "resetTime",
        "resets_at",
        "resetsAt",
    ] {
        if let Some(raw) = data.get(field) {
            if let Some(text) = raw.as_str() {
                if let Ok(date) = DateTime::parse_from_rfc3339(text) {
                    return (Some(date.to_rfc3339()), Some(false));
                }
                if let Ok(epoch) = text.parse::<i64>() {
                    if let Some(date) = DateTime::from_timestamp(epoch, 0) {
                        return (Some(date.to_rfc3339()), Some(false));
                    }
                }
            }
            if let Some(epoch) = raw
                .as_i64()
                .and_then(|value| DateTime::from_timestamp(value, 0))
            {
                return (Some(epoch.to_rfc3339()), Some(false));
            }
        }
    }
    for field in ["reset_in", "resetIn", "ttl"] {
        if let Some(seconds) = data.get(field).and_then(number) {
            let date = Utc::now() + Duration::seconds(seconds.max(0.0) as i64);
            return (Some(date.to_rfc3339()), Some(true));
        }
    }
    (None, None)
}

pub fn safe_percent(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}
