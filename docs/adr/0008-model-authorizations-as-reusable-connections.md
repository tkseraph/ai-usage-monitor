# Model authorizations as reusable Connections

## Decision

Provider authorization is modeled as an independent, reusable **Authorization Connection** rather than credential fields embedded in each Monitor. A compatible Connection may serve one or more Monitors and owns its authorization status, safe source metadata, refresh/rotation behavior, reauthorization, and local-removal lifecycle.

OAuth uses a hybrid ownership policy:

- The application owns an OAuth token bundle only when it has a Provider registration or public native/device flow explicitly permitted for this application. Exchange, refresh, rotation, and persistence occur in the native Rust backend, with secrets stored in the operating-system credential vault.
- Otherwise, authorization is delegated to an official Provider CLI. When a reviewed non-interactive login command exists, the application may start only that fixed allowlisted executable/argument sequence, recognize only Provider-allowlisted HTTPS authorization hosts in transient process output, and open the link in the system browser. The CLI retains its own client identity, callback/exchange, token rotation, and credential-file ownership. Raw CLI output and authorization URLs never enter the webview or logs. After successful CLI exit, the application performs metadata-only detection and still requires explicit user selection before reading an allowlisted credential source. Interactive-only CLI flows are completed by the user in the official CLI and then rescanned; arbitrary commands are never accepted.
- A credential created by a separate local tool is a detected local Connection, not delegated official-CLI OAuth. The initial Codex multi-account integration recognizes only regular, non-symlink `codex-*.json` files in CLIProxyAPI's standard `~/.cli-proxy-api` auth directory. Detection uses directory-entry metadata and filenames only; credential content is read only after explicit user selection and is subsequently reread read-only so CLIProxyAPI remains responsible for token rotation. The application never uses the source refresh token directly or modifies/deletes the file.

OAuth Authorization Sessions are short-lived, in-memory native state. Authorization codes, PKCE verifiers, device codes, access tokens, and refresh tokens are never sent to the webview, backup, diagnostics, telemetry, or logs. Authorization-code callbacks bind a listener before browser launch on `127.0.0.1` only, use an exact callback path and state validation, and never bind `0.0.0.0`. Provider-neutral PKCE/device-flow engines may exist without enabling direct OAuth; the app-owned Provider registry stays empty until registration or permission is verified.

## Consequences

Deleting a Monitor removes only that Monitor and its local history and rules. It never automatically deletes or changes the shared Connection. A Connection may be removed locally only after all Monitor references are gone. Removing an app-owned Connection deletes its secure-store secret with rollback protection; removing a CLI-backed Connection deletes only the application's reference and never changes the source credential. Local removal does not claim remote Provider revocation.

Reauthorizing a shared Connection affects all linked Monitors. A user can instead switch one Monitor to another compatible active Connection without mutating the old Connection. Authorization failure belongs to the Connection, while stale/error state, last-success data, retry behavior, and notifications remain observable per Monitor. Connections are authorization-management objects rather than monitoring targets: no Connection health rates, latency analytics, cooldown history, or operational timeline are collected or presented.

Backup schema 3 preserves non-secret Connection structure and shared relationships but excludes paths, secure-store keys, OAuth session data, tokens, scopes, and raw Provider errors. Imported Connections always require reauthorization.

## Rejected alternatives

Per-Monitor refresh-token copies were rejected because they create conflicting rotation state, multiply secret storage, make shared reauthorization ambiguous, and can cause deleting one Monitor to accidentally affect another authorization.

A universal app-owned OAuth flow using client identities copied from official CLIs or reference projects was rejected. The application will not reuse an OAuth client identity without permission, impersonate an official client, embed Provider sign-in in the webview, or reproduce workarounds that bypass Provider-controlled security measures.
