# Use built-in modular provider adapters

Each provider integration will be isolated behind a built-in adapter that declares its monitoring capabilities, authentication methods, available fields, refresh constraints, data-source status, and error mapping. Adapters will ship through trusted application updates; the first version will not load third-party executable plugins because such plugins would have access to highly sensitive credentials and sessions.
