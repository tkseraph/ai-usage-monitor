# Google / Gemini

## Coding Plan — Gemini Code Assist

- Capability: `google.gemini.code_assist`
- Scope: `google.gemini.oauth`
- Sources:
  - `POST https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist`
  - `POST https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota`
- Classification: Provider internal, read-only quota APIs.

The adapter uses only an unexpired access token from a user-selected Gemini CLI credential. It never uses the refresh token, extracts the Gemini CLI OAuth client ID/secret, or impersonates Gemini CLI. Model buckets remain separate and unavailable values remain absent.

## API billing/quota

- Capability: `google.gemini.api_quota`
- Status: Disabled.

A Gemini API key can invoke models but cannot read current Google Cloud quota consumption. A separately verified Google Cloud OAuth/project authorization contract is required before this capability can be enabled.
