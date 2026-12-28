# Aerie final end-to-end release audit — 2026-12-28

## Verdict

**Release integration is BLOCKED** by one unresolved fixed-version security advisory in the dependency graph: `RUSTSEC-2026-0724` against `zbus 5.19.0` (fixed in zbus 6.9.0), reached through the Linux GPUI/accessibility/portal stack. Per the release gate, main must not be updated while that advisory remains unresolved.

No critical/data-loss failure was found in the manually exercised supported scope. This audit does **not** claim full Eagle parity, native input-to-paint latency, touch support, external drag-and-drop export, macOS/Windows support, or production readiness.

Audited implementation commit: `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862`.
Base `origin/main`: `1313e0bdb3152744fce3b2a3df61633d47f9cf3c`.
Audit branch: `devin/1798410092-final-release-audit`.
The final branch also contains this report/evidence as documentation-only commits; source code is exactly the audited implementation commit unless a later section says otherwise.

## Scope and evidence rules

Evidence classes used here:

- **A**: exact automated regression at the cited source line.
- **M**: manual real native GPUI/Weston interaction with committed screenshot evidence.
- **B**: reproducible benchmark or process measurement, explicitly labelled by harness scope.
- **S**: static source/diff/dependency inspection.
- **U**: unsupported or blocked; not counted as a pass.

No protected Eagle code or assets were copied into the repository. Eagle public references were used only for visual comparison. All library content used in evidence is synthetic/local and owned by this project.

## Git state, ancestry and diff hygiene

Status at audit: base and HEAD share merge-base `1313e0bdb3152744fce3b2a3df61633d47f9cf3c`; implementation source was five normal commits ahead and zero behind. The final audit branch additionally contains documentation/evidence and CI-trigger commits:

1. `bdcb40f52e062e297cc2af9480555810dda02794` — zero-warning Clippy refactor/gate.
2. `6f5410c35a549531496de46bbd75723a47ce3158` — archive/SQLite dependency security upgrades.
3. `3694be1ebb95245f64ed5c6b70ddffcdd478d01e` — quick-preview localization and stale docs corrections.
4. `18ca4e2e0ea96d016873ed20cac0f3b4fe9b201b` — AA contrast fix.
5. `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862` — 10k library render responsiveness fix.

The implementation diff touches only intended project files: CI, Cargo manifest/lock, README, parity documentation, and Rust source files. The final source commit intentionally changes only `src/library.rs`, `src/main.rs`, `src/app_library_state.rs` and `src/app_layout.rs` for the measured 10k responsiveness defect. No credentials, real account data, generated target output, protected Eagle assets, or unrelated files were found in the tracked diff. Token-like diff hits are validation logic in `src/security.rs`, not embedded secrets. Evidence files are synthetic screenshots/audit outputs under `docs/evidence/release/`.

The branch workflow trigger was expanded to `devin/**` because the available GitHub token could not create a pull request (`Resource not accessible by personal access token`) and branch pushes previously had no hosted CI trigger. This expands CI coverage; it does not weaken or bypass any check.

## Reproducible clean verification

A separate clean clone of exact implementation commit `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862` was built with the locked dependency graph. Results:

| Gate | Result | Measurement |
|---|---:|---|
| `cargo fmt --check` | PASS | wall 1.10 s, max RSS 62,584 KiB |
| `cargo clippy --locked --all-targets -- -D warnings` | PASS | wall 177.26 s, max RSS 911,632 KiB, zero warnings because warnings deny the build |
| `cargo test --locked` | PASS | 111 unit/integration + 5 crate tests passed, 0 failed; wall 269.58 s including compilation, max RSS 1,782,860 KiB |
| `cargo build --release --locked` | PASS | wall 319.58 s, max RSS 1,766,808 KiB |
| `cargo package --locked --list` | PASS for source-package inventory | 149 files listed, exit 0; no installer artifact is claimed |
| `cargo package --locked --no-verify` | PASS for source-package creation smoke | `aerie-0.1.0.crate`, 149 files, 28.9 MiB uncompressed / 27.1 MiB compressed, SHA-256 `f1ae4b01df1b3849a0e5f224d6d2664edde5d0214e68b68c9560a2bf66dd46b0`; `--no-verify` means package creation was smoke-tested but the packaged copy was not separately rebuilt |
| Release binary smoke | PASS | ELF produced at `target/release/aerie`, size 88 MiB, SHA-256 `0466bffb33d473b0b0d879e47b72ac825e27af8ff1eb623b2fda9b458555d997` |

