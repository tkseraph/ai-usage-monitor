use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, Mutex},
};

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::models::{
    AdapterSnapshot, AlertRule, AppSettings, AuthorizationConnection, BalanceBreakdown,
    BillingMode, ConnectionMethod, ConnectionRecord, ConnectionStatus, HistoryBatch, HistoryCursor,
    HistoryPoint, Monitor, MonitorRecord, MonitorStatus, MonitorType, ProviderId, SourceAttempt,
    SourceKind, UsageWindow,
};

const LATEST_SCHEMA_VERSION: i64 = 11;

#[derive(Clone)]
pub struct Database {
    connection: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| "Could not create the application data directory".to_string())?;
        }
        let mut connection = Connection::open(path).map_err(db_error)?;
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(db_error)?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;",
            )
            .map_err(db_error)?;
        migrate(&mut connection)?;

        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    pub fn insert_monitor(&self, record: &MonitorRecord, now: &str) -> Result<(), String> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        insert_connection_from_monitor(&transaction, record, now)?;
        insert_monitor_row(&transaction, record, now)?;
        transaction.commit().map_err(db_error)
    }

    pub fn list_connections(&self) -> Result<Vec<AuthorizationConnection>, String> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(CONNECTION_SELECT).map_err(db_error)?;
        let rows = statement
            .query_map([], row_to_connection)
            .map_err(db_error)?;
        rows.map(|row| row.map(|record| record.connection).map_err(db_error))
            .collect()
    }

    pub fn get_connection(&self, id: &str) -> Result<ConnectionRecord, String> {
        let connection = self.lock()?;
        connection
            .query_row(
                &format!("{} WHERE c.id = ?1", CONNECTION_SELECT_BASE),
                [id],
                row_to_connection,
            )
            .optional()
            .map_err(db_error)?
            .ok_or_else(|| "Authorization connection not found".to_string())
    }

    pub fn insert_connection(&self, record: &ConnectionRecord) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO authorization_connections (
                   id, provider, method, credential_kind, label, provider_identity, status,
                   credential_path, credential_store_key, created_at, updated_at, scope_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    record.connection.id,
                    record.connection.provider.as_str(),
                    record.connection.method.as_str(),
                    record.connection.credential_kind,
                    record.connection.label,
                    record.connection.provider_identity,
                    record.connection.status.as_str(),
                    record.credential_path,
                    record.credential_store_key,
                    record.connection.created_at,
                    record.connection.updated_at,
                    record.connection.scope_id,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn delete_connection(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        let linked: u32 = connection
            .query_row(
                "SELECT COUNT(*) FROM monitors WHERE connection_id = ?1",
                [id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        if linked > 0 {
            return Err("Disconnect all linked monitors before removing this connection".into());
        }
        let changed = connection
            .execute("DELETE FROM authorization_connections WHERE id = ?1", [id])
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Authorization connection not found".into());
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_connection_reference(
        &self,
        id: &str,
        method: ConnectionMethod,
        kind: &str,
        label: &str,
        path: Option<&str>,
        store_key: Option<&str>,
        now: &str,
    ) -> Result<(), String> {
        let provider = self.get_connection(id)?.connection.provider;
        let scope = crate::capabilities::infer_scope(provider, method, kind);
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        let changed = transaction
            .execute(
                "UPDATE authorization_connections SET method = ?2, credential_kind = ?3,
                   label = ?4, status = 'active', provider_identity = NULL, credential_path = ?5,
                   credential_store_key = ?6, updated_at = ?7, scope_id = ?8 WHERE id = ?1",
                params![
                    id,
                    method.as_str(),
                    kind,
                    label,
                    path,
                    store_key,
                    now,
                    scope
                ],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Authorization connection not found".into());
        }
        transaction
            .execute(
                "UPDATE monitors SET status = 'stale', next_retry_at = NULL,
             error_message = 'Authorization changed; awaiting a successful refresh', updated_at = ?2
             WHERE connection_id = ?1 AND archived = 0",
                params![id, now],
            )
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn set_connection_status(
        &self,
        id: &str,
        status: ConnectionStatus,
        provider_identity: Option<&str>,
        now: &str,
    ) -> Result<(), String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                "UPDATE authorization_connections
                 SET status = ?2,
                     provider_identity = COALESCE(?3, provider_identity),
                     updated_at = ?4
                 WHERE id = ?1",
                params![id, status.as_str(), provider_identity, now],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Authorization connection not found".into());
        }
        Ok(())
    }

    pub fn switch_monitor_connection(
        &self,
        monitor_id: &str,
        connection_id: &str,
        now: &str,
    ) -> Result<Monitor, String> {
        let record = self.get_record(monitor_id)?;
        let target = self.get_connection(connection_id)?;
        if target.connection.provider != record.monitor.provider {
            return Err("The selected connection belongs to a different Provider".into());
        }
        if target.connection.status != ConnectionStatus::Active {
            return Err("The selected connection requires reauthorization".into());
        }
        {
            let connection = self.lock()?;
            let changed = connection
                .execute(
                    "UPDATE monitors SET connection_id = ?2, updated_at = ?3, status = 'stale', next_retry_at = NULL, error_message = 'Authorization changed; awaiting a successful refresh' WHERE id = ?1",
                    params![monitor_id, connection_id, now],
                )
                .map_err(db_error)?;
            if changed == 0 {
                return Err("Monitor not found".into());
            }
        }
        Ok(self.get_record(monitor_id)?.monitor)
    }

    pub fn list_monitors(&self, include_archived: bool) -> Result<Vec<Monitor>, String> {
        let connection = self.lock()?;
        let sql = if include_archived {
            format!("{} ORDER BY m.provider, m.account_name", SELECT_MONITOR)
        } else {
            format!(
                "{} WHERE m.archived = 0 ORDER BY m.provider, m.account_name",
                SELECT_MONITOR
            )
        };
        let mut statement = connection.prepare(&sql).map_err(db_error)?;
        let rows = statement.query_map([], row_to_record).map_err(db_error)?;
        rows.map(|row| row.map(|record| record.monitor).map_err(db_error))
            .collect()
    }

    pub fn list_records(&self, include_archived: bool) -> Result<Vec<MonitorRecord>, String> {
        let connection = self.lock()?;
        let sql = if include_archived {
            format!("{} ORDER BY m.provider, m.account_name", SELECT_MONITOR)
        } else {
            format!(
                "{} WHERE m.archived = 0 ORDER BY m.provider, m.account_name",
                SELECT_MONITOR
            )
        };
        let mut statement = connection.prepare(&sql).map_err(db_error)?;
        let rows = statement.query_map([], row_to_record).map_err(db_error)?;
        rows.map(|row| row.map_err(db_error)).collect()
    }

    pub fn get_record(&self, id: &str) -> Result<MonitorRecord, String> {
        let connection = self.lock()?;
        let sql = format!("{} WHERE m.id = ?1", SELECT_MONITOR);
        connection
            .query_row(&sql, [id], row_to_record)
            .optional()
            .map_err(db_error)?
            .ok_or_else(|| "Monitor not found".to_string())
    }

    pub fn list_ids_by_type(&self, monitor_type: MonitorType) -> Result<Vec<String>, String> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id FROM monitors WHERE monitor_type = ?1 AND archived = 0 ORDER BY provider, account_name"
        ).map_err(db_error)?;
        let rows = statement
            .query_map([monitor_type.as_str()], |row| row.get(0))
            .map_err(db_error)?;
        rows.map(|row| row.map_err(db_error)).collect()
    }

    pub fn list_ids_by_connection(&self, connection_id: &str) -> Result<Vec<String>, String> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare(
                "SELECT id FROM monitors
                 WHERE connection_id = ?1 AND archived = 0
                 ORDER BY account_name",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map([connection_id], |row| row.get(0))
            .map_err(db_error)?;
        rows.map(|row| row.map_err(db_error)).collect()
    }

    #[cfg(test)]
    pub fn update_success(
        &self,
        id: &str,
        snapshot: &AdapterSnapshot,
        now: &str,
    ) -> Result<Monitor, String> {
        self.update_success_with_attempts(id, snapshot, now, &[])
    }

    pub fn update_success_with_attempts(
        &self,
        id: &str,
        snapshot: &AdapterSnapshot,
        now: &str,
        attempts: &[SourceAttempt],
    ) -> Result<Monitor, String> {
        let windows = serde_json::to_string(&snapshot.usage_windows)
            .map_err(|_| "Could not encode usage windows".to_string())?;
        let balance_breakdown = snapshot
            .balance_breakdown
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| "Could not encode balance breakdown".to_string())?;
        let reset_credit_expiries = snapshot
            .reset_credit_expiries
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| "Could not encode reset credit expiries".to_string())?;
        let source_attempts = serde_json::to_string(attempts)
            .map_err(|_| "Could not encode source attempts".to_string())?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        transaction
            .execute(
                "UPDATE monitors SET
                   provider_identity = ?2, plan_tier = ?3, billing_mode = ?4,
                   currency = ?5, balance = ?6, cycle_spend = ?7, budget = ?8,
                   usage_windows_json = ?9, status = 'healthy', source_kind = ?10,
                   source_label = ?11, last_success_at = ?12, last_attempt_at = ?12,
                   next_retry_at = NULL, error_message = NULL, consecutive_failures = 0,
                   failure_category = NULL,
                   reset_credit_count = ?13, reset_credit_expiries_json = ?14,
                   balance_breakdown_json = ?15, source_attempts_json = ?16,
                   updated_at = ?12
                 WHERE id = ?1",
                params![
                    id,
                    snapshot.provider_identity,
                    snapshot.plan_tier,
                    snapshot.billing_mode.map(BillingMode::as_str),
                    snapshot.currency,
                    snapshot.balance,
                    snapshot.cycle_spend,
                    snapshot.budget,
                    windows,
                    snapshot.source_kind.as_str(),
                    snapshot.source_label,
                    now,
                    snapshot.reset_credit_count.map(i64::from),
                    reset_credit_expiries,
                    balance_breakdown,
                    source_attempts,
                ],
            )
            .map_err(db_error)?;
        let sql = format!("{} WHERE m.id = ?1", SELECT_MONITOR);
        let monitor = transaction
            .query_row(&sql, [id], row_to_record)
            .map_err(db_error)?
            .monitor;
        insert_snapshot_row(&transaction, &monitor, now)?;
        transaction.commit().map_err(db_error)?;
        Ok(monitor)
    }

    #[cfg(test)]
    pub fn update_failure(
        &self,
        id: &str,
        status: MonitorStatus,
        message: &str,
        now: &str,
        next_retry_at: Option<&str>,
        failure_category: Option<&str>,
    ) -> Result<Monitor, String> {
        self.update_failure_with_attempts(
            id,
            status,
            message,
            now,
            next_retry_at,
            failure_category,
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_failure_with_attempts(
        &self,
        id: &str,
        status: MonitorStatus,
        message: &str,
        now: &str,
        next_retry_at: Option<&str>,
        failure_category: Option<&str>,
        attempts: &[SourceAttempt],
    ) -> Result<Monitor, String> {
        let source_attempts = serde_json::to_string(attempts)
            .map_err(|_| "Could not encode source attempts".to_string())?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        transaction
            .execute(
                "UPDATE monitors SET status = ?2, error_message = ?3, last_attempt_at = ?4,
                   next_retry_at = ?5, consecutive_failures = consecutive_failures + 1,
                   failure_category = ?6, source_attempts_json = ?7, updated_at = ?4 WHERE id = ?1",
                params![
                    id,
                    status.as_str(),
                    message,
                    now,
                    next_retry_at,
                    failure_category,
                    source_attempts,
                ],
            )
            .map_err(db_error)?;
        let sql = format!("{} WHERE m.id = ?1", SELECT_MONITOR);
        let monitor = transaction
            .query_row(&sql, [id], row_to_record)
            .map_err(db_error)?
            .monitor;
        insert_snapshot_row(&transaction, &monitor, now)?;
        transaction.commit().map_err(db_error)?;
        Ok(monitor)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn update_connection_auth_failures<F>(
        &self,
        connection_id: &str,
        requested_monitor_id: &str,
        message: &str,
        now: &str,
        retry_at: F,
    ) -> Result<(Monitor, Vec<(Monitor, Monitor)>), String>
    where
        F: Fn(u32) -> Option<String>,
    {
        self.update_connection_auth_failures_with_attempts(
            connection_id,
            requested_monitor_id,
            message,
            now,
            retry_at,
            &[],
        )
    }

    pub fn update_connection_auth_failures_with_attempts<F>(
        &self,
        connection_id: &str,
        requested_monitor_id: &str,
        message: &str,
        now: &str,
        retry_at: F,
        attempts: &[SourceAttempt],
    ) -> Result<(Monitor, Vec<(Monitor, Monitor)>), String>
    where
        F: Fn(u32) -> Option<String>,
    {
        let source_attempts = serde_json::to_string(attempts)
            .map_err(|_| "Could not encode source attempts".to_string())?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        let changed = transaction
            .execute(
                "UPDATE authorization_connections
                 SET status = 'auth_required', updated_at = ?2
                 WHERE id = ?1",
                params![connection_id, now],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Authorization connection not found".into());
        }

        let previous_monitors = {
            let sql = format!(
                "{} WHERE m.connection_id = ?1 AND m.archived = 0 ORDER BY m.account_name",
                SELECT_MONITOR
            );
            let mut statement = transaction.prepare(&sql).map_err(db_error)?;
            let rows = statement
                .query_map([connection_id], row_to_record)
                .map_err(db_error)?;
            rows.map(|row| row.map(|record| record.monitor).map_err(db_error))
                .collect::<Result<Vec<_>, _>>()?
        };
        if !previous_monitors
            .iter()
            .any(|monitor| monitor.id == requested_monitor_id)
        {
            return Err("Monitor not found in its authorization connection".into());
        }

        let mut requested_monitor = None;
        let mut transitions = Vec::with_capacity(previous_monitors.len());
        for previous in previous_monitors {
            let next_retry_at = retry_at(previous.consecutive_failures + 1);
            let requested_attempts =
                (previous.id == requested_monitor_id).then_some(source_attempts.as_str());
            let updated_rows = transaction
                .execute(
                    "UPDATE monitors SET status = 'auth_required', error_message = ?2,
                     last_attempt_at = ?3, next_retry_at = ?4,
                     consecutive_failures = consecutive_failures + 1,
                     failure_category = 'authentication',
                     source_attempts_json = COALESCE(?5, source_attempts_json), updated_at = ?3
                     WHERE id = ?1",
                    params![previous.id, message, now, next_retry_at, requested_attempts],
                )
                .map_err(db_error)?;
            if updated_rows != 1 {
                return Err("Monitor not found".into());
            }

            let mut updated = previous.clone();
            updated.status = MonitorStatus::AuthRequired;
            updated.error_message = Some(message.to_string());
            updated.last_attempt_at = Some(now.to_string());
            updated.next_retry_at = next_retry_at;
            updated.consecutive_failures = updated.consecutive_failures.saturating_add(1);
            updated.failure_category = Some("authentication".into());
            if updated.id == requested_monitor_id {
                updated.source_attempts = attempts.to_vec();
            }
            insert_snapshot_row(&transaction, &updated, now)?;
            if updated.id == requested_monitor_id {
                requested_monitor = Some(updated.clone());
            }
            transitions.push((previous, updated));
        }

        transaction.commit().map_err(db_error)?;
        Ok((
            requested_monitor
                .ok_or_else(|| "Monitor not found in its authorization connection".to_string())?,
            transitions,
        ))
    }

    pub fn set_auto_refresh(&self, id: &str, enabled: bool, now: &str) -> Result<Monitor, String> {
        {
            let connection = self.lock()?;
            let changed = connection
                .execute(
                    "UPDATE monitors SET auto_refresh = ?2, updated_at = ?3 WHERE id = ?1",
                    params![id, enabled, now],
                )
                .map_err(db_error)?;
            if changed == 0 {
                return Err("Monitor not found".into());
            }
        }
        Ok(self.get_record(id)?.monitor)
    }

    pub fn set_alert_rule(&self, id: &str, rule: &AlertRule, now: &str) -> Result<Monitor, String> {
        let monitor_type = self.get_record(id)?.monitor.monitor_type;
        let rule = rule.clone().normalized(monitor_type);
        {
            let connection = self.lock()?;
            let exists = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM monitors WHERE id = ?1)",
                    [id],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(db_error)?;
            if !exists {
                return Err("Monitor not found".into());
            }
            upsert_alert_rule(&connection, id, &rule, now)?;
        }
        Ok(self.get_record(id)?.monitor)
    }

    pub fn set_archived(&self, id: &str, archived: bool, now: &str) -> Result<(), String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                "UPDATE monitors SET archived = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, archived, now],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Monitor not found".into());
        }
        Ok(())
    }

    pub fn delete_monitor(&self, id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        let archived = connection
            .query_row("SELECT archived FROM monitors WHERE id = ?1", [id], |row| {
                row.get::<_, bool>(0)
            })
            .optional()
            .map_err(db_error)?
            .ok_or_else(|| "Monitor not found".to_string())?;
        if !archived {
            return Err("Archive the monitor before deleting it permanently".into());
        }
        connection
            .execute("DELETE FROM monitors WHERE id = ?1", [id])
            .map_err(db_error)?;
        Ok(())
    }

    pub fn list_history(&self, monitor_id: Option<&str>) -> Result<Vec<HistoryPoint>, String> {
        let connection = self.lock()?;
        let (sql, parameter): (&str, Option<&str>) = match monitor_id {
            Some(id) => (
                "SELECT id, monitor_id, captured_at, balance, remaining_percent, status,
                        cycle_spend, budget, currency, failure_category, usage_windows_json,
                        balance_breakdown_json
                 FROM snapshots WHERE monitor_id = ?1 ORDER BY captured_at ASC",
                Some(id),
            ),
            None => (
                "SELECT id, monitor_id, captured_at, balance, remaining_percent, status,
                        cycle_spend, budget, currency, failure_category, usage_windows_json,
                        balance_breakdown_json
                 FROM snapshots ORDER BY captured_at ASC",
                None,
            ),
        };
        let mut statement = connection.prepare(sql).map_err(db_error)?;
        if let Some(id) = parameter {
            let rows = statement.query_map([id], history_row).map_err(db_error)?;
            rows.map(|row| row.map_err(db_error)).collect()
        } else {
            let rows = statement.query_map([], history_row).map_err(db_error)?;
            rows.map(|row| row.map_err(db_error)).collect()
        }
    }

    /// Bounded, newest-first keyset pagination for UI only. Backups keep the
    /// full-history API. Julian days preserve ordering across RFC3339 offsets.
    pub fn list_history_page(
        &self,
        id: &str,
        since: Option<&str>,
        before: Option<&HistoryCursor>,
        limit: u32,
    ) -> Result<HistoryBatch, String> {
        let limit = limit.clamp(1, 1000) as usize;
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, monitor_id, captured_at, balance, remaining_percent, status,
                    cycle_spend, budget, currency, failure_category, usage_windows_json, balance_breakdown_json
             FROM snapshots WHERE monitor_id = ?1
             AND (?2 IS NULL OR julianday(captured_at) >= julianday(?2))
             AND (?3 IS NULL OR (julianday(captured_at), id) < (julianday(?3), ?4))
             ORDER BY julianday(captured_at) DESC, id DESC LIMIT ?5"
        ).map_err(db_error)?;
        let mut points = statement
            .query_map(
                params![
                    id,
                    since,
                    before.map(|c| c.captured_at.as_str()),
                    before.map(|c| c.id.as_str()),
                    limit + 1
                ],
                history_row,
            )
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        let has_more = points.len() > limit;
        points.truncate(limit);
        let next_cursor = if has_more {
            points.last().map(|p| HistoryCursor {
                captured_at: p.captured_at.clone(),
                id: p.id.clone(),
            })
        } else {
            None
        };
        Ok(HistoryBatch {
            points,
            next_cursor,
        })
    }

    pub fn clear_history(&self, monitor_id: Option<&str>) -> Result<usize, String> {
        let connection = self.lock()?;
        let changed = match monitor_id {
            Some(id) => connection.execute("DELETE FROM snapshots WHERE monitor_id = ?1", [id]),
            None => connection.execute("DELETE FROM snapshots", []),
        }
        .map_err(db_error)?;
        Ok(changed)
    }

    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let connection = self.lock()?;
        let raw: Option<String> = connection
            .query_row("SELECT json FROM settings WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_error)?;
        match raw {
            Some(json) => serde_json::from_str::<AppSettings>(&json)
                .map(AppSettings::normalized)
                .map_err(|_| "Stored settings are invalid".to_string()),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings, now: &str) -> Result<(), String> {
        let json =
            serde_json::to_string(settings).map_err(|_| "Could not encode settings".to_string())?;
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO settings (id, json, updated_at) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json, updated_at = excluded.updated_at",
                params![json, now],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn claim_notification(
        &self,
        dedupe_key: &str,
        monitor_id: &str,
        now: &str,
    ) -> Result<bool, String> {
        let connection = self.lock()?;
        let changed = connection
            .execute(
                "INSERT OR IGNORE INTO notification_events (dedupe_key, monitor_id, created_at)
                 VALUES (?1, ?2, ?3)",
                params![dedupe_key, monitor_id, now],
            )
            .map_err(db_error)?;
        Ok(changed > 0)
    }

    pub fn release_notification(&self, dedupe_key: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "DELETE FROM notification_events WHERE dedupe_key = ?1",
                [dedupe_key],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn clear_failure_notifications(&self, monitor_id: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "DELETE FROM notification_events
                 WHERE monitor_id = ?1 AND dedupe_key LIKE 'failure:%'",
                [monitor_id],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn import_backup(
        &self,
        monitors: &[MonitorRecord],
        history: &[HistoryPoint],
        settings: &AppSettings,
        now: &str,
    ) -> Result<(usize, usize, usize), String> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        let mut imported_ids = HashSet::new();
        let mut skipped_monitor_count = 0;

        for record in monitors {
            let exists = transaction
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM monitors WHERE id = ?1)",
                    [&record.monitor.id],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(db_error)?;
            if exists {
                skipped_monitor_count += 1;
                continue;
            }
            insert_connection_from_monitor(&transaction, record, now)?;
            insert_monitor_row(&transaction, record, now)?;
            imported_ids.insert(record.monitor.id.clone());
        }

        let mut imported_history_count = 0;
        for point in history {
            if !imported_ids.contains(&point.monitor_id) {
                continue;
            }
            let windows_json = if point.usage_windows.is_empty() {
                None
            } else {
                Some(
                    serde_json::to_string(&point.usage_windows)
                        .map_err(|_| "Could not encode imported usage windows".to_string())?,
                )
            };
            let balance_breakdown_json = point
                .balance_breakdown
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|_| "Could not encode imported balance breakdown".to_string())?;
            imported_history_count += transaction
                .execute(
                    "INSERT OR IGNORE INTO snapshots (
                       id, monitor_id, captured_at, balance, remaining_percent, status,
                       cycle_spend, budget, currency, failure_category, usage_windows_json,
                       balance_breakdown_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        point.id,
                        point.monitor_id,
                        point.captured_at,
                        point.balance,
                        point.remaining_percent,
                        point.status.as_str(),
                        point.cycle_spend,
                        point.budget,
                        point.currency,
                        point.failure_category,
                        windows_json,
                        balance_breakdown_json,
                    ],
                )
                .map_err(db_error)?;
        }

        let settings_json = serde_json::to_string(settings)
            .map_err(|_| "Could not encode imported settings".to_string())?;
        transaction
            .execute(
                "INSERT INTO settings (id, json, updated_at) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET json = excluded.json, updated_at = excluded.updated_at",
                params![settings_json, now],
            )
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;

        Ok((
            imported_ids.len(),
            skipped_monitor_count,
            imported_history_count,
        ))
    }

    pub fn cleanup_history(&self, retention_days: i32, now: &str) -> Result<(), String> {
        if retention_days < 0 {
            return Ok(());
        }
        let connection = self.lock()?;
        connection.execute(
            "DELETE FROM snapshots WHERE julianday(captured_at) < julianday(?1, '-' || ?2 || ' days')",
            params![now, retention_days],
        ).map_err(db_error)?;
        Ok(())
    }

    /// Record a hard, provider-wide cooldown. Shared across every monitor of
    /// the provider and not bypassable by manual refresh.
    pub fn set_provider_cooldown(
        &self,
        provider: ProviderId,
        blocked_until: &str,
        reason_category: Option<&str>,
        now: &str,
    ) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO provider_cooldowns (provider, blocked_until, reason_category, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(provider) DO UPDATE SET
                   blocked_until = MAX(blocked_until, excluded.blocked_until),
                   reason_category = excluded.reason_category,
                   updated_at = excluded.updated_at",
                params![provider.as_str(), blocked_until, reason_category, now],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// The current hard cooldown for a provider, if it is still in the future.
    pub fn provider_cooldown_until(
        &self,
        provider: ProviderId,
        now: &str,
    ) -> Result<Option<String>, String> {
        let connection = self.lock()?;
        let blocked_until: Option<String> = connection
            .query_row(
                "SELECT blocked_until FROM provider_cooldowns WHERE provider = ?1",
                [provider.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        Ok(blocked_until.filter(|until| until.as_str() > now))
    }

    /// Remove expired cooldown rows so the table stays small.
    pub fn clear_expired_provider_cooldowns(&self, now: &str) -> Result<(), String> {
        let connection = self.lock()?;
        connection
            .execute(
                "DELETE FROM provider_cooldowns WHERE blocked_until <= ?1",
                [now],
            )
            .map_err(db_error)?;
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|_| "Local database lock is unavailable".to_string())
    }
}

fn insert_snapshot_row(
    connection: &Connection,
    monitor: &Monitor,
    captured_at: &str,
) -> Result<(), String> {
    let remaining = monitor
        .usage_windows
        .first()
        .and_then(|window| window.remaining_percent);
    let windows_json = if monitor.usage_windows.is_empty() {
        None
    } else {
        Some(
            serde_json::to_string(&monitor.usage_windows)
                .map_err(|_| "Could not encode usage windows".to_string())?,
        )
    };
    let balance_breakdown_json = monitor
        .balance_breakdown
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| "Could not encode balance breakdown".to_string())?;
    connection
        .execute(
            "INSERT INTO snapshots (
               id, monitor_id, captured_at, balance, remaining_percent, status,
               cycle_spend, budget, currency, failure_category, usage_windows_json,
               balance_breakdown_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                uuid::Uuid::new_v4().to_string(),
                monitor.id,
                captured_at,
                monitor.balance,
                remaining,
                monitor.status.as_str(),
                monitor.cycle_spend,
                monitor.budget,
                monitor.currency,
                monitor.failure_category,
                windows_json,
                balance_breakdown_json,
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

fn migrate(connection: &mut Connection) -> Result<(), String> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
               version INTEGER PRIMARY KEY,
               applied_at TEXT NOT NULL
             );",
        )
        .map_err(db_error)?;
    let current = connection
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(db_error)?;
    if current > LATEST_SCHEMA_VERSION {
        return Err("The local database was created by a newer application version".into());
    }

    for version in (current + 1)..=LATEST_SCHEMA_VERSION {
        let sql = match version {
            1 => MIGRATION_1,
            2 => MIGRATION_2,
            3 => MIGRATION_3,
            4 => MIGRATION_4,
            5 => MIGRATION_5,
            6 => MIGRATION_6,
            7 => MIGRATION_7,
            8 => MIGRATION_8,
            9 => MIGRATION_9,
            10 => MIGRATION_10,
            11 => MIGRATION_11,
            _ => return Err("The local database migration is unavailable".into()),
        };
        let transaction = connection.transaction().map_err(db_error)?;
        transaction.execute_batch(sql).map_err(db_error)?;
        transaction
            .execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
                [version],
            )
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;
    }
    Ok(())
}

