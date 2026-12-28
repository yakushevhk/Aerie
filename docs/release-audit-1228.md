# Aerie final end-to-end release audit — 2026-12-28

## Verdict

**Release integration remains BLOCKED** because the live OSV/RustSec advisory metadata still flags `RUSTSEC-2026-0724` for `zbus 5.19.1` (metadata currently lists only zbus 6.9.0 as fixed while rustsec/advisory-db PR #3841 is open). The compatible upstream 5.19.1 backport is applied and its source/changelog verify the actual unknown-header/unknown-flag fix, but per the release gate main must not be updated while the scanner still flags the advisory.

No critical/data-loss failure was found in the manually exercised supported scope. This audit does **not** claim full Eagle parity, compositor presentation timestamps, touch support, external drag-and-drop export, macOS/Windows support, or production readiness.

Audited production implementation/dependency commit: `8190f30efbccb0f3e0e9e99a6e30b7792501b25f`; exact local validation is reported below. Application runtime source is unchanged from `a35ed7fbef18c63d6d72f885b8de30749253f384` except for the zbus 5.19.1 lockfile backport. The original implementation audit began at `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862`.
Base `origin/main`: `1313e0bdb3152744fce3b2a3df61633d47f9cf3c`.
Audit branch: `devin/1798410092-final-release-audit`.
The final branch also contains this report/evidence as documentation-only commits; production runtime source is exactly the audited implementation commit unless a later section says otherwise.

## Scope and evidence rules

Evidence classes used here:

- **A**: exact automated regression at the cited source line.
- **M**: manual real native GPUI/Weston interaction with committed screenshot evidence.
- **B**: reproducible benchmark or process measurement, explicitly labelled by harness scope.
- **S**: static source/diff/dependency inspection.
- **U**: unsupported or blocked; not counted as a pass.

No protected Eagle code or assets were copied into the repository. Eagle public references were used only for visual comparison. All library content used in evidence is synthetic/local and owned by this project.


## Correction round: semantic controls and native latency

This section supersedes the earlier correction-stage gaps for control coverage, 1920/scale-2 evidence and input latency. The semantic/latency production baseline is commit `a35ed7fbef18c63d6d72f885b8de30749253f384`; the later zbus 5.19.1 lockfile backport is validated separately below.

### Semantic click-through matrix

The committed matrix contains an individual row for each of the 270 statically inventoried controls: **227 pass, 7 disabled, 36 unsupported, 0 fail**. Pass is deliberately narrow: a semantic click was dispatched through gpui-kit test support and observable application state changed; inputs pass when the click focused them and typed text entered input state. It is not a complete functional correctness proof. Disabled rows are visible-but-disabled in the tested state; unsupported rows honestly require external pickers, browsers, AI/model/network capabilities, playback devices, or a scene outside the deterministic 1280×800 matrix. Dynamic compact folder/tag rows are not part of the static 270-ID inventory, but the dedicated 800×600 regression opens the drawer, verifies semantic Button roles and visibility, scrolls to a tag row, activates folder/tag rows, verifies Escape close/focus behavior and enters `natureприрода` into search.

Evidence: `semantic-control-matrix.json`, `semantic-control-matrix.md`, `visible-controls.txt`; implementation references `src/semantic_tests.rs`, compact opener/trap `src/app_layout.rs:270` and `src/app_layout.rs:4364-4371`, context-menu semantics `src/app_context_menus.rs:18`, input labels `src/app_overlays.rs:209-210`.

### Native 10k input-to-captured-pixel matrix

| viewport | scale | state | samples | missed | p50 ms | p95 ms | p99 ms | min ms | max ms | mean ms | input bracket p50/max ms |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 36/36 | 0 | 52.661 | 84.742 | 85.890 | 36.402 | 86.316 | 56.969 | 1.740/12.945 |
| 800×600 | 1 | warm | 36/36 | 0 | 51.040 | 69.679 | 82.604 | 34.009 | 88.173 | 53.588 | 2.388/7.724 |
| 1280×800 | 1 | cold | 36/36 | 0 | 77.567 | 125.356 | 142.382 | 44.360 | 151.392 | 80.635 | 1.855/8.722 |
| 1280×800 | 1 | warm | 36/36 | 0 | 66.992 | 84.821 | 95.911 | 45.580 | 96.872 | 69.480 | 2.415/10.629 |
| 1920×1080 | 1 | cold | 36/36 | 0 | 84.166 | 129.537 | 143.878 | 48.017 | 150.270 | 85.540 | 2.587/6.842 |
| 1920×1080 | 1 | warm | 36/36 | 0 | 77.926 | 112.726 | 148.358 | 51.627 | 155.564 | 81.784 | 2.455/4.505 |
| 1280×800 | 2 | cold | 36/36 | 0 | 95.489 | 126.616 | 135.702 | 55.234 | 139.611 | 96.904 | 1.754/4.266 |
| 1280×800 | 2 | warm | 36/36 | 0 | 89.880 | 126.146 | 136.494 | 64.316 | 141.141 | 94.721 | 1.954/9.750 |

Full per-repetition data, per-key samples, exact binary hash, input-bracket uncertainty and capture diagnostics are in `input-latency-matrix.json`; human-readable tables are in `input-latency-summary.md`; stdout is `input-latency-run-log.txt`; command/exit metadata is `input-latency-exit.txt`; all 24 final full-window PNGs are committed as `input-latency-*-screen.png` and hashed in `artifact-sha256.txt`. The measured exact implementation commit was clean `a35ed7fbef18c63d6d72f885b8de30749253f384`; the only later source commit removes test-harness diagnostic output and does not change production runtime code.

Method and boundaries: real release GPUI binary in nested Weston/X11; synthetic 10,000-asset library; progressive query `bench-000000`; 12 keys/run; 300 ms spacing; three repetitions for each cold/warm state. Input time is bracketed by persistent xdotool write/`getactivewindow` acknowledgement. Paint time is the first glyph-like RGB frame diff inside the search-input crop. This is input-to-captured-screen-pixel-change under an instrumented nested compositor, not compositor presentation time or hardware scanout. The scale-2 row is nested Weston scale factor 2 at 2560×1600 physical pixels, not physical HiDPI hardware. No latency target was supplied, so the matrix is reported as measurement evidence rather than pass/fail performance acceptance.

### Folder/tag, keyboard and layout corrections verified in this round

- Sidebar/library rows and context-menu items now expose deterministic test-support IDs, Button/MenuItem roles and labels; scroll containers are scrollable in compact navigation and folder/tag management (`src/app_layout.rs:525`, `src/app_layout.rs:1083`, `src/app_layout.rs:1301`, `src/app_layout.rs:4364-4371`).
- Inspector action/copy/tag rows wrap instead of clipping (`src/app_layout.rs:3444`, `src/app_layout.rs:3469`, `src/app_layout.rs:3517`, `src/app_layout.rs:3542`, `src/app_layout.rs:3820`).
- Compact navigation has a keyboard-focusable opener, focus trap, Escape close/focus restore and Enter/Space activation (`src/app_layout.rs:270-303`, `src/app_layout.rs:4364-4371`).
- Video thumbnails retry at timestamp zero so short clips do not lose poster frames (`src/library.rs:9542`), preview media surfaces have stable dimensions, and inactive seek buttons are honestly disabled (`src/app_preview.rs:990`, `src/app_preview.rs:1184`).
- Current real compact-navigation PNGs are `semantic-compact-navigation-open-800-dark.png`, `semantic-compact-navigation-closed-click-800-dark.png`, `semantic-compact-folder-selected-800-dark.png` and `semantic-compact-navigation-scrolled-tags-800-dark.png`.

## Git state, ancestry and diff hygiene

Status at audit: base and implementation share merge-base `1313e0bdb3152744fce3b2a3df61633d47f9cf3c`; the audit head is ahead and zero behind. Key scoped normal commits are:

1. `bdcb40f52e062e297cc2af9480555810dda02794` — zero-warning Clippy refactor/gate.
2. `6f5410c35a549531496de46bbd75723a47ce3158` — archive/SQLite dependency security upgrades.
3. `3694be1ebb95245f64ed5c6b70ddffcdd478d01e` — quick-preview localization and stale docs corrections.
4. `18ca4e2e0ea96d016873ed20cac0f3b4fe9b201b` — AA contrast fix.
5. `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862` — 10k library render responsiveness fix.
6. `365551f8cf50c31fb5c16f13e0d0e25eb0feba00` — semantic control audit, accessibility semantics, compact folder/tag/keyboard regression coverage and native latency harness.
7. `4e01924c6991335d234ff015d2849084b33984f3` through `f3144db451111d70448378ba18f630fb6941d21a` — realistic progressive input and stabilized search-input-only latency capture.
8. `eeb46bcdc53368b211794a0cd2aac248aa203a1d` and `d8236d73c6b19186429ee32143fc59650761cdfb` — hosted stack environment and explicit large-stack inventory harness corrections.
9. `613159631de0d03c99538c2616eb529190a9c948` and `dc27431098a571a59af49446ad38b74a2322b498` — serialized semantic tests and structural per-test fixture-root isolation.
10. `f6ccb71fe689ec5b890de0e6473321088e98525b` and `aa7caced1d972cfb9f68891de40b196dd24d0e52` — full-lifecycle semantic serialization and portable MPEG-4 fixture generation.
11. `dee087387082c43b7ad4352a515ed20e2f45b5cb` — removal of recursive broad audio-device fallback.
12. `a35ed7fbef18c63d6d72f885b8de30749253f384` — Linux audio-endpoint preflight before opening playback streams; final application-source implementation head.
13. `c04061b51b4424ddd0a93aa8d0b71114018e4928` — removal of temporary semantic-crash tracing; test harness only, no production runtime change.
14. `8190f30efbccb0f3e0e9e99a6e30b7792501b25f` — compatible zbus/zbus_macros 5.19.1 lockfile security backport with upstream provenance evidence; no application source change.

Additional evidence-only commits record exact validation matrices and audit documents. Diagnostic commits `49ffb37bff7e8ef02f24939eee873823c12d7724`/`e0e2371a88afd5c91874c7e9137f597721b0b6e0` temporarily traced the hosted playback crash and the tracing was subsequently removed; no diagnostic-only behavior remains in the final tree.

The implementation diff touches only intended project files: CI, Cargo manifest/lock, README, parity documentation, Rust source files, semantic test/evidence files and the latency harness. Correction-round production-source changes are limited to accessibility semantics/layout/test-support metadata, media-preview/thumbnail robustness, constructor fixture isolation and audio playback endpoint handling. No credentials, real account data, generated target output, protected Eagle assets, or unrelated files were found in the tracked diff. Token-like diff hits are validation logic in `src/security.rs`, not embedded secrets. Evidence files are synthetic screenshots/audit outputs under `docs/evidence/release/`.

The branch workflow trigger was expanded to `devin/**` because the available GitHub token could not create a pull request (`Resource not accessible by personal access token`) and branch pushes previously had no hosted CI trigger. This expands CI coverage; it does not weaken or bypass any check.

## Reproducible clean verification

A separate clean clone of the original implementation-audit commit `8c0df5ffda28b99eda0e84c3ddb539bffdbb9862` was built with the locked dependency graph as a baseline reproducibility check. Exact final-commit validation is in the next section. Baseline results:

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

### Correction-round exact-SHA local validation

Per the owner correction, exact implementation-validation commit `8190f30efbccb0f3e0e9e99a6e30b7792501b25f` was validated locally on this Devin machine. This commit contains the zbus/zbus_macros 5.19.1 lockfile patch; application source is otherwise unchanged from the prior validation. These are incremental exact-worktree runs, not a second clean-clone compile benchmark; raw logs include SHA, cwd, command, start/finish UTC, exit code and `/usr/bin/time -v` data under `docs/evidence/release/local-gates/`.

| Gate | Result | Exact local measurement |
|---|---:|---|
| `cargo fmt --all -- --check` | PASS | exit 0; wall 1.08 s; max RSS 62,584 KiB |
| `cargo clippy --locked --all-targets -- -D warnings` | PASS | exit 0; wall 21.39 s; max RSS 554,808 KiB; zero warnings because warnings deny the build |
| `env RUST_MIN_STACK=33554432 cargo test --locked` | PASS | exit 0; 111+8 passed, 0 failed; wall 62.55 s; max RSS 1,549,684 KiB; semantic 270-control inventory and compact accessibility/keyboard tests passed |
| `cargo build --release --locked` | PASS | exit 0; wall 2 min 54.53 s; max RSS 1,537,948 KiB; binary SHA-256 `15caa1d5785f5f17aed25cce6e95504d3ee12bb107ef0e005d3a3e0414e24306` |
| `cargo package --locked --list` | PASS for source-package inventory | exit 0; wall 0.36 s; max RSS 97,948 KiB |
| `cargo package --locked --no-verify` | PASS for source-package creation smoke | exit 0; 241 files, 38.1 MiB / 35.4 MiB compressed; crate SHA-256 `cce0818bd16427707964973c126086818daebd0dfaa7f7715be979295a18cf20`; wall 1.83 s; not a packaged-copy rebuild |
| normal dependency scope | PASS | exit 0; no `gpui_bench_metrics` in `cargo tree --locked -e normal`; test/bench support remains dev-only |

Hosted CI is not counted in this local validation table. If a hosted run exists it must be evaluated separately by exact SHA; absence, queueing, zero-step runner or billing failure is infra-blocked/not-run rather than PASS.

Hosted correction-round failures were real test/application failures and are not relabeled as infrastructure. Run `52206816178` overflowed the default hosted test-thread stack; after adding `RUST_MIN_STACK=33554432`, run `52207643289` still overflowed the 32 MiB inventory path. An explicit 64 MiB worker (`52209060396`), body-only serialization (`52210311143`) and initial direct progress tracing (`52211286894`) were insufficient. Direct uncaptured progress in run `52212077507` isolated the abort to control 174/270 `preview-video-toggle`; run `52214867157` placed it inside `window.click`, and run `52216006538` placed it inside `rodio::OutputStreamBuilder::open_default_stream()`. Constructor fixture isolation (`dc27431`), full-lifecycle serialization (`f6ccb71`) and portable MPEG-4 fixture generation (`aa7cace`) were retained as correctness fixes but did not resolve the audio abort. Removing recursive broad fallback alone (`dee0873`, run `52217115822`) was also insufficient. The final Linux endpoint preflight in `a35ed7f` returned `NoDevice` on the hosted audio-less runner instead of entering the crashing cpal/ALSA path: exact implementation-head run `52220011283` completed SUCCESS, with 111 library tests and 8 binary/GPUI semantic tests passed, 0 failed. No assertion was weakened to obtain that result.


### zbus 5.19.1 security-backport validation

The lockfile patch is intentionally narrow: 10 insertions/10 deletions in `Cargo.lock`, changing only zbus/zbus_macros 5.19.0 references, versions and checksums to 5.19.1. `zvariant` remains 5.15.1, `zbus_names` remains 4.3.5, and the accessibility chain `gpui-kit -> gpui_platform_linux -> accesskit_unix/ashpd/atspi -> zbus` remains present. Exact chain evidence: `zbus-dependency-chain.txt`; upstream provenance/source-fix evidence: `zbus-5.19.1-upstream.txt`.

Focused post-patch regression evidence at exact commit `8190f30efbccb0f3e0e9e99a6e30b7792501b25f`: the full locked test gate passed 111 library/unit/integration tests plus 8 binary/GPUI semantic tests, including `semantic_click_through_inventory` and `semantic_compact_navigation_keyboard_and_unicode`. The regenerated matrix remains 270 rows: 227 pass, 7 disabled, 36 unsupported, 0 fail; `preview-video-toggle` remains PASS, so the no-audio-runner fix is preserved. Live OSV scan evidence is `osv-audit.txt`/`osv-audit-details.json`: zbus 5.19.1 is still flagged only because published metadata has not yet been updated to recognize the backport.

The 24-run input-latency matrix was not repeated after this lock-only dependency patch, per the owner instruction that equivalent inputs/state need not be re-benchmarked. The latency artifacts therefore remain exact for pre-backport binary `821e72bc2894312e4f2e80c0ff166f11661d3a7e707b8d85968e955076af5340`; the post-backport release binary hash is different and recorded in the local-gate table. No latency claim is made for the post-backport binary beyond successful build/test smoke.

## Fixed defects found during this audit

| Defect | Before | After | Evidence |
|---|---|---|---|
| Project Clippy warnings | 22 warnings visible; CI did not deny them | Zero-warning `-D warnings` gate in `.github/workflows/ci.yml`; clean clippy PASS | `bdcb40f`; A/B |
| zip advisories | `zip 6.0.0` affected by GHSA-8hxf-qr8p-62x4, GHSA-9hj8-73fh-9963, GHSA-m665-v7pm-7grj, GHSA-q7v9-x93c-xqv3, RUSTSEC-2026-0367/0368/0369/0429/0545/0547/0548 | `zip 9.10.1`; those entries absent from current OSV result | `6f5410c`; `docs/evidence/release/osv-audit.txt` |
| SQLite advisory | `libsqlite3-sys 0.35.0` affected by RUSTSEC-2026-0459 | `rusqlite 0.44.0` / `libsqlite3-sys 0.41.0`; advisory absent | `6f5410c`; B |
| Mixed English quick-preview edit controls in Russian UI | `B&W`, `Annotate`, crop state labels untranslated | RU strings added and exact native preview screenshot shows localized controls | `3694be1`; `final-wide-preview-open-1280-light.png` |
| Muted light-theme explanatory text contrast | about 4.14:1 or lower on light surfaces | light token `0x68707c`, about 5.0:1 on white; dark token unchanged | `18ca4e2`; A/S |
| Stale parity/README statements | overlay drawer/filter dialog incorrectly listed as missing; Clippy caveat stale | README/parity corrected | `3694be1`; S |
| Hosted semantic test stack/race failure | exact hosted runs 52206816178/52207643289 overflowed default/32 MiB test-thread stacks; later runs exposed shared-root lifecycle races | workflow retains 32 MiB, full inventory runs on an explicit 64 MiB worker, semantic lifecycles are serialized, and fixture roots are constructor-isolated | `6131596`, `dc27431`; exact local/hosted 111+8 PASS |
| zbus fixed-version backport | `zbus 5.19.0` affected by RUSTSEC-2026-0724 and the accessibility chain could not simply move to zbus 6 | compatible crates.io `zbus/zbus_macros 5.19.1` lockfile patch applied with upstream source/changelog proof; accessibility chain preserved; live scanner metadata still blocks release until it recognizes the backport | `8190f30`; `zbus-5.19.1-upstream.txt`, `osv-audit.txt` |
| Hosted audio-less video playback abort | control 174/270 terminated synchronously inside `rodio::OutputStreamBuilder::open_default_stream()` on a runner without an audio endpoint | playback preflights Linux ALSA/PulseAudio/PipeWire endpoints and returns `NoDevice` instead of entering the crashing cpal/ALSA path; broad recursive fallback removed | `dee0873`, `a35ed7f`; hosted run 52220011283 SUCCESS |
| 10k native search/render starvation | `folder_entries()`/`tag_entries()` repeatedly materialized every full asset row; warm sidebar render measured 1.21–1.80s and input did not land after 70s | narrow JSON-column derivation plus conservative derived-view/sidebar/palette caching and visible-row asset cloning; search `009999` filters 10k→1 and warm sidebar setup measures about 15–46ms | `8c0df5f`; B/M |

## Dependency, license and security audit

License inventory: 1001 Cargo metadata packages; every package declares license metadata. Licenses are predominantly MIT/Apache-family. MPL-2.0 appears in dependencies such as cbindgen/colored/dwrote/option-ext/Symphonia. GPL/LGPL strings present in the graph are alternatives after `OR` with permissive licenses, not sole strong-copyleft requirements. Full output: `docs/evidence/release/license-audit.txt`.

Current OSV querybatch covered 1001 lockfile packages. Remaining results:

- `RUSTSEC-2026-0724`: live OSV/RustSec metadata still flags `zbus 5.19.1`, CVSS `AV:L/AC:L/PR:L/UI:N/S:U/C:N/I:N/A:H`, because its fixed events currently list only `6.9.0`; rustsec/advisory-db PR #3841 for 5.19.1 remains open. This scanner result, not a hidden or suppressed finding, is the release blocker.
- Unmaintained/informational: `chrono` RUSTSEC-2026-0543, `fxhash` RUSTSEC-2025-0057, `paste` RUSTSEC-2024-0436, `ttf-parser` RUSTSEC-2026-0192, `zbus_names` RUSTSEC-2026-0371, `zvariant` RUSTSEC-2026-0370, `zvariant_derive` RUSTSEC-2026-0372.

The zbus chain is `gpui-kit -> gpui_platform_linux -> accesskit_unix/ashpd/atspi -> zbus 5.19.1`; exact `cargo tree` output is in `docs/evidence/release/zbus-dependency-chain.txt`. Accessibility remains enabled and the chain is unchanged except for the compatible 5.x patch. Official upstream evidence in `docs/evidence/release/zbus-5.19.1-upstream.txt` verifies crates.io zbus/zbus_macros 5.19.1, tag commit `b3af732dcebcdb42deac9574013059d6bfe3adff`, changelog entries and source regression tests for unknown header codes/flags. No local fork, semver-incompatible substitution, advisory suppression or scanner override was used.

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

The complete static extraction is `docs/evidence/release/visible-controls.txt`: 270 button/input/context-menu entries with exact source lines in the scoped branch. The separate semantic matrix now attempts every one of those entries and records individual pass/disabled/unsupported outcomes; static inventory plus bounded semantic activation is still not a complete functional correctness proof. Line references in sections written before the correction round are exact for original implementation commit `8c0df5f`; correction-round line references are exact for the final implementation/validation commits because no later commit changed those UI source files. End-to-end entrypoints:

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
| Context menus | open/reveal/duplicate/replace/subtitles, copy file/path/name/link/base64/image/thumbnail, tags/folders organization, ratings, thumbnail operations, rotate/flip/WebP/combine, exports, similar, trash/restore | `src/app_context_menus.rs:6`, `src/app_context_menus.rs:208` | wide menu open PASS; static menu entries have bounded semantic activation rows, but complete functional correctness remains PARTIAL |
| Dialogs/overlays | quick search, shortcut editor, dependencies, password, replacement confirmation, specified export | `src/app_overlays.rs:112`, `360`, `570`, `676`, `794`, `872` | shortcut/search samples in prior gates plus bounded semantic activation rows; complete functional correctness PARTIAL |

## Native UX evidence matrix

The original final matrix screenshots were captured from the exact freshly rebuilt debug binary at implementation commit `8c0df5f` in nested Weston/GPUI, scale 1, using the same curated synthetic 24-asset visual fixture unless stated otherwise. Correction-round compact PNGs and latency PNGs instead use the exact release binary/hash recorded in `input-latency-summary.md`; they are labelled separately.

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
- PASS bounded/PARTIAL: the semantic GPUI regression enters `natureприрода` and verifies application query state; physical Russian-layout input previously entered `природа` and filtered correctly. Synthetic xdotool Unicode injection remains unreliable, so there is still no robust automated physical-X11 Unicode matrix. Do not treat synthetic xdotool Unicode failure alone as an app defect.
- UNSUPPORTED: no touch/pointer-gesture evidence; touch is not claimed.
- UNSUPPORTED for release: macOS/Windows builds.
- MEASURED: 10k input-to-captured-screen-pixel p50/p95/p99 exists for cold/warm 800×600, 1280×800, 1920×1080 and nested scale-2 1280×800. BLOCKED separately: compositor presentation timestamps/hardware scanout; no literal presentation-timestamp claim is made.
- BLOCKED/PARTIAL: xdg portal picker/external drag paths exist where the platform provides them, but synthetic portal interaction and dragging files out of the app were not proven in this harness. No external-drag claim is made.
- PARTIAL: Linux audio playback now avoids the observed audio-less hosted crash by preflighting ALSA/PulseAudio/PipeWire endpoints. Exotic remote/JACK-only configurations and stale endpoint sockets are not exhaustively probed; playback still reports no-device/error rather than claiming unsupported audio success.

## Failure, recovery and clean restart evidence

Automated regression evidence covers interrupted import/export/replacement/restore, malformed archives, symlink/path traversal, missing source, collision, cancellation and retry. Manual/export evidence from prior exact lifecycle gates remains in `docs/audit-1227.md` and its screenshots. The correction-round audit re-ran the full 119-test regression (111 library/unit/integration tests plus 8 binary/GPUI semantic tests) after those changes. No unrelated destination sentinel loss was observed in the lifecycle tests.

Clean-restart persistence is covered for preferences, thumbnail background, portable library reopening, replacement reconciliation and backup restore. Compact/wide native applications were repeatedly killed and relaunched during screenshot capture without database corruption; this is a smoke observation, not a power-loss fuzz test.

## README and release-notes accuracy

README now accurately states the zero-warning Clippy gate, removes stale claims about missing drawer/filter UI and links the release-candidate draft. `docs/parity.md` accurately describes the wide docked inspector, narrow overlay drawer, compact navigation drawer and advanced-filter dialog, while still marking deep accent customization and broader parity gaps incomplete.

`docs/release-notes-draft.md` is intentionally labelled draft/not approved. It accurately lists included hardening, exact verification and known limits, including the zbus release blocker. It is not a release announcement and does not claim full Eagle parity.

## Final acceptance matrix

| Area | Status | Exact evidence/location |
|---|---|---|
| Git ancestry/diff hygiene | PASS | merge-base `1313e0b`; scoped normal source/harness/evidence commits; no secrets/generated target output/protected assets |
| Capability/control inventory | PASS as inventory plus bounded click-through | `visible-controls.txt` (270 entries), `semantic-control-matrix.json/md` |
| Clean format/clippy/test/build/package inventory+creation smoke | PASS | original clean-clone table plus exact `8190f30` local-gate table above |
| Automated regression suite | PASS | 111+8 passed, 0 failed at exact local validation commit `8190f30`; exact final-head hosted CI is evaluated separately after push |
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
| Compact navigation/folder/filter/search/inspector flows | PASS bounded | final-compact PNG set plus current `semantic-compact-navigation-open/closed/folder-selected/scrolled-tags-800-dark.png` |
| Wide inspector/preview/context menu | PASS bounded | final-wide PNG set |
| Selection/multi-select/Ctrl+A | PASS bounded | final multiselect/select-all PNGs |
| Semantic exercise of all 270 inventoried controls | PASS bounded | 270 individual rows: 227 pass, 7 disabled, 36 unsupported, 0 fail; pass means semantic activation/state change, not full functional correctness |
| Context-menu complete behavior | PARTIAL | menu opens and static entries have bounded semantic activation rows; complete functional correctness of every nested operation is not proven |
| Preview/editing breadth | PARTIAL | image preview PASS; crop/annotate controls visible; broad editing correctness automated but not every media/editing path manually exercised |
| Drag/drop import and sidebar organization | PARTIAL | OS drop/paste/organization implemented; external drag and full synthetic drag matrix not proven |
| Accessibility | PARTIAL | focus trap/visible focus/keyboard subset; no screen reader or full tab-order audit |
| Localization | PARTIAL | primary RU controls localized; nested/dynamic strings incomplete |
| Unicode input | PASS bounded / PARTIAL for automated physical X11 injection | semantic GPUI test enters `natureприрода`; physical Russian-layout input previously passed; synthetic xdotool Unicode injection remains harness-unreliable |
| Scale 10k browsing/search | PASS bounded | populated grid visible; `009999` search visibly filters to 1 asset; render/CPU measurements in `final-10k-measure.txt` |
| CPU/RSS measurement | PASS as bounded observation | native 10k samples in this report; debug build, not optimized-release GUI |
| Native 10k input-to-captured-pixel p50/p95/p99 | PASS as measurement / BLOCKED for presentation timestamps | 288/288 samples measured across 24 runs; see latency matrix; no hardware presentation timestamp claim |
| Touch | UNSUPPORTED | no touch device/harness proof |
| 1920×1080/nested scale-2 matrix | PASS bounded / physical HiDPI UNSUPPORTED | 1920×1080 scale1 and 1280×800 logical at nested scale2 measured and captured; no physical HiDPI hardware claim |
| xdg portal picker/external drag proof | BLOCKED/PARTIAL | platform paths exist; synthetic harness cannot prove end-to-end external drag |
| License audit | PASS with notice-preservation obligations | `license-audit.txt` |
| Dependency security | **BLOCKED** | upstream 5.19.1 fix applied, but live OSV/RustSec metadata still flags `zbus 5.19.1` pending rustsec/advisory-db PR #3841; `osv-audit.txt`, `zbus-dependency-chain.txt` |
| Release notes | PASS as accurate draft / release approval BLOCKED | `docs/release-notes-draft.md`; draft explicitly not approved while zbus gate remains |
| Main integration | **BLOCKED** | required by owner gate because fixed-version security advisory remains unresolved |

## Artifact integrity

`docs/evidence/release/artifact-sha256.txt` contains SHA-256 hashes for 88 committed evidence artifacts; final validation passed 88/88 with `sha256sum -c`, exit 0. The report file's own hash is reported in the final session response because embedding it inside itself would be self-referential.

## Bottom line

The scoped product is substantially safer and more complete than the base main commit: zero-warning lint, current zip/SQLite dependencies, verified export lifecycles, portable backups, localized preview controls, AA contrast correction, a measured 10k responsiveness fix, semantic 270-control evidence, native 10k input-to-captured-pixel measurements, audio-less playback crash hardening, and real compact/wide visual evidence are in place. Nevertheless, the finite release gate correctly stops while the live scanner metadata still flags zbus. The safe branch should be retained and integration deferred until rustsec/advisory-db PR #3841 (or equivalent metadata) is merged/published and a fresh scan genuinely clears 5.19.1, or until the dependency chain provides a zbus-6-compatible path.
