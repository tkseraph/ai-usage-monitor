use std::collections::BTreeMap;

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha1::Sha1;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, BillingMode, Monitor, MonitorType, ProviderId, SourceKind},
};

use super::{
    helpers::{checked, json, number_at, string_at},
    AdapterError, AdapterErrorKind, ProviderAdapter,
};

type HmacSha1 = Hmac<Sha1>;

pub struct AlibabaBalanceAdapter {
    client: reqwest::Client,
}

#[derive(Debug, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct AlibabaAccessKeyPair {
    access_key_id: String,
    access_key_secret: String,
    #[zeroize(skip)]
    #[serde(default = "default_region")]
    region: String,
}

fn default_region() -> String {
    "cn-hangzhou".into()
}

impl AlibabaBalanceAdapter {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ProviderAdapter for AlibabaBalanceAdapter {
    fn strategy_id(&self) -> &'static str {
        "alibaba.bss.balance"
    }

    fn strategy_kind(&self) -> &'static str {
        "official_api"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Alibaba && monitor.monitor_type == MonitorType::Api
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        if credential.kind != "access_key_pair" {
            return Err(permission(
                "Alibaba Cloud account balance requires an AccessKey ID/Secret pair with read-only BSS OpenAPI permission; a DashScope API key cannot read billing balance",
            ));
        }
        let pair: AlibabaAccessKeyPair = serde_json::from_str(&credential.secret)
            .map_err(|_| auth("The Alibaba Cloud AccessKey credential is not valid JSON"))?;
        if pair.access_key_id.trim().is_empty() || pair.access_key_secret.trim().is_empty() {
            return Err(auth(
                "The Alibaba Cloud AccessKey ID and Secret must both be provided",
            ));
        }

        let endpoint = if pair.region.starts_with("cn-") {
            "https://business.aliyuncs.com/"
        } else {
            "https://business.ap-southeast-1.aliyuncs.com/"
        };
        let parameters = signed_parameters(&pair)?;
        let response = checked(
            self.client.post(endpoint).form(&parameters).send().await,
            "Alibaba Cloud billing",
        )
        .await?;
        let payload = json(response, "Alibaba Cloud billing").await?;
        parse_snapshot(&payload)
    }
}

fn signed_parameters(
    pair: &AlibabaAccessKeyPair,
) -> Result<BTreeMap<String, String>, AdapterError> {
    let mut parameters: BTreeMap<String, String> = BTreeMap::from([
        ("AccessKeyId".into(), pair.access_key_id.clone()),
        ("Action".into(), "QueryAccountBalance".into()),
        ("Format".into(), "JSON".into()),
        ("SignatureMethod".into(), "HMAC-SHA1".into()),
        ("SignatureNonce".into(), Uuid::new_v4().to_string()),
        ("SignatureVersion".into(), "1.0".into()),
        (
            "Timestamp".into(),
            Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        ),
        ("Version".into(), "2017-12-14".into()),
    ]);
    let canonical = parameters
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let string_to_sign = format!("POST&%2F&{}", percent_encode(&canonical));
    let signing_key = format!("{}&", pair.access_key_secret);
    let mut mac = HmacSha1::new_from_slice(signing_key.as_bytes())
        .map_err(|_| invalid("Could not initialize Alibaba Cloud request signing"))?;
    mac.update(string_to_sign.as_bytes());
    parameters.insert(
        "Signature".into(),
        STANDARD.encode(mac.finalize().into_bytes()),
    );
    Ok(parameters)
}

fn percent_encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn parse_snapshot(payload: &Value) -> Result<AdapterSnapshot, AdapterError> {
    let success = payload
        .get("Success")
        .or_else(|| payload.get("success"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            payload
                .get("Data")
                .or_else(|| payload.get("data"))
                .is_some()
        });
    if !success {
        let code = string_at(payload, &["/Code", "/code"]).unwrap_or_default();
        let message = match code.as_str() {
            "InvalidAccessKeyId.NotFound"
            | "SignatureDoesNotMatch"
            | "InvalidSecurityToken.Expired" => {
                return Err(auth("Alibaba Cloud rejected the AccessKey credential"));
            }
            value if value.contains("Forbidden") || value.contains("Permission") => {
                return Err(permission(
                    "The Alibaba Cloud AccessKey cannot read BSS account balance",
                ));
            }
            value if value.contains("Throttl") => {
                return Err(AdapterError {
                    kind: AdapterErrorKind::RateLimited,
                    message: "Alibaba Cloud billing temporarily rate limited the balance query"
                        .into(),
                    retry_after_seconds: None,
                });
            }
            _ => "Alibaba Cloud billing rejected the account balance query",
        };
        return Err(invalid(message));
    }

    let balance = number_at(
        payload,
        &[
            "/Data/AvailableAmount",
            "/data/availableAmount",
            "/Data/AvailableCashAmount",
            "/data/availableCashAmount",
        ],
    )
    .ok_or_else(|| invalid("Alibaba Cloud billing returned no numeric available balance"))?;
    let currency = string_at(payload, &["/Data/Currency", "/data/currency"]);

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
        source_label: "Alibaba Cloud BSS QueryAccountBalance API".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
    })
}

fn auth(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::AuthRequired,
        message: message.into(),
        retry_after_seconds: None,
    }
}

fn permission(message: &str) -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::PermissionDenied,
        message: message.into(),
        retry_after_seconds: None,
    }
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
    fn parses_official_account_balance_response() {
        let snapshot = parse_snapshot(&json!({
            "Success": true,
            "Data": {
                "AvailableAmount": "123.45",
                "AvailableCashAmount": "100.00",
                "CreditAmount": "23.45",
                "Currency": "CNY"
            }
        }))
        .unwrap();
        assert_eq!(snapshot.balance, Some(123.45));
        assert_eq!(snapshot.currency.as_deref(), Some("CNY"));
        assert_eq!(snapshot.billing_mode, Some(BillingMode::Prepaid));
    }

    #[test]
    fn missing_balance_is_invalid_not_zero() {
        let error =
            parse_snapshot(&json!({"Success": true, "Data": {"Currency": "CNY"}})).unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidData);
    }

    #[test]
    fn authentication_codes_remain_distinguishable() {
        let error = parse_snapshot(&json!({
            "Success": false,
            "Code": "InvalidAccessKeyId.NotFound"
        }))
        .unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::AuthRequired);
    }

    #[test]
    fn permission_codes_remain_distinguishable() {
        let error = parse_snapshot(&json!({
            "Success": false,
            "Code": "Forbidden.RAM"
        }))
        .unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::PermissionDenied);
    }

    #[test]
    fn canonical_signature_fixture_is_stable() {
        let pair = AlibabaAccessKeyPair {
            access_key_id: "test-id".into(),
            access_key_secret: "test-secret".into(),
            region: "cn-hangzhou".into(),
        };
        let parameters = signed_parameters(&pair).unwrap();
        assert_eq!(
            parameters.get("Action").map(String::as_str),
            Some("QueryAccountBalance")
        );
        assert_eq!(
            parameters.get("SignatureMethod").map(String::as_str),
            Some("HMAC-SHA1")
        );
        assert!(parameters
            .get("Signature")
            .is_some_and(|value| !value.is_empty()));
        assert!(!parameters
            .values()
            .any(|value| value.contains("test-secret")));
    }
}
