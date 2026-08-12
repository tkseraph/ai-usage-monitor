mod delegated;
#[allow(dead_code)]
mod device;
#[allow(dead_code)]
mod engine;
#[allow(dead_code)]
mod loopback;
#[allow(dead_code)]
mod pkce;
#[allow(dead_code)]
mod session;
#[allow(dead_code)]
mod token;

pub use delegated::{
    run_delegated_cli_authorization, DelegatedCliOAuthFlow, DelegatedCliOAuthManager,
    DelegatedCliOAuthSessionView,
};
pub use session::{OAuthSessionManager, OAuthSessionView};
pub use token::OAuthTokenBundle;

use crate::models::{ConnectionMethod, MonitorType, OAuthCapability, ProviderId};

// This registry intentionally remains empty until this application has its own verified
// Provider registration or explicit permission to use a public native/device client.
const APP_MANAGED_CAPABILITIES: &[(ProviderId, MonitorType)] = &[];

pub fn capabilities(provider: ProviderId, monitor_type: MonitorType) -> Vec<OAuthCapability> {
    let mut capabilities = delegated_capabilities(provider, monitor_type);
    if APP_MANAGED_CAPABILITIES.contains(&(provider, monitor_type)) {
        capabilities.push(OAuthCapability {
            provider,
            monitor_type,
            method: ConnectionMethod::OauthApp,
            label: "Browser authorization managed by AI Usage Monitor".into(),
            description:
                "Authorization opens in the system browser and tokens remain in the operating system credential store."
                    .into(),
            cli_name: None,
            cli_installed: None,
            launch_supported: None,
            delegated_flow: None,
        });
    }
    capabilities
}

pub fn supports_app_managed(provider: ProviderId, monitor_type: MonitorType) -> bool {
    APP_MANAGED_CAPABILITIES.contains(&(provider, monitor_type))
}

fn delegated_capabilities(provider: ProviderId, monitor_type: MonitorType) -> Vec<OAuthCapability> {
    let Some(definition) = delegated::definition(provider, monitor_type) else {
        return Vec::new();
    };

    vec![OAuthCapability {
        provider,
        monitor_type,
        method: ConnectionMethod::OauthCli,
        label: definition.label.into(),
        description: definition.description.into(),
        cli_name: Some(definition.cli_name.into()),
        cli_installed: Some(delegated::cli_is_installed(definition)),
        launch_supported: Some(definition.launch_supported),
        delegated_flow: Some(definition.flow),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_is_capability_gated_by_provider_and_monitor_type() {
        assert_eq!(
            capabilities(ProviderId::Openai, MonitorType::Coding).len(),
            1
        );
        assert!(capabilities(ProviderId::Openai, MonitorType::Api).is_empty());
        assert!(capabilities(ProviderId::Deepseek, MonitorType::Coding).is_empty());
        assert!(capabilities(ProviderId::Alibaba, MonitorType::Coding).is_empty());
    }

    #[test]
    fn delegated_flows_never_claim_app_owned_oauth() {
        for provider in [
            ProviderId::Openai,
            ProviderId::Anthropic,
            ProviderId::Google,
            ProviderId::Alibaba,
            ProviderId::Moonshot,
        ] {
            for capability in capabilities(provider, MonitorType::Coding) {
                assert_eq!(capability.method, ConnectionMethod::OauthCli);
            }
        }
    }

    #[test]
    fn app_managed_oauth_stays_disabled_without_verified_registration() {
        for provider in [
            ProviderId::Openai,
            ProviderId::Anthropic,
            ProviderId::Google,
            ProviderId::Alibaba,
            ProviderId::Zhipu,
            ProviderId::Moonshot,
            ProviderId::Deepseek,
        ] {
            for monitor_type in [MonitorType::Coding, MonitorType::Api] {
                assert!(!supports_app_managed(provider, monitor_type));
                assert!(capabilities(provider, monitor_type)
                    .iter()
                    .all(|capability| capability.method != ConnectionMethod::OauthApp));
            }
        }
    }
}
