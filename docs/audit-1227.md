# DAY-AUDIT-1227 closeout

Verified implementation head: `bc6c004` (`test: cover plugin policy identity migration`). Functional plugin/API implementation landed in `b1e1d86`, strict HTTP transport in `cb8375e`, CI failure propagation in `c5b7a63`, sandbox/delegate input correction in `2a8efa1`, directory-keyed plugin policy/origin hardening plus the pinned Rust toolchain in `7330264`, total plugin-output accounting in `6c84afa`, and migration regression coverage in `bc6c004`. The documentation/report update after it is documentation-only, so `bc6c004` is the exact code/data snapshot being assessed. Baseline requested by the owner audit: `fc81e8d`.

Validation host: Linux x86_64, Rust 1.101.0, nested Weston/GPUI desktop, Chromium extension test harness, synthetic fixtures only. No real personal files, destructive tests outside temporary roots, external protected media, paid resources, deployments, merges, force-pushes or new sessions were used.

## Verification summary

| Area | Status | Verified result |
|---|---|---|
| Local API hardening | PARTIAL | Opt-in API, exact loopback Host checks, extension/browser Origin constraints, installation-bound read/mutate tokens, extension pairing code, scoped extension tokens, Admin-only file-path import/mass trash/reveal routes, header-only bearer tokens, JSON object/content-type enforcement, body caps, per-minute rate limits, strict schemas for high-risk sensitive routes and a 24-active-request concurrency bound are implemented. The server now uses a bounded custom HTTP/1.0/1.1 parser: CRLF termination, origin-form targets, 16 KiB/128-header/4096-byte target limits, duplicate Host/Content-Length/Transfer-Encoding/Authorization/token rejection, identity-only content encoding, explicit 501 for transfer encoding, bounded `Expect: 100-continue` handling and socket read/write deadlines. Verified live: health `200`, no token `401`, hostile Host `403`, invalid sensitive payload shape `400`, compressed body `415`; an idle partial-header client received `408` after the socket deadline. Exhaustive schemas for every route, service-wide business-operation cancellation/deadlines and interactive per-operation approval challenges remain incomplete. |
| Browser extension security | PASS | Manifest uses `activeTab` plus local-loopback host permissions rather than broad URL access. Pairing probes 41595/41695/41795, validates the running app through `/api/health`, requires the desktop pairing code and stores an installation-bound extension token. Capture and batch scan are explicit user actions. Synthetic local fixture batch import completed 3/3 in Chromium. |
| Archive and URL import hardening | PARTIAL | Eaglepack/ZIP preflight covers entry count, compressed/uncompressed size, compression ratio, duplicate central-directory names, symlinks, unsafe paths and unsupported modes; extraction is staged with cleanup/recovery. URL import blocks credentials, non-HTTPS by default, private/internal IP literals and DNS resolutions, unbounded redirects and oversized downloads; loopback fixtures require explicit opt-in. Office/text fallback thumbnails no longer use ImageMagick `caption:@file` indirect reads; bounded text is passed directly with `%` neutralized. Mid-file cancellation/resume, item-level archive progress and insufficient-disk behavior are not complete. |
| Plugin security | PASS | Plugins are disabled until explicitly enabled in mode-0600 policy keyed by installation directory (legacy manifest-ID keys are migrated without cross-directory inheritance), manifest paths are canonicalized, symlink escape is denied and thumbnail hooks require both manifest capability and policy opt-in. On Linux hooks run through bubblewrap by default with all namespaces unshared, networking unavailable, no broad host filesystem mount, only runtime system directories plus read-only plugin/input mounts, isolated output staging, a 32 MiB per-file and total staged-output limit, bounded/concurrently drained stdout/stderr, deadline/process-group cleanup and validated regular-file copy-back. If bubblewrap is missing the hook is refused; unsandboxed compatibility requires explicit `AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS=1`. Browser pages are served only on per-plugin `<plugin>.localhost` subdomain origins with CSP and receive per-plugin read-only session tokens rather than the installation master token. Verified live: correct plugin-origin token read `200`, wrong plugin origin `403`, mutation with plugin token `403`, legacy `/plugins/<id>` URL on plain localhost `403`, cross-site `Sec-Fetch-Site` script embedding `403`, plugin index CSP present, directory-keyed policy migration preserved all three installed plugin approvals, and a sandboxed `.xtest` import generated a managed thumbnail. Browser pages are not OS sandboxes and interactive scoped mutation approval is still unsupported. |
| Plugin media compatibility | PASS | Browser plugins render thumbnails without query-string secrets through bearer-token fetches converted to object URLs; direct `thumbnailBlob()`/`thumbnailObjectURL()` helpers exist and the library-summary example now uses them. Verified in Chromium at the per-plugin subdomain: 49 items rendered, 47 thumbnail images loaded. |
| Backup/restore consistency | PASS | Backup uses SQLite online backup, staged copies, integrity verification and a format manifest. Restore verifies backup/staged database integrity, requires explicit destructive confirmation in the UI, uses staging/rollback/recovery markers and has an in-process restore lock preventing accidental recreation of the target during the rename window. Unit coverage includes restore replacement/reconciliation/lock. Cross-process concurrency, cancellation and insufficient-disk cases remain only partially covered. |
| Attribution/license metadata | PASS | `Asset` persists bounded attribution/license metadata through SQLite migration, Eagle `.library` metadata import, Eaglepack export, extension `batchSave` and inspector display. Regression fixture verifies `Synthetic Example Author` / `CC0-1.0` survive import, database reload and export. |
| CLIP download/offline behavior | PASS | No automatic first-query model download. The UI exposes approximate size, license and source before consent; existing complete caches work offline without consent; otherwise a deterministic normalized 512-dimensional mock is used and explicitly exposed as `deterministic-offline-mock-v1`. Live status on the test machine: `fastembed-clip-vit-b32`, `offlineMock:false`, `cacheReady:true`, `downloadConsent:false` because the cache pre-existed. |
| Disk budgets/cache eviction | PASS | Generated animation/video/grayscale/Office conversion caches have an explicit persistent budget (256 MiB/1 GiB/4 GiB), least-recently-modified eviction, startup enforcement and a unit test proving managed originals are untouched. |
| Missing dependency recovery UX | PARTIAL | The desktop exposes FFmpeg, Poppler, LibreOffice, Node.js and bubblewrap install state plus exact install commands in **Library tools → Dependencies…**; video/PDF/Office fallback messages identify the affected capability and recovery command. All dependencies are installed on the validation host, so missing-state rendering is code/unit reviewed but not visually simulated. |
| GPUI modularization | PARTIAL | Incremental extraction started without cosmetic rewrite: shortcut specifications moved to `src/shortcuts.rs`, interface theme/color logic to `src/theme.rs`, persisted preferences shape to `src/settings.rs`, dependency inventory to `src/system_dependencies.rs`, localization table/state to `src/i18n.rs`. `src/main.rs` is still about 14.8k lines and requires deeper import/navigation/preview/transport extraction. |
| Localization/accessibility/high-DPI | PARTIAL | Initial persistent English/Russian localization is implemented and visually verified across primary navigation, library tools and import controls; system locale selects the default when no preference exists. At 1280×800 the inspector is responsively suppressed and toolbar controls switch to compact labels, eliminating the observed clipping. A scale-2 Weston capture of a 10k library is committed. Systematic accessibility semantics, focus/contrast audit and complete translation coverage remain incomplete. |
| Import progress/cancel/resume | PARTIAL | Imports expose cooperative file-granularity progress in the toolbar, a cancel button and exact skipped-file tracking. After cancellation a `Resume import` button imports only files that were not started. Cancellation is cooperative rather than instantaneous mid-file, nested archive/container imports do not expose item-level progress, and insufficient-disk behavior remains unverified. |
| Documentation truthfulness | PASS | README and parity matrix describe opt-in security, token usage, strict-route coverage limits, bubblewrap plugin sandboxing plus the unsafe opt-in, per-plugin browser origins/sessions, backup/restore, cache budgets, offline CLIP behavior, dependencies/recovery UX, attribution/license preservation, Linux-only validation and remaining limitations. Roadmap entries already implemented were removed. |
| Runnable CI definition | PASS | `rust-toolchain.toml` pins Rust 1.101.0. `.github/workflows/ci.yml` uses that same toolchain and runs format, locked Clippy, locked tests with `pipefail` propagation and uploads the test log on Ubuntu. It does not use `-D warnings` because Clippy currently exits 0 with warnings. |
| Hosted CI result | PASS | GitHub Actions run [52096250729](https://github.com/yakushevhk/Aerie/actions/runs/52096250729) completed successfully for exact implementation head `bc6c0040f37c1e95fd08289064deea49beed08d4` at 2026-12-27T10:52:56Z. Superseded heads `7330264` and `6c84afa` also completed successfully. Earlier workflow runs used `cargo test ... | tee` without `pipefail`, so their green conclusions do not prove tests passed; after fixing propagation, `c5b7a63` correctly failed and exposed the ImageMagick indirect-read/docx test failure before `2a8efa1` fixed it. |
| Workflow evidence | PASS | Synthetic workflow captures are committed under `docs/evidence/`: extension batch import, desktop library/security tools, plugin host with authorized thumbnails, Russian localization, responsive 1280×800 viewport, 10k desktop grid and scale-2 high-DPI 10k grid. |
| Import/query benchmark | PARTIAL | Release-binary 1k/10k/50k synthetic import/query measurements are below. UI scroll/frame timing and complete machine-level CPU/RAM telemetry for 50k were not measured. |
| Release artifact size | PASS | `cargo build --release --bin aerie --bin aerie-bench` succeeds with Rust 1.101.0 as stripped Linux x86_64 ELF binaries. Exact sizes on this host: `aerie` 89,941,200 bytes (85.8 MiB), `aerie-bench` 13,884,776 bytes (13.2 MiB). |

## Workflow evidence

![Synthetic extension batch import](evidence/workflow-extension-capture.png)

![Desktop library and security tools](evidence/workflow-library-tools.png)

![Isolated plugin host with authorized thumbnails](evidence/workflow-plugin-host.png)

![Russian localized desktop chrome](evidence/workflow-russian-ui.png)

![Responsive 1280×800 viewport](evidence/workflow-1280x800.png)

![10k asset desktop grid](evidence/workflow-10k-grid.png)

![Scale-2 high-DPI 10k asset desktop grid](evidence/workflow-hidpi-10k.png)

## Benchmarks

Benchmark binary: `target/release/aerie-bench`, 13,884,776 bytes (13.2 MiB), built with `cargo build --release --bin aerie-bench`. Fixture: unique synthetic 32×32 PNG files in `/tmp`; no external or personal content. The benchmark measures managed import, 25 repeated full asset queries, final library bytes and `/usr/bin/time -v` process data where captured. Full asset queries intentionally read/deserialise every asset and therefore are not a virtualized UI scrolling benchmark.

| Fixture | Wall import | Throughput | Per asset | Query p50 | Query p95 | Library size | Peak RSS | User CPU | System CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 PNGs | 7.80 s | 128 assets/s | 7,795 µs | 2,602 µs | 3,955 µs | 9,423,324 B | 17,968 KiB | 37.98 s | 0.82 s |
| 10,000 PNGs | 74.44 s | 134 assets/s | 7,443 µs | 33,742 µs | 46,218 µs | 55,780,802 B | 56,200 KiB | 345.38 s | 8.54 s |
| 50,000 PNGs | 324.21 s | 154 assets/s | 6,484 µs | 185,109 µs | 244,669 µs | 261,295,874 B | 189,064 KiB | 1,557.97 s | 38.21 s |

10k isolated desktop smoke measurements:

| Build/mode | Measurement | Result |
|---|---|---:|
| Debug, scale 1 | API health readiness after launch | 334 ms |
| Debug, scale 1 | RSS after visible grid render | about 243–253 MiB |
| Debug, scale 2 | RSS after visible grid render | 275,452 KiB |
| Release, scale 2 | API health readiness after launch | 342 ms |
| Release, scale 2 | RSS about 2 s after health readiness | 233,568 KiB |

Interpretation: import throughput is approximately linear in this fixture; full asset query time also grows approximately linearly. API-health readiness is not a first-frame or input-latency benchmark, and these numbers do not establish virtualized UI scrolling p95 at 50k assets.

## Local verification at bc6c004

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo test` | PASS, 77 library tests + 1 binary test / 0 failed on pinned Rust 1.101.0 |
| `cargo clippy --locked --all-targets` | PASS, exit 0, 15 warnings remain |
| Release `aerie` build | PASS, stripped ELF, 87 MiB |
| Live API no-token check | PASS, `401` |
| Live API hostile Host check | PASS, `403` |
| Live invalid sensitive payload check | PASS, `400` schema error |
| Plugin host thumbnail rendering | PASS, Chromium verified 49 cards / 47 loaded thumbnails on isolated subdomain |
| Plugin session scope | PASS, correct-origin read `200`; wrong plugin origin `403`; mutation `403` |
| Sandboxed thumbnail hook | PASS, live `.xtest` import through bubblewrap generated a managed thumbnail |
| Plugin managed-file read | PASS, text-preview plugin rendered `notes.txt` content through its subdomain session |
| Plugin host script protection | PASS, `Cross-Origin-Resource-Policy: same-origin`, `nosniff`, `no-store` and cross-site `Sec-Fetch-Site` rejection verified |
| Synthetic extension batch import | PASS, 3 imported / 0 failed |
| Neural status | PASS, CLIP cache active; offline mock available when cache/consent absent |

## Remaining blockers and next implementation slices

1. P0/P1: exhaustive per-route schema validation, service-wide business-operation deadlines/cancellation and explicit interactive approval challenges for sensitive mutations.
2. P1: item-level archive/backup progress, mid-file cancellation and insufficient-disk verification; ordinary file import now has basic cooperative progress/cancel/resume.
3. P1: continue modularizing `src/main.rs` into import manager, navigation/selection, preview/transport, plugin/settings and testable reducers.
4. P1: complete RU/EN translation coverage, accessibility semantics/focus/contrast and keyboard focus audit.
5. P1/P2: UI scroll/frame p95 benchmark at 10k/50k, first-frame/input latency and complete machine-level CPU/RAM telemetry; 50k import/query data exists but is not a scrolling benchmark.
6. P2: keep updating this report only with real hosted CI conclusions; do not treat the workflow definition itself as a green result.

# AERIE-FULL-AUDIT-1227 bounded P0/UX closeout

Verified implementation head: `fb38cbf349c34e683eabf98326a4bc65398daadd` (`feat: harden portable backups and exports`). This closeout documentation is the only later commit; the assessed code/data snapshot is `fb38cbf`. Baseline requested by the owner audit: `d55bd20c9ec17109f4e28d00d17f594445d8c1c6`, with existing duplicate-scan work first preserved in `f925fd5`.

Validation host: Linux x86_64, Rust 1.101.0, nested Weston/GPUI, synthetic local fixtures only. No protected media, real personal files, destructive tests outside temporary fixture roots, merges, deployments, force-pushes, paid resources or new sessions were used.

| Area | Status | Verified result |
|---|---|---|
| Portable managed references | PASS | SQLite asset rows now store root-relative `objects/`, `thumbnails/` and `history/` refs. Opening a library validates components, rejects traversal/outside-root managed refs and symlink escapes, rebases rows to the current root, migrates recognized legacy absolute paths fail-closed and serializes portable metadata sidecars/history. Real default-library migration completed with zero absolute managed paths. Regression coverage includes absolute-row migration, unsafe `/etc/passwd` fail-closed migration and portable sidecar/DB assertions. |
| Cross-root restore data safety | PASS | Synthetic A→B backup/restore test reads bytes only from B, inspects manifest object hashes, performs undo in B through portable image-edit history and proves the source sentinel bytes in A remain untouched before A is removed. After A is deleted, B still opens and the managed object remains readable. |
| Backup containment/coherence | PASS | Canonical same-or-descendant backup destinations are rejected before directory creation. Backup uses SQLite online backup, disk preflight, cancellation checks, staged atomic publish, `PRAGMA integrity_check`, database-referenced object SHA-256 verification and a v2 per-file size/hash manifest. Restore rejects v1/unverified manifests and tampered object bytes; regression coverage proves nested destination and pre-cancelled backup leave no target and byte tampering fails restore. |
| Import/export filename safety | PASS | Eagle item metadata names/extensions are validated as portable single filenames before reading originals; symlink originals and traversal names are rejected. Display names remain metadata, while archive/export filenames are separately sanitized. `unique_export_path` sanitizes unsafe input; computer export uses atomic no-overwrite publishing. Regression fixture proves `../evil.png` is not imported even when a traversable file exists. |
| Eaglepack/Eagle-library export safety | PARTIAL | Export refuses existing destinations, preflights asset bytes, streams originals/subtitles/thumbnails in bounded chunks, supports cooperative cancellation hooks and publishes only after a staged temporary archive is complete using atomic hard-link no-overwrite publication. Eagle-library export stages the whole directory and renames it only after success. Regression coverage proves overwrite attempts preserve bytes and pre-cancelled export leaves no target/temp file. Export cancellation is not yet exposed as a desktop cancel button. |
| Subtitle lifecycle/parser | PASS | Timestamp parsing uses strict digit/range forms and finite arithmetic; BOM, malformed timestamps, overlap selection and end-boundary regressions are covered. File reads are bounded by bytes actually read, not metadata alone. Replacement stages a parsed file and rolls back existing sidecars on failure. Eagle-library re-imports with invalid or absent subtitle files preserve existing valid sidecars; duplicates copy sidecars and permanent delete removes them. |
| Custom export/CSV safety | PASS | Raster custom export reads dimensions before full decode, enforces the 100 MP output guard before allocation, clamps maximum dimensions so they cannot implicitly upscale, sanitizes stems, cleans temporary files and publishes through atomic no-overwrite hard links. Raw CSV remains interoperable; a separate spreadsheet-safe CSV menu mode prefixes formula-leading cells. Regression coverage distinguishes raw `=HYPERLINK` output from protected spreadsheet-safe output. |
| Backup cancellation UX | PASS | Active backups expose a toolbar cancel control wired to cooperative cancellation in the library copy path. Cancellation remains cooperative rather than instantaneous inside SQLite online-backup steps. |
| Bounded image-first UX slice | PARTIAL | Card artwork now uses non-cropping `contain` by default; card title/metadata/palette rows have fixed compact heights and ellipsis rather than overlapping art. The inspector no longer disappears below 1360px: it remains available as a narrow 280px panel. Manual GPUI click verification at compact width selected an asset and populated inspector metadata. Evidence: `docs/evidence/ux-1280-light-compact-inspector-empty.png`, `docs/evidence/ux-1280-light-compact-inspector-selected.png`, `docs/evidence/ux-800-dark-narrow-inspector.png`. At 800px the narrow inspector is visible but still consumes substantial width; it is not yet a true overlay drawer. Filter controls are not yet compact chips/popups and can dominate height when the advanced filter panel is open. |
| Remaining gaps explicitly not full parity | PARTIAL | UI-exposed export cancellation, true drawer overlay behavior, compact filter chips/popups, 1440/1920 and complete theme/DPI matrices, long-Cyrillic stress fixtures, compare/detach/hover-preview slices, real input-to-paint p95/p99 at 1k/10k/50k, first-frame measurements and full accessibility semantics remain unimplemented. This stage is not full Eagle parity. |

## Verification at fb38cbf

| Check | Result |
|---|---|
| `cargo fmt --check` | PASS |
| `cargo test --locked` | PASS, 103 library tests + 5 binary tests, 0 failed |
| `cargo clippy --locked --all-targets` | PASS, exit 0; warnings remain visible and this is not a zero-warning gate |
| Manual GPUI 1280 compact light | PASS, click-selected card populated narrow inspector; evidence committed |
| Manual/visual GPUI 800 dark | PARTIAL, narrow inspector visible; no true drawer/filter popup yet; evidence committed |
| Real default library portable migration | PASS, zero absolute managed paths after opening |
