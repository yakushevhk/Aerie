# Changelog

All notable changes to Aerie are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses semantic versioning once releases are tagged.

## Unreleased

### Security and correctness

- Require admin scope plus current-password verification for existing folder-lock changes and removal; reject empty-password clears and require explicit `removePassword`; restrict `/folder/unlock` to admin scope.
- Harden URL imports with validated pinned addresses, manual redirect revalidation, fail-closed private/special-address blocking, and isolated webpage capture (CSP, meta-refresh removal, scripts/networking disabled, host resolver blocked).
- Isolate locked-folder assets/tags/colors in desktop sidebar counts, suggestions, folder covers, and tag-group API responses; clear folder unlock state on library switch.
- Fix nested folder renames to update descendant folder entries and reject destination collisions.
- Preserve tag ordering and tag-group membership on rename/merge; avoid deleting a tag when renaming to itself; clear stale edit/comment state on selection change.
- Fix bookmark URL parsing for non-ASCII lines and make percent-decoding/HTML head injection/hex color parsing panic-safe for malformed Unicode input.
- Normalize cached preferences (clamped numeric values, repaired saved filters/recent tags) and quarantine corrupt JSON state beside the original instead of overwriting it.
- Enforce cache budgets for PDF page caches and include them in permanent-delete cleanup; normalize Eaglepack thumbnails to valid PNG.

### Added

- Saved filters in the Advanced filters dialog: save, update by name, apply, delete, validate, and persist per library across restarts.
- Folder reparenting with **Move into input**, including nested descendants, cycle/conflict checks, and persisted selection.
- Recent tag suggestions/chips and tag input reset after adding.
- Alt+wheel cursor-anchored focus zoom in quick preview.
- Browser extension preview: preserved pairing token while local API is disabled, relative dropped-URL resolution, popup smoke coverage.
- Open-source project documentation: contribution guide, security policy, third-party notices, changelog, sample synthetic screenshots, and updated format/parity notes.

### Changed

- Libraries now record a schema version to avoid rescanning all assets for portable-path migration on every open; folder/tag catalog derivation uses SQLite JSON queries.
- Preferences, operation history, quick-search history, shortcut overrides, library history, and smart folders use atomic JSON writes with bounded history.
- Added more unit/live synthetic regression coverage for folder locks, URL fixture imports, corrupt state, catalog renames, and preferences normalization.

### Limits

- Not full Eagle parity. See `README.md`, `docs/parity.md`, and the evidence report for measured coverage and remaining gaps (real extension browser E2E, host clipboard/XDND, audio devices, legacy Office delegates, AT-SPI, hosted 10k/50k UI benchmarks).
- Public-network URL imports and real Chrome public-page capture are intentionally not exercised by automated tests.

## 0.1.0

- Initial public development snapshot: local `.aerielib` library, SQLite/FTS5 search, managed imports and Eagle/Eaglepack interoperability, folder/tag/smart-folder organization, previews, backups/restore, local opt-in API/MCP/plugin host, and browser capture extension.
