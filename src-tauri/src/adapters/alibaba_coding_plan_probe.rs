use std::{fmt, time::Duration};

use async_trait::async_trait;
use chrono::DateTime;
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use url::form_urlencoded;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorType, ProviderId, SourceKind, UsageWindow},
};

use super::{helpers::checked, AdapterError, AdapterErrorKind, ProviderAdapter};

const MAX_COOKIE_HEADER_BYTES: usize = 16 * 1024;
const MAX_COOKIE_FIELDS: usize = 128;
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const CONSOLE_QUOTA_API: &str =
    "zeldaEasy.broadscope-bailian.codingPlan.queryCodingPlanInstanceInfoV2";
const CONSOLE_RPC_PRODUCT: &str = "sfm_bailian";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlibabaCodingPlanRegion {
    International,
    ChinaMainland,
}

impl AlibabaCodingPlanRegion {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "intl" | "international" | "ap-southeast-1" => Some(Self::International),
            "cn" | "china" | "cn-beijing" => Some(Self::ChinaMainland),
            _ => None,
        }
    }

    fn host(self) -> &'static str {
        match self {
            Self::International => "modelstudio.console.alibabacloud.com",
            Self::ChinaMainland => "bailian.console.aliyun.com",
        }
    }

    fn current_region_id(self) -> &'static str {
        match self {
            Self::International => "ap-southeast-1",
            Self::ChinaMainland => "cn-beijing",
        }
    }

    fn commodity_code(self) -> &'static str {
        match self {
            Self::International => "sfm_codingplan_public_intl",
            Self::ChinaMainland => "sfm_codingplan_public_cn",
        }
    }

    fn dashboard_origin(self) -> &'static str {
        match self {
            Self::International => "https://modelstudio.console.alibabacloud.com",
            Self::ChinaMainland => "https://bailian.console.aliyun.com",
        }
    }

    fn console_referer(self) -> &'static str {
        match self {
            Self::International => {
                "https://modelstudio.console.alibabacloud.com/ap-southeast-1/?tab=coding-plan"
            }
            Self::ChinaMainland => "https://bailian.console.aliyun.com/cn-beijing/?tab=model",
        }
    }

    fn dashboard_url(self) -> &'static str {
        match self {
            Self::International => {
                "https://modelstudio.console.alibabacloud.com/ap-southeast-1/?tab=coding-plan#/efm/coding_plan"
            }
            Self::ChinaMainland => {
                "https://bailian.console.aliyun.com/cn-beijing/?tab=model#/efm/coding_plan"
            }
        }
    }

    fn console_site(self) -> &'static str {
        match self {
            Self::International => "MODELSTUDIO_ALIBABACLOUD",
            Self::ChinaMainland => "BAILIAN_ALIYUN",
        }
    }

    fn rpc_host(self) -> &'static str {
        match self {
            Self::International => "bailian-singapore-cs.alibabacloud.com",
            Self::ChinaMainland => "bailian-cs.console.aliyun.com",
        }
    }

    fn rpc_action(self) -> &'static str {
        match self {
            Self::International => "IntlBroadScopeAspnGateway",
            Self::ChinaMainland => "BroadScopeAspnGateway",
        }
    }

    fn rpc_url(self) -> String {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("action", self.rpc_action())
            .append_pair("product", CONSOLE_RPC_PRODUCT)
            .append_pair("api", CONSOLE_QUOTA_API)
            .append_pair("_v", "undefined")
            .finish();
        format!("https://{}/data/api.json?{query}", self.rpc_host())
    }
}

#[derive(PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
struct ManualCookieHeader(String);

