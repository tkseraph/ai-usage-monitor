use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, Utc};
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use zeroize::{Zeroize, Zeroizing};

use crate::models::{MonitorType, ProviderId};

use super::{pkce::PkceMaterial, token::OAuthTokenBundle};

const SESSION_ID_BYTES: usize = 32;
const MAX_PENDING_SESSIONS: usize = 32;
const MAX_RETAINED_SESSIONS: usize = 128;
const TERMINAL_RETENTION_MINUTES: i64 = 10;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OAuthFlowKind {
    AuthorizationCodePkce,
    DeviceCode,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OAuthSessionPhase {
    AwaitingBrowser,
    AwaitingDeviceAuthorization,
    Exchanging,
    Ready,
    Completed,
    Cancelled,
    Denied,
    Expired,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OAuthErrorCategory {
    AccessDenied,
    Expired,
    Network,
    Provider,
    InvalidCallback,
    Storage,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OAuthSessionView {
    pub session_id: String,
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    pub flow: OAuthFlowKind,
    pub phase: OAuthSessionPhase,
    pub expires_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_uri_complete: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll_interval_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_category: Option<OAuthErrorCategory>,
}

#[derive(Debug, Clone)]
pub struct DeviceAuthorizationPresentation {
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub user_code: String,
    pub poll_interval_seconds: u64,
}

pub struct BrowserSessionStart {
    pub view: OAuthSessionView,
    pub state: String,
    pub challenge: String,
    pub(super) cancellation: OAuthCancellation,
}

pub struct DeviceSessionStart {
    pub view: OAuthSessionView,
    pub(super) cancellation: OAuthCancellation,
}

#[derive(Clone)]
pub(super) struct OAuthCancellation {
    cancelled: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl OAuthCancellation {
    fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    pub async fn cancelled(&self) {
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return;
            }
            let notified = self.notify.notified();
            if self.cancelled.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
}

pub enum ExchangeSecret {
    PkceVerifier(Zeroizing<String>),
    DeviceCode(Zeroizing<String>),
}

pub struct OAuthFinalizeContext<'a> {
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    pub provider_identity: Option<&'a str>,
    pub token_bundle: &'a OAuthTokenBundle,
}

#[derive(Clone, Default)]
pub struct OAuthSessionManager {
    sessions: Arc<Mutex<HashMap<String, OAuthSession>>>,
}

struct OAuthSession {
    id: String,
    provider: ProviderId,
    monitor_type: MonitorType,
    flow: OAuthFlowKind,
    phase: OAuthSessionPhase,
    expires_at: DateTime<Utc>,
    cancellation: OAuthCancellation,
    presentation: Option<DeviceAuthorizationPresentation>,
    pkce: Option<PkceMaterial>,
    device_code: Option<Zeroizing<String>>,
    token_bundle: Option<OAuthTokenBundle>,
    provider_identity: Option<String>,
    error_category: Option<OAuthErrorCategory>,
}

impl OAuthSessionManager {
    pub fn start_browser(
        &self,
        provider: ProviderId,
        monitor_type: MonitorType,
        lifetime: Duration,
    ) -> Result<BrowserSessionStart, String> {
        let now = Utc::now();
        let mut sessions = self.lock()?;
        prepare_session_slot(&mut sessions, now)?;

        let id = opaque_session_id();
        let pkce = PkceMaterial::generate();
        let state = pkce.state().to_string();
        let challenge = pkce.challenge().to_string();
        let cancellation = OAuthCancellation::new();
        let session = OAuthSession {
            id: id.clone(),
            provider,
            monitor_type,
            flow: OAuthFlowKind::AuthorizationCodePkce,
            phase: OAuthSessionPhase::AwaitingBrowser,
            expires_at: now + normalized_lifetime(lifetime),
            cancellation: cancellation.clone(),
            presentation: None,
            pkce: Some(pkce),
            device_code: None,
            token_bundle: None,
            provider_identity: None,
            error_category: None,
        };
        let view = session.view();
        sessions.insert(id, session);
        Ok(BrowserSessionStart {
            view,
            state,
            challenge,
            cancellation,
        })
    }

    pub fn start_device(
        &self,
        provider: ProviderId,
        monitor_type: MonitorType,
        lifetime: Duration,
        device_code: String,
        presentation: DeviceAuthorizationPresentation,
    ) -> Result<DeviceSessionStart, String> {
        if device_code.trim().is_empty()
            || presentation.user_code.trim().is_empty()
            || presentation.verification_uri.trim().is_empty()
        {
            return Err("The Provider returned an invalid device authorization response".into());
        }
        let now = Utc::now();
        let mut sessions = self.lock()?;
        prepare_session_slot(&mut sessions, now)?;

        let id = opaque_session_id();
        let cancellation = OAuthCancellation::new();
        let session = OAuthSession {
            id: id.clone(),
            provider,
            monitor_type,
            flow: OAuthFlowKind::DeviceCode,
            phase: OAuthSessionPhase::AwaitingDeviceAuthorization,
            expires_at: now + normalized_lifetime(lifetime),
            cancellation: cancellation.clone(),
            presentation: Some(presentation),
            pkce: None,
            device_code: Some(Zeroizing::new(device_code)),
            token_bundle: None,
            provider_identity: None,
            error_category: None,
        };
        let view = session.view();
        sessions.insert(id, session);
        Ok(DeviceSessionStart { view, cancellation })
    }

    pub fn inspect(&self, session_id: &str) -> Result<OAuthSessionView, String> {
        validate_session_id(session_id)?;
        let now = Utc::now();
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        session.expire_if_needed(now);
        Ok(session.view())
    }

    pub fn cancel(&self, session_id: &str) -> Result<OAuthSessionView, String> {
        validate_session_id(session_id)?;
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        if !is_terminal_phase(session.phase) {
            session.phase = OAuthSessionPhase::Cancelled;
            session.error_category = None;
            session.cancellation.cancel();
            session.scrub_secrets();
        }
        Ok(session.view())
    }

    pub fn begin_exchange(&self, session_id: &str) -> Result<ExchangeSecret, String> {
        validate_session_id(session_id)?;
        let now = Utc::now();
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        session.expire_if_needed(now);
        let secret = match session.phase {
            OAuthSessionPhase::AwaitingBrowser => {
                let verifier = session
                    .pkce
                    .as_ref()
                    .ok_or_else(|| "The PKCE session material is unavailable".to_string())?
                    .verifier()
                    .to_string();
                ExchangeSecret::PkceVerifier(Zeroizing::new(verifier))
            }
            OAuthSessionPhase::AwaitingDeviceAuthorization => {
                let device_code = session
                    .device_code
                    .as_ref()
                    .ok_or_else(|| "The device authorization session is unavailable".to_string())?
                    .as_str()
                    .to_string();
                ExchangeSecret::DeviceCode(Zeroizing::new(device_code))
            }
            _ => return Err("The OAuth session is not awaiting token exchange".into()),
        };
        session.phase = OAuthSessionPhase::Exchanging;
        Ok(secret)
    }

    pub fn complete_exchange(
        &self,
        session_id: &str,
        token_bundle: OAuthTokenBundle,
        provider_identity: Option<String>,
    ) -> Result<OAuthSessionView, String> {
        validate_session_id(session_id)?;
        let now = Utc::now();
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        session.expire_if_needed(now);
        if session.phase != OAuthSessionPhase::Exchanging {
            return Err("The OAuth session was cancelled or is no longer pending".into());
        }
        session.token_bundle = Some(token_bundle);
        session.provider_identity = provider_identity;
        session.phase = OAuthSessionPhase::Ready;
        session.error_category = None;
        session.pkce = None;
        session.device_code = None;
        Ok(session.view())
    }

    pub fn fail(
        &self,
        session_id: &str,
        phase: OAuthSessionPhase,
        category: OAuthErrorCategory,
    ) -> Result<OAuthSessionView, String> {
        if !matches!(
            phase,
            OAuthSessionPhase::Denied | OAuthSessionPhase::Expired | OAuthSessionPhase::Failed
        ) {
            return Err("Invalid terminal OAuth session phase".into());
        }
        validate_session_id(session_id)?;
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        if is_terminal_phase(session.phase) {
            return Err("The OAuth session is no longer pending".into());
        }
        session.phase = phase;
        session.error_category = Some(category);
        session.cancellation.cancel();
        session.scrub_secrets();
        Ok(session.view())
    }

    pub fn finalize_ready<T, F>(&self, session_id: &str, persist: F) -> Result<T, String>
    where
        F: FnOnce(OAuthFinalizeContext<'_>) -> Result<T, String>,
    {
        validate_session_id(session_id)?;
        let now = Utc::now();
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "OAuth authorization session not found".to_string())?;
        session.expire_if_needed(now);
        if session.phase != OAuthSessionPhase::Ready {
            return Err("The OAuth session is not ready to be saved".into());
        }
        let token_bundle = session
            .token_bundle
            .as_ref()
            .ok_or_else(|| "The OAuth token result is unavailable".to_string())?;

        // The manager lock stays held through persistence. Cancellation and finalization are
        // therefore linearized, so a cancellation that wins the race cannot save a token.
        let result = persist(OAuthFinalizeContext {
            provider: session.provider,
            monitor_type: session.monitor_type,
            provider_identity: session.provider_identity.as_deref(),
            token_bundle,
        });
        match result {
            Ok(value) => {
                session.phase = OAuthSessionPhase::Completed;
                session.scrub_secrets();
                Ok(value)
            }
            Err(error) => {
                session.error_category = Some(OAuthErrorCategory::Storage);
                Err(error)
            }
        }
    }

    #[cfg(test)]
    fn browser_state_is_valid(&self, session_id: &str, candidate: &str) -> bool {
        self.lock()
            .ok()
            .and_then(|sessions| {
                sessions
                    .get(session_id)
                    .and_then(|session| session.pkce.as_ref())
                    .map(|pkce| pkce.validate_state(candidate))
            })
            .unwrap_or(false)
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<String, OAuthSession>>, String> {
        self.sessions
            .lock()
            .map_err(|_| "OAuth session manager is unavailable".to_string())
    }
}

impl OAuthSession {
    fn view(&self) -> OAuthSessionView {
        let presentation = self.presentation.as_ref();
        OAuthSessionView {
            session_id: self.id.clone(),
            provider: self.provider,
            monitor_type: self.monitor_type,
            flow: self.flow,
            phase: self.phase,
            expires_at: self.expires_at.to_rfc3339(),
            verification_uri: presentation.map(|value| value.verification_uri.clone()),
            verification_uri_complete: presentation
                .and_then(|value| value.verification_uri_complete.clone()),
            user_code: presentation.map(|value| value.user_code.clone()),
            poll_interval_seconds: presentation.map(|value| value.poll_interval_seconds),
            provider_identity: self.provider_identity.clone(),
            error_category: self.error_category,
        }
    }

    fn expire_if_needed(&mut self, now: DateTime<Utc>) {
        if now >= self.expires_at
            && !matches!(
                self.phase,
                OAuthSessionPhase::Completed
                    | OAuthSessionPhase::Cancelled
                    | OAuthSessionPhase::Denied
                    | OAuthSessionPhase::Expired
                    | OAuthSessionPhase::Failed
            )
        {
            self.phase = OAuthSessionPhase::Expired;
            self.error_category = Some(OAuthErrorCategory::Expired);
            self.cancellation.cancel();
            self.scrub_secrets();
        }
    }

    fn scrub_secrets(&mut self) {
        self.pkce = None;
        self.device_code = None;
        self.token_bundle = None;
    }
}

fn prepare_session_slot(
    sessions: &mut HashMap<String, OAuthSession>,
    now: DateTime<Utc>,
) -> Result<(), String> {
    prune_sessions(sessions, now);
    ensure_session_capacity(sessions)?;
    while sessions.len() >= MAX_RETAINED_SESSIONS {
        let Some(oldest_terminal_id) = sessions
            .iter()
            .filter(|(_, session)| is_terminal_phase(session.phase))
            .min_by_key(|(_, session)| session.expires_at)
            .map(|(id, _)| id.clone())
        else {
            return Err("Too many OAuth authorization sessions are active".into());
        };
        sessions.remove(&oldest_terminal_id);
    }
    Ok(())
}

fn ensure_session_capacity(sessions: &HashMap<String, OAuthSession>) -> Result<(), String> {
    let pending = sessions
        .values()
        .filter(|session| !is_terminal_phase(session.phase))
        .count();
    if pending >= MAX_PENDING_SESSIONS {
        Err("Too many OAuth authorization sessions are active".into())
    } else {
        Ok(())
    }
}

fn prune_sessions(sessions: &mut HashMap<String, OAuthSession>, now: DateTime<Utc>) {
    for session in sessions.values_mut() {
        session.expire_if_needed(now);
    }
    sessions.retain(|_, session| {
        !is_terminal_phase(session.phase)
            || now < session.expires_at + Duration::minutes(TERMINAL_RETENTION_MINUTES)
    });
}

fn is_terminal_phase(phase: OAuthSessionPhase) -> bool {
    matches!(
        phase,
        OAuthSessionPhase::Completed
            | OAuthSessionPhase::Cancelled
            | OAuthSessionPhase::Denied
            | OAuthSessionPhase::Expired
            | OAuthSessionPhase::Failed
    )
}

fn normalized_lifetime(lifetime: Duration) -> Duration {
    lifetime
        .max(Duration::seconds(30))
        .min(Duration::minutes(15))
}

fn opaque_session_id() -> String {
    let mut bytes = [0_u8; SESSION_ID_BYTES];
    OsRng.fill_bytes(&mut bytes);
    let id = URL_SAFE_NO_PAD.encode(bytes);
    bytes.zeroize();
    id
}

fn validate_session_id(session_id: &str) -> Result<(), String> {
    if session_id.len() != 43
        || !session_id
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || value == b'-' || value == b'_')
    {
        return Err("Invalid OAuth authorization session ID".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_views_never_serialize_native_secrets() {
        let manager = OAuthSessionManager::default();
        let device_code = "native-device-code-secret".to_string();
        let start = manager
            .start_device(
                ProviderId::Moonshot,
                MonitorType::Coding,
                Duration::minutes(5),
                device_code.clone(),
                DeviceAuthorizationPresentation {
                    verification_uri: "https://example.test/activate".into(),
                    verification_uri_complete: Some(
                        "https://example.test/activate?user_code=ABCD-EFGH".into(),
                    ),
                    user_code: "ABCD-EFGH".into(),
                    poll_interval_seconds: 5,
                },
            )
            .unwrap();
        let serialized = serde_json::to_string(&start.view).unwrap();
        assert!(!serialized.contains(&device_code));
        assert!(!serialized.contains("accessToken"));
        assert!(!serialized.contains("refreshToken"));
        assert!(serialized.contains("ABCD-EFGH"));
    }

    #[test]
    fn validates_state_and_keeps_pkce_verifier_out_of_the_view() {
        let manager = OAuthSessionManager::default();
        let start = manager
            .start_browser(
                ProviderId::Openai,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .unwrap();
        assert!(manager.browser_state_is_valid(&start.view.session_id, &start.state));
        assert!(!manager.browser_state_is_valid(&start.view.session_id, "wrong-state"));
        let serialized = serde_json::to_string(&start.view).unwrap();
        let secret = manager.begin_exchange(&start.view.session_id).unwrap();
        match secret {
            ExchangeSecret::PkceVerifier(verifier) => {
                assert!(!serialized.contains(verifier.as_str()));
            }
            ExchangeSecret::DeviceCode(_) => panic!("unexpected device secret"),
        }
    }

    #[test]
    fn cancellation_winning_exchange_race_prevents_persistence() {
        let manager = OAuthSessionManager::default();
        let start = manager
            .start_browser(
                ProviderId::Anthropic,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .unwrap();
        manager.begin_exchange(&start.view.session_id).unwrap();
        manager.cancel(&start.view.session_id).unwrap();
        assert!(manager
            .complete_exchange(
                &start.view.session_id,
                OAuthTokenBundle::new("access-secret".into(), None, None, None),
                None,
            )
            .is_err());
        let mut persisted = false;
        assert!(manager
            .finalize_ready(&start.view.session_id, |_| {
                persisted = true;
                Ok(())
            })
            .is_err());
        assert!(!persisted);
    }

    #[test]
    fn cancelled_session_cannot_be_overwritten_by_a_late_failure() {
        let manager = OAuthSessionManager::default();
        let start = manager
            .start_browser(
                ProviderId::Anthropic,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .unwrap();
        manager.cancel(&start.view.session_id).unwrap();
        assert!(manager
            .fail(
                &start.view.session_id,
                OAuthSessionPhase::Failed,
                OAuthErrorCategory::Provider,
            )
            .is_err());
        assert_eq!(
            manager.inspect(&start.view.session_id).unwrap().phase,
            OAuthSessionPhase::Cancelled
        );
    }

    #[test]
    fn expired_abandoned_sessions_do_not_permanently_exhaust_capacity() {
        let manager = OAuthSessionManager::default();
        for _ in 0..MAX_PENDING_SESSIONS {
            manager
                .start_browser(
                    ProviderId::Openai,
                    MonitorType::Coding,
                    Duration::minutes(5),
                )
                .unwrap();
        }
        assert!(manager
            .start_browser(
                ProviderId::Openai,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .is_err());

        {
            let mut sessions = manager.lock().unwrap();
            let expired_at = Utc::now() - Duration::minutes(20);
            for session in sessions.values_mut() {
                session.expires_at = expired_at;
            }
        }
        assert!(manager
            .start_browser(
                ProviderId::Openai,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .is_ok());
    }

    #[test]
    fn retained_terminal_sessions_are_bounded_and_do_not_block_new_flows() {
        let manager = OAuthSessionManager::default();
        for _ in 0..(MAX_RETAINED_SESSIONS + 16) {
            let start = manager
                .start_browser(
                    ProviderId::Google,
                    MonitorType::Coding,
                    Duration::minutes(5),
                )
                .unwrap();
            manager.cancel(&start.view.session_id).unwrap();
        }
        assert!(manager.lock().unwrap().len() <= MAX_RETAINED_SESSIONS);
        assert!(manager
            .start_browser(
                ProviderId::Google,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .is_ok());
    }

    #[test]
    fn finalization_winning_the_race_completes_before_late_cancellation() {
        let manager = OAuthSessionManager::default();
        let start = manager
            .start_browser(
                ProviderId::Google,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .unwrap();
        manager.begin_exchange(&start.view.session_id).unwrap();
        manager
            .complete_exchange(
                &start.view.session_id,
                OAuthTokenBundle::new("access-secret".into(), None, None, None),
                None,
            )
            .unwrap();

        let session_id = start.view.session_id.clone();
        let finalize_manager = manager.clone();
        let (persist_started_tx, persist_started_rx) = std::sync::mpsc::channel();
        let (persist_release_tx, persist_release_rx) = std::sync::mpsc::channel();
        let finalizer = std::thread::spawn(move || {
            finalize_manager.finalize_ready(&session_id, |_| {
                persist_started_tx.send(()).unwrap();
                persist_release_rx.recv().unwrap();
                Ok(())
            })
        });
        persist_started_rx.recv().unwrap();

        let cancel_manager = manager.clone();
        let cancel_session_id = start.view.session_id.clone();
        let canceller =
            std::thread::spawn(move || cancel_manager.cancel(&cancel_session_id).unwrap());
        persist_release_tx.send(()).unwrap();

        finalizer.join().unwrap().unwrap();
        assert_eq!(
            canceller.join().unwrap().phase,
            OAuthSessionPhase::Completed
        );
        assert_eq!(
            manager.inspect(&start.view.session_id).unwrap().phase,
            OAuthSessionPhase::Completed
        );
    }

    #[test]
    fn ready_session_finalizes_once_and_scrubs_token_material() {
        let manager = OAuthSessionManager::default();
        let start = manager
            .start_browser(
                ProviderId::Google,
                MonitorType::Coding,
                Duration::minutes(5),
            )
            .unwrap();
        manager.begin_exchange(&start.view.session_id).unwrap();
        manager
            .complete_exchange(
                &start.view.session_id,
                OAuthTokenBundle::new(
                    "access-secret".into(),
                    Some("refresh-secret".into()),
                    Some("Bearer".into()),
                    None,
                ),
                Some("safe@example.test".into()),
            )
            .unwrap();
        let identity = manager
            .finalize_ready(&start.view.session_id, |context| {
                assert_eq!(context.provider, ProviderId::Google);
                assert_eq!(context.monitor_type, MonitorType::Coding);
                assert_eq!(context.token_bundle.access_token, "access-secret");
                Ok(context.provider_identity.unwrap().to_string())
            })
            .unwrap();
        assert_eq!(identity, "safe@example.test");
        assert_eq!(
            manager.inspect(&start.view.session_id).unwrap().phase,
            OAuthSessionPhase::Completed
        );
        assert!(manager
            .finalize_ready(&start.view.session_id, |_| Ok(()))
            .is_err());
    }
}
