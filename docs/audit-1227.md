# DAY-AUDIT-1227 closeout

Verified implementation head: `c659618` (`feat: preserve attribution and license metadata`). The documentation/report update after it is documentation-only, so `c659618` is the exact code/data snapshot being assessed. Baseline requested by the owner audit: `fc81e8d`.

Validation host: Linux x86_64, Rust 1.100.0, nested Weston/GPUI desktop, Chromium extension test harness, synthetic fixtures only. No real personal files, destructive tests outside temporary roots, external protected media, paid resources, deployments, merges, force-pushes or new sessions were used.

## Verification summary

| Area | Status | Verified result |
|---|---|---|
| Local API hardening | PARTIAL | Opt-in API, exact loopback Host checks, extension/browser Origin constraints, installation-bound read/mutate tokens, extension pairing code, scoped extension tokens, Admin-only file-path import/mass trash/reveal routes, header-only bearer tokens, JSON object/content-type enforcement, body caps, per-minute rate limits, strict schemas for high-risk sensitive routes and a 24-active-request concurrency bound are implemented. Verified live: no token `401`, hostile Host `403`, invalid sensitive payload shape `400`. Exhaustive schemas for every route, service-wide per-request deadlines/cancellation/Slowloris protection and interactive per-operation approval challenges remain incomplete. |
| Browser extension security | PASS | Manifest uses `activeTab` plus local-loopback host permissions rather than broad URL access. Pairing probes 41595/41695/41795, validates the running app through `/api/health`, requires the desktop pairing code and stores an installation-bound extension token. Capture and batch scan are explicit user actions. Synthetic local fixture batch import completed 3/3 in Chromium. |
| Archive and URL import hardening | PARTIAL | Eaglepack/ZIP preflight covers entry count, compressed/uncompressed size, compression ratio, duplicate central-directory names, symlinks, unsafe paths and unsupported modes; extraction is staged with cleanup/recovery. URL import blocks credentials, non-HTTPS by default, private/internal IP literals and DNS resolutions, unbounded redirects and oversized downloads; loopback fixtures require explicit opt-in. Mid-file cancellation/resume, item-level archive progress and insufficient-disk behavior are not complete. |
| Plugin security | PARTIAL | Plugins are disabled until explicitly enabled in mode-0600 policy, manifest paths are canonicalized, symlink escape is denied, thumbnail hooks require both manifest capability and policy opt-in, hook environment is minimal, output is bounded/concurrently drained, deadlines kill the child process group, static pages use CSP and a separate localhost origin. Hook supervision is not filesystem/network sandboxing and no per-plugin isolated session/origin exists yet. |
| Plugin media compatibility | PASS | Browser plugins can render thumbnails without query-string secrets: `/api/` image URLs are fetched with the read bearer token and replaced with object URLs; direct `thumbnailBlob()`/`thumbnailObjectURL()` helpers exist. Verified visually with real thumbnails in the library-summary plugin. |
| Backup/restore consistency | PASS | Backup uses SQLite online backup, staged copies, integrity verification and a format manifest. Restore verifies backup/staged database integrity, requires explicit destructive confirmation in the UI, uses staging/rollback/recovery markers and has an in-process restore lock preventing accidental recreation of the target during the rename window. Unit coverage includes restore replacement/reconciliation/lock. Cross-process concurrency, cancellation and insufficient-disk cases remain only partially covered. |
| Attribution/license metadata | PASS | `Asset` persists bounded attribution/license metadata through SQLite migration, Eagle `.library` metadata import, Eaglepack export, extension `batchSave` and inspector display. Regression fixture verifies `Synthetic Example Author` / `CC0-1.0` survive import, database reload and export. |
| CLIP download/offline behavior | PASS | No automatic first-query model download. The UI exposes approximate size, license and source before consent; existing complete caches work offline without consent; otherwise a deterministic normalized 512-dimensional mock is used and explicitly exposed as `deterministic-offline-mock-v1`. Live status on the test machine: `fastembed-clip-vit-b32`, `offlineMock:false`, `cacheReady:true`, `downloadConsent:false` because the cache pre-existed. |
| Disk budgets/cache eviction | PASS | Generated animation/video/grayscale/Office conversion caches have an explicit persistent budget (256 MiB/1 GiB/4 GiB), least-recently-modified eviction, startup enforcement and a unit test proving managed originals are untouched. |
| Missing dependency recovery UX | PARTIAL | The desktop exposes FFmpeg, Poppler, LibreOffice and Node.js install state plus exact install commands in **Library tools → Dependencies…**; video/PDF/Office fallback messages identify the affected capability and recovery command. All dependencies are installed on the validation host, so missing-state rendering is code/unit reviewed but not visually simulated. |
| GPUI modularization | PARTIAL | Incremental extraction started without cosmetic rewrite: shortcut specifications moved to `src/shortcuts.rs`, interface theme/color logic to `src/theme.rs`, persisted preferences shape to `src/settings.rs`, dependency inventory to `src/system_dependencies.rs`, localization table/state to `src/i18n.rs`. `src/main.rs` is still about 14.8k lines and requires deeper import/navigation/preview/transport extraction. |
| Localization/accessibility/high-DPI | PARTIAL | Initial persistent English/Russian localization is implemented and visually verified across primary navigation, library tools and import controls; system locale selects the default when no preference exists. At 1280×800 the inspector is responsively suppressed and toolbar controls switch to compact labels, eliminating the observed clipping. A scale-2 Weston capture of a 10k library is committed. Systematic accessibility semantics, focus/contrast audit and complete translation coverage remain incomplete. |
| Import progress/cancel/resume | PARTIAL | Imports expose cooperative file-granularity progress in the toolbar, a cancel button and exact skipped-file tracking. After cancellation a `Resume import` button imports only files that were not started. Cancellation is cooperative rather than instantaneous mid-file, nested archive/container imports do not expose item-level progress, and insufficient-disk behavior remains unverified. |
| Documentation truthfulness | PASS | README and parity matrix describe opt-in security, token usage, strict-route coverage limits, plugin non-sandboxing, backup/restore, cache budgets, offline CLIP behavior, dependencies/recovery UX, attribution/license preservation, Linux-only validation and remaining limitations. Roadmap entries already implemented were removed. |
| Runnable CI definition | PASS | `.github/workflows/ci.yml` exists and runs format, locked Clippy, locked tests and uploads the test log on Ubuntu. It does not use `-D warnings` because Clippy currently exits 0 with warnings. |
| Hosted CI result | PARTIAL | Real GitHub Actions runs completed green for `ac9d3b1` (12m33s), `352a51d`, `aef8ddd`, `7304f99`, `eb0be7a`, `3cd7e30`, `5777ccd` and `5be2146` (11m39s). The run for `9b5c04e` was still in progress at the time of local verification, and `c659618` had not yet been pushed when this report was written; no green result is claimed for those heads yet. |
| Workflow evidence | PASS | Synthetic workflow captures are committed under `docs/evidence/`: extension batch import, desktop library/security tools, plugin host with authorized thumbnails, Russian localization, responsive 1280×800 viewport, 10k desktop grid and scale-2 high-DPI 10k grid. |
| Import/query benchmark | PARTIAL | Release-binary 1k/10k/50k synthetic import/query measurements are below. UI scroll/frame timing and complete machine-level CPU/RAM telemetry for 50k were not measured. |
| Release artifact size | PASS | `target/release/aerie` builds successfully as a stripped Linux x86_64 ELF. Exact size on this host: 87 MiB. `target/release/aerie-bench`: 17 MiB. |

