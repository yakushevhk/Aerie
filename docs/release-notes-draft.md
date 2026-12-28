# Aerie release notes draft — 2026-12-28 audit candidate

Status: **draft / not approved for release**. This file documents the audited candidate honestly; it is not a release announcement.

## Included in the audited candidate

- Rust/GPUI native asset browser with managed portable libraries, folders, tags, smart folders, search, filters, grid/list/justified/waterfall browsing and inspector workflows.
- Import/export lifecycle hardening: portable path validation, archive traversal/decompression limits, atomic no-overwrite publication, cancellable raster/archive/Eaglepack/bundle exports, retry after failure or cancellation, and recovery reconciliation for interrupted imports/replacements/restores.
- Backup/restore integrity: online SQLite backup, manifest verification, nested-destination rejection, cross-root portable rebasing and explicit destructive-restore confirmation.
- Responsive compact/wide UI: compact navigation drawer, overlay inspector, scrollable advanced-filter dialog, removable filter pills, localized primary Russian controls and corrected light-theme muted-text contrast.
- Scale responsiveness fix for a 10,000-asset synthetic library: folder/tag sidebar derivation no longer materializes every full asset row per render, and derived views/sidebar statistics are conservatively cached.
- Dependency security remediation for the direct zip/SQLite advisories identified in this audit.
- Zero-warning Clippy gate in CI.

## Known limits

- This is not full Eagle parity. The live matrix remains `docs/parity.md`.
- macOS and Windows are not claimed as supported; Linux is the tested development platform.
- Compositor presentation timestamps, screen-reader validation, complete keyboard-only workflow coverage, touch, external drag proof, physical HiDPI hardware evidence and complete functional verification of every control remain partial, blocked or unsupported as detailed in `docs/release-audit-1228.md`. A 10k input-to-captured-screen-pixel matrix and a 270-control semantic click-through matrix now exist, but neither is a presentation-timestamp or complete functional correctness proof.
- Bundle export cancellation is per-artifact atomic, not a cross-artifact transaction: already published earlier artifacts may remain after cancellation; retry completes failed/remaining jobs.
- `.eaglepack` retry recreates the archive rather than resuming individual members.
- The release gate is currently **blocked** by unresolved `RUSTSEC-2026-0724` in transitive `zbus 5.19.0`; see `docs/evidence/release/zbus-dependency-chain.txt`.

## Verification summary for the audit candidate

- Production runtime implementation commit: `eaa2c250a0dcb64e9a756fd75c233e12b0ae9e75`; exact code validation including the test-only semantic inventory stack/serialization harness correction: `613159631de0d03c99538c2616eb529190a9c948`.
- Local regression suite: 111 unit/integration tests plus 8 binary/GPUI semantic tests passed, 0 failed.
- `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` passed on the audited source.
- Evidence, exact acceptance matrix, screenshots and hashes: `docs/release-audit-1228.md` and `docs/evidence/release/`.