Raw clean-clone logs are committed as `clean-fmt.txt`, `clean-clippy.txt`, `clean-test.txt`, `clean-release.txt`, `clean-package-files.txt`, `clean-package-create.txt`, `clean-release-binary-sha256.txt` and `clean-package-sha256.txt` under `docs/evidence/release/`.

These timings are compile-inclusive clean-clone measurements on this VM, not user-perceived application latency.

## Fixed defects found during this audit

| Defect | Before | After | Evidence |
|---|---|---|---|
| Project Clippy warnings | 22 warnings visible; CI did not deny them | Zero-warning `-D warnings` gate in `.github/workflows/ci.yml`; clean clippy PASS | `bdcb40f`; A/B |
| zip advisories | `zip 6.0.0` affected by GHSA-8hxf-qr8p-62x4, GHSA-9hj8-73fh-9963, GHSA-m665-v7pm-7grj, GHSA-q7v9-x93c-xqv3, RUSTSEC-2026-0367/0368/0369/0429/0545/0547/0548 | `zip 9.10.1`; those entries absent from current OSV result | `6f5410c`; `docs/evidence/release/osv-audit.txt` |
| SQLite advisory | `libsqlite3-sys 0.35.0` affected by RUSTSEC-2026-0459 | `rusqlite 0.44.0` / `libsqlite3-sys 0.41.0`; advisory absent | `6f5410c`; B |
| Mixed English quick-preview edit controls in Russian UI | `B&W`, `Annotate`, crop state labels untranslated | RU strings added and exact native preview screenshot shows localized controls | `3694be1`; `final-wide-preview-open-1280-light.png` |
| Muted light-theme explanatory text contrast | about 4.14:1 or lower on light surfaces | light token `0x68707c`, about 5.0:1 on white; dark token unchanged | `18ca4e2`; A/S |
| Stale parity/README statements | overlay drawer/filter dialog incorrectly listed as missing; Clippy caveat stale | README/parity corrected | `3694be1`; S |
| 10k native search/render starvation | `folder_entries()`/`tag_entries()` repeatedly materialized every full asset row; warm sidebar render measured 1.21–1.80s and input did not land after 70s | narrow JSON-column derivation plus conservative derived-view/sidebar/palette caching and visible-row asset cloning; search `009999` filters 10k→1 and warm sidebar setup measures about 15–46ms | `8c0df5f`; B/M |

## Dependency, license and security audit

License inventory: 966 Cargo metadata packages; every package declares license metadata. Licenses are predominantly MIT/Apache-family. MPL-2.0 appears in dependencies such as cbindgen/colored/dwrote/option-ext/Symphonia. GPL/LGPL strings present in the graph are alternatives after `OR` with permissive licenses, not sole strong-copyleft requirements. Full output: `docs/evidence/release/license-audit.txt`.

Current OSV querybatch covered 965 lockfile packages. Remaining results:

- `RUSTSEC-2026-0724`: `zbus 5.19.0`, CVSS `AV:L/AC:L/PR:L/UI:N/S:U/C:N/I:N/A:H`; **fixed-version unresolved** and therefore the release blocker.
- Unmaintained/informational: `chrono` RUSTSEC-2026-0543, `fxhash` RUSTSEC-2025-0057, `paste` RUSTSEC-2024-0436, `ttf-parser` RUSTSEC-2026-0192, `zbus_names` RUSTSEC-2026-0371, `zvariant` RUSTSEC-2026-0370, `zvariant_derive` RUSTSEC-2026-0372.

The zbus chain is `gpui-kit -> gpui_platform_linux -> accesskit_unix/ashpd/atspi -> zbus 5.19.0`; exact `cargo tree` output is in `docs/evidence/release/zbus-dependency-chain.txt`. The latest published atspi/accesskit_unix lines inspected upstream still require zbus 5.x, so a simple Cargo version bump is not available. No unsafe local fork or semver-incompatible substitution was inserted merely to hide the advisory.

## Architecture, data ownership and security review

### Library data ownership and paths

The library owns its managed objects, thumbnails, metadata and SQLite database. Portable root-relative storage and fail-closed validation are centralized at:

