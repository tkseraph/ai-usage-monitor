use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Openai,
    Alibaba,
    Zhipu,
    Moonshot,
    Deepseek,
    Google,
    Anthropic,
}

impl ProviderId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Alibaba => "alibaba",
            Self::Zhipu => "zhipu",
            Self::Moonshot => "moonshot",
            Self::Deepseek => "deepseek",
            Self::Google => "google",
            Self::Anthropic => "anthropic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai" => Some(Self::Openai),
            "alibaba" => Some(Self::Alibaba),
            "zhipu" => Some(Self::Zhipu),
            "moonshot" => Some(Self::Moonshot),
            "deepseek" => Some(Self::Deepseek),
            "google" => Some(Self::Google),
            "anthropic" => Some(Self::Anthropic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MonitorType {
    Coding,
    Api,
}

impl MonitorType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coding => "coding",
            Self::Api => "api",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "coding" => Some(Self::Coding),
            "api" => Some(Self::Api),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MonitorStatus {
    Healthy,
    Stale,
    Error,
    AuthRequired,
    RateLimited,
    Refreshing,
}

impl MonitorStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Stale => "stale",
            Self::Error => "error",
            Self::AuthRequired => "auth_required",
            Self::RateLimited => "rate_limited",
            Self::Refreshing => "refreshing",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "healthy" => Some(Self::Healthy),
            "stale" => Some(Self::Stale),
            "error" => Some(Self::Error),
            "auth_required" => Some(Self::AuthRequired),
            "rate_limited" => Some(Self::RateLimited),
            "refreshing" => Some(Self::Refreshing),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMethod {
    Manual,
    DetectedCli,
    OauthApp,
    OauthCli,
    Reauthorize,
}

impl ConnectionMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::DetectedCli => "detected_cli",
            Self::OauthApp => "oauth_app",
            Self::OauthCli => "oauth_cli",
            Self::Reauthorize => "reauthorize",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "detected" | "detected_cli" => Some(Self::DetectedCli),
            "oauth_app" => Some(Self::OauthApp),
            "oauth_cli" => Some(Self::OauthCli),
            "reauthorize" => Some(Self::Reauthorize),
            _ => None,
        }
    }

    pub fn owns_secret(self) -> bool {
        matches!(self, Self::Manual | Self::OauthApp)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Active,
    AuthRequired,
}

