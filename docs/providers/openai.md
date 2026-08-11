# OpenAI

## Coding Plan — Codex

- Capability: `openai.codex.usage`
- Scope: `openai.codex.oauth`
- Sources:
  - `GET https://chatgpt.com/backend-api/wham/usage`
  - Best-effort reset credits: `GET https://chatgpt.com/backend-api/wham/rate-limit-reset-credits`
- Classification: Provider internal, read-only.
- Credentials: explicitly selected Codex CLI or CLIProxyAPI Codex OAuth file.

The adapter reads primary/secondary windows exactly as returned. A missing readable window is an invalid response, not zero usage. Reset-credit retrieval cannot fail the main usage refresh and never redeems or modifies a credit.

## API billing

- Capability: `openai.organization.costs`
- Scope: `openai.admin_api_key`
- Source: `GET https://api.openai.com/v1/organization/costs`
- Classification: official organization API.

The result represents cycle spend, not a prepaid balance. Cost buckets are aggregated only when their currency is consistent. Project/service-account keys must not be presented as organization Admin keys.
