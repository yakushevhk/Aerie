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

# AERIE-NARROW-DESIGN / OWNER-COMPOSITION bounded visual closeout

Assessed implementation head: `d4a61057bdcd26ac91112c8d287040abab8b2d59` (`feat: redesign responsive asset browser composition`). Baseline for visual comparison: `fd60acc3f8da1d6ed4472bba03b578f1000a4c80` / implementation snapshot `fb38cbf349c34e683eabf98326a4bc65398daadd`. This closeout documentation is a later commit; the assessed code and committed evidence snapshot is exactly `d4a6105`.

Validation host: Linux x86_64, Rust 1.101.0, real nested Weston/GPUI application, Russian UI locale, identical local synthetic 74-asset design fixture for baseline/final captures. The fixture contains mixed landscape/portrait/square/wide abstract and photo-like generated images plus long Cyrillic filenames; no copyrighted assets or protected Eagle code/assets were copied. Public Eagle 4 references were used only as separate visual design references and are not committed.

## Product-level visual acceptance

| Requirement | Status | Verified result |
|---|---|---|
| Calm image-first browser, not admin/form dashboard | PASS | Baseline/final composites show the permanent form rows, dense filter wall, raw path/port status and mostly empty inspector replaced by a central masonry hero, quiet hierarchy, one toolbar and restrained footer. Evidence: `docs/evidence/comparison-wide-light.png`, `docs/evidence/comparison-compact-dark.png`. |
| Wide default composition | PASS | At 1440×900 and 1920×1080 the default home view uses a 240px sidebar, one 52px toolbar, 24px footer and large mixed-aspect masonry cards. Evidence: `responsive-1440x900-light.png`, `responsive-1440x900-dark.png`, `responsive-1920x1080-light.png`, `responsive-1920x1080-dark.png`. |
| Compact layout | PASS | Below 1100px the sidebar becomes a 54px icon/count rail and the grid remains the primary surface; first cards start immediately below the toolbar rather than around mid-window. Evidence: `responsive-800x600-light.png`, `responsive-800x600-dark.png`, `responsive-1024x768-light.png`, `responsive-1024x768-dark.png`. Compact rail abbreviations are visually unclipped but still semantically compressed. |
| True narrow inspector drawer | PASS | Below 1100px selecting an asset opens a 300px right overlay drawer over the grid; backdrop click or Escape closes it and Ctrl+Alt+2 restores it. Manual evidence: `interaction-800-dark-inspector-drawer.png`. Wide screens keep a docked inspector. |
| Inspector only when useful | PASS | The default home state has no empty inspector; selection opens it, multi-select shows a compact `выбрано: 2` state, and deselection/narrow Escape closes it. Manual evidence: `interaction-1440-light-selected.png`, `interaction-1440-light-multiselect.png`. |
| Search always usable | PASS | Search remains visible at every accepted width, including the compact rail layout. Manual typing `wave` filtered the fixture to six matching assets and the cleanable control restored the full grid. Evidence: `interaction-1440-light-search.png`. |
| One compact toolbar plus overflow | PARTIAL | Primary controls are on one toolbar; secondary controls are hidden behind `⋯`. At 800px the overflow row now fits without right-side loss in the normal All-asset state and remains horizontally scrollable as a fallback when extra custom-order controls exist. Evidence: `interaction-800-dark-overflow.png`. Horizontal overflow is a functional fallback, not ideal product design. |
| Filter chips/popover, preserve all filters | PASS | Advanced fields moved from the permanent vertical wall into a centered scrollable 720×520 dialog with Reset/Apply. Shape filter was manually cycled/applied, produced a Russian active pill (`Горизонтальные ×`), the pill click removed it and Reset restored defaults. Evidence: `interaction-1440-light-filter-dialog.png`, `interaction-1440-light-filter-active.png`. All pre-existing advanced controls remain present. |
| Folder/tag creation contextual | PASS | Permanent creation input rows are hidden; folder/tag `+` controls reveal localized creation rows. Manual creation was exercised before fixture cleanup; final evidence shows both localized rows without mutating the fixture. Evidence: `interaction-1440-light-folder-tag-workflow.png`. |
| Duplicate workflow only when active | PASS | Normal home view has no duplicate scan warning/workflow panel. Selecting `Дубликаты` shows only the active duplicate smart-folder state and concise non-truncated `Изменить`/`Удалить` controls. Evidence: `interaction-1440-light-duplicates.png`. |
| Status/path/port clutter | PASS | Footer now shows only count plus a subtle localized status such as `74 объектов · Библиотека готова`; raw library path and API port are not user-facing chrome. |
| Mixed RU/EN | PARTIAL | Primary navigation, toolbar, pills, inspector selection count, creation placeholders, smart-folder actions and empty-state strings are localized. Filter query syntax examples and some proper nouns/format names remain Latin/English by design; complete translation coverage is not claimed. |
| Theme tokens / AA contrast | PASS | Accent white on `#2f68dd` measures 5.07:1. Representative WCAG contrast calculations: light primary 14.46:1, light sidebar 5.09:1, light secondary 5.60:1, dark primary 12.73:1, dark secondary 7.01:1, dark sidebar 7.54:1. No fixed light-only inspector/filter colors were observed in dark captures. |
| Attractive synthetic fixtures | PASS | Final wide captures use generated mixed-aspect abstract/photo-like images (waves, skyline, botanical, collage, gradient landscapes), not solid red/blue/green placeholder grids or copied assets. |
| Official Eagle comparison | PARTIAL | Public Eagle 4 interface references were reviewed separately before finalizing. The final composition follows the same broad product shape: quiet left hierarchy, image-dominant masonry, compact top controls and restrained chrome. It is an analog, not a pixel copy; no proprietary assets/code were used. |
| No clipping / reachable controls | PARTIAL | Accepted normal states show no clipped primary toolbar, grid or duplicate controls. Search placeholder and long asset names intentionally ellipsize; compact rail labels are abbreviated; horizontally scrollable overflow is a fallback rather than proof that every possible custom-order state fits without scrolling. |
| Keyboard/focus behavior | PARTIAL | Search keyboard input, Escape drawer close and Ctrl+Alt+2 restore were manually verified in the real app. Full focus rings, focus trapping and platform accessibility semantics remain unsupported/incomplete. |
| Dynamic resize | PARTIAL | Separate real Weston viewport sizes verify the responsive breakpoints, but continuous mouse-drag resize was not manually captured in this gate. |
| Drag/drop and export cancellation | BLOCKED/UNSUPPORTED | Not part of the completed visual slice. Export cancellation remains a documented gap outside this commit. |
| First-frame/input-to-paint | BLOCKED/UNSUPPORTED | True compositor first-frame and input-to-paint p95/p99 were not measurable with the available nested-Weston harness. API health readiness during matrix launches ranged 166–504ms (median 324ms), but this is explicitly not a first-frame or input latency measurement. |