impl ManualCookieHeader {
    fn parse(raw: &str) -> Result<Self, AlibabaCodingPlanProbeError> {
        let raw = raw.trim();
        let value = raw
            .strip_prefix("Cookie:")
            .or_else(|| raw.strip_prefix("cookie:"))
            .unwrap_or(raw)
            .trim();
        if value.is_empty()
            || value.len() > MAX_COOKIE_HEADER_BYTES
            || value.chars().any(char::is_control)
        {
            return Err(AlibabaCodingPlanProbeError::InvalidCookie);
        }
        let fields: Vec<&str> = value.split(';').collect();
        if fields.len() > MAX_COOKIE_FIELDS
            || fields.iter().any(|field| {
                let field = field.trim();
                let Some((name, value)) = field.split_once('=') else {
                    return true;
                };
                name.is_empty() || value.is_empty()
            })
        {
            return Err(AlibabaCodingPlanProbeError::InvalidCookie);
        }
        Ok(Self(value.to_string()))
    }

    fn cookie_value(&self, name: &str) -> Option<&str> {
        self.0.split(';').find_map(|field| {
            let (field_name, value) = field.trim().split_once('=')?;
            (field_name == name).then_some(value.trim())
        })
    }
}

#[derive(Zeroize, ZeroizeOnDrop)]
struct AlibabaCodingPlanRequestContract {
    #[zeroize(skip)]
    method: &'static str,
    url: String,
    origin: String,
    referer: String,
    #[zeroize(skip)]
    content_type: &'static str,
    cookie_header: String,
    csrf_token: Option<String>,
    body: String,
}

impl fmt::Debug for AlibabaCodingPlanRequestContract {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AlibabaCodingPlanRequestContract")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("origin", &self.origin)
            .field("referer", &self.referer)
            .field("content_type", &self.content_type)
            .field("cookie_header", &"<redacted>")
            .field(
                "csrf_token",
                &self.csrf_token.as_ref().map(|_| "<redacted>"),
            )
            .field("body", &"<redacted>")
            .finish()
    }
}

