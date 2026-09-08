use chrono::{Duration, Utc};

use crate::{
    adapters::{AdapterError, AdapterErrorKind},
    database::Database,
    models::{ConnectionStatus, Monitor, SourceAttempt},
    state::AppState,
};

pub async fn refresh_monitor_inner(state: AppState, id: String) -> Result<Monitor, String> {
    refresh_monitor_with_policy(state, id, RefreshOrigin::Scheduled).await
}

pub async fn refresh_monitor_manual(state: AppState, id: String) -> Result<Monitor, String> {
    refresh_monitor_with_policy(state, id, RefreshOrigin::Manual).await
}

pub async fn refresh_monitor_after_authorization(
    state: AppState,
    id: String,
) -> Result<Monitor, String> {
    refresh_monitor_with_policy(state, id, RefreshOrigin::Manual).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshOrigin {
    Scheduled,
    Manual,
}

async fn refresh_monitor_with_policy(
    state: AppState,
    id: String,
    origin: RefreshOrigin,
) -> Result<Monitor, String> {
    let provider = state.db.get_record(&id)?.monitor.provider;
    // Claim first, then serialize Provider I/O and credential/lifecycle mutations.
    // The RAII claim is also released if this future is cancelled.
    let claim = state.refresh_claims.claim(&id)?;
    let _provider = state
        .provider_gate(provider)
        .acquire_owned()
        .await
        .map_err(|_| "Provider refresh queue is shutting down".to_string())?;
    let _global = state
        .global_gate
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "Refresh scheduler is shutting down".to_string())?;
    // Drop the claim before releasing execution permits on the return path.
    let _claim = claim;
    // Queue wait may have changed authorization, archive state, or cooldown.
    let record = state.db.get_record(&id)?;
    validate_refresh_eligibility(&state.db, &record, origin, Utc::now())?;
    refresh_monitor_exclusive(&state, record).await
}

fn validate_refresh_eligibility(
    db: &Database,
    record: &crate::models::MonitorRecord,
    origin: RefreshOrigin,
    now: chrono::DateTime<Utc>,
) -> Result<(), String> {
    if record.monitor.archived {
        return Err("Archived monitors cannot be refreshed".into());
    }
    if let Some(until) = db.provider_cooldown_until(record.monitor.provider, &now.to_rfc3339())? {
        return Err(format!(
            "This provider is rate limited until {until}; manual refresh cannot bypass it"
        ));
    }
    if origin == RefreshOrigin::Scheduled {
        if !record.monitor.auto_refresh || !db.get_settings()?.auto_refresh_enabled {
            return Err("Scheduled refresh is disabled".into());
        }
        if let Some(until) = retry_blocked_until(&record.monitor, now) {
            return Err(format!(
                "Refresh is paused until {} because a retry delay is active",
                until.to_rfc3339()
            ));
        }
    }
    Ok(())
}

async fn refresh_monitor_exclusive(
    state: &AppState,
    record: crate::models::MonitorRecord,
) -> Result<Monitor, String> {
    let now = Utc::now();
    let now_text = now.to_rfc3339();

    let connection = state.db.get_connection(&record.connection_id)?;
    let credential = match state.credentials.resolve(&connection) {
        Ok(credential) => credential,
        Err(message) => {
            return mark_connection_auth_required(
                state,
                &record,
                &message,
                &now_text,
                &[],
                |failure_count| {
                    Some((now + Duration::minutes(backoff_minutes(failure_count))).to_rfc3339())
                },
            );
        }
    };

    let outcome = state.adapters.fetch(&record.monitor, &credential).await;
    let now = Utc::now();
    let now_text = now.to_rfc3339();
    let attempts = outcome.attempts;
    match outcome.result {
        Ok(snapshot) => {
            state.db.set_connection_status(
                &record.connection_id,
                ConnectionStatus::Active,
                snapshot.provider_identity.as_deref(),
                &now_text,
            )?;
            let updated = state.db.update_success_with_attempts(
                &record.monitor.id,
                &snapshot,
                &now_text,
                &attempts,
            )?;
            crate::notifications::after_success(state, &updated, &now_text);
            Ok(updated)
        }
        Err(error) => {
            if error.kind == AdapterErrorKind::AuthRequired {
                return mark_connection_auth_required(
                    state,
                    &record,
                    &error.message,
                    &now_text,
                    &attempts,
                    |failure_count| next_retry(&error, &now, failure_count),
                );
            }
            let next = next_retry(&error, &now, record.monitor.consecutive_failures + 1);
            // An explicit rate-limit is a hard, provider-wide signal: record a
            // cooldown that every monitor of this provider (and every refresh
            // origin, including manual) must respect.
            if error.kind == AdapterErrorKind::RateLimited {
                if let Some(until) = next.as_deref() {
                    let _ = state.db.set_provider_cooldown(
                        record.monitor.provider,
                        until,
                        Some(error.kind.failure_category()),
                        &now_text,
                    );
                }
            }
            let status = error.status(record.monitor.last_success_at.is_some());
            let updated = state.db.update_failure_with_attempts(
                &record.monitor.id,
                status,
                &error.message,
                &now_text,
                next.as_deref(),
                Some(error.kind.failure_category()),
                &attempts,
            )?;
            crate::notifications::after_failure(state, &record.monitor, &updated, &now_text);
            Ok(updated)
        }
    }
}

