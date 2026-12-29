# Security policy

## Supported versions

Aerie is an early-stage desktop application. Security fixes are applied to the `main` branch and the latest released development line; older untagged development snapshots are not separately supported.

## Reporting a vulnerability

Please report security issues privately using GitHub's **Security → Report a vulnerability** flow for this repository (private vulnerability reporting / security advisory). Include:

- affected commit or version and platform;
- a minimal reproduction using synthetic data only;
- impact and any known workaround;
- whether the issue affects desktop only, the opt-in local API, plugins, or the browser extension.

Do not include real library contents, credentials, API tokens, passwords, or personal data in a report. Do not test against systems or accounts you do not own.

If private reporting is unavailable, open a minimal public issue asking for a private contact channel and avoid publishing exploit details until a fix is coordinated.

## Security model and scope

- Aerie is a local-first desktop app. Libraries are plain directories (`.aerielib`) containing SQLite metadata and managed files; **folder passwords are UI/API access control, not disk encryption**. Anyone with file-system access can read the underlying library files.
- The local HTTP API is disabled by default. When enabled, it binds to loopback only and requires installation-bound tokens in headers, exact `Host`/allowed `Origin` checks, strict JSON schemas, body/rate limits, and admin/mutate/read scopes. Loopback access is not treated as authorization.
- Folder password verifiers use salted PBKDF2-HMAC-SHA256. Existing lock changes require admin scope plus current-password verification; empty passwords cannot clear a lock. API responses never expose password hashes.
- URL imports reject credentials, non-HTTPS public URLs by default, private/internal/special IP ranges, and revalidate redirects. Public-network downloads and public webpage capture are not exercised automatically in CI.
- Browser capture uses a minimal extension with explicit pairing and local-loopback permissions. Plugin pages are served from isolated per-plugin localhost origins with scoped read-only tokens; Node thumbnail hooks use bubblewrap by default when available and refuse unsandboxed execution unless explicitly overridden with `AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS=1`.
- Locked-folder isolation covers the desktop views, sidebar counts/tag/color suggestions, API item/file/thumbnail/search/aggregate routes, and MCP tools as covered by tests. It is not a substitute for OS account separation or disk encryption.

## Known limitations

- Locked-folder metadata and files remain readable on disk to anyone with filesystem access.
- Real Chromium extension execution, host clipboard/XDND, audio devices, legacy Office delegates, and AT-SPI accessibility are not continuously verified in this environment.
- The project is not affiliated with Eagle; do not send reports about Eagle's own software to this repository.

## Disclosure

We aim to acknowledge reports promptly and will coordinate a fix and disclosure timeline with the reporter. Please give us a reasonable opportunity to ship a fix before public disclosure.
