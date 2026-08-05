# Use Tauri, React, Rust, and SQLite

The macOS and Windows desktop application will use Tauri 2 with a React and TypeScript interface, a Rust backend, and SQLite for non-secret configuration, snapshots, and refresh state. Native backend code will own provider requests, scheduling, and operating-system credential-store access so the webview never receives stored plaintext credentials.
