mod alibaba_billing;
pub(crate) mod alibaba_coding_plan_probe;
mod anthropic_billing;
mod claude;
mod codex;
#[cfg(test)]
mod codex_app_server;
mod deepseek;
mod gemini;
mod glm;
mod helpers;
mod kimi;
mod moonshot;
mod openai_billing;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;

use crate::{
    credentials::ResolvedCredential,
    models::{AdapterSnapshot, Monitor, MonitorStatus, SourceAttempt, SourceAttemptStatus},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterErrorKind {
    AuthRequired,
    PermissionDenied,
    RateLimited,
    Unsupported,
    Temporary,
    InvalidData,
}

impl AdapterErrorKind {
    /// Stable, machine-readable category persisted on monitor diagnostics.
    pub fn failure_category(self) -> &'static str {
        match self {
            Self::AuthRequired => "authentication",
            Self::PermissionDenied => "permission",
            Self::RateLimited => "rate_limit",
            Self::Unsupported => "unsupported",
            Self::Temporary => "network",
            Self::InvalidData => "invalid_response",
        }
    }
}

#[derive(Debug)]
pub struct AdapterError {
    pub kind: AdapterErrorKind,
    pub message: String,
    pub retry_after_seconds: Option<u64>,
}

impl AdapterError {
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self {
            kind: AdapterErrorKind::Unsupported,
            message: message.into(),
            retry_after_seconds: None,
        }
    }

    pub fn status(&self, has_snapshot: bool) -> MonitorStatus {
        match self.kind {
            AdapterErrorKind::AuthRequired => MonitorStatus::AuthRequired,
            AdapterErrorKind::RateLimited => MonitorStatus::RateLimited,
            AdapterErrorKind::PermissionDenied
            | AdapterErrorKind::Unsupported
            | AdapterErrorKind::Temporary
            | AdapterErrorKind::InvalidData => {
                if has_snapshot {
                    MonitorStatus::Stale
                } else {
                    MonitorStatus::Error
                }
            }
        }
    }
}

#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    /// Stable diagnostic identifier. It must not contain a URL, path, account,
    /// credential fingerprint, or any other runtime value.
    fn strategy_id(&self) -> &'static str;
    /// Coarse reviewed source class exposed to diagnostics.
    fn strategy_kind(&self) -> &'static str;
    fn supports(&self, monitor: &Monitor) -> bool;
    fn is_available(&self, _monitor: &Monitor, _credential: &ResolvedCredential) -> bool {
        true
    }
    fn should_fallback(&self, _error: &AdapterError) -> bool {
        false
    }
    async fn fetch(
        &self,
        monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError>;
}

#[derive(Debug)]
pub struct AdapterFetchOutcome {
    pub result: Result<AdapterSnapshot, AdapterError>,
    pub attempts: Vec<SourceAttempt>,
}

#[derive(Clone)]
pub struct AdapterRegistry {
    adapters: Arc<Vec<Box<dyn ProviderAdapter>>>,
}

impl AdapterRegistry {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent(format!("AI Usage Monitor/{}", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|_| "Could not initialize the provider HTTP client".to_string())?;
        let adapters: Vec<Box<dyn ProviderAdapter>> = vec![
            Box::new(alibaba_coding_plan_probe::AlibabaCodingPlanAdapter::new()?),
            Box::new(alibaba_billing::AlibabaBalanceAdapter::new(client.clone())),
            Box::new(deepseek::DeepSeekBalanceAdapter::new(client.clone())),
            Box::new(moonshot::MoonshotBalanceAdapter::new(client.clone())),
            Box::new(kimi::KimiCodingAdapter::new(client.clone())),
            Box::new(gemini::GeminiCodeAssistAdapter::new(client.clone())),
            Box::new(glm::GlmCodingAdapter::new(client.clone())),
            Box::new(codex::CodexUsageAdapter::new(client.clone())),
            Box::new(claude::ClaudeUsageAdapter::new(client.clone())),
            Box::new(openai_billing::OpenAICostAdapter::new(client.clone())),
            Box::new(anthropic_billing::AnthropicCostAdapter::new(client)),
        ];
        Ok(Self {
            adapters: Arc::new(adapters),
        })
    }

