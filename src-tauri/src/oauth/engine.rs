use std::{net::SocketAddr, time::Duration as StdDuration};

use chrono::Duration;
use url::Url;
use zeroize::Zeroizing;

use crate::models::{MonitorType, ProviderId};

use super::{
    loopback::{LoopbackCallbackListener, LoopbackError},
    session::{
        ExchangeSecret, OAuthCancellation, OAuthErrorCategory, OAuthSessionManager,
        OAuthSessionPhase, OAuthSessionView,
    },
};

const RESERVED_AUTHORIZATION_PARAMETERS: &[&str] = &[
    "client_id",
    "redirect_uri",
    "response_type",
    "state",
    "code_challenge",
    "code_challenge_method",
    "client_secret",
];

#[derive(Debug, Clone, Copy)]
pub struct AuthorizationCodeConfig {
    pub authorization_endpoint: &'static str,
    pub client_id: &'static str,
    pub scopes: &'static [&'static str],
    pub callback_path: &'static str,
    pub extra_parameters: &'static [(&'static str, &'static str)],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAuthorizationError {
    InvalidConfiguration,
    ListenerUnavailable,
    Cancelled,
    TimedOut,
    AccessDenied,
    Provider,
    Session,
}

pub struct PreparedBrowserAuthorization {
    pub view: OAuthSessionView,
    authorization_url: Url,
    redirect_uri: String,
    expected_state: String,
    listener: LoopbackCallbackListener,
    cancellation: OAuthCancellation,
}

pub struct AuthorizationCodeExchange {
    pub session_id: String,
    pub authorization_code: Zeroizing<String>,
    pub pkce_verifier: Zeroizing<String>,
    pub redirect_uri: String,
}

impl PreparedBrowserAuthorization {
    pub fn authorization_url(&self) -> &Url {
        &self.authorization_url
    }

    pub fn callback_address(&self) -> Result<SocketAddr, BrowserAuthorizationError> {
        self.listener
            .local_addr()
            .map_err(|_| BrowserAuthorizationError::ListenerUnavailable)
    }

    pub async fn receive_callback(
        self,
        sessions: &OAuthSessionManager,
        wait: StdDuration,
    ) -> Result<AuthorizationCodeExchange, BrowserAuthorizationError> {
        let session_id = self.view.session_id.clone();
        let callback = tokio::select! {
            _ = self.cancellation.cancelled() => {
                return Err(BrowserAuthorizationError::Cancelled);
            }
            result = self.listener.wait_for_callback(&self.expected_state, wait) => result,
        };
        let callback = match callback {
            Ok(callback) => callback,
            Err(error) => {
                let (phase, category, mapped) = match error {
                    LoopbackError::Timeout => (
                        OAuthSessionPhase::Expired,
                        OAuthErrorCategory::Expired,
                        BrowserAuthorizationError::TimedOut,
                    ),
                    LoopbackError::ProviderDenied => (
                        OAuthSessionPhase::Denied,
                        OAuthErrorCategory::AccessDenied,
                        BrowserAuthorizationError::AccessDenied,
                    ),
                    LoopbackError::ProviderError => (
                        OAuthSessionPhase::Failed,
                        OAuthErrorCategory::Provider,
                        BrowserAuthorizationError::Provider,
                    ),
                    LoopbackError::InvalidCallbackPath | LoopbackError::ListenerUnavailable => (
                        OAuthSessionPhase::Failed,
                        OAuthErrorCategory::InvalidCallback,
                        BrowserAuthorizationError::ListenerUnavailable,
                    ),
                };
                let _ = sessions.fail(&session_id, phase, category);
                return Err(mapped);
            }
        };

        let verifier = match sessions.begin_exchange(&session_id) {
            Ok(ExchangeSecret::PkceVerifier(verifier)) => verifier,
            Ok(ExchangeSecret::DeviceCode(_)) | Err(_) => {
                return Err(BrowserAuthorizationError::Session)
            }
        };
        Ok(AuthorizationCodeExchange {
            session_id,
            authorization_code: callback.code,
            pkce_verifier: verifier,
            redirect_uri: self.redirect_uri,
        })
    }
}

pub async fn prepare_browser_authorization(
    sessions: &OAuthSessionManager,
    provider: ProviderId,
    monitor_type: MonitorType,
    config: AuthorizationCodeConfig,
    lifetime: Duration,
) -> Result<PreparedBrowserAuthorization, BrowserAuthorizationError> {
    validate_config(config)?;

    // Binding occurs before the authorization URL is constructed or opened. The bound listener
    // is retained, avoiding a port pre-check race and never exposing 0.0.0.0.
    let listener = LoopbackCallbackListener::bind(config.callback_path)
        .await
        .map_err(|_| BrowserAuthorizationError::ListenerUnavailable)?;
    let redirect_uri = listener
        .redirect_uri()
        .map_err(|_| BrowserAuthorizationError::ListenerUnavailable)?;
    let start = sessions
        .start_browser(provider, monitor_type, lifetime)
        .map_err(|_| BrowserAuthorizationError::Session)?;
    let mut authorization_url = Url::parse(config.authorization_endpoint)
        .map_err(|_| BrowserAuthorizationError::InvalidConfiguration)?;
    {
        let mut query = authorization_url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", config.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("state", &start.state)
            .append_pair("code_challenge", &start.challenge)
            .append_pair("code_challenge_method", "S256");
        if !config.scopes.is_empty() {
            query.append_pair("scope", &config.scopes.join(" "));
        }
        for &(key, value) in config.extra_parameters {
            query.append_pair(key, value);
        }
    }

    Ok(PreparedBrowserAuthorization {
        view: start.view,
        authorization_url,
        redirect_uri,
        expected_state: start.state,
        listener,
        cancellation: start.cancellation,
    })
}

