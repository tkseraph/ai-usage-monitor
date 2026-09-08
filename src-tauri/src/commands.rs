use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use chrono::{DateTime, Utc};
use futures::future::join_all;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use uuid::Uuid;
use zeroize::Zeroize;

use crate::{
    credentials::{detect_credentials as detect_provider_credentials, is_allowed_reference},
    models::{
        AlertRule, AppSettings, AuthorizationConnection, BackupBundle, BackupConnection,
        BackupExportResult, BackupImportResult, BackupMonitor, BillingMode, ConnectionMethod,
        ConnectionRecord, ConnectionStatus, CreateMonitorInput, CredentialCandidate,
        DiagnosticExportResult, HistoryPoint, Monitor, MonitorRecord, MonitorStatus, MonitorType,
        OAuthCapability, ProviderId, ReauthorizeMonitorInput, SetAlertRuleInput, SourceAttempt,
        SourceKind, SwitchMonitorConnectionInput,
    },
    refresh::{refresh_monitor_after_authorization, refresh_monitor_manual},
    state::AppState,
};

const BACKUP_SCHEMA_VERSION: u32 = 4;
const MIN_BACKUP_SCHEMA_VERSION: u32 = 1;
const BACKUP_APPLICATION: &str = "com.ai-usage-monitor.desktop";
const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BACKUP_MONITORS: usize = 10_000;
const MAX_BACKUP_CONNECTIONS: usize = 10_000;
const MAX_BACKUP_HISTORY_POINTS: usize = 500_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticBundle {
    schema_version: u32,
    application: &'static str,
    app_version: &'static str,
    exported_at: String,
    platform: DiagnosticPlatform,
    settings: DiagnosticSettings,
    monitors: Vec<DiagnosticMonitor>,
    snapshot_count: usize,
    snapshot_status_counts: BTreeMap<String, usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticPlatform {
    operating_system: &'static str,
    architecture: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticSettings {
    auto_refresh_enabled: bool,
    refresh_interval_minutes: u32,
    retention_days: i32,
    notifications_enabled: bool,
    theme: String,
    language: String,
    launch_at_login: bool,
    show_usage_pace: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticMonitor {
    provider: ProviderId,
    monitor_type: MonitorType,
    status: MonitorStatus,
    source_kind: SourceKind,
    source_attempts: Vec<SourceAttempt>,
    connection_status: ConnectionStatus,
    credential_mode: String,
    consecutive_failures: u32,
    has_last_success: bool,
    auto_refresh: bool,
    notifications_enabled: bool,
    archived: bool,
}

#[tauri::command(rename_all = "camelCase")]
pub fn list_monitors(
    state: State<'_, AppState>,
    include_archived: bool,
) -> Result<Vec<Monitor>, String> {
    state.db.list_monitors(include_archived)
}

#[tauri::command]
pub fn list_connections(
    state: State<'_, AppState>,
) -> Result<Vec<AuthorizationConnection>, String> {
    state.db.list_connections()
}

/// The single source of truth for which (provider, monitor_type) capabilities
/// exist in this build. The frontend uses this to drive the Add Monitor and
/// Reauthorize flows instead of a hard-coded capability table.
#[tauri::command]
pub fn list_capabilities() -> &'static [crate::capabilities::Capability] {
    crate::capabilities::CAPABILITIES
}

#[tauri::command(rename_all = "camelCase")]
pub fn oauth_capabilities(provider: ProviderId, monitor_type: MonitorType) -> Vec<OAuthCapability> {
    crate::oauth::capabilities(provider, monitor_type)
}

#[tauri::command(rename_all = "camelCase")]
pub fn begin_delegated_cli_oauth(
    state: State<'_, AppState>,
    provider: ProviderId,
    monitor_type: MonitorType,
) -> Result<crate::oauth::DelegatedCliOAuthSessionView, String> {
    let start = state
        .delegated_oauth_sessions
        .begin(provider, monitor_type)?;
    let view = start.view.clone();
    let manager = state.delegated_oauth_sessions.clone();
    let app = state.app.clone();
    tauri::async_runtime::spawn(async move {
        crate::oauth::run_delegated_cli_authorization(manager, app, start).await;
    });
    Ok(view)
}

#[tauri::command(rename_all = "camelCase")]
pub fn inspect_delegated_cli_oauth(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<crate::oauth::DelegatedCliOAuthSessionView, String> {
    state.delegated_oauth_sessions.inspect(&session_id)
}

#[tauri::command(rename_all = "camelCase")]
pub fn cancel_delegated_cli_oauth(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<crate::oauth::DelegatedCliOAuthSessionView, String> {
    state.delegated_oauth_sessions.cancel(&session_id)
}

#[tauri::command(rename_all = "camelCase")]
pub fn begin_oauth_authorization(
    provider: ProviderId,
    monitor_type: MonitorType,
) -> Result<crate::oauth::OAuthSessionView, String> {
    if !crate::oauth::supports_app_managed(provider, monitor_type) {
        return Err(
            "App-managed OAuth is unavailable for this Provider and monitor type. Use an official CLI OAuth connection when offered."
                .into(),
        );
    }
    Err("The verified app-managed OAuth Provider implementation is unavailable".into())
}

#[tauri::command(rename_all = "camelCase")]
pub fn inspect_oauth_authorization(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<crate::oauth::OAuthSessionView, String> {
    state.oauth_sessions.inspect(&session_id)
}

#[tauri::command(rename_all = "camelCase")]
pub fn cancel_oauth_authorization(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<crate::oauth::OAuthSessionView, String> {
    state.oauth_sessions.cancel(&session_id)
}

#[tauri::command(rename_all = "camelCase")]
pub fn finalize_oauth_authorization(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<AuthorizationConnection, String> {
    let connection_id = Uuid::new_v4().to_string();
    let store_key = format!("connection-{connection_id}");
    state.oauth_sessions.finalize_ready(&session_id, |context| {
        if !crate::oauth::supports_app_managed(context.provider, context.monitor_type) {
            return Err("The app-managed OAuth capability is no longer available".into());
        }
        state
            .credentials
            .save_oauth_bundle(&store_key, context.token_bundle)?;
        let now = Utc::now().to_rfc3339();
        let record = ConnectionRecord {
            connection: AuthorizationConnection {
                id: connection_id.clone(),
                provider: context.provider,
                method: ConnectionMethod::OauthApp,
                credential_kind: "oauth_token_bundle_v1".into(),
                label: "OAuth managed by AI Usage Monitor".into(),
                provider_identity: context.provider_identity.map(str::to_string),
                status: ConnectionStatus::Active,
                scope_id: crate::capabilities::infer_scope(
                    context.provider,
                    ConnectionMethod::OauthApp,
                    "oauth_token_bundle_v1",
                )
                .map(str::to_string),
                linked_monitor_count: 0,
                created_at: now.clone(),
                updated_at: now,
            },
            credential_path: None,
            credential_store_key: Some(store_key.clone()),
        };
        if let Err(error) = state.db.insert_connection(&record) {
            let _ = state.credentials.delete_manual(&store_key);
            return Err(error);
        }
        Ok(record.connection)
    })
}

#[tauri::command(rename_all = "camelCase")]
pub async fn delete_connection(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let provider = state.db.get_connection(&id)?.connection.provider;
    let _permit = state
        .provider_gate(provider)
        .acquire_owned()
        .await
        .map_err(|_| "Provider queue is shutting down".to_string())?;
    let record = state.db.get_connection(&id)?;
    if record.connection.linked_monitor_count > 0 {
        return Err("Disconnect all linked monitors before removing this connection".into());
    }
    if record.connection.method.owns_secret() {
        if let Some(key) = record.credential_store_key.as_deref() {
            let previous = state
                .credentials
                .load_app_owned(key, &record.connection.credential_kind)?;
            state.credentials.delete_manual(key)?;
            if let Err(error) = state.db.delete_connection(&id) {
                if let Some(previous) = previous.as_ref() {
                    let _ = state.credentials.save_manual(key, &previous.secret);
                }
                return Err(error);
            }
            return Ok(());
        }
    }
    state.db.delete_connection(&id)
}

// Share the Provider execution gate with refreshes. A credential/connection
// mutation cannot overtake an in-flight response and then receive its old data.
async fn lock_monitor_provider(
    state: &AppState,
    id: &str,
) -> Result<tokio::sync::OwnedSemaphorePermit, String> {
    let provider = state.db.get_record(id)?.monitor.provider;
    state
        .provider_gate(provider)
        .acquire_owned()
        .await
        .map_err(|_| "Provider queue is shutting down".to_string())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn switch_monitor_connection(
    state: State<'_, AppState>,
    input: SwitchMonitorConnectionInput,
) -> Result<Monitor, String> {
    let permit = lock_monitor_provider(&state, &input.monitor_id).await?;
    let monitor = state.db.get_record(&input.monitor_id)?;
    let connection = state.db.get_connection(&input.connection_id)?;
    if connection.connection.method == ConnectionMethod::OauthCli
        && crate::oauth::capabilities(monitor.monitor.provider, monitor.monitor.monitor_type)
            .is_empty()
    {
        return Err("The selected OAuth connection is not compatible with this monitor".into());
    }
    let capability =
        crate::capabilities::capability_for(monitor.monitor.provider, monitor.monitor.monitor_type)
            .ok_or_else(|| "This monitor has no registered capability".to_string())?;
    ensure_connection_compatible(&connection.connection, capability.id)?;
    state.db.switch_monitor_connection(
        &input.monitor_id,
        &input.connection_id,
        &Utc::now().to_rfc3339(),
    )?;
    drop(permit);
    refresh_monitor_after_authorization(state.inner().clone(), input.monitor_id).await
}

#[tauri::command(rename_all = "camelCase")]
pub fn list_history_page(
    state: State<'_, AppState>,
    monitor_id: String,
    since: Option<String>,
    before: Option<crate::models::HistoryCursor>,
    limit: Option<u32>,
) -> Result<crate::models::HistoryBatch, String> {
    validate_text(&monitor_id, 1, 128, "monitor ID")?;
    if let Some(since) = &since {
        validate_timestamp(since, "history start")?;
    }
    if let Some(before) = &before {
        validate_timestamp(&before.captured_at, "history cursor time")?;
        validate_text(&before.id, 1, 128, "history cursor ID")?;
    }
    state.db.list_history_page(
        &monitor_id,
        since.as_deref(),
        before.as_ref(),
        limit.unwrap_or(500),
    )
}

#[tauri::command]
pub fn updater_available(app: AppHandle) -> bool {
    app.config().plugins.0.get("updater").is_some_and(|config| {
        config
            .get("pubkey")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
            && config
                .get("endpoints")
                .and_then(|v| v.as_array())
                .is_some_and(|v| !v.is_empty())
    })
}

#[tauri::command(rename_all = "camelCase")]
pub fn list_history(
    state: State<'_, AppState>,
    monitor_id: Option<String>,
) -> Result<Vec<HistoryPoint>, String> {
    state.db.list_history(monitor_id.as_deref())
}

#[tauri::command(rename_all = "camelCase")]
pub fn clear_history(
    state: State<'_, AppState>,
    monitor_id: Option<String>,
) -> Result<usize, String> {
    state.db.clear_history(monitor_id.as_deref())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn refresh_monitor(state: State<'_, AppState>, id: String) -> Result<Monitor, String> {
    refresh_monitor_manual(state.inner().clone(), id).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn refresh_all(
    state: State<'_, AppState>,
    monitor_type: MonitorType,
) -> Result<crate::models::RefreshBatchResult, String> {
    let ids = state.db.list_ids_by_type(monitor_type)?;
    let results = join_all(
        ids.into_iter()
            .map(|id| refresh_monitor_manual(state.inner().clone(), id)),
    )
    .await;
    // A single failed refresh must not discard the successful ones; failures are
    // persisted on each monitor via update_failure, and skipped/failed entries are
    // returned here so the caller can report an accurate per-monitor outcome.
    let mut updated = Vec::new();
    let mut skipped = Vec::new();
    let mut failed = Vec::new();
    for result in results {
        match result {
            Ok(monitor) => updated.push(monitor),
            Err(message) => {
                let entry = crate::models::RefreshSkip {
                    monitor_id: String::new(),
                    reason: classify_refresh_error(&message).to_string(),
                    message: Some(message),
                };
                match entry.reason.as_str() {
                    "cooldown" | "in_flight" | "archived" | "auth_required" => skipped.push(entry),
                    _ => failed.push(entry),
                }
            }
        }
    }
    Ok(crate::models::RefreshBatchResult {
        updated,
        skipped,
        failed,
    })
}

fn classify_refresh_error(message: &str) -> &'static str {
    if message == "already_in_flight" {
        "in_flight"
    } else if message.contains("rate limited until") {
        "cooldown"
    } else if message.contains("Archived monitors") {
        "archived"
    } else if message.contains("retry delay is active") {
        "cooldown"
    } else if message.contains("reauthorization") || message.contains("auth") {
        "auth_required"
    } else {
        "error"
    }
}

#[tauri::command(rename_all = "camelCase")]
pub fn set_monitor_auto_refresh(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<Monitor, String> {
    state
        .db
        .set_auto_refresh(&id, enabled, &Utc::now().to_rfc3339())
}

#[tauri::command(rename_all = "camelCase")]
pub fn set_monitor_alert_rule(
    state: State<'_, AppState>,
    input: SetAlertRuleInput,
) -> Result<Monitor, String> {
    state
        .db
        .set_alert_rule(&input.id, &input.rule, &Utc::now().to_rfc3339())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn set_monitor_archived(
    state: State<'_, AppState>,
    id: String,
    archived: bool,
) -> Result<(), String> {
    let _permit = lock_monitor_provider(&state, &id).await?;
    state
        .db
        .set_archived(&id, archived, &Utc::now().to_rfc3339())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn delete_monitor(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let _permit = lock_monitor_provider(&state, &id).await?;
    state.db.delete_monitor(&id)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn create_monitor(
    state: State<'_, AppState>,
    mut input: CreateMonitorInput,
) -> Result<Monitor, String> {
    validate_create_input(&input)?;
    let permit = state
        .provider_gate(input.provider)
        .acquire_owned()
        .await
        .map_err(|_| "Provider queue is shutting down".to_string())?;
    let reusing_connection = input.connection_id.is_some();
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let mut created_secret_key: Option<String> = None;

    let (connection_id, credential_mode, credential_path, credential_store_key, credential_kind) =
        if let Some(connection_id) = input.connection_id.clone() {
            let connection = state.db.get_connection(&connection_id)?;
            if connection.connection.provider != input.provider {
                return Err("The selected connection belongs to a different Provider".into());
            }
            if connection.connection.status != crate::models::ConnectionStatus::Active {
                return Err("The selected connection requires reauthorization".into());
            }
            if connection.connection.method == ConnectionMethod::OauthCli
                && crate::oauth::capabilities(input.provider, input.monitor_type).is_empty()
            {
                return Err(
                    "The selected OAuth connection is not compatible with this monitor".into(),
                );
            }
            let capability =
                crate::capabilities::capability_for(input.provider, input.monitor_type)
                    .ok_or_else(|| "This monitor has no registered capability".to_string())?;
            ensure_connection_compatible(&connection.connection, capability.id)?;
            (
                connection_id,
                connection.connection.method.as_str().to_string(),
                connection.credential_path,
                connection.credential_store_key,
                connection.connection.credential_kind,
            )
        } else {
            let connection_id = Uuid::new_v4().to_string();
            match input.credential_mode.as_str() {
                "manual" => {
                    let mut secret = input
                        .credential_value
                        .take()
                        .ok_or_else(|| "Credential value is required".to_string())?;
                    if let Err(error) = validate_manual_credential_for_monitor(
                        input.provider,
                        input.monitor_type,
                        &input.credential_kind,
                        &secret,
                    ) {
                        secret.zeroize();
                        return Err(error);
                    }
                    let key = format!("connection-{connection_id}");
                    let saved = state.credentials.save_manual(&key, &secret);
                    secret.zeroize();
                    saved?;
                    created_secret_key = Some(key.clone());
                    (
                        connection_id,
                        "manual".into(),
                        None,
                        Some(key),
                        input.credential_kind.clone(),
                    )
                }
                "detected" | "detected_cli" | "oauth_cli" => {
                    let reference = input
                        .credential_path
                        .clone()
                        .ok_or_else(|| "Select a detected credential".to_string())?;
                    if !is_allowed_reference(input.provider, &reference) {
                        return Err(
                            "The selected credential reference is not an approved provider location"
                                .into(),
                        );
                    }
                    let candidate = detect_provider_credentials(input.provider)
                        .into_iter()
                        .find(|candidate| candidate.path == reference)
                        .ok_or_else(|| {
                            "The selected credential is no longer available".to_string()
                        })?;
                    if input.credential_mode == "oauth_cli"
                        && (!candidate.oauth_eligible
                            || crate::oauth::capabilities(input.provider, input.monitor_type)
                                .is_empty())
                    {
                        return Err(
                            "OAuth through an official CLI is not available for this monitor"
                                .into(),
                        );
                    }
                    (
                        connection_id,
                        if input.credential_mode == "oauth_cli" {
                            "oauth_cli".into()
                        } else {
                            "detected_cli".into()
                        },
                        Some(reference),
                        None,
                        candidate.kind,
                    )
                }
                _ => return Err("Unsupported credential mode".into()),
            }
        };

    if !reusing_connection {
        let method = ConnectionMethod::parse(&credential_mode)
            .ok_or_else(|| "Unsupported authorization connection method".to_string())?;
        if let Err(error) = ensure_credential_kind_compatible(
            input.provider,
            input.monitor_type,
            method,
            &credential_kind,
        ) {
            if let Some(key) = created_secret_key.as_deref() {
                let _ = state.credentials.delete_manual(key);
            }
            return Err(error);
        }
    }

    let monitor = Monitor {
        id: id.clone(),
        provider: input.provider,
        product: input.product.trim().to_string(),
        account_name: input.account_name.trim().to_string(),
        provider_identity: None,
        monitor_type: input.monitor_type,
        capability_id: crate::capabilities::capability_for(input.provider, input.monitor_type)
            .map(|cap| cap.id.to_string()),
        plan_tier: None,
        billing_mode: (input.monitor_type == MonitorType::Api).then_some(BillingMode::Unknown),
        currency: None,
        balance: None,
        balance_breakdown: None,
        cycle_spend: None,
        budget: None,
        usage_windows: Vec::new(),
        alert_rule: AlertRule::default(),
        status: MonitorStatus::Error,
        source_kind: SourceKind::Local,
        source_label: "Local credential · pending validation".into(),
        source_attempts: Vec::new(),
        last_success_at: None,
        last_attempt_at: None,
        next_retry_at: None,
        error_message: None,
        consecutive_failures: 0,
        failure_category: None,
        auto_refresh: true,
        archived: false,
        connection_id: Some(connection_id.clone()),
        credential_source: None,
        reset_credit_count: None,
        reset_credit_expiries: None,
    };
    let record = crate::models::MonitorRecord {
        monitor,
        connection_id,
        connection_status: crate::models::ConnectionStatus::Active,
        credential_mode,
        credential_kind,
        credential_path,
        credential_store_key,
    };
    if let Err(error) = state.db.insert_monitor(&record, &now) {
        if let Some(key) = created_secret_key.as_deref() {
            let _ = state.credentials.delete_manual(key);
        }
        return Err(error);
    }

    drop(permit);
    // Adding an account is an explicit action, independent of auto-refresh.
    match refresh_monitor_after_authorization(state.inner().clone(), id.clone()).await {
        Ok(monitor) => Ok(monitor),
        Err(_) => state.db.get_record(&id).map(|record| record.monitor),
    }
}

#[tauri::command(rename_all = "camelCase")]
pub async fn reauthorize_monitor(
    state: State<'_, AppState>,
    mut input: ReauthorizeMonitorInput,
) -> Result<Monitor, String> {
    let permit = lock_monitor_provider(&state, &input.id).await?;
    let record = state.db.get_record(&input.id)?;
    let connection = state.db.get_connection(&record.connection_id)?;
    let now = Utc::now().to_rfc3339();
    let old_method = connection.connection.method;
    let old_owned_key = old_method
        .owns_secret()
        .then(|| connection.credential_store_key.clone())
        .flatten();

    match input.credential_mode.as_str() {
        "manual" => {
            if ![
                "api_key",
                "admin_api_key",
                "access_token",
                "session",
                "alibaba_console_session",
                "access_key_pair",
            ]
            .contains(&input.credential_kind.as_str())
            {
                return Err("Unsupported manual credential type".into());
            }
            let mut secret = input
                .credential_value
                .take()
                .ok_or_else(|| "Credential value is required".to_string())?;
            if let Err(error) = validate_manual_credential_for_monitor(
                record.monitor.provider,
                record.monitor.monitor_type,
                &input.credential_kind,
                &secret,
            ) {
                secret.zeroize();
                return Err(error);
            }
            if let Err(error) = ensure_credential_kind_compatible(
                record.monitor.provider,
                record.monitor.monitor_type,
                ConnectionMethod::Manual,
                &input.credential_kind,
            ) {
                secret.zeroize();
                return Err(error);
            }
            let key = old_owned_key
                .clone()
                .unwrap_or_else(|| format!("connection-{}", record.connection_id));
            let previous = if old_owned_key.is_some() {
                state
                    .credentials
                    .load_app_owned(&key, &connection.connection.credential_kind)?
            } else {
                None
            };
            let saved = state.credentials.save_manual(&key, &secret);
            secret.zeroize();
            saved?;
            if let Err(error) = state.db.set_connection_reference(
                &record.connection_id,
                ConnectionMethod::Manual,
                &input.credential_kind,
                "macOS Keychain / Windows Credential Manager",
                None,
                Some(&key),
                &now,
            ) {
                if let Some(previous) = previous.as_ref() {
                    let _ = state.credentials.save_manual(&key, &previous.secret);
                } else {
                    let _ = state.credentials.delete_manual(&key);
                }
                return Err(error);
            }
        }
        "detected" | "detected_cli" | "oauth_cli" => {
            let reference = input
                .credential_path
                .clone()
                .ok_or_else(|| "Select a detected credential".to_string())?;
            if !is_allowed_reference(record.monitor.provider, &reference) {
                return Err(
                    "The selected credential reference is not an approved provider location".into(),
                );
            }
            let candidate = detect_provider_credentials(record.monitor.provider)
                .into_iter()
                .find(|candidate| candidate.path == reference)
                .ok_or_else(|| "The selected credential is no longer available".to_string())?;
            let method = if input.credential_mode == "oauth_cli" {
                if !candidate.oauth_eligible
                    || crate::oauth::capabilities(
                        record.monitor.provider,
                        record.monitor.monitor_type,
                    )
                    .is_empty()
                {
                    return Err(
                        "OAuth through an official CLI is not available for this monitor".into(),
                    );
                }
                ConnectionMethod::OauthCli
            } else {
                ConnectionMethod::DetectedCli
            };
            ensure_credential_kind_compatible(
                record.monitor.provider,
                record.monitor.monitor_type,
                method,
                &candidate.kind,
            )?;
            let label = if method == ConnectionMethod::OauthCli {
                "OAuth through official CLI"
            } else {
                &candidate.label
            };
            state.db.set_connection_reference(
                &record.connection_id,
                method,
                &candidate.kind,
                label,
                Some(&reference),
                None,
                &now,
            )?;
            if let Some(old_key) = old_owned_key.as_deref() {
                if let Err(error) = state.credentials.delete_manual(old_key) {
                    let old_label = match old_method {
                        ConnectionMethod::Manual => {
                            "macOS Keychain / Windows Credential Manager".to_string()
                        }
                        ConnectionMethod::OauthApp => {
                            "OAuth managed by AI Usage Monitor".to_string()
                        }
                        _ => connection
                            .credential_path
                            .clone()
                            .unwrap_or_else(|| "Authorization connection".into()),
                    };
                    let _ = state.db.set_connection_reference(
                        &record.connection_id,
                        old_method,
                        &connection.connection.credential_kind,
                        &old_label,
                        connection.credential_path.as_deref(),
                        connection.credential_store_key.as_deref(),
                        &now,
                    );
                    return Err(error);
                }
            }
        }
        _ => return Err("Unsupported credential mode".into()),
    }

    let ids = state.db.list_ids_by_connection(&record.connection_id)?;
    drop(permit);
    let _ = join_all(
        ids.into_iter()
            .map(|id| refresh_monitor_after_authorization(state.inner().clone(), id)),
    )
    .await;
    state
        .db
        .get_record(&record.monitor.id)
        .map(|item| item.monitor)
}

#[tauri::command(rename_all = "camelCase")]
pub fn detect_credentials(provider: ProviderId) -> Vec<CredentialCandidate> {
    detect_provider_credentials(provider)
}

#[tauri::command]
pub async fn export_backup(state: State<'_, AppState>) -> Result<BackupExportResult, String> {
    let monitors = state.db.list_monitors(true)?;
    let connections = state.db.list_connections()?;
    let history = state.db.list_history(None)?;
    let bundle = BackupBundle {
        schema_version: BACKUP_SCHEMA_VERSION,
        application: BACKUP_APPLICATION.into(),
        exported_at: Utc::now().to_rfc3339(),
        settings: state.db.get_settings()?,
        connections: connections.iter().map(Into::into).collect(),
        monitors: monitors.iter().map(Into::into).collect(),
        history,
    };
    let result = BackupExportResult {
        canceled: false,
        monitor_count: bundle.monitors.len(),
        history_count: bundle.history.len(),
    };
    let contents = serde_json::to_vec_pretty(&bundle)
        .map_err(|_| "Could not encode the credential-free backup".to_string())?;
    let filename = format!("ai-usage-monitor-{}.json", Utc::now().format("%Y-%m-%d"));
    let selected = rfd::AsyncFileDialog::new()
        .set_title("Export AI Usage Monitor backup")
        .add_filter("AI Usage Monitor backup", &["json"])
        .set_file_name(&filename)
        .save_file()
        .await;
    let Some(file) = selected else {
        return Ok(BackupExportResult {
            canceled: true,
            ..result
        });
    };
    write_private_file(file.path(), &contents)?;
    Ok(result)
}

#[tauri::command]
pub async fn export_diagnostics(
    state: State<'_, AppState>,
) -> Result<DiagnosticExportResult, String> {
    let records = state.db.list_records(true)?;
    let history = state.db.list_history(None)?;
    let settings = state.db.get_settings()?;
    let bundle = build_diagnostic_bundle(&records, &history, &settings);
    let result = DiagnosticExportResult {
        canceled: false,
        monitor_count: records.len(),
        snapshot_count: history.len(),
    };
    let contents = serde_json::to_vec_pretty(&bundle)
        .map_err(|_| "Could not encode the redacted diagnostic bundle".to_string())?;
    let filename = format!(
        "ai-usage-monitor-diagnostics-{}.json",
        Utc::now().format("%Y-%m-%d")
    );
    let selected = rfd::AsyncFileDialog::new()
        .set_title("Export redacted AI Usage Monitor diagnostics")
        .add_filter("Redacted diagnostic bundle", &["json"])
        .set_file_name(&filename)
        .save_file()
        .await;
    let Some(file) = selected else {
        return Ok(DiagnosticExportResult {
            canceled: true,
            ..result
        });
    };
    write_private_file(file.path(), &contents)?;
    Ok(result)
}

#[tauri::command]
pub async fn import_backup(state: State<'_, AppState>) -> Result<BackupImportResult, String> {
    let selected = rfd::AsyncFileDialog::new()
        .set_title("Import AI Usage Monitor backup")
        .add_filter("AI Usage Monitor backup", &["json"])
        .pick_file()
        .await;
    let Some(file) = selected else {
        return Ok(BackupImportResult {
            canceled: true,
            imported_monitor_count: 0,
            skipped_monitor_count: 0,
            imported_history_count: 0,
        });
    };
    let metadata = fs::symlink_metadata(file.path())
        .map_err(|_| "The selected backup file is unavailable".to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_BACKUP_BYTES
    {
        return Err("The selected backup must be a regular JSON file up to 64 MiB".into());
    }
    let contents =
        fs::read(file.path()).map_err(|_| "Could not read the backup file".to_string())?;
    let bundle: BackupBundle = serde_json::from_slice(&contents)
        .map_err(|_| "The selected file is not a valid AI Usage Monitor backup".to_string())?;
    validate_backup(&bundle)?;

    let current_settings = state.db.get_settings()?;
    let mut imported_settings = bundle.settings.clone().normalized();
    imported_settings.launch_at_login = current_settings.launch_at_login;
    imported_settings.diagnostics_enabled = current_settings.diagnostics_enabled;
    imported_settings.app_lock_enabled = current_settings.app_lock_enabled;

    let records =
        build_import_records(bundle.schema_version, &bundle.connections, bundle.monitors)?;
    let now = Utc::now().to_rfc3339();
    let (imported_monitor_count, skipped_monitor_count, imported_history_count) = state
        .db
        .import_backup(&records, &bundle.history, &imported_settings, &now)?;
    Ok(BackupImportResult {
        canceled: false,
        imported_monitor_count,
        skipped_monitor_count,
        imported_history_count,
    })
}

fn build_import_records(
    schema_version: u32,
    connections: &[BackupConnection],
    monitors: Vec<BackupMonitor>,
) -> Result<Vec<MonitorRecord>, String> {
    let imported_connections: HashMap<String, (String, ConnectionMethod, String)> = connections
        .iter()
        .map(|connection| {
            (
                connection.id.clone(),
                (
                    Uuid::new_v4().to_string(),
                    connection.method,
                    connection.credential_kind.clone(),
                ),
            )
        })
        .collect();

    monitors
        .into_iter()
        .map(|monitor| {
            let (imported_connection_id, connection_method, credential_kind) = if schema_version
                >= 3
            {
                let source_connection_id = monitor.connection_id.as_deref().ok_or_else(|| {
                    "A monitor is missing its validated authorization connection".to_string()
                })?;
                imported_connections
                    .get(source_connection_id)
                    .cloned()
                    .ok_or_else(|| {
                        "A monitor references an unavailable authorization connection".to_string()
                    })?
            } else {
                (
                    Uuid::new_v4().to_string(),
                    ConnectionMethod::Reauthorize,
                    String::new(),
                )
            };
            let source_label = format!(
                "Imported backup · {} · reauthorization required",
                monitor.source_label
            );
            Ok(MonitorRecord {
                monitor: Monitor {
                    id: monitor.id,
                    provider: monitor.provider,
                    product: monitor.product,
                    account_name: monitor.account_name,
                    provider_identity: monitor.provider_identity,
                    monitor_type: monitor.monitor_type,
                    capability_id: crate::capabilities::capability_for(
                        monitor.provider,
                        monitor.monitor_type,
                    )
                    .map(|cap| cap.id.to_string()),
                    plan_tier: monitor.plan_tier,
                    billing_mode: monitor.billing_mode,
                    currency: monitor.currency,
                    balance: monitor.balance,
                    balance_breakdown: monitor.balance_breakdown,
                    cycle_spend: monitor.cycle_spend,
                    budget: monitor.budget,
                    usage_windows: monitor.usage_windows,
                    alert_rule: monitor.alert_rule.normalized(monitor.monitor_type),
                    status: MonitorStatus::AuthRequired,
                    source_kind: monitor.source_kind,
                    source_label,
                    source_attempts: Vec::new(),
                    last_success_at: monitor.last_success_at,
                    last_attempt_at: None,
                    next_retry_at: None,
                    error_message: Some(
                        "Reconnect a credential after importing this credential-free backup".into(),
                    ),
                    consecutive_failures: 0,
                    failure_category: None,
                    auto_refresh: monitor.auto_refresh,
                    archived: monitor.archived,
                    connection_id: Some(imported_connection_id.clone()),
                    credential_source: None,
                    reset_credit_count: None,
                    reset_credit_expiries: None,
                },
                connection_id: imported_connection_id,
                connection_status: crate::models::ConnectionStatus::AuthRequired,
                credential_mode: connection_method.as_str().into(),
                credential_kind,
                credential_path: None,
                credential_store_key: None,
            })
        })
        .collect()
}

#[tauri::command]
pub fn get_settings(app: AppHandle, state: State<'_, AppState>) -> Result<AppSettings, String> {
    let mut settings = state.db.get_settings()?;
    if let Ok(enabled) = app.autolaunch().is_enabled() {
        settings.launch_at_login = enabled;
    }
    Ok(settings)
}

#[tauri::command(rename_all = "camelCase")]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let settings = settings.normalized();
    let previous = state.db.get_settings()?;
    if previous.launch_at_login != settings.launch_at_login {
        set_launch_at_login(&app, settings.launch_at_login)?;
    }
    let now = Utc::now().to_rfc3339();
    if let Err(error) = state.db.save_settings(&settings, &now) {
        if previous.launch_at_login != settings.launch_at_login {
            let _ = set_launch_at_login(&app, previous.launch_at_login);
        }
        return Err(error);
    }
    state.db.cleanup_history(settings.retention_days, &now)?;
    Ok(settings)
}

fn set_launch_at_login(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|_| "Could not update the operating system launch-at-login setting".to_string())
}

fn build_diagnostic_bundle(
    records: &[MonitorRecord],
    history: &[HistoryPoint],
    settings: &AppSettings,
) -> DiagnosticBundle {
    let mut snapshot_status_counts = BTreeMap::new();
    for point in history {
        *snapshot_status_counts
            .entry(point.status.as_str().to_string())
            .or_insert(0) += 1;
    }
    DiagnosticBundle {
        schema_version: 1,
        application: BACKUP_APPLICATION,
        app_version: env!("CARGO_PKG_VERSION"),
        exported_at: Utc::now().to_rfc3339(),
        platform: DiagnosticPlatform {
            operating_system: std::env::consts::OS,
            architecture: std::env::consts::ARCH,
        },
        settings: DiagnosticSettings {
            auto_refresh_enabled: settings.auto_refresh_enabled,
            refresh_interval_minutes: settings.refresh_interval_minutes,
            retention_days: settings.retention_days,
            notifications_enabled: settings.notifications_enabled,
            theme: settings.theme.clone(),
            language: settings.language.clone(),
            launch_at_login: settings.launch_at_login,
            show_usage_pace: settings.show_usage_pace,
        },
        monitors: records
            .iter()
            .map(|record| DiagnosticMonitor {
                provider: record.monitor.provider,
                monitor_type: record.monitor.monitor_type,
                status: record.monitor.status,
                source_kind: record.monitor.source_kind,
                source_attempts: record.monitor.source_attempts.clone(),
                connection_status: record.connection_status,
                credential_mode: record.credential_mode.clone(),
                consecutive_failures: record.monitor.consecutive_failures,
                has_last_success: record.monitor.last_success_at.is_some(),
                auto_refresh: record.monitor.auto_refresh,
                notifications_enabled: record.monitor.alert_rule.enabled,
                archived: record.monitor.archived,
            })
            .collect(),
        snapshot_count: history.len(),
        snapshot_status_counts,
    }
}

fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    if fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err("Refusing to overwrite a symbolic link".into());
    }
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options
        .open(path)
        .map_err(|_| "Could not create the backup file".to_string())?;
    output
        .write_all(contents)
        .and_then(|_| output.sync_all())
        .map_err(|_| "Could not write the backup file".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|_| "Could not secure the backup file permissions".to_string())?;
    }
    Ok(())
}

fn validate_backup(bundle: &BackupBundle) -> Result<(), String> {
    if !(MIN_BACKUP_SCHEMA_VERSION..=BACKUP_SCHEMA_VERSION).contains(&bundle.schema_version)
        || bundle.application != BACKUP_APPLICATION
    {
        return Err("This backup format is not supported by this version".into());
    }
    validate_timestamp(&bundle.exported_at, "backup export time")?;
    if bundle.monitors.len() > MAX_BACKUP_MONITORS
        || bundle.connections.len() > MAX_BACKUP_CONNECTIONS
        || bundle.history.len() > MAX_BACKUP_HISTORY_POINTS
    {
        return Err("The backup contains too many connections, monitors, or history points".into());
    }

    if bundle.schema_version < 3
        && (!bundle.connections.is_empty()
            || bundle
                .monitors
                .iter()
                .any(|monitor| monitor.connection_id.is_some()))
    {
        return Err("Legacy backups cannot contain authorization connections".into());
    }

    let mut connection_providers = HashMap::with_capacity(bundle.connections.len());
    for connection in &bundle.connections {
        validate_text(&connection.id, 1, 128, "connection ID")?;
        validate_text(&connection.credential_kind, 0, 120, "credential kind")?;
        validate_text(&connection.label, 1, 200, "connection label")?;
        if connection.label.contains('/') || connection.label.contains('\\') {
            return Err("The backup contains an unsafe connection label".into());
        }
        if connection_providers
            .insert(connection.id.as_str(), connection.provider)
            .is_some()
        {
            return Err("The backup contains duplicate connection IDs".into());
        }
    }

    let mut monitor_ids = HashSet::with_capacity(bundle.monitors.len());
    for monitor in &bundle.monitors {
        validate_text(&monitor.id, 1, 128, "monitor ID")?;
        if bundle.schema_version >= 3 {
            let connection_id = monitor
                .connection_id
                .as_deref()
                .ok_or_else(|| "A monitor is missing its authorization connection".to_string())?;
            match connection_providers.get(connection_id) {
                Some(provider) if *provider == monitor.provider => {}
                Some(_) => {
                    return Err(
                        "A monitor references an authorization connection for another Provider"
                            .into(),
                    )
                }
                None => {
                    return Err("A monitor references an unknown authorization connection".into())
                }
            }
        }
        validate_text(&monitor.product, 1, 120, "product name")?;
        validate_text(&monitor.account_name, 1, 120, "account name")?;
        validate_optional_text(
            monitor.provider_identity.as_deref(),
            512,
            "provider identity",
        )?;
        validate_optional_text(monitor.plan_tier.as_deref(), 120, "plan tier")?;
        validate_optional_text(monitor.currency.as_deref(), 24, "currency")?;
        validate_text(&monitor.source_label, 1, 512, "source label")?;
        if !monitor_ids.insert(monitor.id.as_str()) {
            return Err("The backup contains duplicate monitor IDs".into());
        }
        if let Some(value) = monitor.last_success_at.as_deref() {
            validate_timestamp(value, "last successful refresh time")?;
        }
        if monitor.usage_windows.len() > 100 {
            return Err("A monitor contains too many usage windows".into());
        }
        for window in &monitor.usage_windows {
            validate_text(&window.id, 1, 128, "usage-window ID")?;
            validate_text(&window.label, 1, 200, "usage-window label")?;
            validate_optional_text(window.unit.as_deref(), 64, "usage-window unit")?;
            if let Some(value) = window.reset_at.as_deref() {
                validate_timestamp(value, "usage-window reset time")?;
            }
            for number in [
                window.remaining_percent,
                window.used_percent,
                window.remaining,
                window.used,
                window.total,
            ]
            .into_iter()
            .flatten()
            {
                if !number.is_finite() {
                    return Err("The backup contains an invalid usage value".into());
                }
            }
        }
        for number in [monitor.balance, monitor.cycle_spend, monitor.budget]
            .into_iter()
            .chain(
                monitor
                    .balance_breakdown
                    .as_ref()
                    .into_iter()
                    .flat_map(|breakdown| [breakdown.paid, breakdown.granted]),
            )
            .flatten()
        {
            if !number.is_finite() {
                return Err("The backup contains an invalid billing value".into());
            }
        }
        validate_alert_rule(&monitor.alert_rule)?;
    }

    let mut history_ids = HashSet::with_capacity(bundle.history.len());
    for point in &bundle.history {
        validate_text(&point.id, 1, 128, "history ID")?;
        validate_text(&point.monitor_id, 1, 128, "history monitor ID")?;
        validate_timestamp(&point.captured_at, "history timestamp")?;
        if !monitor_ids.contains(point.monitor_id.as_str()) {
            return Err("The backup contains history for an unknown monitor".into());
        }
        if !history_ids.insert(point.id.as_str()) {
            return Err("The backup contains duplicate history IDs".into());
        }
        for number in [
            point.balance,
            point.remaining_percent,
            point.cycle_spend,
            point.budget,
        ]
        .into_iter()
        .chain(
            point
                .balance_breakdown
                .as_ref()
                .into_iter()
                .flat_map(|breakdown| [breakdown.paid, breakdown.granted]),
        )
        .flatten()
        {
            if !number.is_finite() {
                return Err("The backup contains an invalid history value".into());
            }
        }
    }
    Ok(())
}

fn validate_alert_rule(rule: &AlertRule) -> Result<(), String> {
    if !rule.quota_warning_percent.is_finite()
        || !rule.quota_critical_percent.is_finite()
        || !(0.0..=100.0).contains(&rule.quota_warning_percent)
        || !(0.0..=rule.quota_warning_percent).contains(&rule.quota_critical_percent)
        || !(1..=20).contains(&rule.consecutive_failure_threshold)
        || rule
            .api_balance_threshold
            .is_some_and(|value| !value.is_finite() || value < 0.0)
    {
        return Err("The backup contains an invalid alert rule".into());
    }
    Ok(())
}

fn validate_text(value: &str, minimum: usize, maximum: usize, field: &str) -> Result<(), String> {
    let length = value.chars().count();
    if length < minimum || length > maximum {
        return Err(format!("The backup contains an invalid {field}"));
    }
    Ok(())
}

fn validate_optional_text(value: Option<&str>, maximum: usize, field: &str) -> Result<(), String> {
    if let Some(value) = value {
        validate_text(value, 0, maximum, field)?;
    }
    Ok(())
}

fn validate_timestamp(value: &str, field: &str) -> Result<(), String> {
    DateTime::parse_from_rfc3339(value)
        .map(|_| ())
        .map_err(|_| format!("The backup contains an invalid {field}"))
}

fn verified_adapter_available(provider: ProviderId, monitor_type: MonitorType) -> bool {
    crate::capabilities::verified_adapter_available(provider, monitor_type)
}

/// The single validator that decides whether an existing connection may drive
/// a given monitor capability. Used by create, reauthorize, and switch so the
/// three paths can never drift apart.
fn ensure_connection_compatible(
    connection: &crate::models::AuthorizationConnection,
    capability_id: &str,
) -> Result<(), String> {
    let scope = connection.scope_id.as_deref().ok_or_else(|| {
        "This connection's authorization scope could not be identified; reauthorize it before reuse"
            .to_string()
    })?;
    if !crate::capabilities::connection_scope_allowed(capability_id, scope) {
        return Err(format!(
            "This connection (scope {scope}) is not authorized for capability {capability_id}"
        ));
    }
    Ok(())
}

fn ensure_credential_kind_compatible(
    provider: ProviderId,
    monitor_type: MonitorType,
    method: ConnectionMethod,
    credential_kind: &str,
) -> Result<(), String> {
    let capability = crate::capabilities::capability_for(provider, monitor_type)
        .ok_or_else(|| "This monitor has no registered capability".to_string())?;
    let scope = crate::capabilities::infer_scope(provider, method, credential_kind).ok_or_else(|| {
        "This credential type does not have a verified authorization scope for the selected monitor"
            .to_string()
    })?;
    if !crate::capabilities::connection_scope_allowed(capability.id, scope) {
        return Err(format!(
            "Credential scope {scope} is not authorized for capability {}",
            capability.id
        ));
    }
    Ok(())
}

fn validate_manual_credential_for_monitor(
    provider: ProviderId,
    monitor_type: MonitorType,
    credential_kind: &str,
    secret: &str,
) -> Result<(), String> {
    if credential_kind == "access_key_pair"
        && !(provider == ProviderId::Alibaba && monitor_type == MonitorType::Api)
    {
        return Err("Alibaba Cloud AccessKey pairs cannot be used for this monitor".into());
    }
    if provider == ProviderId::Alibaba && monitor_type == MonitorType::Coding {
        if credential_kind != "alibaba_console_session" {
            return Err(
                "Alibaba Coding Plan requires a manually supplied Console session; Qwen OAuth and DashScope API keys are not compatible"
                    .into(),
            );
        }
        return crate::adapters::alibaba_coding_plan_probe::validate_console_session_credential(
            secret,
        );
    }
    if provider == ProviderId::Alibaba && monitor_type == MonitorType::Api {
        if credential_kind != "access_key_pair" {
            return Err(
                "Alibaba Cloud account balance requires an AccessKey ID/Secret pair; a DashScope API key cannot read BSS balance"
                    .into(),
            );
        }
        let payload: serde_json::Value = serde_json::from_str(secret)
            .map_err(|_| "Alibaba Cloud AccessKey credential must be valid JSON".to_string())?;
        let id_ok = payload
            .get("accessKeyId")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| value.trim().len() >= 6);
        let secret_ok = payload
            .get("accessKeySecret")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| value.trim().len() >= 12);
        if id_ok && secret_ok {
            return Ok(());
        }
        return Err("Alibaba Cloud AccessKey ID and Secret are both required".into());
    }
    if provider != ProviderId::Openai || monitor_type != MonitorType::Api {
        return Ok(());
    }
    let token = secret.trim();
    if token.starts_with("sk-admin-") && token.len() > "sk-admin-".len() {
        return Ok(());
    }
    if token.starts_with("sk-proj-") {
        return Err(
            "OpenAI project API keys (sk-proj-…) can call models but cannot read organization costs. Use an organization Admin API key (sk-admin-…) created by an organization owner."
                .into(),
        );
    }
    Err(
        "OpenAI API cost monitoring requires an organization Admin API key (sk-admin-…) created by an organization owner."
            .into(),
    )
}

fn validate_create_input(input: &CreateMonitorInput) -> Result<(), String> {
    let account = input.account_name.trim();
    let product = input.product.trim();
    if account.is_empty() || account.chars().count() > 120 {
        return Err("Account name must contain 1 to 120 characters".into());
    }
    if product.is_empty() || product.chars().count() > 120 {
        return Err("Product name must contain 1 to 120 characters".into());
    }
    if !verified_adapter_available(input.provider, input.monitor_type) {
        return Err(
            "This provider/product does not have a verified read-only adapter in this build".into(),
        );
    }
    if input.connection_id.is_none()
        && input.credential_mode == "manual"
        && ![
            "api_key",
            "admin_api_key",
            "access_token",
            "session",
            "access_key_pair",
        ]
        .contains(&input.credential_kind.as_str())
    {
        return Err("Unsupported manual credential type".into());
    }
    if input.connection_id.is_none()
        && !["manual", "detected", "detected_cli", "oauth_cli"]
            .contains(&input.credential_mode.as_str())
    {
        return Err("Unsupported credential mode".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_cost_monitor_rejects_project_keys_before_secure_storage() {
        let error = validate_manual_credential_for_monitor(
            ProviderId::Openai,
            MonitorType::Api,
            "api_key",
            "sk-proj-example",
        )
        .unwrap_err();
        assert!(error.contains("cannot read organization costs"));
        assert!(error.contains("sk-admin-"));

        assert!(validate_manual_credential_for_monitor(
            ProviderId::Openai,
            MonitorType::Api,
            "admin_api_key",
            "sk-admin-example",
        )
        .is_ok());
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Moonshot,
            MonitorType::Api,
            "api_key",
            "sk-example",
        )
        .is_ok());
    }

    #[test]
    fn alibaba_coding_plan_accepts_only_scoped_console_sessions() {
        let valid = serde_json::json!({
            "cookieHeader": "login_aliyunid_ticket=fixture-ticket; login_aliyunid_pk=fixture-account; sec_token=fixture-sec",
            "region": "intl"
        })
        .to_string();
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Alibaba,
            MonitorType::Coding,
            "alibaba_console_session",
            &valid,
        )
        .is_ok());
        assert!(ensure_credential_kind_compatible(
            ProviderId::Alibaba,
            MonitorType::Coding,
            ConnectionMethod::Manual,
            "alibaba_console_session",
        )
        .is_ok());
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Alibaba,
            MonitorType::Coding,
            "api_key",
            "dashscope-key",
        )
        .unwrap_err()
        .contains("not compatible"));
        assert!(ensure_credential_kind_compatible(
            ProviderId::Alibaba,
            MonitorType::Coding,
            ConnectionMethod::DetectedCli,
            "qwen_cli",
        )
        .unwrap_err()
        .contains("not authorized"));
    }

    #[test]
    fn alibaba_balance_requires_a_complete_access_key_pair() {
        let valid = serde_json::json!({
            "accessKeyId": "LTAIexample",
            "accessKeySecret": "long-enough-secret",
            "region": "cn-hangzhou"
        })
        .to_string();
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Alibaba,
            MonitorType::Api,
            "access_key_pair",
            &valid,
        )
        .is_ok());
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Alibaba,
            MonitorType::Api,
            "api_key",
            "dashscope-key",
        )
        .unwrap_err()
        .contains("DashScope API key"));
        assert!(validate_manual_credential_for_monitor(
            ProviderId::Alibaba,
            MonitorType::Api,
            "access_key_pair",
            r#"{"accessKeyId":"LTAIexample"}"#,
        )
        .is_err());
    }

    #[test]
    fn backup_validation_accepts_versions_one_through_four() {
        let bundle = |schema_version| BackupBundle {
            schema_version,
            application: BACKUP_APPLICATION.into(),
            exported_at: "2026-08-05T00:00:00Z".into(),
            settings: AppSettings::default(),
            connections: vec![],
            monitors: vec![],
            history: vec![],
        };

        assert!(validate_backup(&bundle(1)).is_ok());
        assert!(validate_backup(&bundle(2)).is_ok());
        assert!(validate_backup(&bundle(3)).is_ok());
        assert!(validate_backup(&bundle(4)).is_ok());
        assert!(validate_backup(&bundle(0)).is_err());
        assert!(validate_backup(&bundle(5)).is_err());
    }

    fn backup_monitor(id: &str, connection_id: Option<&str>) -> BackupMonitor {
        BackupMonitor {
            id: id.into(),
            connection_id: connection_id.map(str::to_string),
            provider: ProviderId::Openai,
            product: "Codex".into(),
            account_name: format!("Account {id}"),
            provider_identity: None,
            monitor_type: MonitorType::Coding,
            plan_tier: None,
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            alert_rule: AlertRule::default(),
            source_kind: SourceKind::Local,
            source_label: "Local credential source".into(),
            last_success_at: None,
            auto_refresh: true,
            archived: false,
        }
    }

    #[test]
    fn version_three_import_preserves_method_and_shared_connection_structure() {
        let connections = vec![BackupConnection {
            id: "shared-source".into(),
            provider: ProviderId::Openai,
            method: ConnectionMethod::OauthCli,
            credential_kind: "codex_cli".into(),
            label: "OAuth through official CLI".into(),
        }];
        let records = build_import_records(
            3,
            &connections,
            vec![
                backup_monitor("monitor-a", Some("shared-source")),
                backup_monitor("monitor-b", Some("shared-source")),
            ],
        )
        .unwrap();

        assert_eq!(records.len(), 2);
        assert_eq!(records[0].connection_id, records[1].connection_id);
        assert_eq!(records[0].credential_mode, "oauth_cli");
        assert_eq!(records[1].credential_mode, "oauth_cli");
        assert_eq!(records[0].credential_kind, "codex_cli");
        assert_eq!(
            records[0].connection_status,
            crate::models::ConnectionStatus::AuthRequired
        );
        assert!(records.iter().all(|record| record.credential_path.is_none()
            && record.credential_store_key.is_none()
            && record.monitor.status == MonitorStatus::AuthRequired));
    }

    #[test]
    fn legacy_import_creates_separate_reauthorization_connections() {
        let records = build_import_records(
            2,
            &[],
            vec![
                backup_monitor("monitor-a", None),
                backup_monitor("monitor-b", None),
            ],
        )
        .unwrap();

        assert_ne!(records[0].connection_id, records[1].connection_id);
        assert!(records
            .iter()
            .all(|record| record.credential_mode == "reauthorize"
                && record.connection_status == crate::models::ConnectionStatus::AuthRequired));
    }

    #[test]
    fn backup_connection_export_replaces_runtime_paths_with_safe_labels() {
        let runtime = AuthorizationConnection {
            id: "connection-a".into(),
            provider: ProviderId::Openai,
            method: ConnectionMethod::DetectedCli,
            credential_kind: "codex_cli".into(),
            label: "/Users/private/.codex/auth.json".into(),
            provider_identity: Some("private@example.com".into()),
            status: crate::models::ConnectionStatus::Active,
            scope_id: None,
            linked_monitor_count: 1,
            created_at: "2026-08-05T00:00:00Z".into(),
            updated_at: "2026-08-05T00:00:00Z".into(),
        };
        let exported = BackupConnection::from(&runtime);
        let json = serde_json::to_string(&exported).unwrap();

        assert_eq!(exported.label, "Detected CLI credential");
        assert!(!json.contains("/Users/private"));
        assert!(!json.contains("private@example.com"));
        assert!(!json.contains("auth.json"));
    }

    #[test]
    fn diagnostic_bundle_excludes_account_values_paths_and_errors() {
        let record = MonitorRecord {
            monitor: Monitor {
                id: "secret-monitor-id".into(),
                provider: ProviderId::Openai,
                product: "Secret product".into(),
                account_name: "private@example.com".into(),
                provider_identity: Some("private@example.com".into()),
                monitor_type: MonitorType::Api,
                capability_id: None,
                plan_tier: Some("Private tier".into()),
                billing_mode: Some(BillingMode::Prepaid),
                currency: Some("USD".into()),
                balance: Some(9876.54),
                balance_breakdown: Some(crate::models::BalanceBreakdown {
                    paid: Some(9000.0),
                    granted: Some(876.54),
                }),
                cycle_spend: Some(123.45),
                budget: Some(1000.0),
                usage_windows: vec![],
                alert_rule: AlertRule::default(),
                status: MonitorStatus::Stale,
                source_kind: SourceKind::Official,
                source_label: "Sensitive source label".into(),
                source_attempts: vec![SourceAttempt {
                    strategy_id: "openai.organization.costs".into(),
                    kind: "official_api".into(),
                    status: crate::models::SourceAttemptStatus::Failed,
                    failure_category: Some("permission".into()),
                }],
                last_success_at: Some("2026-08-05T00:00:00Z".into()),
                last_attempt_at: Some("2026-08-05T00:10:00Z".into()),
                next_retry_at: Some("2026-08-05T00:40:00Z".into()),
                error_message: Some("Sensitive provider failure".into()),
                consecutive_failures: 2,
                failure_category: None,
                auto_refresh: true,
                archived: false,
                connection_id: Some("connection-secret".into()),
                credential_source: Some("~/.codex/auth.json".into()),
                reset_credit_count: None,
                reset_credit_expiries: None,
            },
            connection_id: "connection-secret".into(),
            connection_status: crate::models::ConnectionStatus::Active,
            credential_mode: "detected_cli".into(),
            credential_kind: "codex_cli".into(),
            credential_path: Some("~/.codex/auth.json".into()),
            credential_store_key: None,
        };
        let history = vec![HistoryPoint {
            id: "private-history-id".into(),
            monitor_id: "secret-monitor-id".into(),
            captured_at: "2026-08-05T00:00:00Z".into(),
            balance: Some(9876.54),
            balance_breakdown: Some(crate::models::BalanceBreakdown {
                paid: Some(9000.0),
                granted: Some(876.54),
            }),
            remaining_percent: Some(17.0),
            status: MonitorStatus::Healthy,
            cycle_spend: None,
            budget: None,
            currency: None,
            failure_category: None,
            usage_windows: vec![],
        }];
        let bundle = build_diagnostic_bundle(&[record], &history, &AppSettings::default());
        let json = serde_json::to_string(&bundle).unwrap();

        for sensitive in [
            "secret-monitor-id",
            "private-history-id",
            "private@example.com",
            "Secret product",
            "Private tier",
            "9876.54",
            "9000.0",
            "876.54",
            "123.45",
            "1000.0",
            "Sensitive source label",
            "Sensitive provider failure",
            "auth.json",
            "codex_cli",
        ] {
            assert!(!json.contains(sensitive), "leaked {sensitive}");
        }
        assert!(!json.contains("\"accountName\""));
        assert!(!json.contains("\"balance\""));
        assert!(!json.contains("\"remainingPercent\""));
        assert!(!json.contains("\"capturedAt\""));
        assert!(json.contains("openai"));
        assert!(json.contains("stale"));
        assert!(json.contains("detected"));
        assert!(json.contains("\"connectionStatus\":\"active\""));
        assert!(json.contains("openai.organization.costs"));
        assert!(json.contains("official_api"));
        assert!(json.contains("permission"));
        assert!(json.contains("\"snapshotCount\":1"));
    }
}