    pub async fn fetch(
        &self,
        monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> AdapterFetchOutcome {
        let strategies: Vec<&dyn ProviderAdapter> = self
            .adapters
            .iter()
            .map(Box::as_ref)
            .filter(|adapter| adapter.supports(monitor))
            .collect();
        if strategies.is_empty() {
            return AdapterFetchOutcome {
                result: Err(AdapterError::unsupported(
                    "This provider/product does not expose a verified read-only usage source in this build",
                )),
                attempts: Vec::new(),
            };
        }

        let mut attempts = Vec::with_capacity(strategies.len());
        let mut last_error = None;
        for adapter in strategies {
            if !adapter.is_available(monitor, credential) {
                attempts.push(SourceAttempt {
                    strategy_id: adapter.strategy_id().into(),
                    kind: adapter.strategy_kind().into(),
                    status: SourceAttemptStatus::Unavailable,
                    failure_category: None,
                });
                continue;
            }
            match adapter.fetch(monitor, credential).await {
                Ok(snapshot) => {
                    attempts.push(SourceAttempt {
                        strategy_id: adapter.strategy_id().into(),
                        kind: adapter.strategy_kind().into(),
                        status: SourceAttemptStatus::Succeeded,
                        failure_category: None,
                    });
                    return AdapterFetchOutcome {
                        result: Ok(snapshot),
                        attempts,
                    };
                }
                Err(error) => {
                    let fallback = adapter.should_fallback(&error);
                    attempts.push(SourceAttempt {
                        strategy_id: adapter.strategy_id().into(),
                        kind: adapter.strategy_kind().into(),
                        status: SourceAttemptStatus::Failed,
                        failure_category: Some(error.kind.failure_category().into()),
                    });
                    last_error = Some(error);
                    if !fallback {
                        break;
                    }
                }
            }
        }

        AdapterFetchOutcome {
            result: Err(last_error.unwrap_or_else(|| {
                AdapterError::unsupported(
                    "No source strategy is available for this authorization connection",
                )
            })),
            attempts,
        }
    }
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;
    use crate::models::{AlertRule, MonitorType, ProviderId, SourceKind};

    #[derive(Clone, Copy)]
    enum Behavior {
        Unavailable,
        FailAndFallback,
        Success,
    }

    struct TestStrategy {
        id: &'static str,
        kind: &'static str,
        behavior: Behavior,
    }

    #[async_trait]
    impl ProviderAdapter for TestStrategy {
        fn strategy_id(&self) -> &'static str {
            self.id
        }

        fn strategy_kind(&self) -> &'static str {
            self.kind
        }

        fn supports(&self, _monitor: &Monitor) -> bool {
            true
        }

        fn is_available(&self, _monitor: &Monitor, _credential: &ResolvedCredential) -> bool {
            !matches!(self.behavior, Behavior::Unavailable)
        }

        fn should_fallback(&self, _error: &AdapterError) -> bool {
            matches!(self.behavior, Behavior::FailAndFallback)
        }

        async fn fetch(
            &self,
            _monitor: &Monitor,
            credential: &ResolvedCredential,
        ) -> Result<AdapterSnapshot, AdapterError> {
            assert_eq!(credential.kind, "shared_test_scope");
            assert_eq!(credential.secret, "same-connection-secret");
            match self.behavior {
                Behavior::Unavailable => panic!("unavailable strategy must not fetch"),
                Behavior::FailAndFallback => Err(AdapterError {
                    kind: AdapterErrorKind::Temporary,
                    message: "sensitive upstream detail https://secret.invalid/account".into(),
                    retry_after_seconds: None,
                }),
                Behavior::Success => Ok(AdapterSnapshot {
                    provider_identity: None,
                    plan_tier: None,
                    billing_mode: None,
                    currency: None,
                    balance: None,
                    balance_breakdown: None,
                    cycle_spend: None,
                    budget: None,
                    usage_windows: vec![],
                    source_kind: SourceKind::Internal,
                    source_label: "Test source".into(),
                    reset_credit_count: None,
                    reset_credit_expiries: None,
                }),
            }
        }
    }

    fn monitor() -> Monitor {
        Monitor {
            id: "monitor".into(),
            provider: ProviderId::Openai,
            product: "Codex".into(),
            account_name: "Test".into(),
            provider_identity: None,
            monitor_type: MonitorType::Coding,
            capability_id: None,
            plan_tier: None,
            billing_mode: None,
            currency: None,
            balance: None,
            balance_breakdown: None,
            cycle_spend: None,
            budget: None,
            usage_windows: vec![],
            alert_rule: AlertRule::default(),
            status: MonitorStatus::Healthy,
            source_kind: SourceKind::Internal,
            source_label: "Test".into(),
            source_attempts: vec![],
            last_success_at: None,
            last_attempt_at: None,
            next_retry_at: None,
            error_message: None,
            consecutive_failures: 0,
            failure_category: None,
            auto_refresh: true,
            archived: false,
            connection_id: Some("one-connection".into()),
            credential_source: None,
            reset_credit_count: None,
            reset_credit_expiries: None,
        }
    }

    #[tokio::test]
    async fn ordered_strategies_share_one_connection_and_emit_redacted_attempts() {
        let registry = AdapterRegistry {
            adapters: Arc::new(vec![
                Box::new(TestStrategy {
                    id: "test.unavailable",
                    kind: "local_probe",
                    behavior: Behavior::Unavailable,
                }),
                Box::new(TestStrategy {
                    id: "test.fallback",
                    kind: "oauth_api",
                    behavior: Behavior::FailAndFallback,
                }),
                Box::new(TestStrategy {
                    id: "test.success",
                    kind: "official_api",
                    behavior: Behavior::Success,
                }),
            ]),
        };
        let credential = ResolvedCredential {
            kind: "shared_test_scope".into(),
            secret: "same-connection-secret".into(),
        };
        let outcome = registry.fetch(&monitor(), &credential).await;
        assert!(outcome.result.is_ok());
        assert_eq!(outcome.attempts.len(), 3);
        assert_eq!(outcome.attempts[0].status, SourceAttemptStatus::Unavailable);
        assert_eq!(outcome.attempts[1].status, SourceAttemptStatus::Failed);
        assert_eq!(
            outcome.attempts[1].failure_category.as_deref(),
            Some("network")
        );
        assert_eq!(outcome.attempts[2].status, SourceAttemptStatus::Succeeded);
        let serialized = serde_json::to_string(&outcome.attempts).unwrap();
        assert!(!serialized.contains("secret.invalid"));
        assert!(!serialized.contains("same-connection-secret"));
        assert!(!serialized.contains("account"));
    }
}
