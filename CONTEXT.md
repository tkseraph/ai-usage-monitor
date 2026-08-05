# AI Usage Monitor

This context describes the provider subscriptions and billing scopes whose current usage or balance the desktop application observes.

## Language

**Coding Plan（编码订阅）**:
A subscription entitlement that grants a code assistant, CLI, or coding agent usage allowance measured in provider-defined time windows. It is distinct from usage-based API billing and excludes general chat memberships that expose no coding allowance.
_Avoid_: 普通会员、API 套餐、API 余额

**API Billing Account（API 计费账户）**:
A provider billing scope whose API calls consume prepaid balance or incur usage-based charges. It is monitored independently from a Coding Plan even when both belong to the same login identity.
_Avoid_: Coding Plan、编码订阅

**Provider（服务提供商）**:
The company or service platform that owns account identity, authentication, subscriptions, or API billing. Products are grouped under their Provider, such as Codex under OpenAI and Gemini under Google.
_Avoid_: 将 ChatGPT、Codex 或 Gemini 等产品名当作厂商层级

**Product（产品）**:
A Provider offering whose name appears as a Monitor label, such as Codex, Qwen Code, GLM Coding Plan, or Gemini API. Products do not form the top-level account grouping.
_Avoid_: 厂商、Provider

**Provider Account（厂商账号）**:
A user-named logical identity belonging to one provider. It may own separate Coding Plan and API Billing Account Monitors, and those Monitors may reuse one compatible Authorization Connection or use separate Connections.
_Avoid_: API Key、认证文件、监控卡片

**Monitor（监控项）**:
The independently refreshable unit shown as one card on exactly one monitoring page. It represents either one Coding Plan entitlement or one API billing scope, not an individual credential.
_Avoid_: 凭证、Token、API Key

**Credential（凭证）**:
Secret material or a local authenticated session used by an Authorization Connection for read-only retrieval. A Credential is not itself an account, Monitor, or Connection, and stored plaintext is never exposed to the webview.
_Avoid_: 账号、监控项、授权连接、余额卡片

**Authorization Connection（授权连接）**:
A reusable Provider authorization or approved credential source with its own status, refresh, reauthorization, and deletion lifecycle. One compatible Connection may serve one or more Monitors. Deleting a Monitor never automatically deletes its Connection, and removing a CLI-backed Connection never modifies the source CLI credential.
_Avoid_: 监控项、厂商账号、每个 Monitor 复制一份 Refresh Token

**OAuth Authorization Session（OAuth 授权会话）**:
Short-lived in-memory state for an authorization-code/PKCE or device authorization attempt, including cancellation and expiry. It is not a Provider Account, Monitor, Authorization Connection, or persisted credential, and authorization codes, PKCE verifiers, device codes, and tokens never enter the webview.
_Avoid_: 登录账号、持久授权连接、Token 记录

**App-owned OAuth（应用管理的 OAuth）**:
OAuth in which this application uses a Provider registration or public native/device client explicitly permitted for this application, completes exchange and rotation in the native backend, and stores the token bundle in operating-system secure storage.
_Avoid_: 借用官方 CLI Client ID、在 WebView 中交换 Token、冒充官方客户端

**Delegated CLI OAuth（委托官方 CLI OAuth）**:
OAuth completed by an official Provider CLI. For reviewed browser/device commands, the application may start only a fixed built-in executable/argument sequence, open only an allowlisted Provider HTTPS authorization URL from transient CLI output, and display safe phase/user-code presentation without exposing raw output or the authorization URL to the webview. The official CLI owns its OAuth identity, callback/exchange, token lifecycle, and generated credential file. After completion the application performs metadata-only detection, requires the user to explicitly select the generated CLI credential, and then references it read-only without modifying the source. Interactive-only CLI flows stay in the user's terminal and are followed by an explicit rescan.
_Avoid_: 自动读取检测到的文件、复制 CLI Token、未经许可复用 CLI OAuth 身份

**Usage Window（额度窗口）**:
A provider-defined allowance measured over a bounded period, with any available used amount, remaining amount, total allowance, and reset time. A Coding Plan may expose zero or more differently named windows, and an unavailable value is unknown rather than zero.
_Avoid_: 固定五小时限额、固定周限额、余额

**Balance（余额）**:
The monetary credit currently available to an API Billing Account, expressed in the provider-reported currency. It is distinct from a percentage-based Usage Window.
_Avoid_: 剩余额度百分比、Coding Plan 用量

**Billing Mode（计费模式）**:
The Provider's actual charging model for an API Billing Account: prepaid, postpaid, free tier, or unknown. A Monitor shows real balance, billing-period spend, or free quota according to this mode and never invents a simulated balance.
_Avoid_: 统一按预付费处理、预算减消费得到的虚拟余额

**Snapshot（监测快照）**:
A time-stamped observation of a Monitor's balance, aggregate usage, quota windows, and retrieval status. Snapshots form local history but do not represent or contain an individual API request, prompt, or model response.
_Avoid_: API 调用日志、请求记录、Prompt 历史

**Alert Rule（提醒规则）**:
A condition attached to a Monitor that notifies the user when remaining usage, monetary balance, or retrieval health crosses a configured boundary. Repeated snapshots in the same abnormal state do not create repeated notifications.
_Avoid_: 每次刷新通知、服务端告警

**Stale Data（过期数据）**:
The last successful Snapshot retained after a newer retrieval fails or becomes too old. It remains visible with its successful timestamp and failure state and must never be presented as current or replaced with zero.
_Avoid_: 当前数据、零余额、获取不到数据

**Reset Time（重置时间）**:
The provider-reported instant or estimate when a Usage Window renews. It is shown in the user's local timezone with relative time while preserving the source timezone and whether the value is exact or estimated.
_Avoid_: 数据刷新时间、无标记的推算时间

**Archived Monitor（已归档监控项）**:
A Monitor removed from active pages and all refresh schedules while its configuration and historical Snapshots remain recoverable. It is distinct from permanent Monitor deletion, which removes the Monitor's application-owned data but preserves its independent Authorization Connection. Connection removal is a separate explicit action and never modifies source CLI credentials.
_Avoid_: 关闭定时刷新、永久删除、断开授权连接