fn build_manual_cookie_request(
    region: AlibabaCodingPlanRegion,
    raw_cookie_header: &str,
) -> Result<AlibabaCodingPlanRequestContract, AlibabaCodingPlanProbeError> {
    let cookie = ManualCookieHeader::parse(raw_cookie_header)?;
    let sec_token = cookie
        .cookie_value("sec_token")
        .ok_or(AlibabaCodingPlanProbeError::MissingSecToken)?;
    let has_ticket = cookie.cookie_value("login_aliyunid_ticket").is_some();
    let has_account = ["login_aliyunid_pk", "login_current_pk", "login_aliyunid"]
        .iter()
        .any(|name| cookie.cookie_value(name).is_some());
    if !has_ticket || !has_account {
        return Err(AlibabaCodingPlanProbeError::MissingSessionCookies);
    }
    let mut cornerstone = json!({
        "feTraceId": uuid::Uuid::new_v4().to_string().to_ascii_lowercase(),
        "feURL": region.dashboard_url(),
        "protocol": "V2",
        "console": "ONE_CONSOLE",
        "productCode": "p_efm",
        "domain": region.host(),
        "consoleSite": region.console_site(),
        "userNickName": "",
        "userPrincipalName": "",
        "xsp_lang": "en-US"
    });
    if let Some(anonymous_id) = cookie.cookie_value("cna") {
        cornerstone["X-Anonymous-Id"] = Value::String(anonymous_id.to_string());
    }
    let params = json!({
        "Api": CONSOLE_QUOTA_API,
        "V": "1.0",
        "Data": {
            "queryCodingPlanInstanceInfoRequest": {
                "commodityCode": region.commodity_code(),
                "onlyLatestOne": true
            },
            "cornerstoneParam": cornerstone
        }
    });
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("params", &params.to_string())
        .append_pair("region", region.current_region_id())
        .append_pair("sec_token", sec_token)
        .finish();
    Ok(AlibabaCodingPlanRequestContract {
        method: "POST",
        url: region.rpc_url(),
        origin: region.dashboard_origin().to_string(),
        referer: region.console_referer().to_string(),
        content_type: "application/x-www-form-urlencoded",
        cookie_header: cookie.0.clone(),
        csrf_token: cookie
            .cookie_value("login_aliyunid_csrf")
            .or_else(|| cookie.cookie_value("csrf"))
            .map(str::to_string),
        body,
    })
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
enum AlibabaCodingPlanProbeError {
    #[error("Alibaba Coding Plan manual Cookie header is invalid")]
    InvalidCookie,
    #[error("Alibaba Coding Plan manual Cookie header is missing sec_token")]
    MissingSecToken,
    #[error("Alibaba Coding Plan manual Cookie header lacks an authenticated console session")]
    MissingSessionCookies,
    #[error("Alibaba Coding Plan console login is required")]
    LoginRequired,
    #[error("Alibaba Coding Plan response payload is invalid")]
    InvalidPayload,
    #[error("Alibaba Coding Plan response contains no usable quota window")]
    MissingQuota,
}

#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
struct AlibabaConsoleSessionCredential {
    cookie_header: String,
    region: String,
}

impl AlibabaConsoleSessionCredential {
    fn parse(secret: &str) -> Result<Self, AlibabaCodingPlanProbeError> {
        let credential: Self =
            serde_json::from_str(secret).map_err(|_| AlibabaCodingPlanProbeError::InvalidCookie)?;
        let region = AlibabaCodingPlanRegion::parse(credential.region.trim())
            .ok_or(AlibabaCodingPlanProbeError::InvalidCookie)?;
        build_manual_cookie_request(region, &credential.cookie_header)?;
        Ok(credential)
    }

    fn selected_region(&self) -> Result<AlibabaCodingPlanRegion, AlibabaCodingPlanProbeError> {
        AlibabaCodingPlanRegion::parse(self.region.trim())
            .ok_or(AlibabaCodingPlanProbeError::InvalidCookie)
    }
}

pub fn validate_console_session_credential(secret: &str) -> Result<(), String> {
    AlibabaConsoleSessionCredential::parse(secret)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub struct AlibabaCodingPlanAdapter {
    client: reqwest::Client,
}

impl AlibabaCodingPlanAdapter {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent(format!("AI Usage Monitor/{}", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(25))
            // A Console-session Cookie must never follow a redirect to another host.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Could not initialize the Alibaba Coding Plan client".to_string())?;
        Ok(Self { client })
    }
}

#[async_trait]
impl ProviderAdapter for AlibabaCodingPlanAdapter {
    fn strategy_id(&self) -> &'static str {
        "alibaba.coding_plan.console_rpc"
    }

    fn strategy_kind(&self) -> &'static str {
        "console_session"
    }

    fn supports(&self, monitor: &Monitor) -> bool {
        monitor.provider == ProviderId::Alibaba && monitor.monitor_type == MonitorType::Coding
    }

    fn is_available(&self, _monitor: &Monitor, credential: &ResolvedCredential) -> bool {
        credential.kind == "alibaba_console_session"
    }

    async fn fetch(
        &self,
        _monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError> {
        let parsed =
            AlibabaConsoleSessionCredential::parse(&credential.secret).map_err(map_probe_error)?;
        let region = parsed.selected_region().map_err(map_probe_error)?;
        let contract =
            build_manual_cookie_request(region, &parsed.cookie_header).map_err(map_probe_error)?;
        let mut request = self
            .client
            .post(&contract.url)
            .header(reqwest::header::ACCEPT, "*/*")
            .header(reqwest::header::CONTENT_TYPE, contract.content_type)
            .header(reqwest::header::COOKIE, &contract.cookie_header)
            .header(reqwest::header::ORIGIN, &contract.origin)
            .header(reqwest::header::REFERER, &contract.referer)
            .header("X-Requested-With", "XMLHttpRequest")
            .body(contract.body.clone());
        if let Some(csrf) = contract.csrf_token.as_deref() {
            request = request
                .header("x-xsrf-token", csrf)
                .header("x-csrf-token", csrf);
        }
        let response = checked(request.send().await, "Alibaba Coding Plan console").await?;
        let mut payload = read_response_capped(response).await?;
        let snapshot = parse_fixture_snapshot(&payload).map_err(map_probe_error);
        payload.zeroize();
        snapshot
    }
}

async fn read_response_capped(response: reqwest::Response) -> Result<String, AdapterError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(response_too_large());
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| AdapterError {
            kind: AdapterErrorKind::Temporary,
            message: "Alibaba Coding Plan response ended before completion".into(),
            retry_after_seconds: None,
        })?;
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            bytes.zeroize();
            return Err(response_too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            let mut invalid = error.into_bytes();
            invalid.zeroize();
            return Err(AdapterError {
                kind: AdapterErrorKind::InvalidData,
                message: "Alibaba Coding Plan returned non-text quota data".into(),
                retry_after_seconds: None,
            });
        }
    };
    Ok(text)
}

