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

A test-only fixed-argument `codex app-server` probe is documented in [Codex app-server technical probe](../experiments/codex-app-server.md). It is not registered as a production strategy because the isolated local CLI did not complete initialization and successful credential-write semantics remain unverified.

The shared ordered-strategy pipeline records only redacted source IDs, kinds, statuses, and failure categories; see [Ordered source strategies and redacted attempts](../experiments/ordered-source-strategies.md). It never falls back to another Authorization Connection.

## API billing

- Capability: `openai.organization.costs`
- Scope: `openai.admin_api_key`
- Source: `GET https://api.openai.com/v1/organization/costs`
- Classification: official organization API.

The result represents cycle spend, not a prepaid balance. Cost buckets are aggregated only when their currency is consistent. Project/service-account keys must not be presented as organization Admin keys.