const MIGRATION_1: &str = "
CREATE TABLE IF NOT EXISTS monitors (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  product TEXT NOT NULL,
  account_name TEXT NOT NULL,
  provider_identity TEXT,
  monitor_type TEXT NOT NULL,
  plan_tier TEXT,
  billing_mode TEXT,
  currency TEXT,
  balance REAL,
  cycle_spend REAL,
  budget REAL,
  usage_windows_json TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL,
  source_kind TEXT NOT NULL,
  source_label TEXT NOT NULL,
  last_success_at TEXT,
  last_attempt_at TEXT,
  next_retry_at TEXT,
  error_message TEXT,
  consecutive_failures INTEGER NOT NULL DEFAULT 0,
  auto_refresh INTEGER NOT NULL DEFAULT 1,
  archived INTEGER NOT NULL DEFAULT 0,
  credential_mode TEXT NOT NULL,
  credential_kind TEXT NOT NULL,
  credential_path TEXT,
  credential_store_key TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS snapshots (
  id TEXT PRIMARY KEY,
  monitor_id TEXT NOT NULL REFERENCES monitors(id) ON DELETE CASCADE,
  captured_at TEXT NOT NULL,
  balance REAL,
  remaining_percent REAL,
  status TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_snapshots_monitor_time
  ON snapshots(monitor_id, captured_at);
CREATE INDEX IF NOT EXISTS idx_monitors_refresh
  ON monitors(archived, auto_refresh, monitor_type);
CREATE TABLE IF NOT EXISTS settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  json TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS notification_events (
  dedupe_key TEXT PRIMARY KEY,
  monitor_id TEXT NOT NULL REFERENCES monitors(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_notification_events_time
  ON notification_events(created_at);
";

const MIGRATION_2: &str = "
CREATE TABLE IF NOT EXISTS alert_rules (
  monitor_id TEXT PRIMARY KEY REFERENCES monitors(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1,
  quota_warning_percent REAL NOT NULL DEFAULT 20,
  quota_critical_percent REAL NOT NULL DEFAULT 10,
  api_balance_threshold REAL,
  consecutive_failure_threshold INTEGER NOT NULL DEFAULT 3,
  notify_auth_failure INTEGER NOT NULL DEFAULT 1,
  updated_at TEXT NOT NULL
);
";

const MIGRATION_3: &str = "
CREATE TABLE IF NOT EXISTS authorization_connections (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  method TEXT NOT NULL,
  credential_kind TEXT NOT NULL,
  label TEXT NOT NULL,
  provider_identity TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  credential_path TEXT,
  credential_store_key TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
ALTER TABLE monitors ADD COLUMN connection_id TEXT REFERENCES authorization_connections(id);
INSERT INTO authorization_connections (
  id, provider, method, credential_kind, label, provider_identity, status,
  credential_path, credential_store_key, created_at, updated_at
)
SELECT
  'connection-' || id,
  provider,
  CASE credential_mode
    WHEN 'detected' THEN 'detected_cli'
    ELSE credential_mode
  END,
  credential_kind,
  CASE credential_mode
    WHEN 'manual' THEN 'macOS Keychain / Windows Credential Manager'
    WHEN 'reauthorize' THEN 'Reauthorization required'
    ELSE COALESCE(credential_path, source_label)
  END,
  provider_identity,
  CASE credential_mode WHEN 'reauthorize' THEN 'auth_required' ELSE 'active' END,
  credential_path,
  credential_store_key,
  created_at,
  updated_at
FROM monitors;
UPDATE monitors SET connection_id = 'connection-' || id WHERE connection_id IS NULL;
CREATE INDEX IF NOT EXISTS idx_monitors_connection ON monitors(connection_id);
CREATE INDEX IF NOT EXISTS idx_connections_provider ON authorization_connections(provider, updated_at);
";

const MIGRATION_4: &str = "
ALTER TABLE monitors ADD COLUMN credential_expires_at TEXT;
ALTER TABLE monitors ADD COLUMN credential_refreshed_at TEXT;
";

// Migration 4's credential columns turned out to track the wrong concept (OAuth
// file expiry rather than Codex reset credits). They stay in place as harmless
// dead columns; migration 5 adds the columns that actually back the UI.
const MIGRATION_5: &str = "
ALTER TABLE monitors ADD COLUMN reset_credit_count INTEGER;
ALTER TABLE monitors ADD COLUMN reset_credit_expiries_json TEXT;
";

// Migration 6 adds a fine-grained authorization scope to connections and a
// resolved capability id to monitors, so that two connections on the same
// provider (e.g. a Codex OAuth file vs an OpenAI org Admin key) can no longer
// be silently interchanged. Scope backfill is conservative: only combinations
// we can positively identify are assigned a scope; anything ambiguous keeps a
// NULL scope and must be re-confirmed before it can drive new monitors.
const MIGRATION_6: &str = "
ALTER TABLE authorization_connections ADD COLUMN scope_id TEXT;
ALTER TABLE monitors ADD COLUMN capability_id TEXT;

UPDATE authorization_connections SET scope_id = CASE
  WHEN provider = 'openai' AND credential_kind = 'admin_api_key' THEN 'openai.admin_api_key'
  WHEN provider = 'openai' AND credential_kind IN ('codex_cli','cliproxyapi_codex_oauth','oauth_token_bundle_v1') THEN 'openai.codex.oauth'
  WHEN provider = 'zhipu' AND credential_kind IN ('api_key','env_api_key','access_token') THEN 'zhipu.glm.api_key'
  WHEN provider = 'moonshot' AND credential_kind IN ('kimi_cli','access_token','oauth_token_bundle_v1') THEN 'moonshot.kimi.access_token'
  WHEN provider = 'moonshot' AND credential_kind IN ('api_key','env_api_key') THEN 'moonshot.api_key'
  WHEN provider = 'deepseek' AND credential_kind IN ('api_key','env_api_key') THEN 'deepseek.api_key'
  WHEN provider = 'google' AND credential_kind IN ('gemini_cli','oauth_token_bundle_v1') THEN 'google.gemini.oauth'
  WHEN provider = 'anthropic' AND credential_kind = 'admin_api_key' THEN 'anthropic.admin_api_key'
  WHEN provider = 'anthropic' AND credential_kind IN ('claude_cli','oauth_token_bundle_v1') THEN 'anthropic.claude.oauth'
  ELSE NULL
END;

UPDATE monitors SET capability_id = CASE
  WHEN provider = 'openai' AND monitor_type = 'coding' THEN 'openai.codex.usage'
  WHEN provider = 'openai' AND monitor_type = 'api' THEN 'openai.organization.costs'
  WHEN provider = 'zhipu' AND monitor_type = 'coding' THEN 'zhipu.glm.coding_usage'
  WHEN provider = 'moonshot' AND monitor_type = 'coding' THEN 'moonshot.kimi.coding_usage'
  WHEN provider = 'moonshot' AND monitor_type = 'api' THEN 'moonshot.api.balance'
  WHEN provider = 'deepseek' AND monitor_type = 'api' THEN 'deepseek.api.balance'
  WHEN provider = 'google' AND monitor_type = 'coding' THEN 'google.gemini.code_assist'
  WHEN provider = 'anthropic' AND monitor_type = 'coding' THEN 'anthropic.claude.usage'
  WHEN provider = 'anthropic' AND monitor_type = 'api' THEN 'anthropic.organization.costs'
  ELSE NULL
END;

CREATE INDEX IF NOT EXISTS idx_connections_scope ON authorization_connections(scope_id);
CREATE INDEX IF NOT EXISTS idx_monitors_capability ON monitors(capability_id);
";

// Migration 7 separates a hard, provider-wide cooldown (driven by explicit
// rate-limit / Retry-After signals) from the per-monitor soft retry backoff,
// and persists a machine-readable failure category on each monitor so the UI
// and history can distinguish auth, permission, rate-limit, network, and
// provider failures instead of only a free-form message.
const MIGRATION_7: &str = "
ALTER TABLE monitors ADD COLUMN failure_category TEXT;

CREATE TABLE IF NOT EXISTS provider_cooldowns (
  provider TEXT PRIMARY KEY,
  blocked_until TEXT NOT NULL,
  reason_category TEXT,
  updated_at TEXT NOT NULL
);
";

// Migration 8 makes snapshots self-contained: postpaid monitors now persist
// cycle spend and budget, every snapshot keeps the full set of usage windows
// (not just the first window's percent), and the failure category is captured
// so history can distinguish auth/rate-limit/network/provider failures. Older
// snapshots keep only the legacy scalar columns and are still readable.
const MIGRATION_8: &str = "
ALTER TABLE snapshots ADD COLUMN cycle_spend REAL;
ALTER TABLE snapshots ADD COLUMN budget REAL;
ALTER TABLE snapshots ADD COLUMN currency TEXT;
ALTER TABLE snapshots ADD COLUMN failure_category TEXT;
ALTER TABLE snapshots ADD COLUMN usage_windows_json TEXT;
";

// Migration 9 persists an optional same-currency balance decomposition. The
// authoritative total remains in `balance`; absent paid/granted components stay
// NULL in the JSON rather than being invented as zero.
const MIGRATION_9: &str = "
ALTER TABLE monitors ADD COLUMN balance_breakdown_json TEXT;
ALTER TABLE snapshots ADD COLUMN balance_breakdown_json TEXT;
";

// Migration 10 persists only redacted strategy metadata from the latest refresh.
// It never stores raw errors, URLs, paths, account identifiers, or credentials.
const MIGRATION_10: &str = "
ALTER TABLE monitors ADD COLUMN source_attempts_json TEXT NOT NULL DEFAULT '[]';
UPDATE monitors SET capability_id = 'alibaba.coding_plan.usage'
WHERE capability_id = 'alibaba.qwen.coding_usage';
";

fn insert_connection_from_monitor(
    connection: &Connection,
    record: &MonitorRecord,
    now: &str,
) -> Result<(), String> {
    let method = ConnectionMethod::parse(&record.credential_mode)
        .ok_or_else(|| "Unsupported authorization connection method".to_string())?;
    let label = connection_label(
        method,
        &record.credential_kind,
        record.credential_path.as_deref(),
    );
    connection
        .execute(
            "INSERT OR IGNORE INTO authorization_connections (
               id, provider, method, credential_kind, label, provider_identity, status,
               credential_path, credential_store_key, created_at, updated_at, scope_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)",
            params![
                record.connection_id,
                record.monitor.provider.as_str(),
                method.as_str(),
                record.credential_kind,
                label,
                record.monitor.provider_identity,
                record.connection_status.as_str(),
                record.credential_path,
                record.credential_store_key,
                now,
                crate::capabilities::infer_scope(
                    record.monitor.provider,
                    method,
                    &record.credential_kind,
                ),
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

fn connection_label(method: ConnectionMethod, credential_kind: &str, path: Option<&str>) -> String {
    match method {
        ConnectionMethod::Manual => "macOS Keychain / Windows Credential Manager".into(),
        ConnectionMethod::DetectedCli if credential_kind == "cliproxyapi_codex_oauth" => {
            "CLIProxyAPI OAuth file (read-only)".into()
        }
        ConnectionMethod::DetectedCli => path.unwrap_or("Detected CLI credential").into(),
        ConnectionMethod::OauthCli => path.unwrap_or("Official CLI OAuth").into(),
        ConnectionMethod::OauthApp => "OAuth managed by AI Usage Monitor".into(),
        ConnectionMethod::Reauthorize => "Reauthorization required".into(),
    }
}

fn insert_monitor_row(
    connection: &Connection,
    record: &MonitorRecord,
    now: &str,
) -> Result<(), String> {
    let monitor = &record.monitor;
    let windows = serde_json::to_string(&monitor.usage_windows)
        .map_err(|_| "Could not encode usage windows".to_string())?;
    let balance_breakdown = monitor
        .balance_breakdown
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| "Could not encode balance breakdown".to_string())?;
    let source_attempts = serde_json::to_string(&monitor.source_attempts)
        .map_err(|_| "Could not encode source attempts".to_string())?;
    connection
        .execute(
            "INSERT INTO monitors (
               id, provider, product, account_name, provider_identity, monitor_type,
               plan_tier, billing_mode, currency, balance, cycle_spend, budget,
               usage_windows_json, status, source_kind, source_label,
               last_success_at, last_attempt_at, next_retry_at, error_message,
               consecutive_failures, auto_refresh, archived, credential_mode,
               credential_kind, credential_path, credential_store_key, created_at, updated_at,
               connection_id, capability_id, balance_breakdown_json, source_attempts_json
             ) VALUES (
               ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
               ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
               ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33
             )",
            params![
                monitor.id,
                monitor.provider.as_str(),
                monitor.product,
                monitor.account_name,
                monitor.provider_identity,
                monitor.monitor_type.as_str(),
                monitor.plan_tier,
                monitor.billing_mode.map(BillingMode::as_str),
                monitor.currency,
                monitor.balance,
                monitor.cycle_spend,
                monitor.budget,
                windows,
                monitor.status.as_str(),
                monitor.source_kind.as_str(),
                monitor.source_label,
                monitor.last_success_at,
                monitor.last_attempt_at,
                monitor.next_retry_at,
                monitor.error_message,
                monitor.consecutive_failures,
                monitor.auto_refresh,
                monitor.archived,
                record.credential_mode,
                record.credential_kind,
                record.credential_path,
                record.credential_store_key,
                now,
                now,
                record.connection_id,
                monitor.capability_id,
                balance_breakdown,
                source_attempts,
            ],
        )
        .map_err(db_error)?;
    upsert_alert_rule(connection, &monitor.id, &monitor.alert_rule, now)?;
    Ok(())
}

fn upsert_alert_rule(
    connection: &Connection,
    monitor_id: &str,
    rule: &AlertRule,
    now: &str,
) -> Result<(), String> {
    connection
        .execute(
            "INSERT INTO alert_rules (
               monitor_id, enabled, quota_warning_percent, quota_critical_percent,
               api_balance_threshold, consecutive_failure_threshold,
               notify_auth_failure, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(monitor_id) DO UPDATE SET
               enabled = excluded.enabled,
               quota_warning_percent = excluded.quota_warning_percent,
               quota_critical_percent = excluded.quota_critical_percent,
               api_balance_threshold = excluded.api_balance_threshold,
               consecutive_failure_threshold = excluded.consecutive_failure_threshold,
               notify_auth_failure = excluded.notify_auth_failure,
               updated_at = excluded.updated_at",
            params![
                monitor_id,
                rule.enabled,
                rule.quota_warning_percent,
                rule.quota_critical_percent,
                rule.api_balance_threshold,
                rule.consecutive_failure_threshold,
                rule.notify_auth_failure,
                now,
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

const CONNECTION_SELECT_BASE: &str =
    "SELECT c.id, c.provider, c.method, c.credential_kind, c.label,
            c.provider_identity, c.status, c.created_at, c.updated_at,
            c.credential_path, c.credential_store_key,
            (SELECT COUNT(*) FROM monitors m WHERE m.connection_id = c.id),
            c.scope_id
     FROM authorization_connections c";

const CONNECTION_SELECT: &str = "SELECT c.id, c.provider, c.method, c.credential_kind, c.label,
            c.provider_identity, c.status, c.created_at, c.updated_at,
            c.credential_path, c.credential_store_key,
            (SELECT COUNT(*) FROM monitors m WHERE m.connection_id = c.id),
            c.scope_id
     FROM authorization_connections c
     ORDER BY c.provider, c.updated_at DESC";

fn row_to_connection(row: &Row<'_>) -> rusqlite::Result<ConnectionRecord> {
    let provider: String = row.get(1)?;
    let method: String = row.get(2)?;
    let status: String = row.get(6)?;
    Ok(ConnectionRecord {
        connection: AuthorizationConnection {
            id: row.get(0)?,
            provider: ProviderId::parse(&provider).ok_or_else(|| invalid_value("provider"))?,
            method: ConnectionMethod::parse(&method)
                .ok_or_else(|| invalid_value("connection_method"))?,
            credential_kind: row.get(3)?,
            label: row.get(4)?,
            provider_identity: row.get(5)?,
            status: ConnectionStatus::parse(&status)
                .ok_or_else(|| invalid_value("connection_status"))?,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
            linked_monitor_count: row.get(11)?,
            scope_id: row.get(12)?,
        },
        credential_path: row.get(9)?,
        credential_store_key: row.get(10)?,
    })
}

const SELECT_MONITOR: &str =
    "SELECT m.id, m.provider, m.product, m.account_name, m.provider_identity, m.monitor_type,
            m.plan_tier, m.billing_mode, m.currency, m.balance, m.cycle_spend, m.budget,
            m.usage_windows_json, m.status, m.source_kind, m.source_label,
            m.last_success_at, m.last_attempt_at, m.next_retry_at, m.error_message,
            m.consecutive_failures, m.auto_refresh, m.archived, m.connection_id,
            c.method, c.credential_kind, c.credential_path, c.credential_store_key, c.status,
            ar.enabled, ar.quota_warning_percent, ar.quota_critical_percent,
            ar.api_balance_threshold, ar.consecutive_failure_threshold,
            ar.notify_auth_failure,
            m.reset_credit_count, m.reset_credit_expiries_json, m.capability_id,
            m.failure_category, m.balance_breakdown_json, m.source_attempts_json
     FROM monitors m
     JOIN authorization_connections c ON c.id = m.connection_id
     LEFT JOIN alert_rules ar ON ar.monitor_id = m.id";

fn row_to_record(row: &Row<'_>) -> rusqlite::Result<MonitorRecord> {
    let provider: String = row.get(1)?;
    let monitor_type: String = row.get(5)?;
    let parsed_monitor_type =
        MonitorType::parse(&monitor_type).ok_or_else(|| invalid_value("monitor_type"))?;
    let billing_mode: Option<String> = row.get(7)?;
    let windows_json: String = row.get(12)?;
    let status: String = row.get(13)?;
    let source_kind: String = row.get(14)?;
    let connection_id: String = row.get(23)?;
    let credential_mode: String = row.get(24)?;
    let credential_path: Option<String> = row.get(26)?;
    let connection_status: String = row.get(28)?;
    let credential_source = match credential_mode.as_str() {
        "manual" => Some("macOS Keychain / Windows Credential Manager".to_string()),
        "detected_cli" => credential_path.clone(),
        "oauth_cli" => credential_path
            .clone()
            .or_else(|| Some("OAuth through official CLI".to_string())),
        "oauth_app" => Some("OAuth managed by AI Usage Monitor".to_string()),
        "reauthorize" => Some("Reauthorization required".to_string()),
        _ => None,
    };

    let usage_windows: Vec<UsageWindow> =
        serde_json::from_str(&windows_json).map_err(|_| invalid_value("usage_windows_json"))?;
    let balance_breakdown = row
        .get::<_, Option<String>>(39)?
        .map(|raw| {
            serde_json::from_str::<BalanceBreakdown>(&raw)
                .map_err(|_| invalid_value("balance_breakdown_json"))
        })
        .transpose()?;
    let source_attempts: Vec<SourceAttempt> = row
        .get::<_, Option<String>>(40)?
        .map(|raw| serde_json::from_str(&raw).map_err(|_| invalid_value("source_attempts_json")))
        .transpose()?
        .unwrap_or_default();
    let stored_capability_id: Option<String> = row.get(37)?;
    let capability_id = stored_capability_id
        .as_deref()
        .and_then(crate::capabilities::capability_by_id)
        .map(|capability| capability.id.to_string())
        .or(stored_capability_id)
        .or_else(|| {
            crate::capabilities::capability_for(ProviderId::parse(&provider)?, parsed_monitor_type)
                .map(|capability| capability.id.to_string())
        });
    let defaults = AlertRule::default();
    let alert_rule = AlertRule {
        enabled: row.get::<_, Option<bool>>(29)?.unwrap_or(defaults.enabled),
        quota_warning_percent: row
            .get::<_, Option<f64>>(30)?
            .unwrap_or(defaults.quota_warning_percent),
        quota_critical_percent: row
            .get::<_, Option<f64>>(31)?
            .unwrap_or(defaults.quota_critical_percent),
        api_balance_threshold: row.get(32)?,
        consecutive_failure_threshold: row
            .get::<_, Option<u32>>(33)?
            .unwrap_or(defaults.consecutive_failure_threshold),
        notify_auth_failure: row
            .get::<_, Option<bool>>(34)?
            .unwrap_or(defaults.notify_auth_failure),
    }
    .normalized(parsed_monitor_type);

    Ok(MonitorRecord {
        monitor: Monitor {
            id: row.get(0)?,
            provider: ProviderId::parse(&provider).ok_or_else(|| invalid_value("provider"))?,
            product: row.get(2)?,
            account_name: row.get(3)?,
            provider_identity: row.get(4)?,
            monitor_type: parsed_monitor_type,
            capability_id,
            plan_tier: row.get(6)?,
            billing_mode: billing_mode
                .as_deref()
                .map(BillingMode::parse)
                .transpose_option("billing_mode")?,
            currency: row.get(8)?,
            balance: row.get(9)?,
            balance_breakdown,
            cycle_spend: row.get(10)?,
            budget: row.get(11)?,
            usage_windows,
            alert_rule,
            status: MonitorStatus::parse(&status).ok_or_else(|| invalid_value("status"))?,
            source_kind: SourceKind::parse(&source_kind)
                .ok_or_else(|| invalid_value("source_kind"))?,
            source_label: row.get(15)?,
            source_attempts,
            last_success_at: row.get(16)?,
            last_attempt_at: row.get(17)?,
            next_retry_at: row.get(18)?,
            error_message: row.get(19)?,
            consecutive_failures: row.get(20)?,
            auto_refresh: row.get(21)?,
            archived: row.get(22)?,
            connection_id: Some(connection_id.clone()),
            credential_source,
            reset_credit_count: row
                .get::<_, Option<i64>>(35)?
                .map(|count| u32::try_from(count).map_err(|_| invalid_value("reset_credit_count")))
                .transpose()?,
            reset_credit_expiries: row
                .get::<_, Option<String>>(36)?
                .and_then(|raw| serde_json::from_str(&raw).ok()),
            failure_category: row.get(38)?,
        },
        connection_id,
        connection_status: ConnectionStatus::parse(&connection_status)
            .ok_or_else(|| invalid_value("connection_status"))?,
        credential_mode,
        credential_kind: row.get(25)?,
        credential_path,
        credential_store_key: row.get(27)?,
    })
}

trait TransposeOption<T> {
    fn transpose_option(self, field: &'static str) -> rusqlite::Result<Option<T>>;
}

impl<T> TransposeOption<T> for Option<Option<T>> {
    fn transpose_option(self, field: &'static str) -> rusqlite::Result<Option<T>> {
        match self {
            None => Ok(None),
            Some(Some(value)) => Ok(Some(value)),
            Some(None) => Err(invalid_value(field)),
        }
    }
}

fn invalid_value(field: &'static str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid {field}"),
        )),
    )
}

fn db_error(_error: rusqlite::Error) -> String {
    "The local database operation failed".to_string()
}

fn history_row(row: &Row<'_>) -> rusqlite::Result<HistoryPoint> {
    let status: String = row.get(5)?;
    let windows_json: Option<String> = row.get(10)?;
    let usage_windows: Vec<UsageWindow> = windows_json
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let balance_breakdown = row
        .get::<_, Option<String>>(11)?
        .and_then(|raw| serde_json::from_str::<BalanceBreakdown>(&raw).ok());
    Ok(HistoryPoint {
        id: row.get(0)?,
        monitor_id: row.get(1)?,
        captured_at: row.get(2)?,
        balance: row.get(3)?,
        balance_breakdown,
        remaining_percent: row.get(4)?,
        status: MonitorStatus::parse(&status).ok_or_else(|| invalid_value("status"))?,
        cycle_spend: row.get(6)?,
        budget: row.get(7)?,
        currency: row.get(8)?,
        failure_category: row.get(9)?,
        usage_windows,
    })
}

const MIGRATION_11: &str = "
CREATE INDEX IF NOT EXISTS idx_snapshots_monitor_time_id
ON snapshots(monitor_id, julianday(captured_at), id);
";

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> (Database, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        (Database::open(&path).expect("open test database"), path)
    }

    fn record() -> MonitorRecord {
        MonitorRecord {
            monitor: Monitor {
                id: "monitor-1".into(),
                provider: ProviderId::Deepseek,
                product: "DeepSeek API".into(),
                account_name: "Test".into(),
                provider_identity: None,
                monitor_type: MonitorType::Api,
                capability_id: None,
                plan_tier: None,
                billing_mode: Some(BillingMode::Unknown),
                currency: None,
                balance: None,
                balance_breakdown: None,
                cycle_spend: None,
                budget: None,
                usage_windows: vec![],
                alert_rule: AlertRule::default(),
                status: MonitorStatus::Error,
                source_kind: SourceKind::Local,
                source_label: "Pending".into(),
                source_attempts: Vec::new(),
                last_success_at: None,
                last_attempt_at: None,
                next_retry_at: None,
                error_message: None,
                consecutive_failures: 0,
                failure_category: None,
                auto_refresh: true,
                archived: false,
                connection_id: Some("connection-1".into()),
                credential_source: None,
                reset_credit_count: None,
                reset_credit_expiries: None,
            },
            connection_id: "connection-1".into(),
            connection_status: ConnectionStatus::Active,
            credential_mode: "detected_cli".into(),
            credential_kind: "env_api_key".into(),
            credential_path: Some("env://DEEPSEEK_API_KEY".into()),
            credential_store_key: None,
        }
    }

    #[test]
    fn history_pages_keep_equal_instants_and_monitor_boundaries() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let mut other = record();
        other.monitor.id = "other".into();
        db.insert_monitor(&other, "2026-08-01T00:00:00Z").unwrap();
        for (id, monitor, time) in [
            ("a", "monitor-1", "2026-08-02T00:00:00Z"),
            ("b", "monitor-1", "2026-08-02T08:00:00+08:00"),
            ("c", "monitor-1", "2026-08-02T00:00:00Z"),
            ("old", "monitor-1", "2026-07-01T00:00:00Z"),
            ("foreign", "other", "2026-08-02T00:00:00Z"),
        ] {
            db.connection.lock().unwrap().execute(
                "INSERT INTO snapshots(id,monitor_id,captured_at,status) VALUES (?1,?2,?3,'healthy')", params![id,monitor,time]
            ).unwrap();
        }
        let one = db
            .list_history_page("monitor-1", Some("2026-08-01T00:00:00Z"), None, 2)
            .unwrap();
        assert_eq!(
            one.points.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["c", "b"]
        );
        let two = db
            .list_history_page(
                "monitor-1",
                Some("2026-08-01T00:00:00Z"),
                one.next_cursor.as_ref(),
                2,
            )
            .unwrap();
        assert_eq!(
            two.points.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["a"]
        );
        assert!(two.next_cursor.is_none());
        assert_eq!(db.list_history(None).unwrap().len(), 5); // backup still complete
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn new_database_applies_all_schema_migrations() {
        let (db, path) = test_db();
        let connection = db.connection.lock().unwrap();
        let version: i64 = connection
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let alert_table_exists: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'alert_rules')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, LATEST_SCHEMA_VERSION);
        assert!(alert_table_exists);
        drop(connection);
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn rejects_database_from_a_newer_schema_version() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-newer-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                   version INTEGER PRIMARY KEY,
                   applied_at TEXT NOT NULL
                 );
                 INSERT INTO schema_migrations (version, applied_at)
                 VALUES (12, '2026-08-05T00:00:00Z');",
            )
            .unwrap();
        drop(connection);

        let error = match Database::open(&path) {
            Ok(_) => panic!("newer database unexpectedly opened"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            "The local database was created by a newer application version"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_schema_migrates_without_losing_monitors() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-legacy-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(MIGRATION_1).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                   version INTEGER PRIMARY KEY,
                   applied_at TEXT NOT NULL
                 );
                 INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-08-01T00:00:00Z');",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO monitors (
                   id, provider, product, account_name, monitor_type, usage_windows_json,
                   status, source_kind, source_label, consecutive_failures, auto_refresh,
                   archived, credential_mode, credential_kind, created_at, updated_at
                 ) VALUES (
                   'legacy-monitor', 'deepseek', 'DeepSeek API', 'Legacy', 'api', '[]',
                   'healthy', 'official', 'Legacy source', 0, 1, 0, 'detected',
                   'env_api_key', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z'
                 )",
                [],
            )
            .unwrap();
        drop(connection);

        let db = Database::open(&path).unwrap();
        assert_eq!(db.list_monitors(true).unwrap().len(), 1);
        assert_eq!(
            db.list_monitors(true).unwrap()[0].alert_rule,
            AlertRule::default()
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn schema_two_to_three_preserves_legacy_credential_references() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-schema-two-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(MIGRATION_1).unwrap();
        connection.execute_batch(MIGRATION_2).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                   version INTEGER PRIMARY KEY,
                   applied_at TEXT NOT NULL
                 );
                 INSERT INTO schema_migrations (version, applied_at) VALUES
                   (1, '2026-08-01T00:00:00Z'),
                   (2, '2026-08-02T00:00:00Z');
                 INSERT INTO monitors (
                   id, provider, product, account_name, monitor_type, usage_windows_json,
                   status, source_kind, source_label, consecutive_failures, auto_refresh,
                   archived, credential_mode, credential_kind, credential_path,
                   credential_store_key, created_at, updated_at
                 ) VALUES
                   ('manual-monitor', 'openai', 'OpenAI API', 'Manual', 'api', '[]',
                    'healthy', 'official', 'Official', 0, 1, 0, 'manual', 'api_key', NULL,
                    'monitor-legacy-key', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z'),
                   ('cli-monitor', 'openai', 'Codex', 'CLI', 'coding', '[]',
                    'healthy', 'local', 'Local CLI', 0, 1, 0, 'detected', 'codex_cli',
                    '/Users/example/.codex/auth.json', NULL,
                    '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z');",
            )
            .unwrap();
        drop(connection);

        let db = Database::open(&path).unwrap();
        let manual = db.get_record("manual-monitor").unwrap();
        assert_eq!(manual.connection_id, "connection-manual-monitor");
        assert_eq!(manual.credential_mode, "manual");
        assert_eq!(
            manual.credential_store_key.as_deref(),
            Some("monitor-legacy-key")
        );
        assert!(manual.credential_path.is_none());

        let cli = db.get_record("cli-monitor").unwrap();
        assert_eq!(cli.connection_id, "connection-cli-monitor");
        assert_eq!(cli.credential_mode, "detected_cli");
        assert_eq!(cli.credential_kind, "codex_cli");
        assert_eq!(
            cli.credential_path.as_deref(),
            Some("/Users/example/.codex/auth.json")
        );
        assert!(cli.credential_store_key.is_none());
        assert_eq!(db.list_connections().unwrap().len(), 2);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn migration_six_backfills_identifiable_scopes_and_leaves_ambiguous_null() {
        let path = std::env::temp_dir().join(format!(
            "usage-monitor-migration-six-test-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(MIGRATION_1).unwrap();
        connection.execute_batch(MIGRATION_2).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                   version INTEGER PRIMARY KEY,
                   applied_at TEXT NOT NULL
                 );
                 INSERT INTO schema_migrations (version, applied_at) VALUES
                   (1, '2026-08-01T00:00:00Z'),
                   (2, '2026-08-02T00:00:00Z');
                 INSERT INTO monitors (
                   id, provider, product, account_name, monitor_type, usage_windows_json,
                   status, source_kind, source_label, consecutive_failures, auto_refresh,
                   archived, credential_mode, credential_kind, credential_path,
                   credential_store_key, created_at, updated_at
                 ) VALUES
                   -- identifiable: Codex OAuth CLI file
                   ('codex-monitor', 'openai', 'Codex', 'Codex CLI', 'coding', '[]',
                    'healthy', 'local', 'Local CLI', 0, 1, 0, 'detected', 'codex_cli',
                    '/Users/example/.codex/auth.json', NULL,
                    '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z'),
                   -- identifiable: explicit OpenAI admin key
                   ('admin-monitor', 'openai', 'OpenAI API', 'Admin', 'api', '[]',
                    'healthy', 'official', 'Official', 0, 1, 0, 'manual', 'admin_api_key', NULL,
                    'monitor-admin-key', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z'),
                   -- ambiguous: generic env api key on openai (cannot tell admin vs not)
                   ('env-monitor', 'openai', 'OpenAI API', 'Env', 'api', '[]',
                    'healthy', 'official', 'Official', 0, 1, 0, 'detected', 'env_api_key', NULL,
                    NULL, '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z');",
            )
            .unwrap();
        drop(connection);

        let db = Database::open(&path).unwrap();
        let codex = db.get_record("codex-monitor").unwrap();
        let codex_conn = db.get_connection(&codex.connection_id).unwrap();
        assert_eq!(
            codex_conn.connection.scope_id.as_deref(),
            Some("openai.codex.oauth")
        );

        let admin = db.get_record("admin-monitor").unwrap();
        let admin_conn = db.get_connection(&admin.connection_id).unwrap();
        assert_eq!(
            admin_conn.connection.scope_id.as_deref(),
            Some("openai.admin_api_key")
        );

        let env = db.get_record("env-monitor").unwrap();
        let env_conn = db.get_connection(&env.connection_id).unwrap();
        assert_eq!(env_conn.connection.scope_id, None);

        // Codex OAuth connection must not be reusable for organization costs.
        assert!(!crate::capabilities::connection_scope_allowed(
            "openai.organization.costs",
            "openai.codex.oauth"
        ));
        assert!(crate::capabilities::connection_scope_allowed(
            "openai.organization.costs",
            "openai.admin_api_key"
        ));

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stores_normalized_per_monitor_alert_rules() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let updated = db
            .set_alert_rule(
                "monitor-1",
                &AlertRule {
                    enabled: true,
                    quota_warning_percent: 15.0,
                    quota_critical_percent: 30.0,
                    api_balance_threshold: Some(25.5),
                    consecutive_failure_threshold: 99,
                    notify_auth_failure: false,
                },
                "2026-08-01T00:10:00Z",
            )
            .unwrap();
        assert_eq!(updated.alert_rule.quota_warning_percent, 15.0);
        assert_eq!(updated.alert_rule.quota_critical_percent, 15.0);
        assert_eq!(updated.alert_rule.api_balance_threshold, Some(25.5));
        assert_eq!(updated.alert_rule.consecutive_failure_threshold, 20);
        assert!(!updated.alert_rule.notify_auth_failure);
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn failed_refresh_preserves_last_successful_snapshot() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let snapshot = AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency: Some("CNY".into()),
            balance: Some(42.5),
            balance_breakdown: Some(BalanceBreakdown {
                paid: Some(40.0),
                granted: Some(2.5),
            }),
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            source_kind: SourceKind::Official,
            source_label: "Official".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };
        db.update_success("monitor-1", &snapshot, "2026-08-01T00:10:00Z")
            .unwrap();
        let failed = db
            .update_failure(
                "monitor-1",
                MonitorStatus::Stale,
                "Temporary failure",
                "2026-08-01T00:20:00Z",
                Some("2026-08-01T00:50:00Z"),
                Some("network"),
            )
            .unwrap();
        assert_eq!(failed.balance, Some(42.5));
        assert_eq!(
            failed.balance_breakdown,
            Some(BalanceBreakdown {
                paid: Some(40.0),
                granted: Some(2.5),
            })
        );
        assert_eq!(failed.currency.as_deref(), Some("CNY"));
        assert_eq!(failed.status, MonitorStatus::Stale);
        assert_eq!(failed.consecutive_failures, 1);
        assert_eq!(failed.failure_category.as_deref(), Some("network"));
        let history = db.list_history(Some("monitor-1")).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].balance_breakdown, failed.balance_breakdown);
        assert_eq!(history[1].balance_breakdown, failed.balance_breakdown);
        db.connection.lock().unwrap().execute_batch(
            "CREATE TRIGGER reject_snapshot BEFORE INSERT ON snapshots BEGIN SELECT RAISE(ABORT, 'injected test failure'); END;"
        ).unwrap();
        let mut replacement = snapshot.clone();
        replacement.balance = Some(999.0);
        assert!(db
            .update_success("monitor-1", &replacement, "2026-08-01T00:30:00Z")
            .is_err());
        assert_eq!(
            db.get_record("monitor-1").unwrap().monitor.balance,
            Some(42.5)
        );
        assert!(db
            .update_failure(
                "monitor-1",
                MonitorStatus::Stale,
                "test",
                "2026-08-01T00:40:00Z",
                None,
                Some("network")
            )
            .is_err());
        assert_eq!(
            db.get_record("monitor-1")
                .unwrap()
                .monitor
                .consecutive_failures,
            failed.consecutive_failures
        );
        assert_eq!(db.list_history(Some("monitor-1")).unwrap().len(), 2);
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn provider_cooldown_is_shared_and_expires() {
        let (db, path) = test_db();
        let now = "2026-08-01T00:00:00Z";
        // No cooldown recorded yet.
        assert_eq!(
            db.provider_cooldown_until(ProviderId::Openai, now).unwrap(),
            None
        );
        // Record a cooldown 30 minutes out; it is shared across all monitors of
        // the provider and survives repeated writes (later block wins).
        db.set_provider_cooldown(
            ProviderId::Openai,
            "2026-08-01T00:30:00Z",
            Some("rate_limit"),
            now,
        )
        .unwrap();
        assert_eq!(
            db.provider_cooldown_until(ProviderId::Openai, now)
                .unwrap()
                .as_deref(),
            Some("2026-08-01T00:30:00Z")
        );
        // A shorter cooldown does not shrink the existing block (MAX wins).
        db.set_provider_cooldown(
            ProviderId::Openai,
            "2026-08-01T00:10:00Z",
            Some("rate_limit"),
            now,
        )
        .unwrap();
        assert_eq!(
            db.provider_cooldown_until(ProviderId::Openai, now)
                .unwrap()
                .as_deref(),
            Some("2026-08-01T00:30:00Z")
        );
        // After the block expires it no longer applies, and a cleanup sweep removes it.
        assert_eq!(
            db.provider_cooldown_until(ProviderId::Openai, "2026-08-01T01:00:00Z")
                .unwrap(),
            None
        );
        db.clear_expired_provider_cooldowns("2026-08-01T01:00:00Z")
            .unwrap();
        assert_eq!(
            db.provider_cooldown_until(ProviderId::Openai, "2026-08-01T00:15:00Z")
                .unwrap(),
            None
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn success_clears_failure_category() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        db.update_failure(
            "monitor-1",
            MonitorStatus::Error,
            "boom",
            "2026-08-01T00:10:00Z",
            None,
            Some("network"),
        )
        .unwrap();
        assert_eq!(
            db.get_record("monitor-1")
                .unwrap()
                .monitor
                .failure_category
                .as_deref(),
            Some("network")
        );
        let snapshot = AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency: Some("CNY".into()),
            balance: Some(1.0),
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            source_kind: SourceKind::Official,
            source_label: "Official".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };
        db.update_success("monitor-1", &snapshot, "2026-08-01T00:20:00Z")
            .unwrap();
        assert_eq!(
            db.get_record("monitor-1").unwrap().monitor.failure_category,
            None
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn latest_redacted_source_attempts_persist_on_success_and_failure() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let success_attempts = vec![SourceAttempt {
            strategy_id: "deepseek.api.balance".into(),
            kind: "official_api".into(),
            status: crate::models::SourceAttemptStatus::Succeeded,
            failure_category: None,
        }];
        let snapshot = AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency: Some("CNY".into()),
            balance: Some(1.0),
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            source_kind: SourceKind::Official,
            source_label: "Official".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };
        db.update_success_with_attempts(
            "monitor-1",
            &snapshot,
            "2026-08-01T00:10:00Z",
            &success_attempts,
        )
        .unwrap();
        assert_eq!(
            db.get_record("monitor-1").unwrap().monitor.source_attempts,
            success_attempts
        );

        let failed_attempts = vec![SourceAttempt {
            strategy_id: "deepseek.api.balance".into(),
            kind: "official_api".into(),
            status: crate::models::SourceAttemptStatus::Failed,
            failure_category: Some("network".into()),
        }];
        db.update_failure_with_attempts(
            "monitor-1",
            MonitorStatus::Stale,
            "safe summary",
            "2026-08-01T00:20:00Z",
            None,
            Some("network"),
            &failed_attempts,
        )
        .unwrap();
        assert_eq!(
            db.get_record("monitor-1").unwrap().monitor.source_attempts,
            failed_attempts
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn notification_claims_are_deduplicated_per_key() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();

        assert!(db
            .claim_notification(
                "low:monitor-1:window:cycle:20",
                "monitor-1",
                "2026-08-01T00:10:00Z"
            )
            .unwrap());
        assert!(!db
            .claim_notification(
                "low:monitor-1:window:cycle:20",
                "monitor-1",
                "2026-08-01T00:11:00Z"
            )
            .unwrap());
        assert!(db
            .claim_notification(
                "low:monitor-1:window:next-cycle:20",
                "monitor-1",
                "2026-08-01T00:12:00Z"
            )
            .unwrap());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn notification_claims_can_be_released_after_recovery() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();

        let balance_key = "balance:monitor-1:25";
        assert!(db
            .claim_notification(balance_key, "monitor-1", "2026-08-01T00:10:00Z")
            .unwrap());
        db.release_notification(balance_key).unwrap();
        assert!(db
            .claim_notification(balance_key, "monitor-1", "2026-08-01T00:11:00Z")
            .unwrap());

        let failure_key = "failure:monitor-1:stale:never";
        assert!(db
            .claim_notification(failure_key, "monitor-1", "2026-08-01T00:12:00Z")
            .unwrap());
        db.clear_failure_notifications("monitor-1").unwrap();
        assert!(db
            .claim_notification(failure_key, "monitor-1", "2026-08-01T00:13:00Z")
            .unwrap());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn backup_import_is_additive_and_requires_reauthorization() {
        let (db, path) = test_db();
        let mut imported = record();
        imported.credential_mode = "reauthorize".into();
        imported.credential_kind.clear();
        imported.credential_path = None;
        imported.monitor.status = MonitorStatus::AuthRequired;
        imported.monitor.alert_rule = AlertRule {
            enabled: true,
            quota_warning_percent: 15.0,
            quota_critical_percent: 5.0,
            api_balance_threshold: Some(20.0),
            consecutive_failure_threshold: 4,
            notify_auth_failure: false,
        };
        let history = vec![HistoryPoint {
            id: "history-1".into(),
            monitor_id: "monitor-1".into(),
            captured_at: "2026-08-01T00:10:00Z".into(),
            balance: Some(12.5),
            balance_breakdown: Some(BalanceBreakdown {
                paid: Some(10.0),
                granted: Some(2.5),
            }),
            remaining_percent: None,
            status: MonitorStatus::Healthy,
            cycle_spend: None,
            budget: None,
            currency: None,
            failure_category: None,
            usage_windows: vec![],
        }];
        let settings = AppSettings {
            auto_refresh_enabled: false,
            ..AppSettings::default()
        };

        assert_eq!(
            db.import_backup(
                std::slice::from_ref(&imported),
                &history,
                &settings,
                "2026-08-05T00:00:00Z"
            )
            .unwrap(),
            (1, 0, 1)
        );
        let stored = db.get_record("monitor-1").unwrap();
        assert_eq!(stored.credential_mode, "reauthorize");
        assert!(stored.credential_path.is_none());
        assert!(stored.credential_store_key.is_none());
        assert_eq!(stored.monitor.status, MonitorStatus::AuthRequired);
        assert_eq!(stored.monitor.alert_rule, imported.monitor.alert_rule);
        let imported_history = db.list_history(Some("monitor-1")).unwrap();
        assert_eq!(imported_history.len(), 1);
        assert_eq!(
            imported_history[0].balance_breakdown,
            history[0].balance_breakdown
        );
        assert!(!db.get_settings().unwrap().auto_refresh_enabled);

        assert_eq!(
            db.import_backup(
                std::slice::from_ref(&imported),
                &history,
                &settings,
                "2026-08-05T00:01:00Z"
            )
            .unwrap(),
            (0, 1, 0)
        );
        assert_eq!(db.list_history(Some("monitor-1")).unwrap().len(), 1);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reauthorization_updates_the_shared_connection_reference() {
        let (db, path) = test_db();
        let mut imported = record();
        imported.credential_mode = "reauthorize".into();
        imported.credential_kind.clear();
        imported.credential_path = None;
        imported.monitor.status = MonitorStatus::AuthRequired;
        db.insert_monitor(&imported, "2026-08-05T00:00:00Z")
            .unwrap();

        db.set_connection_reference(
            &imported.connection_id,
            ConnectionMethod::DetectedCli,
            "env_api_key",
            "Environment variable DEEPSEEK_API_KEY",
            Some("env://DEEPSEEK_API_KEY"),
            None,
            "2026-08-05T00:01:00Z",
        )
        .unwrap();
        let stored = db.get_record("monitor-1").unwrap();
        assert_eq!(stored.credential_mode, "detected_cli");
        assert_eq!(stored.credential_kind, "env_api_key");
        assert_eq!(
            stored.credential_path.as_deref(),
            Some("env://DEEPSEEK_API_KEY")
        );
        assert_eq!(stored.monitor.status, MonitorStatus::Stale);
        assert_eq!(stored.connection_status, ConnectionStatus::Active);
        assert!(stored
            .monitor
            .error_message
            .as_deref()
            .unwrap()
            .contains("Authorization changed"));

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn shared_connection_counts_and_provider_compatible_switches_are_enforced() {
        let (db, path) = test_db();
        let first = record();
        db.insert_monitor(&first, "2026-08-01T00:00:00Z").unwrap();

        let mut second = record();
        second.monitor.id = "monitor-2".into();
        second.monitor.account_name = "Second".into();
        db.insert_monitor(&second, "2026-08-01T00:00:00Z").unwrap();
        assert_eq!(
            db.get_connection("connection-1")
                .unwrap()
                .connection
                .linked_monitor_count,
            2
        );

        let mut other_provider = record();
        other_provider.monitor.id = "monitor-openai".into();
        other_provider.monitor.provider = ProviderId::Openai;
        other_provider.monitor.product = "OpenAI API".into();
        other_provider.connection_id = "connection-openai".into();
        other_provider.monitor.connection_id = Some("connection-openai".into());
        db.insert_monitor(&other_provider, "2026-08-01T00:00:00Z")
            .unwrap();
        assert_eq!(
            db.switch_monitor_connection("monitor-1", "connection-openai", "2026-08-01T00:01:00Z")
                .unwrap_err(),
            "The selected connection belongs to a different Provider"
        );

        let mut compatible = record();
        compatible.monitor.id = "monitor-3".into();
        compatible.monitor.account_name = "Third".into();
        compatible.connection_id = "connection-2".into();
        compatible.monitor.connection_id = Some("connection-2".into());
        db.insert_monitor(&compatible, "2026-08-01T00:00:00Z")
            .unwrap();
        db.switch_monitor_connection("monitor-1", "connection-2", "2026-08-01T00:02:00Z")
            .unwrap();

        assert_eq!(
            db.get_connection("connection-1")
                .unwrap()
                .connection
                .linked_monitor_count,
            1
        );
        assert_eq!(
            db.get_connection("connection-2")
                .unwrap()
                .connection
                .linked_monitor_count,
            2
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn clearing_history_keeps_monitor_configuration() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let snapshot = AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency: Some("USD".into()),
            balance: Some(5.0),
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            source_kind: SourceKind::Official,
            source_label: "Official".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };
        db.update_success("monitor-1", &snapshot, "2026-08-01T00:10:00Z")
            .unwrap();
        db.update_failure(
            "monitor-1",
            MonitorStatus::Stale,
            "Temporary failure",
            "2026-08-01T00:20:00Z",
            None,
            Some("network"),
        )
        .unwrap();

        assert_eq!(db.clear_history(Some("monitor-1")).unwrap(), 2);
        assert!(db.list_history(Some("monitor-1")).unwrap().is_empty());
        assert_eq!(
            db.get_record("monitor-1").unwrap().monitor.balance,
            Some(5.0)
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn permanent_monitor_delete_cascades_owned_data_but_preserves_connection() {
        let (db, path) = test_db();
        db.insert_monitor(&record(), "2026-08-01T00:00:00Z")
            .unwrap();
        let snapshot = AdapterSnapshot {
            provider_identity: None,
            plan_tier: None,
            billing_mode: Some(BillingMode::Prepaid),
            currency: Some("USD".into()),
            balance: Some(1.0),
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            source_kind: SourceKind::Official,
            source_label: "Official".into(),
            reset_credit_count: None,
            reset_credit_expiries: None,
        };
        db.update_success("monitor-1", &snapshot, "2026-08-01T00:10:00Z")
            .unwrap();
        db.claim_notification("balance:monitor-1:5", "monitor-1", "2026-08-01T00:11:00Z")
            .unwrap();
        assert_eq!(
            db.delete_connection("connection-1").unwrap_err(),
            "Disconnect all linked monitors before removing this connection"
        );
        assert_eq!(
            db.delete_monitor("monitor-1").unwrap_err(),
            "Archive the monitor before deleting it permanently"
        );
        assert!(db.get_record("monitor-1").is_ok());
        assert_eq!(db.list_history(None).unwrap().len(), 1);

        db.set_archived("monitor-1", true, "2026-08-01T00:12:00Z")
            .unwrap();
        db.delete_monitor("monitor-1").unwrap();
        assert!(db.list_history(None).unwrap().is_empty());
        let remaining_connection = db.get_connection("connection-1").unwrap();
        assert_eq!(remaining_connection.connection.linked_monitor_count, 0);
        let connection = db.connection.lock().unwrap();
        let alert_rule_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM alert_rules", [], |row| row.get(0))
            .unwrap();
        let notification_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM notification_events", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(alert_rule_count, 0);
        assert_eq!(notification_count, 0);
        drop(connection);
        db.delete_connection("connection-1").unwrap();
        assert_eq!(
            db.get_connection("connection-1").unwrap_err(),
            "Authorization connection not found"
        );
        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