fn response_too_large() -> AdapterError {
    AdapterError {
        kind: AdapterErrorKind::InvalidData,
        message: "Alibaba Coding Plan response exceeded the 1 MiB safety limit".into(),
        retry_after_seconds: None,
    }
}

fn map_probe_error(error: AlibabaCodingPlanProbeError) -> AdapterError {
    let kind = match error {
        AlibabaCodingPlanProbeError::InvalidCookie
        | AlibabaCodingPlanProbeError::MissingSecToken
        | AlibabaCodingPlanProbeError::MissingSessionCookies
        | AlibabaCodingPlanProbeError::LoginRequired => AdapterErrorKind::AuthRequired,
        AlibabaCodingPlanProbeError::InvalidPayload | AlibabaCodingPlanProbeError::MissingQuota => {
            AdapterErrorKind::InvalidData
        }
    };
    AdapterError {
        kind,
        message: error.to_string(),
        retry_after_seconds: None,
    }
}

fn parse_fixture_snapshot(payload: &str) -> Result<AdapterSnapshot, AlibabaCodingPlanProbeError> {
    let parsed: Value =
        serde_json::from_str(payload).map_err(|_| AlibabaCodingPlanProbeError::InvalidPayload)?;
    let expanded = expand_embedded_json(parsed);
    if is_login_required(&expanded) {
        return Err(AlibabaCodingPlanProbeError::LoginRequired);
    }

    let instances = find_array(&expanded, "codingPlanInstanceInfos")
        .or_else(|| find_array(&expanded, "coding_plan_instance_infos"));
    let selected_instance = match instances.as_ref() {
        Some(entries) => {
            Some(select_active_instance(entries).ok_or(AlibabaCodingPlanProbeError::MissingQuota)?)
        }
        None => None,
    };
    let plan_tier = selected_instance
        .and_then(|instance| first_string(instance, &["planName", "plan_name", "packageName"]));
    let quota = selected_instance
        .and_then(|instance| {
            instance
                .get("codingPlanQuotaInfo")
                .or_else(|| instance.get("coding_plan_quota_info"))
        })
        .or_else(|| {
            if instances.is_none() {
                find_object(&expanded, "codingPlanQuotaInfo")
                    .or_else(|| find_object(&expanded, "coding_plan_quota_info"))
            } else {
                None
            }
        })
        .ok_or(AlibabaCodingPlanProbeError::MissingQuota)?;

    let mut usage_windows = Vec::new();
    if let Some(window) = quota_window(
        quota,
        "alibaba-5h",
        "5-hour limit",
        &["per5HourUsedQuota", "perFiveHourUsedQuota"],
        &["per5HourTotalQuota", "perFiveHourTotalQuota"],
        &[
            "per5HourQuotaNextRefreshTime",
            "perFiveHourQuotaNextRefreshTime",
        ],
        Some(5 * 60 * 60),
    ) {
        usage_windows.push(window);
    }
    if let Some(window) = quota_window(
        quota,
        "alibaba-weekly",
        "Weekly limit",
        &["perWeekUsedQuota"],
        &["perWeekTotalQuota"],
        &["perWeekQuotaNextRefreshTime"],
        Some(7 * 24 * 60 * 60),
    ) {
        usage_windows.push(window);
    }
    if let Some(window) = quota_window(
        quota,
        "alibaba-billing-month",
        "Billing month limit",
        &["perBillMonthUsedQuota", "perMonthUsedQuota"],
        &["perBillMonthTotalQuota", "perMonthTotalQuota"],
        &[
            "perBillMonthQuotaNextRefreshTime",
            "perMonthQuotaNextRefreshTime",
        ],
        None,
    ) {
        usage_windows.push(window);
    }
    if usage_windows.is_empty() {
        return Err(AlibabaCodingPlanProbeError::MissingQuota);
    }

    Ok(AdapterSnapshot {
        provider_identity: None,
        plan_tier,
        billing_mode: None,
        currency: None,
        balance: None,
        balance_breakdown: None,
        cycle_spend: None,
        budget: None,
        usage_windows,
        source_kind: SourceKind::Internal,
        source_label: "Alibaba Coding Plan Console RPC · experimental non-public source".into(),
        reset_credit_count: None,
        reset_credit_expiries: None,
    })
}