fn validate_config(config: AuthorizationCodeConfig) -> Result<(), BrowserAuthorizationError> {
    let endpoint = Url::parse(config.authorization_endpoint)
        .map_err(|_| BrowserAuthorizationError::InvalidConfiguration)?;
    if endpoint.scheme() != "https"
        || endpoint.host_str().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.fragment().is_some()
        || endpoint.query().is_some()
        || config.client_id.trim().is_empty()
        || config.callback_path.trim().is_empty()
        || config.scopes.iter().any(|scope| scope.trim().is_empty())
        || config.extra_parameters.iter().any(|(key, _)| {
            key.trim().is_empty()
                || RESERVED_AUTHORIZATION_PARAMETERS
                    .iter()
                    .any(|reserved| key.eq_ignore_ascii_case(reserved))
        })
    {
        return Err(BrowserAuthorizationError::InvalidConfiguration);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::{io::AsyncWriteExt, net::TcpStream};

    use super::*;

    const MOCK_CONFIG: AuthorizationCodeConfig = AuthorizationCodeConfig {
        authorization_endpoint: "https://provider.example.test/oauth/authorize",
        client_id: "registered-public-native-client",
        scopes: &["usage.read", "identity.read"],
        callback_path: "/oauth/callback",
        extra_parameters: &[("prompt", "consent")],
    };

    #[tokio::test]
    async fn prepares_pkce_after_binding_loopback_and_keeps_verifier_native() {
        let sessions = OAuthSessionManager::default();
        let prepared = prepare_browser_authorization(
            &sessions,
            ProviderId::Openai,
            MonitorType::Coding,
            MOCK_CONFIG,
            Duration::minutes(5),
        )
        .await
        .unwrap();
        let address = prepared.callback_address().unwrap();
        assert_eq!(
            address.ip(),
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
        );

        let url = prepared.authorization_url().clone();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            query.get("redirect_uri").map(String::as_str),
            Some(prepared.redirect_uri.as_str())
        );
        assert!(!query.contains_key("client_secret"));
        assert!(!url.as_str().contains("verifier"));
        assert_eq!(query.get("state"), Some(&prepared.expected_state));

        let state = prepared.expected_state.clone();
        let callback = tokio::spawn(async move {
            prepared
                .receive_callback(&sessions, StdDuration::from_secs(2))
                .await
        });
        let mut client = TcpStream::connect(address).await.unwrap();
        let request = format!(
            "GET /oauth/callback?code=native-code&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        );
        client.write_all(request.as_bytes()).await.unwrap();
        client.shutdown().await.unwrap();

        let exchange = callback.await.unwrap().unwrap();
        assert_eq!(exchange.authorization_code.as_str(), "native-code");
        assert!(!exchange.pkce_verifier.is_empty());
        assert_eq!(exchange.session_id.len(), 43);
        assert!(exchange.redirect_uri.starts_with("http://127.0.0.1:"));
    }

    #[tokio::test]
    async fn cancellation_closes_the_pending_callback_flow() {
        let sessions = OAuthSessionManager::default();
        let prepared = prepare_browser_authorization(
            &sessions,
            ProviderId::Anthropic,
            MonitorType::Coding,
            MOCK_CONFIG,
            Duration::minutes(5),
        )
        .await
        .unwrap();
        let session_id = prepared.view.session_id.clone();
        let callback_sessions = sessions.clone();
        let callback = tokio::spawn(async move {
            prepared
                .receive_callback(&callback_sessions, StdDuration::from_secs(5))
                .await
        });
        sessions.cancel(&session_id).unwrap();
        assert!(matches!(
            callback.await.unwrap(),
            Err(BrowserAuthorizationError::Cancelled)
        ));
    }

    #[tokio::test]
    async fn rejects_client_secrets_and_non_https_authorization_endpoints() {
        let sessions = OAuthSessionManager::default();
        let with_secret = AuthorizationCodeConfig {
            extra_parameters: &[("client_secret", "must-not-be-embedded")],
            ..MOCK_CONFIG
        };
        assert!(matches!(
            prepare_browser_authorization(
                &sessions,
                ProviderId::Google,
                MonitorType::Coding,
                with_secret,
                Duration::minutes(5),
            )
            .await,
            Err(BrowserAuthorizationError::InvalidConfiguration)
        ));
        let insecure = AuthorizationCodeConfig {
            authorization_endpoint: "http://provider.example.test/oauth/authorize",
            ..MOCK_CONFIG
        };
        assert!(matches!(
            prepare_browser_authorization(
                &sessions,
                ProviderId::Google,
                MonitorType::Coding,
                insecure,
                Duration::minutes(5),
            )
            .await,
            Err(BrowserAuthorizationError::InvalidConfiguration)
        ));
    }
}