## Workflow evidence

![Synthetic extension batch import](evidence/workflow-extension-capture.png)

![Desktop library and security tools](evidence/workflow-library-tools.png)

![Isolated plugin host with authorized thumbnails](evidence/workflow-plugin-host.png)

![Russian localized desktop chrome](evidence/workflow-russian-ui.png)

![Responsive 1280×800 viewport](evidence/workflow-1280x800.png)

![10k asset desktop grid](evidence/workflow-10k-grid.png)

![Scale-2 high-DPI 10k asset desktop grid](evidence/workflow-hidpi-10k.png)

## Benchmarks

Benchmark binary: `target/release/aerie-bench`, 17 MiB, built with `cargo build --release --bin aerie-bench`. Fixture: unique synthetic 32×32 PNG files in `/tmp`; no external or personal content. The benchmark measures managed import, 25 repeated full asset queries, final library bytes and `/usr/bin/time -v` process data where captured. Full asset queries intentionally read/deserialise every asset and therefore are not a virtualized UI scrolling benchmark.

| Fixture | Wall import | Throughput | Per asset | Query p50 | Query p95 | Library size | Peak RSS | User CPU | System CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 PNGs | 7.20 s | 139 assets/s | 7,200 µs | 2,661 µs | 11,679 µs | 9,410,113 B | 17,856 KiB | 32.55 s | 0.72 s |
| 10,000 PNGs | 69.39 s | 144 assets/s | 6,938 µs | 31,021 µs | 33,327 µs | 55,731,866 B | 54,764 KiB | 328.05 s | 7.52 s |
| 50,000 PNGs | 379.95 s | 132 assets/s | 7,598 µs | 177,993 µs | 197,851 µs | 258,999,035 B | not captured | not captured | not captured |