fn quota_window(
    quota: &Value,
    id: &str,
    label: &str,
    used_keys: &[&str],
    total_keys: &[&str],
    reset_keys: &[&str],
    window_duration_seconds: Option<u64>,
) -> Option<UsageWindow> {
    let used = first_number(quota, used_keys);
    let total = first_number(quota, total_keys);
    let reset_at = first_date(quota, reset_keys);
    if used.is_none() && total.is_none() && reset_at.is_none() {
        return None;
    }
    let remaining = match (used, total) {
        (Some(used), Some(total)) if total >= 0.0 => Some((total - used).max(0.0)),
        _ => None,
    };
    let used_percent = match (used, total) {
        (Some(used), Some(total)) if total > 0.0 => Some((used / total * 100.0).clamp(0.0, 100.0)),
        _ => None,
    };
    let remaining_percent = used_percent.map(|percent| 100.0 - percent);
    Some(UsageWindow {
        id: id.into(),
        label: label.into(),
        remaining_percent,
        used_percent,
        remaining,
        used,
        total,
        unit: Some("requests".into()),
        reset_at,
        estimated_reset: Some(false),
        window_duration_seconds,
    })
}

fn expand_embedded_json(value: Value) -> Value {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                    return expand_embedded_json(parsed);
                }
            }
            Value::String(text)
        }
        Value::Array(values) => {
            Value::Array(values.into_iter().map(expand_embedded_json).collect())
        }
        Value::Object(values) => Value::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, expand_embedded_json(value)))
                .collect::<Map<_, _>>(),
        ),
        other => other,
    }
}

fn is_login_required(value: &Value) -> bool {
    let code = find_string(value, &["code", "status", "statusCode"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    let message = find_string(value, &["message", "msg", "statusMessage"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    code.contains("needlogin")
        || code.contains("login")
        || message.contains("need to log in")
        || message.contains("login required")
}

fn select_active_instance(entries: &[Value]) -> Option<&Value> {
    let objects: Vec<&Value> = entries.iter().filter(|entry| entry.is_object()).collect();
    objects
        .iter()
        .copied()
        .find(|entry| {
            first_string(entry, &["status", "instanceStatus"])
                .map(|status| matches!(status.to_ascii_uppercase().as_str(), "ACTIVE" | "VALID"))
                .unwrap_or(false)
        })
        .or_else(|| (objects.len() == 1).then_some(objects[0]))
}

fn find_array(value: &Value, key: &str) -> Option<Vec<Value>> {
    match value {
        Value::Object(map) => {
            if let Some(array) = map.get(key).and_then(Value::as_array) {
                return Some(array.clone());
            }
            map.values().find_map(|value| find_array(value, key))
        }
        Value::Array(values) => values.iter().find_map(|value| find_array(value, key)),
        _ => None,
    }
}

fn find_object<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if let Some(object) = map.get(key).filter(|value| value.is_object()) {
                return Some(object);
            }
            map.values().find_map(|value| find_object(value, key))
        }
        Value::Array(values) => values.iter().find_map(|value| find_object(value, key)),
        _ => None,
    }
}

fn find_string(value: &Value, keys: &[&str]) -> Option<String> {
    match value {
        Value::Object(map) => {
            if let Some(value) = first_string(value, keys) {
                return Some(value);
            }
            map.values().find_map(|value| find_string(value, keys))
        }
        Value::Array(values) => values.iter().find_map(|value| find_string(value, keys)),
        _ => None,
    }
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str).map(str::to_owned))
}

