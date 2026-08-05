use std::{future::Future, time::Duration as StdDuration};

use chrono::{DateTime, Duration, Utc};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

use crate::models::{MonitorType, ProviderId};

use super::{
    session::{
        DeviceAuthorizationPresentation, ExchangeSecret, OAuthCancellation, OAuthErrorCategory,
        OAuthSessionManager, OAuthSessionPhase, OAuthSessionView,
    },
    token::OAuthTokenBundle,
};

const MIN_POLL_SECONDS: i64 = 1;
const SLOW_DOWN_INCREMENT_SECONDS: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTokenResponse {
    AuthorizationPending,
    SlowDown,
    AccessDenied,
    ExpiredToken,
    Authorized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePollDecision {
    WaitUntil(DateTime<Utc>),
    ExchangeComplete,
    AccessDenied,
    Expired,
}

#[derive(Debug, Clone)]
pub struct DevicePollingState {
    interval_seconds: i64,
    expires_at: DateTime<Utc>,
    next_poll_at: DateTime<Utc>,
}

impl DevicePollingState {
    pub fn new(now: DateTime<Utc>, expires_in_seconds: u64, interval_seconds: u64) -> Self {
        let expires_in_seconds = i64::try_from(expires_in_seconds).unwrap_or(i64::MAX);
        let interval_seconds = i64::try_from(interval_seconds)
            .unwrap_or(i64::MAX)
            .max(MIN_POLL_SECONDS);
        Self {
            interval_seconds,
            expires_at: now + Duration::seconds(expires_in_seconds),
            next_poll_at: now + Duration::seconds(interval_seconds),
        }
    }

    pub fn next_poll_at(&self) -> DateTime<Utc> {
        self.next_poll_at
    }

    pub fn interval_seconds(&self) -> i64 {
        self.interval_seconds
    }

    pub fn can_poll(&self, now: DateTime<Utc>) -> bool {
        now >= self.next_poll_at && now < self.expires_at
    }

    pub fn record_response(
        &mut self,
        response: DeviceTokenResponse,
        now: DateTime<Utc>,
    ) -> DevicePollDecision {
        if now >= self.expires_at || response == DeviceTokenResponse::ExpiredToken {
            return DevicePollDecision::Expired;
        }
        match response {
            DeviceTokenResponse::AuthorizationPending => {
                self.next_poll_at = now + Duration::seconds(self.interval_seconds);
                DevicePollDecision::WaitUntil(self.next_poll_at)
            }
            DeviceTokenResponse::SlowDown => {
                self.interval_seconds = self
                    .interval_seconds
                    .saturating_add(SLOW_DOWN_INCREMENT_SECONDS);
                self.next_poll_at = now + Duration::seconds(self.interval_seconds);
                DevicePollDecision::WaitUntil(self.next_poll_at)
            }
            DeviceTokenResponse::AccessDenied => DevicePollDecision::AccessDenied,
            DeviceTokenResponse::ExpiredToken => DevicePollDecision::Expired,
            DeviceTokenResponse::Authorized => DevicePollDecision::ExchangeComplete,
        }
    }
}

pub struct DeviceAuthorizationResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub expires_in_seconds: u64,
    pub interval_seconds: u64,
}