fn mark_connection_auth_required<F>(
    state: &AppState,
    record: &crate::models::MonitorRecord,
    message: &str,
    now: &str,
    attempts: &[SourceAttempt],
    retry_at: F,
) -> Result<Monitor, String>
where
    F: Fn(u32) -> Option<String>,
{
    let (requested_monitor, transitions) =
        update_connection_auth_failures(&state.db, record, message, now, attempts, retry_at)?;
    for (previous, updated) in transitions {
        crate::notifications::after_failure(state, &previous, &updated, now);
    }
    Ok(requested_monitor)
}

fn update_connection_auth_failures<F>(
    db: &Database,
    record: &crate::models::MonitorRecord,
    message: &str,
    now: &str,
    attempts: &[SourceAttempt],
    retry_at: F,
) -> Result<(Monitor, Vec<(Monitor, Monitor)>), String>
where
    F: Fn(u32) -> Option<String>,
{
    db.update_connection_auth_failures_with_attempts(
        &record.connection_id,
        &record.monitor.id,
        message,
        now,
        retry_at,
        attempts,
    )
}

fn retry_blocked_until(
    monitor: &Monitor,
    now: chrono::DateTime<Utc>,
) -> Option<chrono::DateTime<Utc>> {
    monitor
        .next_retry_at
        .as_deref()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
        .filter(|until| *until > now)
}

fn next_retry(
    error: &AdapterError,
    now: &chrono::DateTime<Utc>,
    failure_count: u32,
) -> Option<String> {
    let seconds = match error.kind {
        AdapterErrorKind::Unsupported | AdapterErrorKind::PermissionDenied => 24 * 60 * 60,
        AdapterErrorKind::RateLimited => error.retry_after_seconds.unwrap_or(30 * 60).max(60),
        AdapterErrorKind::AuthRequired => 60 * 60,
        AdapterErrorKind::Temporary | AdapterErrorKind::InvalidData => {
            backoff_minutes(failure_count) as u64 * 60
        }
    };
    Some((*now + Duration::seconds(seconds.min(365 * 24 * 60 * 60) as i64)).to_rfc3339())
}

