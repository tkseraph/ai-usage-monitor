# Provider capability acceptance matrix

| Provider | Capability | Domain | Status | Authorization scope | Data source | Stability | Required acceptance evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| OpenAI | `openai.codex.usage` | Coding Plan | Verified | `openai.codex.oauth` | ChatGPT Codex usage and reset-credit endpoints; app-server remains test-only | Internal, read-only | Sanitized parser fixtures; explicit credential selection; unknown windows rejected; reset-credit failures remain best-effort; app-server cannot be enabled until a successful account-matched probe |
| OpenAI | `openai.organization.costs` | API billing | Verified | `openai.admin_api_key` | Organization costs API | Official | Admin-key permission failure mapping; bucket aggregation fixture; mixed currencies rejected |
| Alibaba | `alibaba.coding_plan.usage` | Coding Plan | Experimental | `alibaba.coding_plan.console_session` | Fixed-host OneConsole quota RPC with manual Console Cookie | Experimental/non-public | Sanitized parser/request fixtures; Keychain storage; no browser scanning or Qwen OAuth reuse; 1 MiB response cap; sanitized live regional acceptance still required for Verified |
| Alibaba | `alibaba.bss.account_balance` | API billing | Verified | `alibaba.bss.access_key` | BSS `QueryAccountBalance` RPC | Official | HMAC signature tests; China/international endpoint coverage; read-only BSS permission; DashScope keys rejected |
| Zhipu | `zhipu.glm.coding_usage` | Coding Plan | Verified | `zhipu.glm.api_key` | GLM Coding Plan quota endpoint | Internal, read-only | Global/China route fixtures; real window/reset parsing; invalid payload remains unknown |
| Zhipu | `zhipu.api.balance` | API billing | Disabled | `zhipu.glm.api_key` | No stable verified balance contract | Unverified | Sanitized live fixture and meaningful read-only balance semantics required |
| Moonshot | `moonshot.kimi.coding_usage` | Coding Plan | Verified | `moonshot.kimi.access_token` | Kimi Coding usage endpoint | Official product API | Multiple window-shape fixtures; reset fidelity; access token never logged |
| Moonshot | `moonshot.api.balance` | API billing | Verified | `moonshot.api_key` | Moonshot account balance endpoint | Official | Numeric balance fixture; missing balance remains unknown; original currency preserved |
| DeepSeek | `deepseek.api.balance` | API billing | Verified | `deepseek.api_key` | DeepSeek user balance endpoint | Official | Total balance plus optional paid/granted components; missing components remain unknown; no currency conversion |
| Google | `google.gemini.code_assist` | Coding Plan | Verified | `google.gemini.oauth` | Gemini Code Assist internal quota APIs | Internal, read-only | Unexpired access token only; no refresh token; no copied CLI OAuth client identity; quota buckets remain model-specific |
| Google | `google.gemini.api_quota` | API billing | Disabled | `google.gemini.api_key` | API key cannot read current Cloud quota consumption | Unavailable | Separate verified Google Cloud authorization and project contract required |
| Anthropic | `anthropic.claude.usage` | Coding Plan | Verified | `anthropic.claude.oauth` | Claude usage endpoint | Internal, read-only | Usage-window fixtures; invalid reset timestamps omitted; plaintext token never reaches WebView |
| Anthropic | `anthropic.organization.costs` | API billing | Verified | `anthropic.admin_api_key` | Organization cost report API | Official | Admin-key permission mapping; cost aggregation fixture; mixed currencies rejected |

## Status meanings

- **Verified**: enabled in the Capability Manifest and covered by parser/contract tests.
- **Disabled**: visible as unsupported but cannot create a Monitor in this build.
- **Official**: documented Provider API intended for the represented account/billing operation.
- **Internal, read-only**: non-public product endpoint used only for retrieving existing usage; it may change and must be labeled in the UI.