pub enum DevicePollResponse {
    AuthorizationPending,
    SlowDown,
    AccessDenied,
    ExpiredToken,
    ProviderError,
    Authorized {
        token_bundle: OAuthTokenBundle,
        provider_identity: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceAuthorizationError {
    InvalidConfiguration,
    Cancelled,
    AccessDenied,
    Expired,
    Provider,
    Session,
}

pub struct PreparedDeviceAuthorization {
    pub view: OAuthSessionView,
    device_code: Zeroizing<String>,
    polling: DevicePollingState,
    cancellation: OAuthCancellation,
}

impl PreparedDeviceAuthorization {
    pub async fn poll_until_ready<F, Fut>(
        mut self,
        sessions: &OAuthSessionManager,
        mut poll: F,
    ) -> Result<OAuthSessionView, DeviceAuthorizationError>
    where
        F: FnMut(&str) -> Fut,
        Fut: Future<Output = DevicePollResponse>,
    {
        loop {
            let interval = u64::try_from(self.polling.interval_seconds()).unwrap_or(u64::MAX);
            tokio::select! {
                _ = self.cancellation.cancelled() => {
                    return Err(DeviceAuthorizationError::Cancelled);
                }
                _ = tokio::time::sleep(StdDuration::from_secs(interval)) => {}
            }

            let response = tokio::select! {
                _ = self.cancellation.cancelled() => {
                    return Err(DeviceAuthorizationError::Cancelled);
                }
                response = poll(&self.device_code) => response,
            };
            let now = Utc::now();
            match response {
                DevicePollResponse::AuthorizationPending => {
                    if matches!(
                        self.polling
                            .record_response(DeviceTokenResponse::AuthorizationPending, now),
                        DevicePollDecision::Expired
                    ) {
                        expire_session(sessions, &self.view.session_id);
                        return Err(DeviceAuthorizationError::Expired);
                    }
                }
                DevicePollResponse::SlowDown => {
                    if matches!(
                        self.polling
                            .record_response(DeviceTokenResponse::SlowDown, now),
                        DevicePollDecision::Expired
                    ) {
                        expire_session(sessions, &self.view.session_id);
                        return Err(DeviceAuthorizationError::Expired);
                    }
                }
                DevicePollResponse::AccessDenied => {
                    let _ = sessions.fail(
                        &self.view.session_id,
                        OAuthSessionPhase::Denied,
                        OAuthErrorCategory::AccessDenied,
                    );
                    return Err(DeviceAuthorizationError::AccessDenied);
                }
                DevicePollResponse::ExpiredToken => {
                    expire_session(sessions, &self.view.session_id);
                    return Err(DeviceAuthorizationError::Expired);
                }
                DevicePollResponse::ProviderError => {
                    let _ = sessions.fail(
                        &self.view.session_id,
                        OAuthSessionPhase::Failed,
                        OAuthErrorCategory::Provider,
                    );
                    return Err(DeviceAuthorizationError::Provider);
                }
                DevicePollResponse::Authorized {
                    token_bundle,
                    provider_identity,
                } => {
                    if matches!(
                        self.polling
                            .record_response(DeviceTokenResponse::Authorized, now),
                        DevicePollDecision::Expired
                    ) {
                        expire_session(sessions, &self.view.session_id);
                        return Err(DeviceAuthorizationError::Expired);
                    }
                    let stored_device_code = match sessions.begin_exchange(&self.view.session_id) {
                        Ok(ExchangeSecret::DeviceCode(device_code)) => device_code,
                        Ok(ExchangeSecret::PkceVerifier(_)) | Err(_) => {
                            return Err(DeviceAuthorizationError::Session)
                        }
                    };
                    if stored_device_code.as_bytes() != self.device_code.as_bytes() {
                        let _ = sessions.fail(
                            &self.view.session_id,
                            OAuthSessionPhase::Failed,
                            OAuthErrorCategory::Provider,
                        );
                        return Err(DeviceAuthorizationError::Session);
                    }
                    return sessions
                        .complete_exchange(&self.view.session_id, token_bundle, provider_identity)
                        .map_err(|_| DeviceAuthorizationError::Session);
                }
            }
        }
    }
}

pub fn prepare_device_authorization(
    sessions: &OAuthSessionManager,
    provider: ProviderId,
    monitor_type: MonitorType,
    mut response: DeviceAuthorizationResponse,
) -> Result<PreparedDeviceAuthorization, DeviceAuthorizationError> {
    validate_device_response(&response)?;
    let lifetime_seconds = response.expires_in_seconds.clamp(30, 15 * 60);
    let polling = DevicePollingState::new(Utc::now(), lifetime_seconds, response.interval_seconds);
    let device_code = Zeroizing::new(response.device_code.clone());
    response.device_code.zeroize();
    let start = sessions
        .start_device(
            provider,
            monitor_type,
            Duration::seconds(i64::try_from(lifetime_seconds).unwrap_or(15 * 60)),
            device_code.as_str().to_string(),
            DeviceAuthorizationPresentation {
                verification_uri: response.verification_uri,
                verification_uri_complete: response.verification_uri_complete,
                user_code: response.user_code,
                poll_interval_seconds: u64::try_from(polling.interval_seconds()).unwrap_or(1),
            },
        )
        .map_err(|_| DeviceAuthorizationError::Session)?;
    Ok(PreparedDeviceAuthorization {
        view: start.view,
        device_code,
        polling,
        cancellation: start.cancellation,
    })
}

fn validate_device_response(
    response: &DeviceAuthorizationResponse,
) -> Result<(), DeviceAuthorizationError> {
    let verification_uri = Url::parse(&response.verification_uri)
        .map_err(|_| DeviceAuthorizationError::InvalidConfiguration)?;
    let complete_is_valid = response
        .verification_uri_complete
        .as_deref()
        .map(|value| {
            Url::parse(value)
                .map(|url| url.scheme() == "https" && url.host_str().is_some())
                .unwrap_or(false)
        })
        .unwrap_or(true);
    if verification_uri.scheme() != "https"
        || verification_uri.host_str().is_none()
        || !complete_is_valid
        || response.device_code.trim().is_empty()
        || response.device_code.len() > 8 * 1024
        || response.user_code.trim().is_empty()
        || response.user_code.len() > 128
        || response.verification_uri.len() > 2 * 1024
        || response
            .verification_uri_complete
            .as_ref()
            .map(|value| value.len() > 2 * 1024)
            .unwrap_or(false)
        || response.expires_in_seconds == 0
    {
        return Err(DeviceAuthorizationError::InvalidConfiguration);
    }
    Ok(())
}

fn expire_session(sessions: &OAuthSessionManager, session_id: &str) {
    let _ = sessions.fail(
        session_id,
        OAuthSessionPhase::Expired,
        OAuthErrorCategory::Expired,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_pending_slow_down_denial_and_expiry() {
        let now = DateTime::parse_from_rfc3339("2026-08-05T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut polling = DevicePollingState::new(now, 60, 5);
        assert!(!polling.can_poll(now + Duration::seconds(4)));
        assert!(polling.can_poll(now + Duration::seconds(5)));

        assert_eq!(
            polling.record_response(
                DeviceTokenResponse::AuthorizationPending,
                now + Duration::seconds(5)
            ),
            DevicePollDecision::WaitUntil(now + Duration::seconds(10))
        );
        assert_eq!(
            polling.record_response(DeviceTokenResponse::SlowDown, now + Duration::seconds(10)),
            DevicePollDecision::WaitUntil(now + Duration::seconds(20))
        );
        assert_eq!(polling.interval_seconds(), 10);
        assert_eq!(
            polling.record_response(
                DeviceTokenResponse::AccessDenied,
                now + Duration::seconds(20)
            ),
            DevicePollDecision::AccessDenied
        );
        assert_eq!(
            polling.record_response(DeviceTokenResponse::Authorized, now + Duration::seconds(60)),
            DevicePollDecision::Expired
        );
    }

    #[test]
    fn clamps_zero_poll_intervals() {
        let now = Utc::now();
        let polling = DevicePollingState::new(now, 60, 0);
        assert_eq!(polling.interval_seconds(), 1);
        assert_eq!(polling.next_poll_at(), now + Duration::seconds(1));
    }

    fn mock_device_response() -> DeviceAuthorizationResponse {
        DeviceAuthorizationResponse {
            device_code: "native-device-secret".into(),
            user_code: "ABCD-EFGH".into(),
            verification_uri: "https://provider.example.test/activate".into(),
            verification_uri_complete: Some(
                "https://provider.example.test/activate?user_code=ABCD-EFGH".into(),
            ),
            expires_in_seconds: 300,
            interval_seconds: 1,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn polls_pending_and_slow_down_before_completing_in_native_state() {
        let sessions = OAuthSessionManager::default();
        let prepared = prepare_device_authorization(
            &sessions,
            ProviderId::Moonshot,
            MonitorType::Coding,
            mock_device_response(),
        )
        .unwrap();
        let session_id = prepared.view.session_id.clone();
        let serialized = serde_json::to_string(&prepared.view).unwrap();
        assert!(!serialized.contains("native-device-secret"));

        let mut calls = 0;
        let ready = prepared
            .poll_until_ready(&sessions, |device_code| {
                assert_eq!(device_code, "native-device-secret");
                calls += 1;
                std::future::ready(match calls {
                    1 => DevicePollResponse::AuthorizationPending,
                    2 => DevicePollResponse::SlowDown,
                    _ => DevicePollResponse::Authorized {
                        token_bundle: OAuthTokenBundle::new(
                            "access-secret".into(),
                            Some("refresh-secret".into()),
                            Some("Bearer".into()),
                            None,
                        ),
                        provider_identity: Some("safe-device-identity".into()),
                    },
                })
            })
            .await
            .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(ready.phase, OAuthSessionPhase::Ready);
        assert_eq!(
            ready.provider_identity.as_deref(),
            Some("safe-device-identity")
        );

        sessions
            .finalize_ready(&session_id, |context| {
                assert_eq!(context.token_bundle.access_token, "access-secret");
                Ok(())
            })
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn cancellation_stops_device_polling_before_provider_request() {
        let sessions = OAuthSessionManager::default();
        let prepared = prepare_device_authorization(
            &sessions,
            ProviderId::Moonshot,
            MonitorType::Coding,
            mock_device_response(),
        )
        .unwrap();
        sessions.cancel(&prepared.view.session_id).unwrap();
        let mut called = false;
        let result = prepared
            .poll_until_ready(&sessions, |_| {
                called = true;
                std::future::ready(DevicePollResponse::AuthorizationPending)
            })
            .await;
        assert!(matches!(result, Err(DeviceAuthorizationError::Cancelled)));
        assert!(!called);
    }

    #[test]
    fn rejects_insecure_device_verification_urls() {
        let sessions = OAuthSessionManager::default();
        let mut response = mock_device_response();
        response.verification_uri = "http://provider.example.test/activate".into();
        assert!(matches!(
            prepare_device_authorization(
                &sessions,
                ProviderId::Moonshot,
                MonitorType::Coding,
                response,
            ),
            Err(DeviceAuthorizationError::InvalidConfiguration)
        ));
    }
}