- `src/library.rs:89` `validated_library_join`
- `src/library.rs:115` `rebase_library_path`
- `src/library.rs:120` `portable_asset`
- `src/library.rs:177` `sanitize_portable_file_name`

Atomic/no-overwrite publication and cancellation-aware copying are centralized at:

- `src/library.rs:221` `publish_temporary_file_no_overwrite`
- `src/library.rs:240` `rename_directory_no_overwrite`
- `src/library.rs:279` `copy_file_no_overwrite`
- `src/library.rs:283` cancellation-aware streaming copy
- `src/library.rs:316` `write_file_no_overwrite`

Import entrypoint: `src/library.rs:4962`. Replacement entrypoint: `src/library.rs:4655`. Backup entrypoint: `src/library.rs:2346`; restore: `src/library.rs:2290`.

### Backup/restore integrity

`backup_to_with_control` rejects an existing destination and a destination equal to or inside the library, performs an online SQLite backup, runs `PRAGMA integrity_check`, copies payload files with cancellation checks, verifies asset objects, writes a manifest, then publishes a staged directory. Backup file copy/manifest helpers are `src/library.rs:1458`, `src/library.rs:1565`, `src/library.rs:1580`.

Relevant automated evidence:

- portable cross-root restore and untouched source sentinel: `src/library.rs:11826`
- nested backup rejection and tampered-manifest restore rejection: `src/library.rs:11969`
- legacy absolute-path migration/fail-closed unsafe paths: `src/library.rs:11916`
- online SQLite backup/open-as-library: `src/library.rs:12593`
- explicit replace restore: `src/library.rs:12623`
- interrupted restore staging reconciliation: `src/library.rs:12652`
- restore reopen lock: `src/library.rs:12682`

### Import/replacement interruption safety

Relevant automated evidence:

- interrupted import artifacts reconciled without deleting committed assets: `src/library.rs:11801`
- cancelled managed file copy leaves no partial object: `src/library.rs:11337`
- replacement swaps content/extension/metadata atomically: `src/library.rs:11222`
- reopening recovers interrupted replacement: `src/library.rs:11270`
- symlink/repeated-target Eaglepack rejection before staging: `src/library.rs:11717`
- malformed Eaglepack metadata cleans staging: `src/library.rs:11753`
- traversal names rejected: `src/library.rs:12010`
- high-ratio archive entry rejected without oversized payload: `src/library.rs:11777`
- invalid/absent subtitles preserve existing sidecar: `src/library.rs:12543`
- import cancellation before files: `src/library.rs:12693`
- cancelled Eaglepack import resumes/cleans staging: `src/library.rs:12762`

### Export lifecycle

Raster batch export uses per-job cancellation and atomic publication. Eaglepack/archive and legacy bundle operations now run with progress/cancel/retry control:

- raster export implementation: `src/library.rs:452`; regression `src/library.rs:10992`
- Eagle-library export: `src/library.rs:2675`
- bundle export: `src/library.rs:2791`; cancellation/hash regression `src/library.rs:12300`; collision/missing-source retry `src/library.rs:12452`
- Eaglepack export: `src/library.rs:2869`; cancellation/hash regression `src/library.rs:12137`; source-error retry `src/library.rs:12243`; pre-cancel/no-overwrite `src/library.rs:12054`; read-only source connection `src/library.rs:12113`
- raw versus spreadsheet-safe CSV: `src/library.rs:12034`
- bounded custom raster conversion/no-implicit-upscale/alpha flattening: `src/library.rs:11118`

Important limitation: bundle export is several independent artifacts. Cancellation is atomic per artifact, not a cross-artifact transaction. Fully published earlier files can remain after cancel; failed/remaining jobs are retried. This is documented behavior, not a hidden pass.

### Local API, browser surface and plugins

Local API protections include Origin allowlist `src/api.rs:451`, Host validation `src/api.rs:458`, scoped authorization `src/api.rs:527`, constant-time equal-length token comparison `src/security.rs:96`, atomic 0600 security config writes `src/security.rs:79`, rate limiting and bounded schemas. Tests cover strict HTTP parsing, schema bounds, plugin traversal and MCP mutation scope.

