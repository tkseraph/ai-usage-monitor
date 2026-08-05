use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    time::Duration as StdDuration,
};

use chrono::{DateTime, Duration, Utc};
use futures::future::join_all;
use tauri::{AppHandle, Emitter};

use crate::{models::ConnectionStatus, refresh::refresh_monitor_inner, state::AppState};

pub fn start(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(15)).await;
        loop {
            if let Err(message) = run_due_refreshes(&app, &state).await {
                eprintln!("scheduler: {message}");
            }
            tokio::time::sleep(StdDuration::from_secs(60)).await;
        }
    });
}

async fn run_due_refreshes(app: &AppHandle, state: &AppState) -> Result<(), String> {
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
    let results = join_all(
        ids.into_iter()
            .map(|id| refresh_monitor_inner(state.clone(), id)),
    )
    .await;
    if results.iter().any(Result::is_ok) {
        let _ = app.emit("monitors-updated", ());
    }
    state
        .db
        .cleanup_history(settings.retention_days, &now.to_rfc3339())?;
    Ok(())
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