10k isolated desktop smoke measurements:

| Build/mode | Measurement | Result |
|---|---|---:|
| Debug, scale 1 | API health readiness after launch | 334 ms |
| Debug, scale 1 | RSS after visible grid render | about 243–253 MiB |
| Debug, scale 2 | RSS after visible grid render | 275,452 KiB |
| Release, scale 2 | API health readiness after launch | 342 ms |
| Release, scale 2 | RSS about 2 s after health readiness | 233,568 KiB |

Interpretation: import throughput is approximately linear in this fixture; full asset query time also grows approximately linearly. API-health readiness is not a first-frame or input-latency benchmark, and these numbers do not establish virtualized UI scrolling p95 at 50k assets.

## Local verification at c659618

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo test` | PASS, 71 library tests + 1 binary test / 0 failed |
| `cargo clippy --locked --all-targets` | PASS, exit 0, 15 warnings remain |
| Release `aerie` build | PASS, stripped ELF, 87 MiB |
| Live API no-token check | PASS, `401` |
| Live API hostile Host check | PASS, `403` |
| Live invalid sensitive payload check | PASS, `400` schema error |
| Plugin host thumbnail rendering | PASS, visually verified |
| Synthetic extension batch import | PASS, 3 imported / 0 failed |
| Neural status | PASS, CLIP cache active; offline mock available when cache/consent absent |

## Remaining blockers and next implementation slices

1. P0/P1: exhaustive per-route schema validation, service-wide request deadlines/cancellation/Slowloris protection and explicit interactive approval challenges for sensitive mutations.
2. P0/P1: true optional plugin sandboxing or clearer hard refusal of unsafe execution outside a sandbox; per-plugin session/origin isolation.
3. P1: item-level archive/backup progress, mid-file cancellation and insufficient-disk verification; ordinary file import now has basic cooperative progress/cancel/resume.
4. P1: continue modularizing `src/main.rs` into import manager, navigation/selection, preview/transport, plugin/settings and testable reducers.
5. P1: complete RU/EN translation coverage, accessibility semantics/focus/contrast and keyboard focus audit.
6. P1/P2: UI scroll/frame p95 benchmark at 10k/50k, first-frame/input latency and complete machine-level CPU/RAM telemetry; 50k import/query data exists but is not a scrolling benchmark.
7. P2: update this report with real hosted CI conclusions for `9b5c04e` and `c659618` after GitHub finishes; do not treat the workflow definition itself as a green result.
