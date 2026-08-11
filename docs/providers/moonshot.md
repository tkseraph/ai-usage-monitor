# Moonshot / Kimi

## Coding Plan — Kimi Coding

- Capability: `moonshot.kimi.coding_usage`
- Scope: `moonshot.kimi.access_token`
- Source: `GET https://api.kimi.com/coding/v1/usages`
- Classification: official product usage API.

The parser accepts the Provider's actual limit collection and keeps each independently reported window. Missing totals or resets remain absent.

## API billing — Moonshot API

- Capability: `moonshot.api.balance`
- Scope: `moonshot.api_key`
- Source: `GET https://api.moonshot.cn/v1/users/me/balance`
- Classification: official balance API.

The adapter parses only numeric balances, preserves the returned currency, and never converts an unavailable balance to zero.