## Layout measurements

Logical measurements use default home state with no inspector: toolbar 52px, footer 24px, wide sidebar 240px, compact rail 54px, narrow overlay drawer 300px, wide inline inspector 288px and compact inline inspector 272px.

| Viewport | Sidebar | Grid viewport | Width ratio | Height ratio | Grid area ratio |
|---|---:|---:|---:|---:|---:|
| 800×600 | 54px | 746×524px | 93.2% | 87.3% | 81.4% |
| 1024×768 | 54px | 970×692px | 94.7% | 90.1% | 85.4% |
| 1280×800 | 240px | 1040×724px | 81.2% | 90.5% | 73.5% |
| 1440×900 | 240px | 1200×824px | 83.3% | 91.6% | 76.3% |
| 1920×1080 | 240px | 1680×1004px | 87.5% | 93.0% | 81.3% |

With a docked inspector open, the wide grid remains functional but smaller: approximately 912×824px at 1440×900 (58.0% area) and 768×724px at 1280×800 (54.3% area). At narrow widths the underlying grid keeps the full compact-layout width while the inspector is an overlay rather than permanent layout consumption.

## Responsive evidence matrix

| Size/theme | scale 1 | scale 2 |
|---|---|---|
| 800×600 light/dark | PASS, captured | PASS, captured |
| 1024×768 light/dark | PASS, captured | PASS, captured |
| 1280×800 light/dark | PASS, captured | PASS, captured |
| 1440×900 light/dark | PASS, captured | BLOCKED, resulting 2880×1800 capture exceeds available host geometry |
| 1920×1080 light/dark | PASS, captured | BLOCKED, resulting 3840×2160 capture exceeds available host geometry |

Committed evidence files use `responsive-{size}-{theme}.png` for scale 1 and `responsive-{size}-{theme}-2x.png` for scale 2. The scale-2 files are real Weston `--scale=2` captures, not resized scale-1 images.

## Verification at d4a6105