Plugin hooks are explicit-policy/capability gated. The Linux sandbox uses bubblewrap with network/namespaces removed and minimal mounts; runtime output is bounded and process cleanup enforced. Resource limits include `RLIMIT_FSIZE`/`RLIMIT_CPU`/`RLIMIT_NOFILE`/`RLIMIT_CORE` around `src/plugins.rs:639-642`; hook runner starts at `src/plugins.rs:392`. Tests prove output bounds, open-file limits, non-image rejection, path traversal/symlink rejection, timeout/process cleanup and mismatched-image normalization.

Subtitle parsing is strict and bounded at `src/subtitles.rs:13` and `src/subtitles.rs:81`; BOM/overlap/malformed/reversed-cue tests pass.

## Visible capability and control inventory

The complete static extraction is `docs/evidence/release/visible-controls.txt`: 270 button/input/context-menu entries with exact source lines. It is an inventory, not a claim that all 270 were manually clicked. End-to-end entrypoints:

| Surface | Actual controls/capabilities | Source entrypoints | Evidence |
|---|---|---|---|
| Library tools | open/switch library, backup/restore, duplicates all/current/selected, icon, auto-import, shortcuts, local API, cache budget, language, AI consent, pairing code, dependencies, plugins | `src/app_layout.rs:586-777` | automated library/API/plugin tests; sample manual navigation |
| Sidebar/catalog | all/unfiled/untagged/random/trash, smart folders/builder, folder create/protect/move/rename/merge/delete, tags/groups create/order/rename/merge/star/delete, quick access | `src/app_layout.rs:429`, compact rail `src/app_layout.rs:221` | compact folder selection PASS (`final-compact-folder-selected-800-dark.png`); folder create/delete manual evidence retained in interaction artifacts |
| Toolbar | cancel/resume import, cancel/retry raster/archive/bundle exports, search scope, URL, folder import, theme, order/direction, kind/rating/color, AI, sort, layout, zoom, filters, overflow | `src/app_layout.rs:1529` | export lifecycle prior gates + compact filter/search manual PASS |
| Advanced filters | scrollable dialog, color accuracy, exact rating, shape, annotations, fonts, cameras, exclude/include modes, duration/size/BPM/camera/note/URL/dimensions/dates, Reset/Apply/Close, removable active pills | `src/app_layout.rs:2029`, pills `src/app_layout.rs:1985`, dialog `src/app_overlays.rs:4` | exact-rating 5 PASS: dialog/applied/pill removal screenshots |
| Grid/browser | image-first masonry/grid/list layouts, noncropping artwork, stable metadata, selection, ctrl multi-select, Ctrl+A, drag organization onto sidebar folders/tags | render root `src/main.rs:1530` | `final-multiselect-1440-light.png`, `final-keyboard-select-all-1440-light.png`; direct sidebar drag not fully proven |
| Inspector | preview, metadata, rename, rating, tags, folders, pin/cover, notes/comments, export/open, plugin view, media playback, edit operations, duplicate/trash/delete | `src/app_layout.rs:3106` | wide docked and compact overlay PASS |
| Compact navigation | menu button opens focus-trapped drawer, folder/tag/smart navigation, Enter/Space activation, Esc close/focus restore | `src/app_layout.rs:4193` | `final-compact-navigation-800-dark.png`; folder selection count changed 24→6 |
| Compact inspector | true overlay drawer below 1100 px, close button/backdrop/Esc, wide layout remains docked | `src/app_layout.rs:4267` | `final-compact-inspector-open/closed-800-dark.png`, `final-wide-inspector-open-1280-light.png` |
| Quick preview | zoom out/in, actual/fit, grayscale, annotate, crop, media controls, PDF navigation, thumbnail strip | `src/app_preview.rs:594` | `final-wide-preview-open-1280-light.png`; localized controls visible |
| Context menus | open/reveal/duplicate/replace/subtitles, copy file/path/name/link/base64/image/thumbnail, tags/folders organization, ratings, thumbnail operations, rotate/flip/WebP/combine, exports, similar, trash/restore | `src/app_context_menus.rs:6`, `src/app_context_menus.rs:208` | wide menu open PASS; only representative items manually exercised, full menu remains PARTIAL |
| Dialogs/overlays | quick search, shortcut editor, dependencies, password, replacement confirmation, specified export | `src/app_overlays.rs:112`, `360`, `570`, `676`, `794`, `872` | shortcut/search samples in prior gates; full matrix PARTIAL |

## Native UX evidence matrix

