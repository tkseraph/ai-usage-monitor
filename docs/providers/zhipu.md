# Zhipu / GLM

## Coding Plan

- Capability: `zhipu.glm.coding_usage`
- Scope: `zhipu.glm.api_key`
- Sources:
  - Global: `https://api.z.ai/api/monitor/usage/quota/limit`
  - China: `https://open.bigmodel.cn/api/monitor/usage/quota/limit`
- Classification: Provider internal, read-only quota endpoint.

The adapter keeps Provider window types, durations, totals, remaining values, and reset timestamps. It does not fabricate a monthly window from an unrelated limit type.

## API billing

- Capability: `zhipu.api.balance`
- Status: Disabled.

No stable public balance response contract has been verified. Enabling it requires a sanitized live fixture and a meaningful read-only metric; a model call is not acceptable as a probe.
