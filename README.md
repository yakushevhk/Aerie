# Aerie

Aerie is a local-first visual asset and reference manager for Linux, written in Rust with GPUI. It keeps images, videos, audio, fonts, documents, bookmarks, design files, and 3D models in a self-contained `.aerielib` directory and is designed as a clean-room, Eagle-inspired alternative rather than an Eagle component or clone.

> **Status:** early public development snapshot. Linux is the tested platform. Aerie implements a substantial subset of Eagle-style library workflows, but it is **not full Eagle parity**; see [Limits and roadmap](#limits-and-roadmap) and [docs/parity.md](docs/parity.md) for measured coverage and remaining gaps. Aerie is independent and not affiliated with Eagle.

![Aerie main window with synthetic library](docs/screenshots/main-light.png)

## Highlights

- **Local library**: SQLite metadata, FTS5 trigram search, managed objects, thumbnails, sidecars, atomic writes, portable root-relative references, and a plain open directory format.
- **Import**: files, recursive folders, clipboard images/files, drag-and-drop, opt-in auto-import watch folders, streams, Eagle `.library` / `.eaglepack` import/export, `.aerielib` merge, URL import with SSRF protections, and duplicate preflight (reuse or keep both).
- **Browse and organize**: Waterfall, Grid, Justified, and virtualized List layouts; nested folders; tags and tag groups; ratings; notes; comments/rectangular annotations; smart folders with nested rule builders; manual ordering, pinning, folder covers, and quick access.
- **Search and filters**: boolean/quoted/field search plus structured filters for type, rating, color palette, shape/dimensions, size, dates, camera/EXIF fields, annotations, and content; saved filter snapshots; local `ai:` CLIP search when its model is available and an explicit deterministic offline mock fallback.
- **Preview and editing**: image quick preview with zoom/pan and Alt+wheel cursor-anchored focus zoom, crop/rotate/flip/undo-redo, grayscale preview, animated GIF/WebP playback, audio/video playback controls when host audio/decoders are available, PDF/Office/design/3D thumbnails and multi-page previews where renderers exist, subtitles, and optional plugin preview pages.
- **Backup and portability**: verified online SQLite backups with per-file SHA-256 manifests, explicit destructive restore with staging/recovery markers, portable backup/restore across roots, bounded generated-cache budgets, CSV/Files/Eaglepack/Eagle-library/bundle exports, atomic no-overwrite publishing, and cancellable export jobs.
- **Integrations**: opt-in loopback local HTTP API with installation-bound read/mutate/admin tokens, scoped MCP JSON-RPC tools, isolated read-only web plugin host, sandboxed Node thumbnail hooks via bubblewrap, and a minimal Chromium capture extension with pairing-code authentication.
- **Desktop polish**: persistent Light/LightGray/Gray/Dark/Blue/Purple/Auto themes, responsive desktop/compact layouts and overlay inspector, keyboard shortcut editor, English/Russian interface strings, focus traps/Escape handling in dialogs, and a visible status/error surface.

More screenshots using synthetic data are in [docs/screenshots](docs/screenshots):

| Light desktop | Dark desktop |
|---|---|
| ![Light desktop](docs/screenshots/main-light.png) | ![Dark desktop](docs/screenshots/main-dark.png) |

| Compact dark | Saved filters | Preview focus zoom |
|---|---|---|
| ![Compact dark](docs/screenshots/compact-dark.png) | ![Saved filters](docs/screenshots/saved-filters.png) | ![Preview focus zoom](docs/screenshots/preview-zoom.png) |

[Synthetic recent-tag suggestions screenshot](docs/screenshots/recent-tags.png). All sample screenshots were captured from the compiled app with a generated synthetic fixture; no private or protected media is included.

## Install and run

### Requirements

Aerie is currently built and tested on Linux. The pinned toolchain is Rust **1.101.0** (`rust-toolchain.toml`). Required build dependencies are the normal Rust/GPUI Linux stack:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config cmake clang \
  libfontconfig1-dev libfreetype6-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev wayland-protocols \
  libx11-dev libx11-xcb-dev libxcb1-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxcb-randr0-dev \
  libxcb-xinerama0-dev libxi-dev libxcursor-dev libxrandr-dev \
  libxinerama-dev libxrender-dev libxext-dev libxfixes-dev \
  libasound2-dev libssl-dev libdbus-1-dev
```

Optional runtime dependencies improve format coverage and plugin hooks:

- **FFmpeg / FFprobe**: video/audio dimensions, thumbnails, waveforms, streaming frame playback
- **ImageMagick**: additional design/RAW/document image delegates
- **Poppler (`pdftoppm`)**: PDF page previews and thumbnails
- **LibreOffice**: multi-page Office layout previews
- **Node.js + bubblewrap**: explicitly enabled sandboxed plugin thumbnail hooks

Missing optional tools degrade only the affected capability. Use **Library tools → Dependencies…** for live detection and exact install commands.

### Build and launch from source

```bash
cargo run --locked --release --bin aerie
```

For a development build:

```bash
cargo run --locked --bin aerie
```

The default library is created at:

```text
~/.local/share/aerie/default.aerielib
```

Use **Library tools → Open library…** to open or create another library directory. Backup, restore, auto-import, dependencies, theme/language, local API, and cache controls live in **Library tools / ⋯ toolbar overflow**.

### CLI importer and benchmark

```bash
# Import files, folders, .library, or .aerielib directories into the default library
cargo run --locked --bin aerie-import -- ~/Pictures ~/Downloads/references

# Synthetic repeatable import/query benchmark (no personal data)
cargo run --locked --bin aerie-bench -- 1000
```

## Verification

Run the same checks used by the Linux CI workflow:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets
cargo test --locked
cargo build --locked --release --bin aerie
```

Current local validation (see the evidence report for exact counts/logs): formatting passes, locked workspace tests pass (`cargo test --locked`), the debug/release `aerie` binary builds, and Clippy exits successfully with warnings visible. Clippy is not currently a zero-warning gate. Optional format/plugin tests skip cleanly when system delegates or sandbox tools are absent. `.github/workflows/ci.yml` runs format, Clippy, locked tests, and the browser-extension Node smoke test on Ubuntu for pushes and pull requests.

A small synthetic browser-extension smoke test is runnable with:

```bash
node --check browser-extension/popup.js
node --check browser-extension/background.js
node browser-extension/popup_smoke_test.js
```

## Local API and browser extension

The local API is **disabled by default** for a new installation. Enable it from **Library tools → Local API: Off**, then use **Copy API pairing code** for the browser extension.

- Listener: loopback only on ports `41595`, `41695`, or `41795`.
- Security state: `~/.local/share/aerie/security.json` (mode `0600`) with separate installation-bound read, mutate/admin, extension, and plugin tokens plus a pairing code.
- Tokens are accepted in `Authorization: Bearer` or `X-Aerie-Token` headers only, never query strings.
- Requests require exact `Host` and allowed `Origin` checks, JSON content types, bounded bodies/rates/concurrency, strict schemas for high-risk routes, and read/mutate/admin scope separation. API custom-thumbnail updates require non-symlink image files inside the library and re-encode them as PNG.

Read example:

```bash
TOKEN=$(python3 -c 'import json,os;print(json.load(open(os.path.expanduser("~/.local/share/aerie/security.json")))["read_token"])')
curl -H "Authorization: Bearer $TOKEN" \
  'http://127.0.0.1:41595/api/v2/item/get?limit=20'
```

Implemented route families include app/library info/history/switch, item get/query/count/file/thumbnail/comments/trash/add/update/replace/transform/crop/duplicate/convert/edit-history, folder/tag/tag-group CRUD and aggregation, smart-folder CRUD/items/rules, AI search, MCP JSON-RPC at `/mcp`, and import-from-path/base64/URL. The surface is an Eagle-inspired compatibility subset with Aerie's own asset schema; it is not a complete clone of every Eagle route or field. HTTPS URL imports reject credentials, non-HTTPS public URLs, and private/internal/special network addresses; redirects are bounded and revalidated. `AERIE_ALLOW_LOCAL_URL_IMPORT=1` is a loopback-only opt-in for local test fixtures.

The Chromium extension lives in [browser-extension](browser-extension/README.md). Load it unpacked, pair it with the desktop code, and use its popup/context menu for images, links, pages, visible-area/full-page screenshots, page image scanning with filters, batch progress/cancel/retry, and drop-zone URLs. The manifest intentionally uses `activeTab` plus local-loopback host permissions instead of broad site access.

## Plugins

Aerie serves explicitly enabled Eagle-style web plugins from `~/.local/share/aerie/plugins` at `http://localhost:41595/plugins/` while the app is running. Each plugin gets its own `<plugin>.localhost` origin, restrictive CSP/nosniff/no-referrer headers, and a read-oriented `eagle` JavaScript compatibility layer using a per-plugin read-only token. Plugin pages are not OS sandboxes.

Execution and thumbnail hooks are opt-in through `~/.local/share/aerie/plugin-security.json` (mode `0600`), keyed by plugin installation directory. Manifest paths are canonicalized; symlink/path escapes are rejected. Node thumbnail hooks require both policy opt-in and a manifest capability declaration and run through bubblewrap by default with networking/namespaces unavailable, narrow read-only runtime/plugin/input mounts, output limits, deadlines, and validated image output. If bubblewrap is unavailable the hook is refused; `AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS=1` is an explicit unsafe compatibility override.

Example plugins are in `examples/plugins/library-summary` and `examples/plugins/text-preview`. Copy them into the plugin directory and enable the intended directory keys/capabilities in `plugin-security.json`. Browser pages are not Electron: general Node filesystem APIs, native modules, embedded in-app preview rendering, and the full Eagle window/context-menu API are not implemented.

## Library format, backup, and cache

```text
default.aerielib/
  library.db       SQLite index (authoritative)
  objects/         managed asset copies
  thumbnails/      generated/custom thumbnails and render caches
  metadata/        per-asset JSON sidecars
  history/         image-edit snapshots
  cache/           generated preview caches
  preferences.json per-library UI preferences (and saved filters/recent tags)
  smartfolders.json
```

Managed references in SQLite and sidecars are root-relative inside `objects/`, `thumbnails/`, and `history/`; opening a library validates containment and migrates recognized legacy paths fail-closed. Details are in [docs/format.md](docs/format.md).

Use **Library tools → Backup library…** for a timestamped verified backup; **Restore backup…** requires a second explicit destructive confirm and validates manifest bytes/hashes plus SQLite integrity before replacement. Generated preview caches (video streams, animation frames, grayscale previews, Office/PDF conversion and PDF pages) are bounded by **Cache budget** (256 MiB / 1 GiB / 4 GiB) and least-recently-modified eviction never touches managed originals, thumbnails, metadata, or the database.

## Security notes

- Folder passwords use salted PBKDF2-HMAC-SHA256 verifiers with one-way migration from legacy values. Existing lock changes/removal require admin scope plus the current password; empty passwords cannot clear locks; unlock sessions are scoped per API token for 30 minutes. **Folder locks are access control, not encryption**; files remain readable on disk. Locked assets, counts, tags, colors, thumbnails, and tag-group references are filtered from desktop and API views as covered by tests.
- URL imports pin validated addresses and revalidate redirects; webpage capture sanitizes HTML with a fail-closed CSP, removes meta refresh, disables scripts/networking, and blocks host resolution in headless Chrome.
- Archive/Eaglepack imports preflight entry count/size/compression ratio, unsafe paths, duplicates, symlinks, and unsupported modes; extraction is staged and cleaned up.
- Preferences, smart folders, histories, and shortcut overrides use atomic JSON writes; malformed state is quarantined as `*.corrupt-<timestamp>` beside the original instead of silently overwritten.

Please report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

## Limits and roadmap

Aerie is intentionally honest about what is verified:

- **Not full Eagle parity**: no Action macros, AI Action workflow, video bookmarks/embed, compare/multi-window, cloud sync backend, full floating tag popup/plugin center/installer, or complete Eagle application-state roundtrip.
- **Linux only** is built/tested here; macOS/Windows require their own build and validation.
- Real Chromium extension runtime/UI E2E, host clipboard/XDND, audio output devices, legacy Office delegates (`catdoc`/`xls2csv`/`catppt`), AT-SPI accessibility tree, public-network URL downloads/real Chrome public-page capture, and hosted 10k/50k UI input-to-paint benchmarks remain unverified/blocked in this environment.
- AI search defaults to a labelled deterministic offline mock unless the optional CLIP model cache is present or the user explicitly consents to download it; model quality/coverage is not Eagle AI parity.
- Full localization coverage is partial (English/Russian primary UI); some status strings and advanced labels remain English.
- Large-library rendering still evaluates filters in memory per render; search is FTS-candidate narrowed and catalogs use SQL JSON queries, but SQL-paginated UI rendering is future work.

See [docs/parity.md](docs/parity.md) for the capability matrix and [docs/reverse-engineering.md](docs/reverse-engineering.md) for clean-room interoperability notes.

## Project documentation

- [CONTRIBUTING.md](CONTRIBUTING.md) — development setup, tests, and contribution rules
- [SECURITY.md](SECURITY.md) — vulnerability reporting and security model
- [CHANGELOG.md](CHANGELOG.md) — notable changes
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — dependency and runtime tool notices
- [docs/format.md](docs/format.md) — library format
- [docs/parity.md](docs/parity.md) — capability matrix and verified gaps
- [browser-extension/README.md](browser-extension/README.md) — capture extension setup

## License

MIT. See [LICENSE](LICENSE). Aerie is independent and not affiliated with Eagle.