All final matrix screenshots were captured from the exact freshly rebuilt debug binary at implementation commit `8c0df5f` in nested Weston/GPUI, scale 1, using the same curated synthetic 24-asset visual fixture unless stated otherwise.

| Viewport/theme | Evidence | Result |
|---|---|---|
| 800×600 light/dark compact home | `final-home-800-light.png`, `final-home-800-dark.png` | PASS; toolbar/search reachable, compact rail visible |
| 1280×800 light/dark wide home | `final-home-1280-light.png`, `final-home-1280-dark.png` | PASS; docked navigation, image-first grid |
| 1440×900 light/dark wide home | `final-home-1440-light.png`, `final-home-1440-dark.png` | PASS |
| Compact navigation/folder selection | `final-compact-navigation-800-dark.png`, `final-compact-folder-selected-800-dark.png` | PASS; folder count changed to 6 |
| Compact exact-rating filter | `final-compact-filter-rating5-dialog-800-dark.png`, `final-compact-filter-rating5-applied-800-dark.png`, `final-compact-filter-pill-removed-800-dark.png` | PASS; dialog shows `Рейтинг=5`, applied count 1 in folder, pill removal restores 6 |
| Compact search | `final-compact-search-urban-800-dark.png` | PASS for Latin input; `urban` → 1 result |
| Compact inspector overlay | `final-compact-inspector-open-800-dark.png`, `final-compact-inspector-closed-800-dark.png` | PASS; Ctrl+Alt+2 eventually toggled and Esc closed; first synthetic keypress was occasionally swallowed by the nested harness and is not counted as an app defect without reproduction |
| Wide inspector/preview/context menu | `final-wide-inspector-open-1280-light.png`, `final-wide-preview-open-1280-light.png`, `final-wide-context-menu-1280-light.png` | PASS |
| Multi-select and Ctrl+A | `final-multiselect-1440-light.png`, `final-keyboard-select-all-1440-light.png` | PASS; inspector shows 2 then 24 selected |
| Layout modes 1280×800 light | `final-layouts-contact-1280-light.png`, individual grid/waterfall/justified/list screenshots plus `final-waterfall-scrolled-1280-light.png` | PASS; all four layouts and waterfall scroll render correct noncropping synthetic artwork |

Visual comparison against public Eagle references: the current composition is materially closer to the Eagle asset-browser shape—quiet left navigation, one-line toolbar, central noncropping image-first masonry, restrained metadata, useful inspector—without copying protected assets. Remaining differences include less polished iconography/spacing, incomplete deep theme accents, incomplete localization, and missing full Eagle feature breadth. This is a bounded visual acceptance pass, not full design parity.

## Scale, CPU/RSS and performance

The final scale fix is traceable in source: narrow folder/tag derivation is `src/library.rs:3678` and `src/library.rs:3978`; active-assets caching is `src/app_library_state.rs:244-319`; conditional duplicate computation is `src/app_library_state.rs:320-332`; signature-gated reload is `src/app_library_state.rs:1391` plus `src/app_library_state.rs:3`; sidebar stats caching is `src/app_layout.rs:344`; visible-row sharing starts at `src/app_layout.rs:2688`.

Measurements are explicitly labelled:

| Measurement | Result | Scope |
|---|---|---|
| Duplicate scan cache harness, 10k assets ×3 passes | before 12,822.543 ms; after 2.416 ms; correctness PASS; 5,307.1× | **algorithmic render-path harness only, not native input-to-paint** |
| Release import/query benchmark, 1k 32×32 PNGs | import 7,746 ms total / 7,746 µs per asset; `assets()` p50 26,058 µs, p95 29,332 µs; library 9,102,497 bytes | CLI/library benchmark, not GUI paint |
| Release import/query benchmark, 10k 32×32 PNGs | import 69,012 ms total / 6,901 µs per asset; `assets()` p50 302,913 µs, p95 360,768 µs; library 53,054,923 bytes | CLI/library benchmark, not GUI paint |
| Native 10k debug launch | latest API ready 1,128 ms; final runs 1,120–1,349 ms | local HTTP readiness only, not first paint |
| Native 10k render root cause, before | warm sidebar render 1,213.69–1,803.41 ms and first render 3,287.94 ms; `folder_entries()`/`tag_entries()` each consumed roughly 750–900 ms by materializing all full asset rows | temporary instrumentation in nested Weston debug build |
| Native 10k render, after | first active-assets compute 28.51 ms, cache hits 0.02–0.04 ms; first sidebar setup 45.72 ms, warm setup 14.78–45.95 ms | temporary instrumentation in nested Weston debug build |
| Native 10k input/CPU, before | synthetic search input did not land after 70 s; process CPU time matched wall time for the observation | real nested-Weston debug app |
| Native 10k input/CPU, after | `009999` visibly filtered 10,000 assets to `bench-009999.png`/1 asset; cumulative process CPU TIME stayed flat at 2 s through the final eight 0.5 s samples, RSS about 242 MiB | real nested-Weston debug app; not a latency percentile |
| Native 10k visible grid | populated grid captured in `final-10k-grid-1280-light.png`; precise first-frame timestamp unavailable | PARTIAL/BLOCKED for first-frame timing, PASS for visible populated grid |

