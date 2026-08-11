# Anthropic / Claude

## Coding Plan — Claude Code

- Capability: `anthropic.claude.usage`
- Scope: `anthropic.claude.oauth`
- Source: `GET https://api.anthropic.com/api/oauth/usage`
- Classification: Provider internal, read-only.

Usage windows are preserved as returned. Invalid reset timestamps are omitted while the corresponding usage window remains available. Stored OAuth tokens never enter the WebView.

## API billing

- Capability: `anthropic.organization.costs`
- Scope: `anthropic.admin_api_key`
- Source: `GET https://api.anthropic.com/v1/organizations/cost_report`
- Classification: official organization API.

The adapter aggregates organization cost buckets only when currencies are consistent. The value is cycle spend, not a prepaid balance.