impl ConnectionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::AuthRequired => "auth_required",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "auth_required" => Some(Self::AuthRequired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizationConnection {
    pub id: String,
    pub provider: ProviderId,
    pub method: ConnectionMethod,
    pub credential_kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    pub status: ConnectionStatus,
    /// Fine-grained authorization scope (e.g. `openai.codex.oauth`). `None`
    /// means the scope could not be positively identified and the connection
    /// must be re-confirmed before it can drive new monitors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
    pub linked_monitor_count: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct ConnectionRecord {
    pub connection: AuthorizationConnection,
    pub credential_path: Option<String>,
    pub credential_store_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthCapability {
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    pub method: ConnectionMethod,
    pub label: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_installed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_supported: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegated_flow: Option<crate::oauth::DelegatedCliOAuthFlow>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Official,
    Local,
    Internal,
    Demo,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Local => "local",
            Self::Internal => "internal",
            Self::Demo => "demo",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "official" => Some(Self::Official),
            "local" => Some(Self::Local),
            "internal" => Some(Self::Internal),
            "demo" => Some(Self::Demo),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BillingMode {
    Prepaid,
    Postpaid,
    FreeTier,
    Unknown,
}

impl BillingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepaid => "prepaid",
            Self::Postpaid => "postpaid",
            Self::FreeTier => "free_tier",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "prepaid" => Some(Self::Prepaid),
            "postpaid" => Some(Self::Postpaid),
            "free_tier" => Some(Self::FreeTier),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AlertRule {
    pub enabled: bool,
    pub quota_warning_percent: f64,
    pub quota_critical_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_balance_threshold: Option<f64>,
    pub consecutive_failure_threshold: u32,
    pub notify_auth_failure: bool,
}

impl Default for AlertRule {
    fn default() -> Self {
        Self {
            enabled: true,
            quota_warning_percent: 20.0,
            quota_critical_percent: 10.0,
            api_balance_threshold: None,
            consecutive_failure_threshold: 3,
            notify_auth_failure: true,
        }
    }
}

impl AlertRule {
    pub fn normalized(mut self, monitor_type: MonitorType) -> Self {
        self.quota_warning_percent = normalize_percent(self.quota_warning_percent, 20.0);
        self.quota_critical_percent =
            normalize_percent(self.quota_critical_percent, 10.0).min(self.quota_warning_percent);
        self.consecutive_failure_threshold = self.consecutive_failure_threshold.clamp(1, 20);
        self.api_balance_threshold = match (monitor_type, self.api_balance_threshold) {
            (MonitorType::Api, Some(value)) if value.is_finite() && value >= 0.0 => Some(value),
            _ => None,
        };
        self
    }
}

fn normalize_percent(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        fallback
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BalanceBreakdown {
    /// Credit purchased or topped up by the account owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid: Option<f64>,
    /// Promotional or Provider-granted credit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted: Option<f64>,
}

impl BalanceBreakdown {
    pub fn has_values(&self) -> bool {
        self.paid.is_some() || self.granted.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_reset: Option<bool>,
    /// Provider-reported or contract-defined window length. Pace estimates are
    /// hidden when this is unknown; labels are never parsed to invent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_duration_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceAttemptStatus {
    Unavailable,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceAttempt {
    /// Stable reviewed identifier; never a URL, path, account, or credential value.
    pub strategy_id: String,
    /// Coarse source class such as `oauth_api`, `official_api`, or `console_session`.
    pub kind: String,
    pub status: SourceAttemptStatus,
    /// Machine-readable category only. Raw Provider and process errors are excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: String,
    pub provider: ProviderId,
    pub product: String,
    pub account_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    pub monitor_type: MonitorType,
    /// Resolved capability identifier (e.g. `openai.codex.usage`). Drives
    /// which adapters and connection scopes are valid for this monitor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_mode: Option<BillingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<f64>,
    /// Optional same-currency decomposition of the authoritative total balance.
    /// Missing components remain unknown rather than being coerced to zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_breakdown: Option<BalanceBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_spend: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<f64>,
    pub usage_windows: Vec<UsageWindow>,
    pub alert_rule: AlertRule,
    pub status: MonitorStatus,
    pub source_kind: SourceKind,
    pub source_label: String,
    /// Ordered, redacted source attempts from the most recent refresh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_attempts: Vec<SourceAttempt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_retry_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub consecutive_failures: u32,
    /// Machine-readable category of the most recent failure (e.g.
    /// `rate_limit`, `authentication`). Cleared on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_category: Option<String>,
    pub auto_refresh: bool,
    pub archived: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_credit_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_credit_expiries: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct MonitorRecord {
    pub monitor: Monitor,
    pub connection_id: String,
    pub connection_status: ConnectionStatus,
    pub credential_mode: String,
    pub credential_kind: String,
    pub credential_path: Option<String>,
    pub credential_store_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub id: String,
    pub monitor_id: String,
    pub captured_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_breakdown: Option<BalanceBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    pub status: MonitorStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_spend: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_category: Option<String>,
    /// Full usage-window set captured at this point; empty for legacy rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage_windows: Vec<UsageWindow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub captured_at: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryBatch {
    pub points: Vec<HistoryPoint>,
    pub next_cursor: Option<HistoryCursor>,
}

/// One skipped/failed entry in a batch refresh, with a stable reason so the
/// UI can distinguish cooldown, in-flight, and genuine failures.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshSkip {
    pub monitor_id: String,
    /// `cooldown` | `in_flight` | `archived` | `auth_required` | `error`
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Structured outcome of a whole-page refresh so the UI can report
/// "refreshed N, skipped M, failed K" instead of silently dropping failures.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshBatchResult {
    pub updated: Vec<Monitor>,
    pub skipped: Vec<RefreshSkip>,
    pub failed: Vec<RefreshSkip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub auto_refresh_enabled: bool,
    pub refresh_interval_minutes: u32,
    pub retention_days: i32,
    pub theme: String,
    pub language: String,
    pub launch_at_login: bool,
    pub notifications_enabled: bool,
    pub update_checks_enabled: bool,
    pub diagnostics_enabled: bool,
    pub show_usage_pace: bool,
    pub app_lock_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_refresh_enabled: true,
            refresh_interval_minutes: 30,
            retention_days: 365,
            theme: "system".into(),
            language: "system".into(),
            launch_at_login: false,
            notifications_enabled: true,
            update_checks_enabled: true,
            diagnostics_enabled: false,
            show_usage_pace: true,
            app_lock_enabled: false,
        }
    }
}

impl AppSettings {
    pub fn normalized(mut self) -> Self {
        self.refresh_interval_minutes = self.refresh_interval_minutes.max(30);
        if ![-1, 30, 90, 180, 365].contains(&self.retention_days) {
            self.retention_days = 365;
        }
        if !["system", "light", "dark"].contains(&self.theme.as_str()) {
            self.theme = "system".into();
        }
        if !["system", "zh-CN", "en"].contains(&self.language.as_str()) {
            self.language = "system".into();
        }
        // These controls remain off until their native implementations are available.
        self.diagnostics_enabled = false;
        self.app_lock_enabled = false;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialCandidate {
    pub id: String,
    pub label: String,
    pub path: String,
    pub kind: String,
    pub provider: ProviderId,
    pub oauth_eligible: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMonitorInput {
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    pub product: String,
    pub account_name: String,
    pub connection_id: Option<String>,
    pub credential_mode: String,
    pub credential_kind: String,
    pub credential_value: Option<String>,
    pub credential_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReauthorizeMonitorInput {
    pub id: String,
    pub credential_mode: String,
    pub credential_kind: String,
    pub credential_value: Option<String>,
    pub credential_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchMonitorConnectionInput {
    pub monitor_id: String,
    pub connection_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetAlertRuleInput {
    pub id: String,
    pub rule: AlertRule,
}

#[derive(Debug, Clone)]
pub struct AdapterSnapshot {
    pub provider_identity: Option<String>,
    pub plan_tier: Option<String>,
    pub billing_mode: Option<BillingMode>,
    pub currency: Option<String>,
    pub balance: Option<f64>,
    pub balance_breakdown: Option<BalanceBreakdown>,
    pub cycle_spend: Option<f64>,
    pub budget: Option<f64>,
    pub usage_windows: Vec<UsageWindow>,
    pub source_kind: SourceKind,
    pub source_label: String,
    pub reset_credit_count: Option<u32>,
    pub reset_credit_expiries: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupBundle {
    pub schema_version: u32,
    pub application: String,
    pub exported_at: String,
    pub settings: AppSettings,
    #[serde(default)]
    pub connections: Vec<BackupConnection>,
    pub monitors: Vec<BackupMonitor>,
    pub history: Vec<HistoryPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupConnection {
    pub id: String,
    pub provider: ProviderId,
    pub method: ConnectionMethod,
    pub credential_kind: String,
    pub label: String,
}

impl From<&AuthorizationConnection> for BackupConnection {
    fn from(connection: &AuthorizationConnection) -> Self {
        Self {
            id: connection.id.clone(),
            provider: connection.provider,
            method: connection.method,
            credential_kind: connection.credential_kind.clone(),
            label: match connection.method {
                ConnectionMethod::Manual => "Secure credential".into(),
                ConnectionMethod::DetectedCli => "Detected CLI credential".into(),
                ConnectionMethod::OauthApp => "OAuth managed by AI Usage Monitor".into(),
                ConnectionMethod::OauthCli => "OAuth through official CLI".into(),
                ConnectionMethod::Reauthorize => "Reauthorization required".into(),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupMonitor {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub provider: ProviderId,
    pub product: String,
    pub account_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    pub monitor_type: MonitorType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_mode: Option<BillingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<f64>,
    /// Optional same-currency decomposition of the authoritative total balance.
    /// Missing components remain unknown rather than being coerced to zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_breakdown: Option<BalanceBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle_spend: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<f64>,
    pub usage_windows: Vec<UsageWindow>,
    #[serde(default)]
    pub alert_rule: AlertRule,
    pub source_kind: SourceKind,
    pub source_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<String>,
    pub auto_refresh: bool,
    pub archived: bool,
}

impl From<&Monitor> for BackupMonitor {
    fn from(monitor: &Monitor) -> Self {
        Self {
            id: monitor.id.clone(),
            connection_id: monitor.connection_id.clone(),
            provider: monitor.provider,
            product: monitor.product.clone(),
            account_name: monitor.account_name.clone(),
            provider_identity: monitor.provider_identity.clone(),
            monitor_type: monitor.monitor_type,
            plan_tier: monitor.plan_tier.clone(),
            billing_mode: monitor.billing_mode,
            currency: monitor.currency.clone(),
            balance: monitor.balance,
            balance_breakdown: monitor.balance_breakdown.clone(),
            cycle_spend: monitor.cycle_spend,
            budget: monitor.budget,
            usage_windows: monitor.usage_windows.clone(),
            alert_rule: monitor.alert_rule.clone(),
            source_kind: monitor.source_kind,
            source_label: match monitor.source_kind {
                SourceKind::Official => "Official Provider API".into(),
                SourceKind::Local => "Local credential source".into(),
                SourceKind::Internal => "Provider internal read-only source".into(),
                SourceKind::Demo => "Demo data".into(),
            },
            last_success_at: monitor.last_success_at.clone(),
            auto_refresh: monitor.auto_refresh,
            archived: monitor.archived,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportResult {
    pub canceled: bool,
    pub monitor_count: usize,
    pub history_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticExportResult {
    pub canceled: bool,
    pub monitor_count: usize,
    pub snapshot_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupImportResult {
    pub canceled: bool,
    pub imported_monitor_count: usize,
    pub skipped_monitor_count: usize,
    pub imported_history_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_breakdown_omits_unknown_components_instead_of_serializing_zero() {
        let value = serde_json::to_value(BalanceBreakdown {
            paid: None,
            granted: Some(2.5),
        })
        .unwrap();
        assert!(value.get("paid").is_none());
        assert_eq!(
            value.get("granted").and_then(|value| value.as_f64()),
            Some(2.5)
        );
    }

    #[test]
    fn settings_enforce_minimum_refresh_interval() {
        let settings = AppSettings {
            refresh_interval_minutes: 5,
            diagnostics_enabled: true,
            app_lock_enabled: true,
            ..AppSettings::default()
        }
        .normalized();
        assert_eq!(settings.refresh_interval_minutes, 30);
        assert!(!settings.diagnostics_enabled);
        assert!(!settings.app_lock_enabled);
    }

    #[test]
    fn older_settings_default_new_notification_field() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({
            "autoRefreshEnabled": false,
            "refreshIntervalMinutes": 60,
            "retentionDays": 90,
            "theme": "dark",
            "language": "en",
            "launchAtLogin": false,
            "diagnosticsEnabled": false,
            "appLockEnabled": false
        }))
        .unwrap();

        assert!(settings.notifications_enabled);
        assert!(settings.update_checks_enabled);
        assert!(settings.show_usage_pace);
        assert!(!settings.auto_refresh_enabled);
        assert_eq!(settings.refresh_interval_minutes, 60);
    }

    #[test]
    fn backup_monitor_omits_credential_references_and_failure_details() {
        let monitor = Monitor {
            id: "monitor-1".into(),
            provider: ProviderId::Openai,
            product: "Codex".into(),
            account_name: "Test".into(),
            provider_identity: Some("account@example.com".into()),
            monitor_type: MonitorType::Coding,
            capability_id: None,
            plan_tier: Some("Plus".into()),
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            alert_rule: AlertRule::default(),
            status: MonitorStatus::AuthRequired,
            source_kind: SourceKind::Internal,
            source_label: "Internal usage endpoint".into(),
            source_attempts: Vec::new(),
            last_success_at: Some("2026-08-05T00:00:00Z".into()),
            last_attempt_at: Some("2026-08-05T00:10:00Z".into()),
            next_retry_at: Some("2026-08-05T01:10:00Z".into()),
            error_message: Some("Safe failure".into()),
            consecutive_failures: 2,
            failure_category: None,
            auto_refresh: true,
            archived: false,
            connection_id: Some("connection-1".into()),
            credential_source: Some("~/.codex/auth.json".into()),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };

        let value = serde_json::to_value(BackupMonitor::from(&monitor)).unwrap();
        assert!(value.get("credentialSource").is_none());
        assert!(value.get("errorMessage").is_none());
        assert!(value.get("lastAttemptAt").is_none());
        assert_eq!(
            value
                .get("alertRule")
                .and_then(|rule| rule.get("quotaWarningPercent"))
                .and_then(|value| value.as_f64()),
            Some(20.0)
        );
        assert!(!value.to_string().contains("auth.json"));
    }

    #[test]
    fn backup_schema_rejects_credential_fields() {
        let value = serde_json::json!({
            "schemaVersion": 1,
            "application": "com.ai-usage-monitor.desktop",
            "exportedAt": "2026-08-05T00:00:00Z",
            "settings": AppSettings::default(),
            "monitors": [{
                "id": "monitor-1",
                "provider": "openai",
                "product": "Codex",
                "accountName": "Test",
                "monitorType": "coding",
                "usageWindows": [],
                "sourceKind": "internal",
                "sourceLabel": "Internal",
                "autoRefresh": true,
                "archived": false,
                "credentialPath": "~/.codex/auth.json"
            }],
            "history": []
        });

        assert!(serde_json::from_value::<BackupBundle>(value).is_err());
    }

    #[test]
    fn alert_rules_normalize_thresholds_by_monitor_type() {
        let api = AlertRule {
            enabled: false,
            quota_warning_percent: f64::NAN,
            quota_critical_percent: 150.0,
            api_balance_threshold: Some(-1.0),
            consecutive_failure_threshold: 0,
            notify_auth_failure: false,
        }
        .normalized(MonitorType::Api);
        assert_eq!(api.quota_warning_percent, 20.0);
        assert_eq!(api.quota_critical_percent, 20.0);
        assert_eq!(api.api_balance_threshold, None);
        assert_eq!(api.consecutive_failure_threshold, 1);
        assert!(!api.enabled);
        assert!(!api.notify_auth_failure);

        let coding = AlertRule {
            api_balance_threshold: Some(25.0),
            ..AlertRule::default()
        }
        .normalized(MonitorType::Coding);
        assert_eq!(coding.api_balance_threshold, None);
    }

    #[test]
    fn version_one_backup_defaults_missing_alert_rules() {
        let value = serde_json::json!({
            "schemaVersion": 1,
            "application": "com.ai-usage-monitor.desktop",
            "exportedAt": "2026-08-05T00:00:00Z",
            "settings": AppSettings::default(),
            "monitors": [{
                "id": "monitor-1",
                "provider": "openai",
                "product": "Codex",
                "accountName": "Test",
                "monitorType": "coding",
                "usageWindows": [],
                "sourceKind": "internal",
                "sourceLabel": "Internal",
                "autoRefresh": true,
                "archived": false
            }],
            "history": []
        });

        let bundle: BackupBundle = serde_json::from_value(value).unwrap();
        assert_eq!(bundle.schema_version, 1);
        assert_eq!(bundle.monitors[0].alert_rule, AlertRule::default());
    }

    #[test]
    fn frontend_contract_uses_camel_case_fields() {
        let window = UsageWindow {
            id: "w".into(),
            label: "Window".into(),
            remaining_percent: Some(50.0),
            used_percent: None,
            remaining: None,
            used: None,
            total: None,
            unit: None,
            reset_at: None,
            estimated_reset: None,
            window_duration_seconds: None,
        };
        let value = serde_json::to_value(window).unwrap();
        assert_eq!(
            value
                .get("remainingPercent")
                .and_then(|value| value.as_f64()),
            Some(50.0)
        );
        assert!(value.get("remaining_percent").is_none());
    }
}