Raw benchmark output: `docs/evidence/release/scale-benchmarks.txt` and `docs/evidence/release/final-10k-measure.txt`. Native 10k screenshots: `final-10k-grid-1280-light.png`, `final-10k-search-1280-light.png`; the search screenshot visibly contains query `009999` and one result.

## Keyboard, accessibility, touch and platform limitations

- PASS bounded: Ctrl+A selection, Ctrl/Ctrl-click multi-select, Ctrl+F search in normal library, Ctrl+Alt panel shortcuts after nested-focus warmup, Enter/Space activation and Esc close/focus restore in compact navigation.
- PARTIAL: visible focus exists in compact navigation, but no screen-reader tree validation, complete tab-order audit, reduced-motion audit, or full keyboard-only workflow matrix was performed.
- PARTIAL/BLOCKED: synthetic Unicode injection through xdotool remains unreliable. Physical Russian-layout input previously entered `природа` and filtered correctly, but there is no robust final automated Unicode matrix. Do not treat synthetic xdotool Unicode failure alone as an app defect.
- UNSUPPORTED: no touch/pointer-gesture evidence; touch is not claimed.
- UNSUPPORTED for release: macOS/Windows builds.
- BLOCKED: real input-to-paint p95/p99; no presentation-timestamp harness exists.
- BLOCKED/PARTIAL: xdg portal picker/external drag paths exist where the platform provides them, but synthetic portal interaction and dragging files out of the app were not proven in this harness. No external-drag claim is made.

## Failure, recovery and clean restart evidence

Automated regression evidence covers interrupted import/export/replacement/restore, malformed archives, symlink/path traversal, missing source, collision, cancellation and retry. Manual/export evidence from prior exact lifecycle gates remains in `docs/audit-1227.md` and its screenshots. The current audit re-ran the full 116-test regression after those changes. No unrelated destination sentinel loss was observed in the lifecycle tests.

Clean-restart persistence is covered for preferences, thumbnail background, portable library reopening, replacement reconciliation and backup restore. Compact/wide native applications were repeatedly killed and relaunched during screenshot capture without database corruption; this is a smoke observation, not a power-loss fuzz test.

## README and release-notes accuracy

README now accurately states the zero-warning Clippy gate, removes stale claims about missing drawer/filter UI and links the release-candidate draft. `docs/parity.md` accurately describes the wide docked inspector, narrow overlay drawer, compact navigation drawer and advanced-filter dialog, while still marking deep accent customization and broader parity gaps incomplete.

`docs/release-notes-draft.md` is intentionally labelled draft/not approved. It accurately lists included hardening, exact verification and known limits, including the zbus release blocker. It is not a release announcement and does not claim full Eagle parity.

## Final acceptance matrix

