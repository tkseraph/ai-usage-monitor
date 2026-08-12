# AI Usage Monitor

[简体中文](#简体中文) · [English](#english)

## 简体中文

AI Usage Monitor 是一款面向 macOS 和 Windows 的本地优先桌面应用，用于分别监控 AI 编码订阅的用量以及 API 账户的余额与消费。项目基于 Tauri 2、React、TypeScript、Rust 和 SQLite 构建。

### 产品边界

- 汇总监控 Coding Plan 的用量窗口，以及 API 账户的余额和消费。
- 数据保存在本地，不提供应用云账号、服务端同步或跨设备同步。
- 不采集 Prompt、模型回复或单次 API 请求载荷。
- 永远不会要求用户输入厂商账号密码。
- 手动输入的凭证保存在 macOS 钥匙串或 Windows 凭据管理器中。
- 用户明确选择的 CLI 凭证文件只会作为只读引用，不会被应用修改或删除。
- 厂商未提供或暂时无法获取的数据保持为“未知”，不会被转换成零。
- 浏览器模式会明确标记为 Demo，不会执行真实 OAuth 或向厂商发起真实请求。

完整约束请参阅[产品规格](docs/product-spec.md)和[架构决策记录](docs/adr/)。

### 能力状态

只有在应用能够通过范围匹配的凭证，以只读方式获取有意义的指标时，对应能力才会启用。仅仅拥有某个厂商的会员或账号并不代表该能力受支持。

| 厂商 | Coding Plan | API 计费 / 余额 |
| --- | --- | --- |
| OpenAI | Codex 用量——已验证 | 组织消费——已验证；需要由组织所有者创建的 `sk-admin-…` Key |
| 阿里云 | Alibaba Coding Plan Console——实验性；需要用户明确粘贴 Console Cookie，并将其保存在操作系统凭证库中；不会扫描浏览器，也不会复用 Qwen OAuth | 阿里云 BSS 账户余额——已验证；需要只读 RAM AccessKey 对，不能使用 DashScope API Key 代替 |
| 智谱 AI | GLM Coding Plan——已验证 | 保留目标但暂未启用；需要先通过脱敏 Fixture 验证账户余额响应协议 |
| Moonshot AI | Kimi Coding——已验证 | Moonshot API 余额——已验证 |
| DeepSeek | 没有可单独查询的 Coding Plan | DeepSeek API 余额——已验证 |
| Google | Gemini CLI / Code Assist 配额——已验证；只读取尚未过期的 CLI Access Token，永远不使用其 Refresh Token | 保留目标但暂未启用；Gemini API Key 无法查询当前用量，而 Cloud Quotas 需要单独的 Google Cloud OAuth 和项目授权 |
| Anthropic | Claude Code 用量——已验证 | 组织消费报告——已验证 |

部分目标被禁用是有意为之。应用不会为了推测配额而发送模型生成请求，不会复制官方 CLI 的 OAuth 身份，也不会根据未经验证的字段伪造支持状态。

### 开发

环境要求：

- Node.js 22.22.2 或更高版本
- Rust stable
- macOS 或 Windows 对应的 Tauri 平台依赖

安装依赖：

```bash
npm ci
```

启动浏览器 Demo：

```bash
npm run dev
```

启动桌面应用：

```bash
npm run tauri dev
```

运行全部本地检查：

```bash
npm run check:versions
```

```bash
npm test
```

```bash
npm run build
```

```bash
cd src-tauri && cargo fmt --all -- --check
```

```bash
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

```bash
cd src-tauri && cargo test --lib
```

### 发布与更新

CI 会在 macOS 和 Windows 上验证前端及 Rust 代码，并上传用于安装测试的未签名安装包。`v0.1.0-rc.1` 这类版本标签会触发独立的 Release 工作流，使用仓库 Secrets 构建已签名安装程序和已签名更新产物。

桌面更新器遵循以下规则：

- 只有用户启用更新检查后才会检查；
- 显示新版本号和发布说明；
- 只有用户明确批准后才会下载并安装；
- 使用应用内嵌的更新公钥验证产物；
- 永远不加载远程 Adapter 脚本。

关于密钥生成、代码签名、公证、未签名发布标记和 RC 验证，请参阅[发布与签名](docs/release.md)。

### 隐私与安全

- [隐私说明](PRIVACY.md)
- [安全策略](SECURITY.md)
- [更新日志](CHANGELOG.md)

应用默认不发送遥测或崩溃报告。诊断包只有在用户手动操作后才会导出，并且会进行脱敏；其中不包含账号名称、凭证、用量值、厂商响应或本地凭证路径。

---

## English

A local-first macOS and Windows desktop application for monitoring AI coding
subscription usage and API account billing. Built with Tauri 2, React,
TypeScript, Rust, and SQLite.

## Product boundary

- Monitors aggregate Coding Plan usage windows and API balance/spend.
- Stores data locally; there is no account server or cross-device sync.
- Never captures prompts, model responses, or per-request payloads.
- Never asks for a Provider account password.
- Manual secrets are stored in macOS Keychain or Windows Credential Manager.
- Selected CLI credential files remain read-only references and are never
  modified or deleted.
- Unknown or unavailable Provider values are never converted to zero.
- Browser mode is explicitly demo-only and does not perform real OAuth or
  Provider requests.

See [the product specification](docs/product-spec.md) and
[architecture decisions](docs/adr/) for the full contract.

## Capability status

A capability is enabled only when the application has a meaningful read-only
metric and a credential scope that matches it. Provider membership alone is not
enough.

| Provider | Coding Plan | API billing / balance |
| --- | --- | --- |
| OpenAI | Codex usage — verified | Organization costs — verified; requires an owner-created `sk-admin-…` key |
| Alibaba Cloud | Alibaba Coding Plan Console — experimental; requires an explicitly pasted Console Cookie stored in the OS credential vault, with no browser scanning or Qwen OAuth reuse | Alibaba Cloud BSS account balance — verified; requires a read-only RAM AccessKey pair, not a DashScope API key |
| Zhipu AI | GLM Coding Plan — verified | Target retained, but disabled until the account-balance response contract is validated with a sanitized fixture |
| Moonshot AI | Kimi Coding — verified | Moonshot API balance — verified |
| DeepSeek | No distinct queryable Coding Plan | DeepSeek API balance — verified |
| Google | Gemini CLI / Code Assist quota — verified; reads only an unexpired CLI access token and never uses its refresh token | Target retained, but disabled: Gemini API keys cannot query current usage; Cloud Quotas requires separate Google Cloud OAuth/project authorization |
| Anthropic | Claude Code usage — verified | Organization cost report — verified |

Disabled targets are intentional. The application does not issue model
generation requests merely to infer quota, copy official CLI OAuth identities,
or fabricate support from undocumented fields.

## Development

Requirements:

- Node.js 22.22.2+
- Rust stable
- Tauri platform prerequisites for macOS or Windows

Install dependencies:

```bash
npm ci
```

Run the browser demo:

```bash
npm run dev
```

Run the desktop application:

```bash
npm run tauri dev
```

Run all local checks:

```bash
npm run check:versions
```

```bash
npm test
```

```bash
npm run build
```

```bash
cd src-tauri && cargo fmt --all -- --check
```

```bash
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

```bash
cd src-tauri && cargo test --lib
```

## Releases and updates

CI validates the frontend and Rust code on macOS and Windows and uploads
unsigned installation-test bundles. Version tags such as `v0.1.0-rc.1` invoke
the separate release workflow, which builds signed installers and signed
updater artifacts from repository secrets.

The desktop updater:

- checks only when enabled by the user;
- displays version and release notes;
- downloads and installs only after explicit approval;
- verifies artifacts against the embedded updater public key;
- never loads remote adapter scripts.

See [Release & Signing](docs/release.md) for key generation, code signing,
notarization, unsigned-release labeling, and RC verification.

## Privacy and security

- [Privacy](PRIVACY.md)
- [Security policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

No telemetry or crash reporting is sent by default. A manually exported
diagnostic bundle is redacted and excludes account names, credentials, usage
values, Provider responses, and local credential paths.
