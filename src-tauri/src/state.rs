use std::{collections::HashSet, sync::Arc};

use tauri::AppHandle;
use tokio::sync::Semaphore;

use crate::{
    adapters::AdapterRegistry,
    credentials::CredentialStore,
    database::Database,
    models::ProviderId,
    oauth::{DelegatedCliOAuthManager, OAuthSessionManager},
};

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub app: AppHandle,
    pub credentials: CredentialStore,
    pub adapters: AdapterRegistry,
    pub oauth_sessions: OAuthSessionManager,
    pub delegated_oauth_sessions: DelegatedCliOAuthManager,
    pub global_gate: Arc<Semaphore>,
    provider_gates: ProviderGates,
    pub refresh_claims: RefreshClaims,
}

#[derive(Clone)]
struct ProviderGates {
    openai: Arc<Semaphore>,
    alibaba: Arc<Semaphore>,
    zhipu: Arc<Semaphore>,
    moonshot: Arc<Semaphore>,
    deepseek: Arc<Semaphore>,
    google: Arc<Semaphore>,
    anthropic: Arc<Semaphore>,
}

impl AppState {
    pub fn new(db: Database, adapters: AdapterRegistry, app: AppHandle) -> Self {
        Self {
            db,
            app,
            credentials: CredentialStore,
            adapters,
            oauth_sessions: OAuthSessionManager::default(),
            delegated_oauth_sessions: DelegatedCliOAuthManager::default(),
            global_gate: Arc::new(Semaphore::new(3)),
            provider_gates: ProviderGates {
                openai: Arc::new(Semaphore::new(1)),
                alibaba: Arc::new(Semaphore::new(1)),
                zhipu: Arc::new(Semaphore::new(1)),
                moonshot: Arc::new(Semaphore::new(1)),
                deepseek: Arc::new(Semaphore::new(1)),
                google: Arc::new(Semaphore::new(1)),
                anthropic: Arc::new(Semaphore::new(1)),
            },
            refresh_claims: RefreshClaims::default(),
        }
    }

    pub fn provider_gate(&self, provider: ProviderId) -> Arc<Semaphore> {
        match provider {
            ProviderId::Openai => self.provider_gates.openai.clone(),
            ProviderId::Alibaba => self.provider_gates.alibaba.clone(),
            ProviderId::Zhipu => self.provider_gates.zhipu.clone(),
            ProviderId::Moonshot => self.provider_gates.moonshot.clone(),
            ProviderId::Deepseek => self.provider_gates.deepseek.clone(),
            ProviderId::Google => self.provider_gates.google.clone(),
            ProviderId::Anthropic => self.provider_gates.anthropic.clone(),
        }
    }
}

/// Cancellation-safe per-Monitor claim; no async work or secrets in Drop.
#[derive(Clone, Default)]
pub struct RefreshClaims(Arc<std::sync::Mutex<HashSet<String>>>);

impl RefreshClaims {
    pub fn claim(&self, id: &str) -> Result<RefreshClaim, String> {
        let mut ids = self
            .0
            .lock()
            .map_err(|_| "Refresh claims unavailable".to_string())?;
        if !ids.insert(id.to_owned()) {
            return Err("already_in_flight".into());
        }
        Ok(RefreshClaim {
            claims: self.clone(),
            id: id.to_owned(),
        })
    }
}

pub struct RefreshClaim {
    claims: RefreshClaims,
    id: String,
}
impl Drop for RefreshClaim {
    fn drop(&mut self) {
        if let Ok(mut ids) = self.claims.0.lock() {
            ids.remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dropped_claim_allows_retry_and_duplicate_claim_is_rejected() {
        let claims = RefreshClaims::default();
        let claim = claims.claim("monitor").unwrap();
        assert!(claims.claim("monitor").is_err());
        drop(claim);
        assert!(claims.claim("monitor").is_ok());
    }
}