fn first_number(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        let raw = value.get(*key)?;
        raw.as_f64()
            .or_else(|| raw.as_str()?.parse::<f64>().ok())
            .filter(|number| number.is_finite())
    })
}

fn first_date(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| parse_date(value.get(*key)?))
}

fn parse_date(value: &Value) -> Option<String> {
    if let Some(epoch) = value.as_i64() {
        let seconds = if epoch > 10_000_000_000 {
            epoch / 1000
        } else {
            epoch
        };
        return DateTime::from_timestamp(seconds, 0).map(|date| date.to_rfc3339());
    }
    let text = value.as_str()?.trim();
    if let Ok(epoch) = text.parse::<i64>() {
        return parse_date(&Value::Number(epoch.into()));
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUCCESS: &str = include_str!("fixtures/alibaba-coding-plan/success.json");
    const PARTIAL: &str = include_str!("fixtures/alibaba-coding-plan/partial.json");
    const LOGIN_REQUIRED: &str = include_str!("fixtures/alibaba-coding-plan/login-required.json");
    const MULTI_INSTANCE: &str = include_str!("fixtures/alibaba-coding-plan/multi-instance.json");

    #[test]
    fn parses_all_provider_reported_windows_from_sanitized_fixture() {
        let snapshot = parse_fixture_snapshot(SUCCESS).unwrap();
        assert_eq!(snapshot.plan_tier.as_deref(), Some("Coding Plan Pro"));
        assert_eq!(snapshot.usage_windows.len(), 3);
        let five_hour = &snapshot.usage_windows[0];
        assert_eq!(five_hour.used, Some(52.0));
        assert_eq!(five_hour.total, Some(1000.0));
        assert_eq!(five_hour.remaining, Some(948.0));
        assert_eq!(five_hour.remaining_percent, Some(94.8));
        assert_eq!(five_hour.window_duration_seconds, Some(5 * 60 * 60));
        assert!(five_hour.reset_at.is_some());
    }

    #[test]
    fn partial_fixture_preserves_unknown_usage_instead_of_zeroing_it() {
        let snapshot = parse_fixture_snapshot(PARTIAL).unwrap();
        let five_hour = snapshot
            .usage_windows
            .iter()
            .find(|window| window.id == "alibaba-5h")
            .unwrap();
        assert_eq!(five_hour.used, None);
        assert_eq!(five_hour.total, Some(500.0));
        assert_eq!(five_hour.remaining, None);
        assert_eq!(five_hour.remaining_percent, None);
        assert!(five_hour.reset_at.is_some());
    }

    #[test]
    fn console_need_login_fixture_maps_to_authentication_requirement() {
        assert_eq!(
            parse_fixture_snapshot(LOGIN_REQUIRED).unwrap_err(),
            AlibabaCodingPlanProbeError::LoginRequired
        );
    }

    #[test]
    fn wrapped_multi_instance_fixture_uses_only_the_active_plan() {
        let snapshot = parse_fixture_snapshot(MULTI_INSTANCE).unwrap();
        assert_eq!(snapshot.plan_tier.as_deref(), Some("Active Pro"));
        assert_eq!(snapshot.usage_windows[0].used, Some(20.0));
        assert_eq!(snapshot.usage_windows[0].total, Some(1000.0));
    }

    #[test]
    fn multi_instance_payload_without_active_proof_does_not_borrow_expired_quota() {
        let payload = r#"{
          "data": {
            "codingPlanInstanceInfos": [
              {
                "planName": "Expired Starter",
                "status": "EXPIRED",
                "codingPlanQuotaInfo": {
                  "per5HourUsedQuota": 99,
                  "per5HourTotalQuota": 100
                }
              },
              { "planName": "Unproven Pro" }
            ]
          }
        }"#;
        assert_eq!(
            parse_fixture_snapshot(payload).unwrap_err(),
            AlibabaCodingPlanProbeError::MissingQuota
        );
    }

    #[test]
    fn manual_cookie_contract_uses_only_fixed_https_console_hosts() {
        for (region, expected_rpc_host, expected_origin, expected_referer) in [
            (
                AlibabaCodingPlanRegion::International,
                "bailian-singapore-cs.alibabacloud.com",
                "https://modelstudio.console.alibabacloud.com",
                "https://modelstudio.console.alibabacloud.com/ap-southeast-1/?tab=coding-plan",
            ),
            (
                AlibabaCodingPlanRegion::ChinaMainland,
                "bailian-cs.console.aliyun.com",
                "https://bailian.console.aliyun.com",
                "https://bailian.console.aliyun.com/cn-beijing/?tab=model",
            ),
        ] {
            let request = build_manual_cookie_request(
                region,
                "Cookie: login_aliyunid_ticket=fixture; login_aliyunid_pk=fixture; sec_token=fixture-sec; login_aliyunid_csrf=fixture-csrf; cna=fixture-anonymous",
            )
            .unwrap();
            let url = url::Url::parse(&request.url).unwrap();
            assert_eq!(request.method, "POST");
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some(expected_rpc_host));
            assert_eq!(request.origin, expected_origin);
            assert_eq!(request.referer, expected_referer);
            assert_eq!(request.content_type, "application/x-www-form-urlencoded");
            assert!(request.cookie_header.contains("sec_token=fixture-sec"));
            assert!(request.body.contains("sec_token=fixture-sec"));
            assert!(request.body.contains("queryCodingPlanInstanceInfoV2"));
            assert!(request.body.contains("consoleSite"));
            assert!(request.body.contains("X-Anonymous-Id"));
            assert_eq!(request.csrf_token.as_deref(), Some("fixture-csrf"));
            let debug = format!("{request:?}");
            assert!(!debug.contains("fixture-sec"));
            assert!(!debug.contains("fixture-csrf"));
            assert!(debug.contains("<redacted>"));
        }
    }

    #[test]
    fn manual_cookie_contract_rejects_crlf_oversize_and_missing_sec_token() {
        assert_eq!(
            build_manual_cookie_request(
                AlibabaCodingPlanRegion::International,
                "session=fixture\r\nX-Injected: true; sec_token=fixture"
            )
            .unwrap_err(),
            AlibabaCodingPlanProbeError::InvalidCookie
        );
        assert_eq!(
            build_manual_cookie_request(
                AlibabaCodingPlanRegion::International,
                &format!("sec_token={}", "x".repeat(MAX_COOKIE_HEADER_BYTES))
            )
            .unwrap_err(),
            AlibabaCodingPlanProbeError::InvalidCookie
        );
        assert_eq!(
            build_manual_cookie_request(
                AlibabaCodingPlanRegion::International,
                "login_aliyunid_ticket=fixture"
            )
            .unwrap_err(),
            AlibabaCodingPlanProbeError::MissingSecToken
        );
        assert_eq!(
            build_manual_cookie_request(
                AlibabaCodingPlanRegion::International,
                "sec_token=fixture-sec"
            )
            .unwrap_err(),
            AlibabaCodingPlanProbeError::MissingSessionCookies
        );
    }
}
