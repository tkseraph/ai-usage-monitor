# Release Candidate Checklist

Record the application version, commit, runner image, test machine OS version,
and result for every item. A production release is blocked by any unchecked
item.

## Automated gates

- [ ] `npm run check:versions`
- [ ] `npm test`
- [ ] `npm run build`
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test --lib`
- [ ] macOS CI tests and unsigned bundle
- [ ] Windows CI tests and unsigned bundle
- [ ] release workflow validates all signing secrets

## macOS clean-machine acceptance

- [ ] Developer ID signature validates
- [ ] Notarization succeeds and ticket is stapled
- [ ] First launch succeeds without bypassing Gatekeeper/XProtect
- [ ] Keychain stores and retrieves a manual test credential
- [ ] Selected CLI credential remains unchanged after read/refresh/delete
- [ ] Notification permission grant, denial, and test notification behave correctly
- [ ] Tray hide/show and explicit Quit work
- [ ] Launch at login starts in the expected state
- [ ] Sleep/wake triggers at most one staggered catch-up per overdue Monitor
- [ ] Backup/export/import and diagnostic export contain no credentials

## Windows clean-machine acceptance

- [ ] Authenticode signature and timestamp validate
- [ ] Installer, upgrade, and uninstall succeed
- [ ] SmartScreen/Defender scan has no unexplained warning beyond reputation
- [ ] Credential Manager stores and retrieves a manual test credential
- [ ] Final handle-path containment rejects reparse-point/path-swap attempts
- [ ] Notification permission/state and test notification behave correctly
- [ ] Tray hide/show and explicit Quit work
- [ ] Launch at login starts in the expected state
- [ ] Sleep/wake triggers at most one staggered catch-up per overdue Monitor
- [ ] Backup/export/import and diagnostic export contain no credentials

## Functional acceptance

- [ ] Coding Plan and API pages are separate and page-wide refresh ignores filters
- [ ] Multiple accounts under one Provider remain distinct
- [ ] Compatible Connections can be reused; incompatible scopes are hidden/rejected
- [ ] Shared-Connection reauthorization warning and single-Monitor switch work
- [ ] Failed refresh preserves the last successful value and marks stale
- [ ] Provider cooldown blocks repeated manual refresh
- [ ] Unknown/unavailable values never display as zero
- [ ] Original currencies remain unchanged and are never cross-currency subtotaled
- [ ] History metric/window selection and CSV escaping work
- [ ] Archive, restore, and permanent-delete confirmation preserve Connections
- [ ] Browser mode remains explicitly labeled Demo

## Provider acceptance

For every enabled capability, validate with a dedicated non-production test
account and record only sanitized field shapes, not raw responses or secrets.

- [ ] OpenAI Codex
- [ ] OpenAI organization costs
- [ ] Alibaba Cloud BSS account balance
- [ ] Zhipu GLM Coding Plan
- [ ] Moonshot Kimi Coding
- [ ] Moonshot API balance
- [ ] DeepSeek API balance
- [ ] Google Gemini CLI / Code Assist quota
- [ ] Anthropic Claude Code usage
- [ ] Anthropic organization costs

Disabled targets (Qwen Coding quota, Zhipu API balance, Gemini API quota) must
remain disabled until their documented blocker is resolved and a sanitized
contract fixture is added.

## Updater chain

- [ ] `rc.1` sees `rc.2` and shows release notes
- [ ] No download begins without explicit approval
- [ ] Signed install succeeds on macOS
- [ ] Signed install succeeds on Windows
- [ ] Restart preserves SQLite data and credential references
- [ ] Tampered artifact or signature is rejected
- [ ] Disabling automatic checks prevents launch-time checks