| Check | Result |
|---|---|
| `cargo fmt --check` | PASS |
| `cargo test --locked` | PASS, 103 library tests + 5 binary tests, 0 failed |
| `cargo clippy --locked --all-targets` | PASS, exit 0; warnings remain and this is not a zero-warning gate |
| Real native captures | PASS, nested Weston/GPUI only; no mocked browser/DOM substitute |
| Manual search | PASS, typed query and clear control |
| Manual filter apply/remove/reset | PASS |
| Manual selected inspector/multi-select | PASS |
| Manual narrow drawer open/Esc/restore | PASS |
| Manual folder/tag creation controls | PASS |
| Manual duplicate active state | PASS |
| Manual compact overflow | PASS for normal state; horizontally scrollable fallback remains PARTIAL |
| First-frame/input-to-paint p95/p99 | BLOCKED/UNSUPPORTED, not fabricated |
| Full accessibility semantics/focus trap | PARTIAL/UNSUPPORTED |
| Hosted CI | PASS for exact implementation head `d4a61057bdcd26ac91112c8d287040abab8b2d59`: [run 52134886217](https://github.com/yakushevhk/Aerie/actions/runs/52134886217); PASS for closeout head `f7f88ef9184fee4fc01e455ee047d6b811371d79`: [run 52135016513](https://github.com/yakushevhk/Aerie/actions/runs/52135016513) |

## Owner full-audit acceptance — 2026-12-27

### Exact starting state

The audit started from clean branch `main`, with local `HEAD` and `origin/main` both at `547068e3d6deddc36dd63621dc485a9c41f1b241`. No reset, merge, force-push or deployment was performed. The resulting implementation commits are `887e007ca26db607dbc950fbcafbb660e9bd278f`, `90b6840ba2862d28abbd05ea785c72a2e97b2a1e` and `63963c95cc4411e7d523aff6a37940ee4c6e96c5`.

### P0/P1/P2 findings and verification

| Priority | Finding | File:line at final implementation | Result / before-after test |
| --- | --- | --- | --- |
| P0 | Portable library references and fail-closed legacy migration | `src/library.rs:25-128`, `src/library.rs:1798-1838`, `src/library.rs:2077` | PASS — no regression found. `portable_backup_restore_rebases_paths_and_preserves_source_sentinel` (`src/library.rs:11306`) passed. |
| P0 | Backup staging/manifest/restore consistency | `src/library.rs:1267-1572`, `src/library.rs:2081-2205` | PASS — no regression found. `backup_rejects_nested_destination_and_restore_rejects_tampered_manifest_bytes` (`src/library.rs:11449`) passed. |
| P0 | Filename traversal and archive overwrite/cancellation protections | `src/library.rs:177-218`, `src/library.rs:2556-2780`, `src/library.rs:2965`, `src/library.rs:3135` | PASS — `eagle_import_rejects_traversal_original_names` (`src/library.rs:11490`) and `eaglepack_export_refuses_overwrite_and_precancelled_export_leaves_no_file` (`src/library.rs:11534`) passed. |
| P0 | Subtitle import/replacement rollback and lifecycle | `src/library.rs:3135-3172`, `src/library.rs:3868-3876`, `src/library.rs:5829`, `src/subtitles.rs:13-139` | PASS — existing strict parser and replacement/import regression tests pass in the full suite; malformed/large/cancellation cases were not expanded in this bounded gate. |
| P1 | Compact layout lost access to folders, tags and smart navigation | fixed around `src/main.rs:453`, `src/main.rs:1282`, `src/main.rs:1635`, `src/app_layout.rs:53`, `src/app_layout.rs:225`, `src/app_layout.rs:284`, `src/app_layout.rs:3935`, `src/app_keyboard_actions.rs:743` | FIXED — before: 800px compact rail exposed only primary rows and no folder/tag routes. After: menu opens a scrollable drawer; manual native GPUI test opened the drawer, scrolled to folders/tags, selected Architecture, closed the drawer automatically and showed the 10-item folder view. Escape also closed it. Evidence: `docs/evidence/audit-800-compact-navigation-scrolled.png`, `docs/evidence/audit-800-compact-navigation-folder-selected.png`. |
| P1 | Empty filtered/smart-folder state misleadingly showed first-run import CTA | fixed around `src/app_layout.rs:2450-2510` | FIXED — before: an empty smart folder was indistinguishable from an empty library, and Clear search/filters cleared the visible input without clearing the internal query. After: it shows localized “Nothing found” recovery copy plus Clear search/filters and Show all. Manual native GPUI tests at 1280x800 used both Clear search/filters and Show all; each returned the 74-asset grid. Evidence: `docs/evidence/audit-empty-filtered-final.png`, `docs/evidence/audit-clear-search-fixed.png`. |
| P1 | Search-scope toolbar status was still hardcoded English | fixed in `src/app_layout.rs` near the compact toolbar status | FIXED in `90b6840` — the existing RU/EN translations are now used. |
| P1 | Per-render full-library filtering/cloning and waterfall recompute | open at `src/main.rs:1455`, `src/app_library_state.rs:221-410`, `src/app_layout.rs:2579`, `src/app_layout.rs:2659` | PARTIAL/OPEN — confirmed by source inspection, not fixed in this bounded gate because correct cache invalidation is not yet designed. Existing release benchmarks remain in this report, but they are not real input-to-paint measurements. |
| P1 | Accessibility/focus semantics incomplete | related keyboard entry points `src/app_keyboard_actions.rs:733-793`; modal/drawer rendering in `src/app_layout.rs:3935-3992`, `src/app_overlays.rs:27-65` | PARTIAL/OPEN — keyboard commands and Escape exist, but there is no complete focus trap/order or semantic-label audit. Compact-rail tooltips are present but abbreviated visible labels remain. |
| P1 | In-progress export cancellation UI | export execution around `src/app_asset_operations.rs:695-824`; cancellation helpers only close the dialog at `src/app_asset_operations.rs:710` | BLOCKED/OPEN — pre-cancelled library export is tested, but cancelling an already-running custom export from the UI is not implemented. This is an explicit remaining gap. |
| P1 | Loading/error/disconnected visual matrix | import error surface exists at `src/app_import.rs:134` | PARTIAL/OPEN — import errors have a UI surface, but this gate did not produce a systematic visual loading/error/disconnected matrix. |
| P2 | Dynamic continuous resize, drag/drop and native Unicode text input | external drop hook `src/main.rs:1560-1563`; manual reorder drop hooks in `src/app_layout.rs` | PARTIAL/OPEN — implementation exists, but nested-Weston automation did not provide trustworthy continuous native resize or external file drag/drop evidence. Unicode injection through the automation tool is also unreliable, so it is not counted as an app failure. |

### Automated verification at final implementation

- `cargo fmt --check`: PASS.
- `cargo test --locked`: PASS — 103 library tests and 5 binary tests, 0 failed.
- `cargo clippy --locked --all-targets`: exit 0; warnings remain and are not claimed as zero-warning.
- Targeted security regressions listed above: PASS.
- Hosted CI for `887e007ca26db607dbc950fbcafbb660e9bd278f`: [run 52137021159](https://github.com/yakushevhk/Aerie/actions/runs/52137021159): PASS.
- Hosted CI for `90b6840ba2862d28abbd05ea785c72a2e97b2a1e`: [run 52137132731](https://github.com/yakushevhk/Aerie/actions/runs/52137132731): PASS.
- Hosted CI for `63963c95cc4411e7d523aff6a37940ee4c6e96c5`: [run 52137564694](https://github.com/yakushevhk/Aerie/actions/runs/52137564694): PASS.

### Native manual verification in this gate

| Journey/control | Result | Evidence / limitation |
| --- | --- | --- |
| Compact navigation open, scroll, select folder, auto-close, Escape close | PASS | Real nested-Weston GPUI at 800x600 dark; evidence PNGs listed above. |
| Filtered/smart empty state, Clear search/filters and Show all recovery | PASS | Real nested-Weston GPUI at 1280x800 light; `docs/evidence/audit-empty-filtered-final.png`, `docs/evidence/audit-clear-search-fixed.png`; both recovery actions restored the 74-asset grid. |
| Wide composition regression | PASS | Real 1280x800 light capture after changes: wide sidebar/grid composition remained intact; `docs/evidence/audit-1280-light-regression.png`. |
| Search/filter apply/remove/reset, multi-select, narrow inspector, duplicate state and toolbar overflow | PASS from the immediately preceding verified composition gate | Existing evidence under `docs/evidence/interactions-*`; unchanged by this stage except compact navigation/empty-state localization. Additional native check in this stage: Ctrl+F focused search and typing `wave` filtered to six matching assets with the selected inspector visible (`docs/evidence/audit-ctrlf-search-wave.png`). |
| Drag/drop | PARTIAL | Internal reorder and external-path drop handlers exist, but this gate lacks trusted native end-to-end drag evidence. |
| Loading/error/disconnected states | PARTIAL | Import error surface exists; full visual matrix missing. |
| Keyboard/accessibility | PARTIAL | Ctrl+F and root-context Escape work, but while search input remains focused repeated Escape did not clear the selection until focus was moved back to the grid; no complete focus/semantics audit. |
| Dynamic continuous resize | BLOCKED | Kiosk-style nested Weston fixtures are fixed-size; continuous native resize was not trustworthy. |
| Real input-to-paint p95/p99 | BLOCKED/UNSUPPORTED | No reliable GPUI presentation-timestamp harness exists yet. API readiness and benchmark numbers in this document are not input-to-paint measurements. |
| Unicode typing | PARTIAL/UNVERIFIED | Automation text injection is not trustworthy for Cyrillic input; this is not counted as an application failure. |

### Concise status table

| Area | Status |
| --- | --- |
| Exact source/git verification | PASS |
| P0 portable/backup/export safety regressions | PASS |
| Compact navigation regression | PASS after fix |
| Filtered empty-state regression | PASS after fix |
| Wide-layout regression check | PASS |
| Search/selection/filter/inspector core interactions | PASS/PARTIAL — verified in prior gate; Unicode input not proven |
| Performance/render caching | PARTIAL |
| Accessibility/focus semantics | PARTIAL — concrete input-focused Escape/focus restoration gap observed |
| Loading/error/disconnected matrix | PARTIAL |
| Drag/drop and continuous resize | PARTIAL/BLOCKED |
| Real input-to-paint p95/p99 | BLOCKED/UNSUPPORTED |
| In-progress export cancellation UI | BLOCKED/OPEN |
| Known current FAIL items | None in the manually tested paths; before-state compact-navigation and empty-state failures were fixed and verified |

This is not a full Eagle parity declaration. It is a bounded owner full-audit stage with verified fixes and explicit remaining gaps.

## Performance, keyboard focus and Unicode acceptance — 2026-12-27

### Scope and exact implementation

This bounded stage inspected the duplicate-scan render path, compact navigation keyboard focus, search text input, and the exact thumbnail call path. It did not merge, deploy, force-push, change API capabilities, or rerun destructive tests. The implementation commit is `c7cdcc44e2d30a1cb03e3c4875375ee0d93433f3`; hosted CI for that exact commit is PASS: [run 52147010749](https://github.com/yakushevhk/Aerie/actions/runs/52147010749).

Thumbnail inspection result: normal grid/list/inspector artwork calls `artwork` in `src/ui_helpers.rs:36-93`; non-large image cards prefer existing `thumbnail_path` and fall back to the managed original, while `large` previews intentionally use the managed original for images. No additional application-level thumbnail re-encode or thumbnail regeneration loop was found in this render path. GPUI image decode/cache behavior was not benchmarked here, so no thumbnail performance claim is made.

| Area | Exact implementation | Result |
| --- | --- | --- |
| Repeated duplicate scan work | Before, exact duplicate filtering recomputed a full-library hash-count scan inside the per-asset predicate. The scan is now shared for one `active_assets` pass at `src/app_library_state.rs:224-235`, `src/app_library_state.rs:350-355` and `src/app_library_state.rs:638-661`. | FIXED |
| Cache invalidation | `DuplicateHashCache` and `exact_duplicate_hashes` are implemented at `src/model.rs:60-91`; the cache is keyed by duplicate scope plus non-trashed asset ids/hashes/dimensions through `duplicate_cache_signature` at `src/app_library_state.rs:513-538`. Regression coverage: `duplicate_hash_cache_reuses_matching_signature_and_invalidates_new_signature` at `src/model.rs:1395-1417`. | PASS |
| Reproducible benchmark | `src/bin/duplicate_scan_bench.rs` builds the same deterministic synthetic 10k library for both sides, asserts identical duplicate hash sets and identical matched row counts, and prints machine-readable before/after values. Command: `cargo run --release --locked --bin duplicate_scan_bench -- --assets 10000 --passes 3`. | PASS |
| Benchmark result on this VM | `assets=10000 passes=3 duplicate_hashes=512`; `before_recompute_per_asset_ms=10739.402`; `after_cached_scan_ms=2.413`; `correctness=PASS matched_rows=30000`. The harness labels itself `algorithmic duplicate-scan render-path harness; not native input-to-paint`. | PASS, algorithmic only |
| Input-to-paint | No reliable GPUI presentation-timestamp/input-to-paint harness exists in this project. API readiness around 322-359 ms in the captures is startup/API readiness only and is not first-frame or input-to-paint evidence. | BLOCKED/UNSUPPORTED, not fabricated |
| Platform keybinding preservation | `register_key_bindings` now snapshots the GPUI/gpui-component keybindings before clearing and rebuilding application shortcuts at `src/shortcuts.rs:150-175`. This repairs input editing bindings such as Ctrl+A/C/X/V and root Tab/Shift-Tab navigation that the rebuild had been discarding. | FIXED |
| Compact drawer focus | Compact navigation now has a real focus handle, deferred initial focus, Escape close/focus restore, focus trap, visible focus style, and Enter/Space row activation at `src/main.rs:347`, `src/main.rs:715`, `src/app_layout.rs:268-290` and `src/app_layout.rs:4017-4082`. Selecting a static or dynamic navigation row closes only the compact drawer and restores focus to the main view. | FIXED |
| Unicode input | Cyrillic input was verified with a real Russian XKB layout using physical key events in nested Weston/GPUI: Ctrl+A replaced search text and `природа` filtered to 20 assets. Direct synthetic Unicode injection remains a harness limitation, but real layout input works. | PASS for real-layout Unicode; synthetic Unicode injection BLOCKED as harness evidence |

### Native verification evidence

All captures are real nested-Weston GPUI captures of the running application, not browser mocks. The fixture library was the existing synthetic library with 74 non-trash assets.

| Journey/control | Viewport/theme | Result | Evidence |
| --- | --- | --- | --- |
| Compact drawer Tab focus | 800x600 dark | PASS — Tab moved visibly from Close to navigation rows; the focused row is visibly highlighted. | `docs/evidence/perf-800-compact-drawer-tab-focus.png` |
| Compact drawer Enter activation | 800x600 dark | PASS — keyboard activation selected “Без папки”, closed the drawer, restored focus, and showed 23 assets. | `docs/evidence/perf-800-compact-drawer-enter-selected.png` |
| Search Ctrl+A replacement | 800x600 dark | PASS — Ctrl+F, typed `wave`, Ctrl+A, typed `city`; final query was exactly `city` and four matching assets were shown. | `docs/evidence/perf-800-search-ctrl-a-replace.png` |
| Unicode search | 800x600 dark | PASS — real Russian-layout key events entered `природа`; 20 matching assets were shown. | `docs/evidence/perf-800-search-unicode-layout.png` |
| Duplicate view after caching | 1280x800 dark | PASS — duplicate selection showed the expected four duplicate still-life assets; no stale-cache mismatch observed. | `docs/evidence/perf-1280-duplicates-cached.png` |
| Standard viewport regression | 1280x800 light | PASS — normal wide Eagle-like sidebar/grid composition remained intact. | `docs/evidence/perf-1280-light-standard.png` |

### Automated verification

- `cargo fmt --check`: PASS.
- `cargo test --locked`: PASS — 109 tests passed, 0 failed.
- `cargo clippy --locked --all-targets`: exit 0; 22 warnings remain and this is not a zero-warning claim.
- Release benchmark: PASS with the exact algorithmic-only figures above.

### Remaining limitations

- The benchmark does not measure native input-to-paint, frame presentation, thumbnail decode, rasterization or scrolling latency.
- Synthetic `xdotool type` Unicode injection is not accepted as evidence either way; the passing Unicode evidence uses a real keyboard layout and physical key events.
- Compact drawer keyboard interaction was verified manually for Tab, Enter and Escape; it is not a complete accessibility-semantics audit.
- Continuous native resize and trusted external drag/drop remain unverified in the nested-Weston harness.

## Custom export lifecycle acceptance — 2026-12-27

### Scope and implementation

This bounded stage closed the previously open custom-export lifecycle gap for the existing specified format/dimension export. It did not add API capabilities, merge, deploy, force-push, or claim native input-to-paint/external-drag evidence. Export cancellation is cooperative between files: a file already being encoded is allowed to finish atomically, while remaining files are not started. This is deliberate because the existing encoder does not expose a safe mid-file cancellation callback.

| Area | Exact implementation | Result |
| --- | --- | --- |
| Batch lifecycle | `RasterExportJob`, `RasterExportReport` and `export_raster_jobs_with_options` at `src/library.rs:310-360` now process custom raster export as a batch, checking cancellation before each file and recording exported/failed/remaining indices. | PASS |
| Atomic output | Per-file export still writes `.aerie-exporting-*` temporary output and publishes through no-overwrite hard-link/rename-style atomic publication at `src/library.rs:221-233` and `src/library.rs:455-464`; temporary cleanup remains RAII at `src/library.rs:1268-1292`. No half-final file is intentionally published. | PASS |
| Application state | `ExportControl` and `PendingCustomExport` at `src/main.rs:105-145` track progress/cancellation and remaining retry work. `src/app_asset_operations.rs:715-870` starts the background export, updates progress, stores only failed/remaining jobs for explicit retry, and clears retry state after success. | PASS |
| Toolbar design | Progress/cancel and retry controls are visible immediately after search instead of being clipped behind lower-priority toolbar controls; compact labels are used at narrow widths at `src/app_layout.rs:1511-1541` and `src/app_layout.rs:1697`. After cancellation is requested the control switches to a disabled cancelling state so a second click cannot morph into an accidental retry. Russian labels/status were added. | PASS |
| Debug harness | `AERIE_TEST_CUSTOM_EXPORT_DIRECTORY` at `src/app_asset_operations.rs:888-922` is debug-build-only and only bypasses the native portal folder-picker step after the real Export button is clicked. It does not bypass export encoding, cancellation, errors or retry logic. Release builds do not use it. | PASS, harness limitation disclosed |
| Regression coverage | `raster_batch_export_cancels_atomically_and_retries_remaining_jobs` at `src/library.rs:10651` proves cancellation after the first job, no temporary leftovers, sentinel preservation, progress callback count and retry of only the remaining job. `raster_batch_export_reports_errors_without_losing_successes` at `src/library.rs:10737` proves per-file error reporting without losing successful output. | PASS |

### Native GPUI verification

Real nested-Weston GPUI was used. The wide lifecycle fixture was five synthetic noise/gradient JPEGs, each 5000x3500 and about 14 MiB, imported temporarily into an isolated copy of the local library and removed afterward. The narrow error/retry fixture used one temporary synthetic 6000x4000 JPEG and a read-only destination. The library was restored to its prior 74-asset fixture after verification; exported fixtures and large outputs were deleted.

| State/journey | Viewport | Result | Evidence |
| --- | --- | --- | --- |
| Progress during real batch export | 1280x800 dark | PASS — WebP batch progressed visibly to `3/5`; cancel control remained reachable in the final toolbar design. | `docs/evidence/export-progress-1280.png` |
| User cancellation during progress | 1280x800 dark | PASS — cancel was clicked while the first/current file was active; after that file completed atomically, status showed `Экспорт отменён · 1 готово · 4 осталось`, retry appeared, exactly one final WebP existed and temporary-export files were zero. | `docs/evidence/export-cancelled-1280.png` |
| Retry after cancellation | 1280x800 dark | PASS — explicit retry exported only the four remaining jobs; final output count was five valid WebP files. An unrelated sentinel file in the destination kept SHA-256 `1615b7d4e92ca81194889e005de2b6a2f66d7699f29d64cd6038179571df65e2`; temporary-export files were zero. | `docs/evidence/export-success-1280.png` |
| Error state | 800x600 dark | PASS — read-only destination produced a visible localized error status and compact retry control without clipping; no output or temporary artifacts existed. | `docs/evidence/export-error-800.png` |
| Compact progress during retry | 800x600 dark | PASS — compact `Отмена · 0/1` control remained visible after search instead of being clipped while the single-file retry was active. | `docs/evidence/export-progress-800.png` |
| Retry/success at compact width | 800x600 dark | PASS — after making the destination writable, retry produced one valid WebP and success status; compact cancel control was visible while the retry was running. | `docs/evidence/export-success-800.png` |

The five final wide WebP outputs were additionally opened with Pillow verification: `valid=5/5`, `bad=[]`. This proves complete readable output files, not merely file existence.

### Automated verification

- `cargo fmt --check`: PASS.
- `cargo test --locked`: PASS — 106 library tests plus 5 integration tests passed, 0 failed.
- `cargo clippy --locked`: exit 0; warnings remain and this is not a zero-warning claim.

### Limits and non-claims

- Cancellation is checked between files, not inside image decode/encode. A cancellation requested during one large file completes that file atomically before stopping the remaining batch.
- Mid-process kill/crash during encoding is outside this gate; atomic temporary naming reduces publication risk but crash orphan cleanup was not tested here.
- The native xdg-desktop-portal folder picker itself could not be driven reliably by synthetic input in the nested harness, so the debug-only destination override was used after real UI confirmation. Export lifecycle behavior after destination selection was real.
- Duplicate-cache invalidation after import/trash/restore was not exercised because this export lifecycle does not mutate library assets or the duplicate-cache input signature; it was not directly relevant.
- No native input-to-paint, continuous-resize or external drag/drop claim is made.

| Area | Status |
| --- | --- |
| Synthetic large export progress | PASS |
| User cancellation during progress | PASS |
| No half-final artifact after cancellation | PASS within between-file cooperative cancellation scope |
| State cleanup and explicit retry | PASS |
| Unrelated destination files preserved | PASS |
| Error state and retry | PASS |
| 800x600 compact evidence | PASS for progress/error/retry/success and responsive control reachability |
| Wide evidence | PASS for progress/cancelled/success |
| Restored 74-asset regression launch | PASS at 800x600 dark and 1280x800 light — `docs/evidence/export-regression-800.png`, `docs/evidence/export-regression-1280.png` |
| Native latency/input-to-paint | BLOCKED/UNSUPPORTED, not claimed |

## Eaglepack archive export lifecycle acceptance — 2026-12-27

### Scope and implementation

This bounded stage closed the remaining explicit Eaglepack archive-export lifecycle gap for the existing `Export as .eaglepack` action. It did not add API capabilities, merge, deploy, force-push, or claim native input-to-paint/external-drag evidence. Raster custom export behavior was preserved and remains covered by the preceding acceptance section.

| Area | Exact implementation | Result |
| --- | --- | --- |
| Background archive lifecycle | `PendingArchiveExport` at `src/main.rs:146` and `archive_export_control`/`pending_archive_export` at `src/main.rs:516-517` retain the selected asset snapshot, destination directory and library root. `src/app_library_tools.rs:262-399` starts export on a background executor, updates progress, exposes cancel, and keeps the complete archive job for explicit retry after cancellation or error. | PASS |
| Read-only export connection | `Library::open_read_only` at `src/library.rs:1916` opens the existing SQLite database read-only for background archive export instead of rerunning library-open recovery/migration side effects. `read_only_library_connection_can_export_eaglepack` at `src/library.rs:11832` covers this path. | PASS |
| Cooperative cancellation | `copy_stream_with_cancellation` at `src/library.rs:1494` checks cancellation inside streaming writes; `export_eaglepack_with_control` at `src/library.rs:2631` also checks before each asset and after ZIP finalization before publication. Cancellation can stop mid-file, but not inside the final central-directory write itself. | PASS within cooperative scope |
| Atomic publication | The archive is written to `.aerie-writing-*` in the destination and published only through existing no-overwrite atomic publication. Cancellation/error drops the temporary file through RAII; no partial final `.eaglepack` is intentionally published. | PASS |
| Collision and error recovery | `unique_export_path` collision recovery is regression-covered in `eaglepack_export_refuses_overwrite_and_precancelled_export_leaves_no_file`; `eaglepack_source_error_preserves_destination_and_retry_recovers` at `src/library.rs:11954` proves missing-source failure leaves no archive/temp artifacts and succeeds after the source is restored. | PASS |
| Toolbar design | Archive cancel/retry controls use the same compact operation-control slot as raster export at `src/app_layout.rs:1530-1564`, with compact labels at narrow widths, localized Russian status, and disabled cancelling state after the cancel click. | PASS |
| Debug harness | `AERIE_TEST_ARCHIVE_EXPORT_DIRECTORY` at `src/app_library_tools.rs:425-448` is debug-build-only and bypasses only the native portal folder-picker step after the real context-menu action. `AERIE_TEST_ARCHIVE_EXPORT_COPY_DELAY_MS` at `src/library.rs:1505-1511` is debug-build-only and was used to slow synthetic writes enough for nested-harness clicks/captures. Neither hook bypasses archive encoding, cancellation, errors, retry or publication; release builds do not use them. | PASS, harness limitation disclosed |

### Regression coverage

`eaglepack_cancel_during_write_retries_and_verifies_content_hash` at `src/library.rs:11852` uses a synthetic noisy image and a write-progress hook to cancel deterministically after real archive bytes have been written, proves no final/temporary archive and unchanged sentinel bytes, retries the whole archive, then verifies `pack.json`, thumbnail entry and SHA-256 equality between the archived original and managed source bytes. This test does not use the debug write-delay hook.

Cancellation retry is intentionally whole-archive retry rather than remaining-file resume: one `.eaglepack` is an indivisible archive, and partially written archive members are never published as resumable state.

### Native GPUI verification

Real nested-Weston GPUI was used with temporary synthetic fixtures. The wide fixture was six 6000x4000 BMP images, about 68.7 MiB each, exported as one archive of about 432 MiB. The compact error/retry fixture used one such BMP. Temporary fixtures were removed afterward and the local library was restored to 74 non-trash assets/about 22 MiB.

| State/journey | Viewport | Result | Evidence |
| --- | --- | --- | --- |
| Progress during real archive export | 1280x800 dark | PASS — toolbar/status showed localized progress `Отмена · 2/6` / `Экспорт Eaglepack · 2/6`; cancel remained reachable. | `docs/evidence/archive-progress-1280.png` |
| User cancellation during writing | 1280x800 dark | PASS — cancel was clicked while the archive was being written; final `.eaglepack` was absent, `.aerie-writing-*` count was zero, retry appeared, and sentinel SHA-256 remained `52b13a46d7c85628721289f3506211eb987f3d857cfa3f590daeab3e75d49a95`. | `docs/evidence/archive-cancelled-1280.png` |
| Retry after cancellation | 1280x800 dark | PASS — explicit whole-archive retry completed. The resulting archive had 19 entries, six `pack.json` images and six thumbnails; all six archived original content SHA-256 hashes matched managed source bytes; no temporary files remained and sentinel hash was unchanged. | `docs/evidence/archive-success-1280.png` |
| Compact progress | 800x600 dark | PASS — compact `Отмена · 0/1` remained visible after search instead of clipping while archive export was active. | `docs/evidence/archive-progress-800.png` |
| Compact cancellation | 800x600 dark | PASS — compact cancellation produced the localized cancelled/retry state; no final or temporary archive existed and sentinel SHA-256 remained `d553bcc4132270f8e257493771476145dedc3cf3c5712cf49801fd763f44fdaa`. | `docs/evidence/archive-cancelled-800.png` |
| Error state | 800x600 dark | PASS — read-only destination produced visible localized `Ошибка Eaglepack · Permission denied` with compact retry; no final or temporary archive existed and sentinel bytes were unchanged. | `docs/evidence/archive-error-800.png` |
| Retry/success at compact width | 800x600 dark | PASS — after chmod made the destination writable, retry completed one valid archive: 4 entries, one image, archived original SHA-256 matched source, no temp files, sentinel unchanged. | `docs/evidence/archive-success-800.png` |
| Restored fixture regression | 800x600 dark and 1280x800 light | PASS — final binary opened the restored 74-asset fixture normally after deleting temporary fixtures. | `docs/evidence/archive-regression-800.png`, `docs/evidence/archive-regression-1280.png` |

### Automated verification

- `cargo fmt --check`: PASS.
- `cargo test --locked`: PASS — 109 library tests plus 5 integration tests passed, 0 failed.
- `cargo clippy --locked`: exit 0; warnings remain and this is not a zero-warning claim.

### Limits and non-claims

- Cancellation is cooperative at streaming-copy boundaries and before publication; it cannot interrupt the ZIP central-directory write or atomic publication once those very small final steps begin.
- Retry rewrites the complete archive from the original selected asset snapshot. It is not partial member resume.
- At that point the `Export selected…` bundle path still performed its additional bundle/eagle-library work through the older synchronous flow; that remaining gap is closed in the following bundle acceptance section.
- The native xdg-desktop-portal folder picker itself could not be driven reliably by synthetic input in the nested harness, so the debug-only destination override was used after real UI confirmation. Archive lifecycle behavior after destination selection was real.
- Debug write delay was used only to make the fast synthetic nested-harness export manually clickable/capturable. No timing, latency, input-to-paint, continuous-resize or external drag/drop claim is made.

| Area | Status |
| --- | --- |
| Synthetic large archive progress | PASS |
| User cancellation during writing | PASS |
| No partial final archive after cancellation/error | PASS within cooperative cancellation scope |
| State cleanup and explicit retry | PASS |
| Archive entries and content hashes | PASS |
| Collision recovery | PASS in regression tests |
| Error recovery | PASS in regression tests and GPUI read-only destination journey |
| Unrelated destination files preserved | PASS |
| 800x600 compact evidence | PASS for progress/cancelled/error/success |
| Wide evidence | PASS for progress/cancelled/success |
| Raster export regression | PASS through existing test suite; raster implementation path unchanged |
| Native latency/input-to-paint/external drag | BLOCKED/UNSUPPORTED, not claimed |


## Bundle and Eagle-library export lifecycle acceptance — 2026-12-27

### Baseline reproduction on exact `c299fd6`

The exact previous head was inspected before changing it. The legacy `Export selected…` path wrote `metadata.csv`, copied originals, wrote `selection.eaglepack` and extracted `eagle-library` synchronously inside the foreground UI update. Because the native portal picker cannot be driven reliably in this nested harness, a temporary uncommitted baseline-only destination override was added to a disposable worktree of `c299fd6`; the export operations themselves were copied unchanged and were not committed to the real branch.

Using two owned synthetic 6000x4000 BMP files (72,000,054 bytes each), the baseline reproduced the problem:

- While the synchronous archive write was still growing, `metadata.csv` and both original BMP outputs were already visible in the destination. The incomplete `.aerie-writing-*` archive grew from 95,221,238 to 137,164,278 bytes across five one-second samples. This is the old partial-bundle state: independent outputs were already published while later bundle components were still incomplete.
- The context menu remained frozen open and there was no cancel/progress control. Typing into search during the synchronous write did not update the visible query. Evidence: `docs/evidence/bundle-baseline-blocked-1280-dark.png`.
- Baseline cancellation was absent by design; this reproduction does not claim that a hidden cancellation path existed.

### Implementation

| Area | Exact implementation | Result |
| --- | --- | --- |
| Background lifecycle | `PendingBundleExport` at `src/main.rs:153` and `bundle_export_control`/`pending_bundle_export` at `src/main.rs:525-526` retain planned jobs, asset count and library root. `src/app_library_tools.rs:316-459` starts work on a background executor, updates progress, supports disabled cancelling state, explicit retry, cancellation and error completion. | PASS |
| Real action routing | `src/app_library_tools.rs:705-727` routes the real post-picker `Export selected…` bundle action to the same lifecycle. The old synchronous bundle/eagle-library branch was removed from this action; `FilesOnly`, standalone CSV and explicit `.eaglepack` behavior remain separate. | PASS |
| Planned output names | `planned_bundle_export_jobs` at `src/app_library_tools.rs:12-60` reserves `metadata.csv`, duplicate-safe original filenames, `selection.eaglepack` and `eagle-library` before writing. `unique_export_path_with_reserved` at `src/library.rs:344-379` prevents collisions both with existing destination files and with other planned outputs. | PASS |
| Job runner | `BundleExportJobKind` at `src/library.rs:425-431` represents only the actual supported bundle outputs: metadata CSV, original managed files, `.eaglepack` and Eagle-compatible `.library`. `export_bundle_jobs_with_control` at `src/library.rs:2792-2874` executes bounded jobs with progress, per-job errors, cooperative cancellation and retry indices. | PASS |
| Cancellation during copies | Original copies use `copy_file_no_overwrite_with_cancellation_and_progress` at `src/library.rs:291-314` and the streaming copy checks cancellation between bounded chunks. Eaglepack and Eagle-library streaming paths receive the same control without double-counting their internal per-asset progress. | PASS |
| Atomic publication | Metadata CSV uses `write_file_no_overwrite` at `src/library.rs:316-338`; originals and `.eaglepack` use no-overwrite temporary-file publication; `eagle-library` is assembled in `.aerie-library-export-incomplete-*` and published with `renameat2(RENAME_NOREPLACE)` on Linux at `src/library.rs:240-268` with a non-Linux prechecked fallback. | PASS |
| Error/collision behavior | Existing files are never overwritten. A missing source or collision fails the affected job, preserves the existing destination bytes and can be retried after the user fixes the destination/source. Unrelated files are not removed. | PASS |
| Retry semantics | Retry restarts only failed/not-yet-executed jobs. Because a bundle is a multi-artifact export rather than one indivisible archive, artifacts already completely published before cancellation remain valid complete outputs; there is no claim of a cross-artifact atomic transaction. Incomplete artifacts and staging directories are removed. | PASS, explicitly scoped |
| Compact/wide UX | Bundle cancel/retry buttons use the existing localized compact operation-control slot at `src/app_layout.rs:1566-1595`; compact labels use `Отмена`/`Повторить`, wide labels use full export wording, and cancellation disables the cancel button. | PASS |
| Localization | Russian bundle progress/cancel/error/success/retry strings were added at `src/i18n.rs:119-126`. | PASS |

### Regression coverage

`bundle_cancel_during_original_copy_retries_and_verifies_all_formats` at `src/library.rs:12261` uses a deterministic write-progress cancellation hook, not the debug write-delay environment variable. It proves:

- cancellation occurs after real bytes are written;
- no partial original file, `.eaglepack`, `eagle-library` or `.aerie*` temporary output remains;
- an unrelated sentinel file is byte-identical;
- retry through `Library::open_read_only` completes the remaining jobs;
- exported original SHA-256 matches managed source bytes;
- `.eaglepack` contains `pack.json`, thumbnail and original entries, and the archived original SHA-256 matches source bytes;
- `eagle-library/images/*.info/*` original SHA-256 matches source bytes and `metadata.json`/`tags.json` exist.

`bundle_collision_and_missing_source_retry_recover_without_overwrite` at `src/library.rs:12413` covers missing-source error/retry, existing-file collision without overwrite, retry after removal, existing `eagle-library` destination preservation, successful retry after removing the collision and absence of `.aerie*` leftovers.

### Real GPUI verification matrix

The application was run in nested Weston/GPUI with owned synthetic BMP fixtures. The 1280x800 dark cancellation captures used debug-only `AERIE_TEST_ARCHIVE_EXPORT_COPY_DELAY_MS` to make fast writes manually clickable; deterministic regression coverage does not depend on that delay. Success/error/retry verification was also run without the delay, so success is not a debug-only claim. The destination override is debug-only and bypasses only the undrivable portal picker after the real context-menu action; all export, cancellation, retry, error and publication behavior is the production path.

| Journey/state | Viewport/theme | Result | Evidence |
| --- | --- | --- | --- |
| Legacy baseline blocking/partial behavior | 1280x800 dark | PASS reproduction — synchronous foreground write, no progress/cancel control, frozen menu/search, partial completed outputs visible while archive temp was growing. | `docs/evidence/bundle-baseline-blocked-1280-dark.png` |
| Bundle progress | 1280x800 dark | PASS — localized toolbar/status progress `Отмена · 1/5` / `Экспорт набора · 1/5` for two large assets. | `docs/evidence/bundle-progress-1280-dark.png` |
| Bundle cancellation during write | 1280x800 dark | PASS — cancel click produced localized cancelled/retry state; metadata and two complete originals were already published, no `.aerie*` temp/staging remained, and no partial `.eaglepack`/`eagle-library` was published. | `docs/evidence/bundle-cancelled-1280-dark.png` |
| Retry after cancellation | 1280x800 dark | PASS — retry completed remaining `.eaglepack`/`eagle-library`; top-level outputs were two BMP originals, `metadata.csv`, `selection.eaglepack` and `eagle-library`; no temporary files remained. | `docs/evidence/bundle-success-1280-dark.png` |
| No-delay wide success | 1280x800 light | PASS — without debug write delay, bundle completed; 7 archive entries, both archived BMP hashes matched sources, both Eagle-library BMP hashes matched sources, no temp files. | `docs/evidence/bundle-success-1280-light.png` |
| Compact progress | 800x600 dark | PASS — compact `Отмена · 2/4` stayed reachable without clipping. | `docs/evidence/bundle-progress-800-dark.png` |
| Compact cancellation | 800x600 dark | PASS — cancellation left only complete metadata/original artifact(s), no `.aerie*` leftovers, and compact retry appeared. | `docs/evidence/bundle-cancelled-800-dark.png` |
| Compact error | 800x600 dark | PASS — read-only destination produced visible localized error/retry state and wrote no outputs. | `docs/evidence/bundle-error-800-dark.png` |
| Compact retry/success | 800x600 dark | PASS — after chmod restored write permission, retry completed all artifacts; archive had 7 entries, both BMP hashes matched in archive and Eagle-library, no temp files. | `docs/evidence/bundle-success-800-dark.png` |
| Compact light success | 800x600 light | PASS — no-delay bundle success in light theme with hash-verified archive/Eagle-library outputs and no temp files. | `docs/evidence/bundle-success-800-light.png` |

### Automated verification

- `cargo fmt --check`: PASS.
- `cargo test --locked`: PASS — 111 library tests plus 5 integration tests, 0 failed. This includes existing raster custom-export and explicit `.eaglepack` cancellation regressions.
- `cargo clippy --locked`: exit 0; warnings remain and this is not a zero-warning claim.

### Limits and non-claims

- A bundle is several independent output artifacts. Cancellation can leave earlier artifacts that were already completely published; those files are valid complete outputs and retry covers only failed/remaining jobs. No half-written file, partial `.eaglepack` or partial `eagle-library` is intentionally published.
- There is no cross-artifact atomic transaction covering every file in a bundle. Such a transaction is not representable as a single filesystem rename without changing the user-visible bundle layout.
- Cancellation is cooperative at bounded streaming-copy boundaries and before publication. It does not interrupt a tiny final ZIP central-directory write or an individual atomic rename/hard-link publication already in progress.
- Retrying after cancellation rewrites the remaining `.eaglepack` and `eagle-library` artifacts as complete artifacts; it does not resume individual archive members.
- The portal folder picker itself remains harness-blocked; the debug destination override was used only after real menu confirmation. No native latency, input-to-paint, continuous-resize or external drag/drop claim is made.
- Raster custom export and explicit `.eaglepack` export were regression-tested through the full suite; no new manual timing comparison is claimed.

| Area | Status |
| --- | --- |
| Baseline blocking/partial reproduction | PASS |
| Background progress/cancel/retry UX | PASS |
| Cancellation during copy | PASS in deterministic regression and real GPUI cancellation journeys |
| Atomic per-artifact publication/staging cleanup | PASS |
| Collision/error/retry | PASS |
| Hash/entry verification | PASS |
| Unrelated destination files preserved | PASS in regression tests |
| 800x600 dark | PASS for progress/cancelled/error/retry/success |
| 800x600 light | PASS for no-delay success |
| 1280x800 dark | PASS for progress/cancelled/retry/success |
| 1280x800 light | PASS for no-delay success |
| Raster/.eaglepack regressions | PASS through full test suite |
| Cross-artifact all-or-nothing bundle transaction | NOT CLAIMED |
| Native latency/input-to-paint/external drag | BLOCKED/UNSUPPORTED, not claimed |