fn backoff_minutes(failure_count: u32) -> i64 {
    let exponent = failure_count.saturating_sub(1).min(4);
    (30_i64 * 2_i64.pow(exponent)).min(360)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AlertRule, BillingMode, MonitorRecord, MonitorStatus, MonitorType, ProviderId, SourceKind,
    };

    fn shared_record(id: &str, archived: bool, balance: f64) -> MonitorRecord {
        MonitorRecord {
            monitor: Monitor {
                id: id.into(),
                provider: ProviderId::Deepseek,
                product: "DeepSeek API".into(),
                account_name: id.into(),
                provider_identity: None,
                monitor_type: MonitorType::Api,
                capability_id: None,
                plan_tier: None,
                billing_mode: Some(BillingMode::Prepaid),
                currency: Some("CNY".into()),
                balance: Some(balance),
                balance_breakdown: None,
                cycle_spend: None,
                budget: None,
                usage_windows: vec![],
                alert_rule: AlertRule::default(),
                status: MonitorStatus::Healthy,
                source_kind: SourceKind::Official,
                source_label: "Official".into(),
                source_attempts: Vec::new(),
                last_success_at: Some("2026-08-05T00:00:00Z".into()),
                last_attempt_at: Some("2026-08-05T00:00:00Z".into()),
                next_retry_at: None,
                error_message: None,
                consecutive_failures: 0,
                failure_category: None,
                auto_refresh: true,
                archived,
                connection_id: Some("shared-connection".into()),
                credential_source: None,
                reset_credit_count: None,
                reset_credit_expiries: None,
            },
            connection_id: "shared-connection".into(),
            connection_status: ConnectionStatus::Active,
            credential_mode: "detected_cli".into(),
            credential_kind: "env_api_key".into(),
            credential_path: Some("env://DEEPSEEK_API_KEY".into()),
            credential_store_key: None,
        }
    }

    #[test]
    fn execution_rechecks_new_cooldowns_and_archive_state() {
        let path =
            std::env::temp_dir().join(format!("usage-queue-test-{}.sqlite", uuid::Uuid::new_v4()));
        let db = Database::open(&path).unwrap();
        let queued = shared_record("queued", false, 10.0);
        db.insert_monitor(&queued, "2026-08-05T00:00:00Z").unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-08-05T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(validate_refresh_eligibility(&db, &queued, RefreshOrigin::Manual, now).is_ok());
        db.set_provider_cooldown(
            queued.monitor.provider,
            "2026-08-05T02:00:00Z",
            Some("rate_limit"),
            "2026-08-05T01:00:00Z",
        )
        .unwrap();
        assert!(validate_refresh_eligibility(
            &db,
            &db.get_record("queued").unwrap(),
            RefreshOrigin::Manual,
            now
        )
        .is_err());
        db.set_archived("queued", true, "2026-08-05T01:00:00Z")
            .unwrap();
        assert!(validate_refresh_eligibility(
            &db,
            &db.get_record("queued").unwrap(),
            RefreshOrigin::Manual,
            now + Duration::hours(3)
        )
        .is_err());
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn monitor_retry_gate_blocks_only_until_the_recorded_time() {
        let mut monitor = shared_record("monitor-a", false, 42.0).monitor;
        monitor.next_retry_at = Some("2026-08-05T01:00:00Z".into());
        let before = chrono::DateTime::parse_from_rfc3339("2026-08-05T00:59:59Z")
            .unwrap()
            .with_timezone(&Utc);
        let at = chrono::DateTime::parse_from_rfc3339("2026-08-05T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            retry_blocked_until(&monitor, before).map(|value| value.to_rfc3339()),
            Some("2026-08-05T01:00:00+00:00".into())
        );
        assert!(retry_blocked_until(&monitor, at).is_none());

        monitor.next_retry_at = Some("invalid-provider-time".into());
        assert!(retry_blocked_until(&monitor, before).is_none());
    }

    #[test]
    fn retry_schedule_honors_provider_delay_and_bounded_backoff() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-08-05T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let rate_limited = AdapterError {
            kind: AdapterErrorKind::RateLimited,
            message: "rate limited".into(),
            retry_after_seconds: Some(90),
        };
        assert_eq!(
            next_retry(&rate_limited, &now, 1).as_deref(),
            Some("2026-08-05T00:01:30+00:00")
        );
        assert_eq!(backoff_minutes(1), 30);
        assert_eq!(backoff_minutes(2), 60);
        assert_eq!(backoff_minutes(3), 120);
        assert_eq!(backoff_minutes(4), 240);
        assert_eq!(backoff_minutes(5), 360);
        assert_eq!(backoff_minutes(20), 360);
    }

    #[test]
    fn shared_authorization_failure_rolls_back_as_one_transaction() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-shared-auth-rollback-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let db = Database::open(&path).unwrap();
        let first = shared_record("monitor-a", false, 42.0);
        db.insert_monitor(&first, "2026-08-05T00:00:00Z").unwrap();

        let mut missing = first.clone();
        missing.monitor.id = "missing-monitor".into();
        let result = update_connection_auth_failures(
            &db,
            &missing,
            "Authorization expired",
            "2026-08-05T01:00:00Z",
            &[],
            |_| Some("2026-08-05T02:00:00Z".into()),
        );
        assert!(result.is_err());

        let stored = db.get_record("monitor-a").unwrap();
        assert_eq!(stored.connection_status, ConnectionStatus::Active);
        assert_eq!(stored.monitor.status, MonitorStatus::Healthy);
        assert_eq!(stored.monitor.consecutive_failures, 0);
        assert!(db.list_history(Some("monitor-a")).unwrap().is_empty());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn authorization_failure_updates_every_active_monitor_on_the_connection() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-shared-auth-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let db = Database::open(&path).unwrap();
        let first = shared_record("monitor-a", false, 42.0);
        let second = shared_record("monitor-b", false, 7.0);
        let archived = shared_record("monitor-archived", true, 3.0);
        db.insert_monitor(&first, "2026-08-05T00:00:00Z").unwrap();
        db.insert_monitor(&second, "2026-08-05T00:00:00Z").unwrap();
        db.insert_monitor(&archived, "2026-08-05T00:00:00Z")
            .unwrap();

        let (requested, transitions) = update_connection_auth_failures(
            &db,
            &first,
            "Authorization expired",
            "2026-08-05T01:00:00Z",
            &[],
            |_| Some("2026-08-05T02:00:00Z".into()),
        )
        .unwrap();

        assert_eq!(requested.id, "monitor-a");
        assert_eq!(transitions.len(), 2);
        for id in ["monitor-a", "monitor-b"] {
            let stored = db.get_record(id).unwrap();
            assert_eq!(stored.connection_status, ConnectionStatus::AuthRequired);
            assert_eq!(stored.monitor.status, MonitorStatus::AuthRequired);
            assert_eq!(stored.monitor.consecutive_failures, 1);
            assert_eq!(
                stored.monitor.next_retry_at.as_deref(),
                Some("2026-08-05T02:00:00Z")
            );
        }
        assert_eq!(
            db.get_record("monitor-a").unwrap().monitor.balance,
            Some(42.0)
        );
        assert_eq!(
            db.get_record("monitor-b").unwrap().monitor.balance,
            Some(7.0)
        );
        let archived_stored = db.get_record("monitor-archived").unwrap();
        assert_eq!(archived_stored.monitor.status, MonitorStatus::Healthy);
        assert_eq!(archived_stored.monitor.consecutive_failures, 0);
        assert_eq!(
            archived_stored.connection_status,
            ConnectionStatus::AuthRequired
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
