# Codex app-server technical probe

Status: **test-only; not registered as a Provider strategy**

## Goal

Evaluate whether the official Codex CLI can supply account and rate-limit data through its local JSON-RPC `app-server` without exposing token material to the application or invoking an interactive login flow.

## Fixed process contract

The probe launches an explicitly selected executable directly, never through a shell, with the immutable arguments:

```text
-s read-only -a untrusted app-server
```

It sends only:

1. `initialize`
2. `initialized`
3. `account/read`
4. `account/rateLimits/read`

Safety controls implemented by the probe:

- Fresh or explicitly supplied `CODEX_HOME`; it never defaults to the user's ambient Codex home.
- Cleared child environment with only reviewed runtime/proxy variables restored.
- Common browser and askpass helpers blocked during Unix probes.
- Separate initialization and per-request timeouts.
- Dedicated process group and forced termination on timeout.
- 64 KiB maximum JSON-RPC line and stderr capture.
- No raw stdout/stderr, RPC payload, token, or authorization URL in the result.
- Before/after SHA-256 fingerprint of only the explicitly scoped `auth.json`, capped at 1 MiB and rejecting symlinks.
- Typed detection of auth-file mutation and interactive-auth hints.

## Test evidence

Stub-process tests verify:

- The exact fixed RPC sequence.
- An unchanged auth file is reported as unchanged.
- CLI-owned auth-file mutation is detected.
- Interactive login wording is detected without returning the original output.
- Hung RPC calls are terminated within the configured budget.
- Oversized JSON-RPC output is rejected before an unbounded allocation.

## Isolated local result — 2026-08-12

An opt-in probe was run against the locally installed npm package `@openai/codex` 0.111.0 (`/usr/local/bin/codex`) with a new empty temporary `CODEX_HOME`. It did not read the user's real Codex authentication file.

Observed result:

- `initialize`: timed out after 8 seconds.
- Temporary `auth.json`: not created or changed.
- Captured interactive-login hint: none.
- `account/read` and `account/rateLimits/read`: not reached.

The installed `codex --version` command also failed to complete during a bounded local check. Therefore this machine does not currently provide evidence that the live app-server path is operational. It also does not prove that a successful logged-in app-server session would leave a CLI-owned credential file unchanged.

## Decision

Do not enable this strategy yet. Productization requires:

- A successful probe against an explicitly selected, account-matched Codex home.
- Confirmation of acceptable CLI-owned token refresh/write semantics.
- Windows subprocess lifecycle validation.
- Stable response fixtures for all supported account and rate-limit shapes.
- Identity matching before any fallback to the existing selected OAuth-file strategy.
