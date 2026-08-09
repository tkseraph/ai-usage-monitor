use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    time::{Duration as StdDuration, Instant},
};

use chrono::{DateTime, Duration, Utc};
use futures::future::join_all;
use tauri::{AppHandle, Emitter};

use crate::{models::ConnectionStatus, refresh::refresh_monitor_inner, state::AppState};

pub fn start(app: AppHandle, state: AppState) {
    // Refresh scheduler: checks for due monitors every minute.
    tauri::async_runtime::spawn({
        let state = state.clone();
        let app = app.clone();
        async move {
            let mut last_check = Instant::now();
            tokio::time::sleep(StdDuration::from_secs(15)).await;
            loop {
                let now = Instant::now();
                // A large monotonic gap means the machine likely slept. Refresh
                // each overdue monitor at most once, with deterministic staggering,
                // rather than replaying every missed interval as a burst.
                let catch_up_after_wake =
                    now.duration_since(last_check) > StdDuration::from_secs(150);
                last_check = now;
                if let Err(message) = run_due_refreshes(&app, &state, catch_up_after_wake).await {
                    eprintln!("scheduler: {message}");
                }
                tokio::time::sleep(StdDuration::from_secs(60)).await;
            }
        }
    });
    // Maintenance scheduler: history retention and cooldown-table cleanup run on
    // their own daily cadence so they are not gated behind auto-refresh being on
    // or behind any monitor being due.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(60)).await;
        loop {
            if let Err(message) = run_maintenance(&state).await {
                eprintln!("maintenance: {message}");
            }
            tokio::time::sleep(StdDuration::from_secs(24 * 60 * 60)).await;
        }
    });
}

async fn run_maintenance(state: &AppState) -> Result<(), String> {
    let settings = state.db.get_settings()?;
    let now = Utc::now().to_rfc3339();
    state.db.cleanup_history(settings.retention_days, &now)?;
    state.db.clear_expired_provider_cooldowns(&now)?;
    Ok(())
}

async fn run_due_refreshes(
    app: &AppHandle,
    state: &AppState,
    catch_up_after_wake: bool,
) -> Result<(), String> {
    let settings = state.db.get_settings()?;
    if !settings.auto_refresh_enabled {
        return Ok(());
    }
    let now = Utc::now();
    let interval = Duration::minutes(settings.refresh_interval_minutes.max(30) as i64);
    let records = state.db.list_records(false)?;
    let ids: Vec<String> = records
        .into_iter()
        .filter(|record| record.monitor.auto_refresh)
        .filter(|record| record.connection_status == ConnectionStatus::Active)
        .filter(|record| is_due(record, now, interval))
        .map(|record| record.monitor.id)
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let results = join_all(ids.into_iter().map(|id| {
        let state = state.clone();
        async move {
            let delay = catch_up_delay(&id, catch_up_after_wake);
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            refresh_monitor_inner(state, id).await
        }
    }))
    .await;
    if results.iter().any(Result::is_ok) {
        let _ = app.emit("monitors-updated", ());
    }
    // History retention is handled by the maintenance task, not here, so that it
    // still runs when auto-refresh is disabled or no monitor is due.
    Ok(())
}

fn catch_up_delay(monitor_id: &str, catch_up_after_wake: bool) -> StdDuration {
    if !catch_up_after_wake {
        return StdDuration::ZERO;
    }
    let mut hasher = DefaultHasher::new();
    monitor_id.hash(&mut hasher);
    StdDuration::from_secs(hasher.finish() % 30)
}

fn is_due(record: &crate::models::MonitorRecord, now: DateTime<Utc>, interval: Duration) -> bool {
    if let Some(next_retry) = record
        .monitor
        .next_retry_at
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
    {
        if next_retry > now {
            return false;
        }
    }
    let Some(last_attempt) = record
        .monitor
        .last_attempt_at
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
    else {
        return true;
    };
    let mut hasher = DefaultHasher::new();
    record.monitor.id.hash(&mut hasher);
    let jitter = Duration::seconds((hasher.finish() % 120) as i64);
    now >= last_attempt + interval + jitter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_scheduler_ticks_do_not_add_catch_up_delay() {
        assert_eq!(catch_up_delay("monitor-a", false), StdDuration::ZERO);
    }

    #[test]
    fn wake_catch_up_is_stable_and_bounded() {
        let first = catch_up_delay("monitor-a", true);
        let again = catch_up_delay("monitor-a", true);
        assert_eq!(first, again);
        assert!(first < StdDuration::from_secs(30));
    }
}
