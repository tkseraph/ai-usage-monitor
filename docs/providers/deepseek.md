# DeepSeek

## API billing

- Capability: `deepseek.api.balance`
- Scope: `deepseek.api_key`
- Source: `GET https://api.deepseek.com/user/balance`
- Classification: official balance API.

The authoritative total comes from `balance_infos[].total_balance`. When supplied for the same currency, the app also preserves:

- `topped_up_balance` as paid balance.
- `granted_balance` as granted balance.

The breakdown is informational and never replaces or recomputes the official total. Missing or malformed components remain unknown and are omitted from the UI. The app does not convert currencies or prefer a different currency solely for display.
