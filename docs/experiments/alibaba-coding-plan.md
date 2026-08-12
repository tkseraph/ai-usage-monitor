# Alibaba Coding Plan console integration

Status: **experimental Capability; manual Console session only**

## Goal

Expose Alibaba Coding Plan quota without scanning browser stores or treating Qwen CLI OAuth, DashScope keys, and Alibaba Console sessions as interchangeable credentials.

- Capability: `alibaba.coding_plan.usage`
- Authorization scope: `alibaba.coding_plan.console_session`
- Credential kind: `alibaba_console_session`
- Source stability: non-public/internal and explicitly experimental

No Qwen OAuth, DashScope API key, BSS AccessKey, or model request can drive this Capability.

## Manual session contract

The user explicitly pastes a Cookie header from the Alibaba Coding Plan console and selects the matching region. The secret is submitted once to Rust, stored in Keychain/Credential Manager, and is never returned to the WebView, backup, diagnostic bundle, or logs.

Required Cookie fields:

- `sec_token`
- `login_aliyunid_ticket`
- One account cookie: `login_aliyunid_pk`, `login_current_pk`, or `login_aliyunid`

Input limits:

- Maximum 16 KiB.
- Maximum 128 Cookie fields.
- No control characters or CRLF.
- Every field must contain a non-empty name and value.

The app never scans browser Cookie databases and never silently changes regions or accounts.

## Fixed network boundary

Fixed HTTPS RPC hosts:

- International: `bailian-singapore-cs.alibabacloud.com`
- China mainland: `bailian-cs.console.aliyun.com`

Fixed console origins:

- International: `modelstudio.console.alibabacloud.com`
- China mainland: `bailian.console.aliyun.com`

The request uses the reviewed OneConsole action for `queryCodingPlanInstanceInfoV2`. Custom hosts and endpoint overrides are not accepted, and redirects are disabled so the Console Cookie cannot follow a response to another host. Responses are capped at 1 MiB. Request Debug output redacts the Cookie, CSRF value, and form body, and Provider response bodies are never logged.

## Parser evidence

Sanitized fixtures cover:

- 5-hour, weekly, and billing-month quota fields.
- Millisecond epoch and RFC 3339 reset values.
- Missing `used` values remaining unknown rather than becoming zero.
- Wrapped JSON response bodies.
- Multiple plan instances selecting only an explicitly `ACTIVE` or `VALID` instance.
- Refusal to borrow quota from an expired instance when no active instance is proven.
- `ConsoleNeedLogin` mapping to an authentication requirement.

The parser supplies explicit durations only for the contract-defined 5-hour and weekly windows. It does not invent a fixed 30-day billing-month duration or shift an expired reset timestamp forward.

## Current acceptance status

The offline request and parser contracts are covered, but a sanitized live acceptance run has not yet been recorded in this repository. For that reason:

- The Capability is labelled **Experimental**, not Verified.
- The Add/Reauthorize UI warns that the source is non-public.
- Failures preserve the last successful snapshot and expose only a typed failure category.
- Promotion to Verified requires a user-authorized live run for both supported regions and a sanitized response fixture for each distinct payload shape.