| Area | Status | Exact evidence/location |
|---|---|---|
| Git ancestry/diff hygiene | PASS | merge-base `1313e0b`; five scoped normal source commits; no secrets/generated target output/protected assets |
| Capability/control inventory | PASS as inventory | `docs/evidence/release/visible-controls.txt` (270 entries) |
| Clean format/clippy/test/build/package inventory+creation smoke | PASS | clean-clone table above |
| Automated regression suite | PASS | 111+5 passed, 0 failed exact implementation commit |
| Library portable storage/path containment | PASS | `src/library.rs:89`, `115`, `120`, `177`; tests `11826`, `11916` |
| Backup/restore integrity | PASS | `src/library.rs:2346`, `2290`; tests `11826`, `11969`, `12593`, `12623`, `12652`, `12682` |
| Interrupted import/replacement recovery | PASS | tests `11337`, `11222`, `11270`, `11801`, `12693`, `12762` |
| Archive/Eaglepack cancellation/retry/hash safety | PASS | `src/library.rs:2869`; tests `12054`, `12113`, `12137`, `12243` |
| Legacy bundle cancellation/retry/hash safety | PASS with explicit per-artifact limit | `src/library.rs:2791`; tests `12300`, `12452` |
| Raster export cancellation/retry | PASS | `src/library.rs:452`; test `10992` |
| CSV formula-safety mode | PASS | test `12034` |
| Managed import/archive traversal and decompression protection | PASS | tests `11717`, `11753`, `11777`, `12010` |
| API authentication/scope/host/origin/schema hardening | PASS bounded automated | `src/api.rs:451`, `458`, `527`; API tests in clean run |
| Plugin sandbox/resource bounds | PASS bounded automated | `src/plugins.rs:392`, `639-642`; plugin tests |
| Wide/compact visual matrix 800/1280/1440 light+dark | PASS bounded | final-home PNG set |
| Compact navigation/folder/filter/search/inspector flows | PASS bounded | final-compact PNG set |
| Wide inspector/preview/context menu | PASS bounded | final-wide PNG set |
| Selection/multi-select/Ctrl+A | PASS bounded | final multiselect/select-all PNGs |
| Full manual exercise of all 270 controls | PARTIAL | representative end-to-end controls manually exercised; inventory exists but not every control clicked |
| Context-menu complete behavior | PARTIAL | menu opens; many operations have tests/prior gates, not every nested item manually clicked |
| Preview/editing breadth | PARTIAL | image preview PASS; crop/annotate controls visible; broad editing correctness automated but not every media/editing path manually exercised |
| Drag/drop import and sidebar organization | PARTIAL | OS drop/paste/organization implemented; external drag and full synthetic drag matrix not proven |
| Accessibility | PARTIAL | focus trap/visible focus/keyboard subset; no screen reader or full tab-order audit |
| Localization | PARTIAL | primary RU controls localized; nested/dynamic strings incomplete |
| Unicode input | PARTIAL/BLOCKED | physical-layout Russian input previously PASS; synthetic final matrix unreliable |
| Scale 10k browsing/search | PASS bounded | populated grid visible; `009999` search visibly filters to 1 asset; render/CPU measurements in `final-10k-measure.txt` |
| CPU/RSS measurement | PASS as bounded observation | native 10k samples in this report; debug build, not optimized-release GUI |
| Native input-to-paint p95/p99 | BLOCKED | no presentation timestamp harness |
| Touch | UNSUPPORTED | no touch device/harness proof |
| 1920×1080/HiDPI final matrix | UNSUPPORTED in this audit | not claimed as release-supported evidence |
| xdg portal picker/external drag proof | BLOCKED/PARTIAL | platform paths exist; synthetic harness cannot prove end-to-end external drag |
| License audit | PASS with notice-preservation obligations | `license-audit.txt` |
| Dependency security | **BLOCKED** | `zbus 5.19.0` RUSTSEC-2026-0724 remains; `osv-audit.txt`, `zbus-dependency-chain.txt` |
| Release notes | PASS as accurate draft / release approval BLOCKED | `docs/release-notes-draft.md`; draft explicitly not approved while zbus gate remains |
| Main integration | **BLOCKED** | required by owner gate because fixed-version security advisory remains unresolved |

## Artifact integrity

`docs/evidence/release/artifact-sha256.txt` contains SHA-256 hashes for the committed evidence artifacts. The report file's own hash is reported in the final session response because embedding it inside itself would be self-referential.

## Bottom line

The scoped product is substantially safer and more complete than the base main commit: zero-warning lint, current zip/SQLite dependencies, verified export lifecycles, portable backups, localized preview controls, AA contrast correction, a measured 10k responsiveness fix, and real compact/wide visual evidence are in place. Nevertheless, the finite release gate correctly stops at the unresolved zbus fixed-version advisory. The safe branch should be retained and integration deferred until the GPUI/accessibility/portal dependency chain provides a zbus-6-compatible path or a reviewed minimal backport is deliberately accepted.
