mod alibaba_billing;
mod anthropic_billing;
mod claude;
mod codex;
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
    models::{AdapterSnapshot, Monitor, MonitorStatus},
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
    fn supports(&self, monitor: &Monitor) -> bool;
    async fn fetch(
        &self,
        monitor: &Monitor,
        credential: &ResolvedCredential,
    ) -> Result<AdapterSnapshot, AdapterError>;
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
    ) -> Result<AdapterSnapshot, AdapterError> {
        let adapter = self.adapters.iter().find(|adapter| adapter.supports(monitor))
            .ok_or_else(|| AdapterError::unsupported(
                "This provider/product does not expose a verified read-only usage source in this build"
            ))?;
        adapter.fetch(monitor, credential).await
    }
}
