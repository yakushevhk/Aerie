# Aerie

Aerie is an open-source visual asset and reference manager built with Rust and GPUI. It is designed as a clean-room, local-first analog of Eagle: a fast desktop library for images, videos, audio, fonts, documents, bookmarks and design references.

The project is independent and is not affiliated with Eagle. Compatibility notes are based on inspection of publicly distributed artifacts and interoperability formats; Aerie does not reuse Eagle's proprietary code or assets.

## Current features

- Native Rust/GPUI desktop interface
- Local `.aerielib` library with SQLite metadata and indexed FTS5 trigram search
- Import files and recursive folders preserving source subfolders and prompting on duplicates, without moving the originals through streaming copies with disk-space preflight, live per-file/archive extraction progress, mid-file cancellation/resume and visible per-file error details, plus an opt-in per-library auto-import watch folder; Eaglepack/Eagle-library re-imports reuse original item IDs instead of duplicating assets
- Raster thumbnails, dimensions and automatic color palettes
- Video thumbnails and dimensions through FFmpeg/FFprobe
- Indexed FTS5 trigram search with boolean/negated/quoted/field queries (name, notes, tags, folders, extension, URL, comments, media metadata) plus neural cross-modal `ai:` search in the desktop search field
- Filter by kind (including bookmarks), rating, color, shape, duration, file size, dimensions, dates, annotation state, BPM, camera, folder, tag, trash and duplicates
- Sidebar counts, smart built-ins, inspector, quick preview and zoomable card size
- Rating, tags, folders, notes, tag/folder copy-paste-clear workflows, trash/restore and confirmed permanent deletion with staged cleanup
- Multi-select with Ctrl/Super-click, Shift ranges and batch metadata operations
- Grid, waterfall, justified and row-virtualized grid/list layouts with global/per-folder/smart-folder ordering and direction, multi-select drag-based manual ordering, folder-scoped pinning and persistent view preferences
- Eagle-inspired keyboard shortcuts for navigation, layouts, panels, filters, zoom and organization, plus quick preview, Ctrl+J quick-search palette, clipboard import and drag-and-drop import
- Persistent Auto, Light, LightGray, Gray, Dark, Blue and Purple desktop colorways covering native controls and the custom library interface
- Persistent thumbnail backgrounds (none/white/gray/black/checkerboard) with alpha-preserving PNG thumbnails for transparent images
- Replace selected asset files through a confirmation workflow with staged rollback, metadata refresh and crash reconciliation
- Batch export with separate computer/Eaglepack/raw-or-spreadsheet-safe CSV workflows plus JPEG/PNG/WebP proportional-dimension export guarded against implicit upscaling/overwrite, image-to-WebP conversion, rotate/flip, vertical/horizontal multi-image combining, interactive freeform/center-crop editing with persistent undo/redo and removable tag/folder badges
- Visual smart-folder editor with nested condition groups, TRUE/FALSE inversion, parent selection, any/all matching, regex/date/between/set rules and Eagle nested-condition import
- Folder/tag catalogs, nested folder display, folder auto-tags, batch rename and exact/perceptual duplicate resolution with all/current-list/selected scan scopes
- Playback-timestamped audio comments plus inspector add/edit/delete UI, attribution/license metadata preservation through import, export and extension batch save, Eagle rectangular/video annotation metadata compatibility with interactive quick-preview rectangle drawing, moving and resizing, custom thumbnails, thumbnail refresh, responsive embedded text/code quick preview, broad Russian/English localization across primary navigation, toolbars, context menus and library controls, responsive narrow-viewport chrome and viewport-clamped scrolling context menus, webpage screenshot capture and browser capture extension
- Verified SQLite online backup and explicit destructive restore with portable root-relative managed references, nested-destination rejection, disk preflight, cancellation hooks, per-file hash manifests and tamper failure, `.aerielib` merge import, standalone CSV metadata export (including attribution/license/camera fields) and hardened streaming atomic Eaglepack/Eagle-library export/import roundtrip plus background cancellable/retryable multi-artifact bundle export
- Local CLIP neural text/image embedding search endpoints with cached vectors, plus compact fallback visual similarity
- Audio waveform/BPM metadata plus embedded pure-Rust playback controls, and font preview/activation; multi-page PDF and LibreOffice-rendered Office quick previews plus PDF/RAW/design previews, embedded archive previews for Sketch/XD/iWork/mindmap-style formats, text fallbacks for legacy Office plus shaded material-aware thumbnails across supported 3D formats
- External SRT/WebVTT subtitles for videos: explicit per-item loading, synchronized quick-preview overlay, removal and Eaglepack/Eagle-library roundtrip preservation
- Library switching, local library history and per-library preferences
- Eagle `.library` import for originals with original item IDs/thumbnails, tags, folder hierarchy/covers/order metadata, visible sidebar folder covers, nested smart folders, annotations, ratings, URLs, EXIF/audio metadata and trash state
- Opt-in local HTTP API on port 41595 (fallback 41695/41795) with installation-bound read/mutate tokens, exact Host/Origin checks, extension pairing, rate/body limits, an Eagle-inspired v2 surface, a streamable-HTTP MCP endpoint at `/mcp` with scoped import/update/replace-file tools, and an isolated local web plugin host
- CLI importer: `cargo run --bin aerie-import -- <paths...>`

## Desktop architecture

The GPUI shell is split by responsibility instead of concentrated in one application file: `app_import`, `app_navigation`, `app_catalog`, `app_library_state`, `app_library_tools`, `app_asset_operations`, `app_playback`, `app_preview`, `app_layout`, `app_context_menus`, `app_overlays` and `app_keyboard_actions` contain the domain-specific `Aerie` implementations; shortcuts, themes, settings, localization, dependency inventory, smart-rule definitions, query parsing, preview geometry, formatting and operation-history snapshots live in smaller modules. `main.rs` keeps application state construction, top-level render composition and process startup. Library/domain logic remains in `library.rs`, `model.rs`, `api.rs`, `plugins.rs`, `security.rs` and `neural.rs`.


## Run

Linux system dependencies for GPUI include fontconfig, wayland/x11 development packages, FFmpeg for video thumbnails and optional renderer utilities such as ImageMagick plus Poppler (`pdftoppm`) for design/RAW/PDF previews. LibreOffice is optional and enables real multi-page layout rendering for Office documents. Node.js plus bubblewrap are optional and enable sandboxed Eagle-style JavaScript thumbnail hooks supplied by preview plugins.

```bash
cargo run
```

Run the importer:

```bash
cargo run --bin aerie-import -- ~/Pictures ~/Downloads/reference-board
cargo run --bin aerie-import -- "~/Eagle libraries/Main.library"
```

The default library is stored at:

```text
~/.local/share/aerie/default.aerielib
```

Use **Library tools → Auto-import: Off/On** to opt in to the per-library watch folder. Files dropped into `~/.local/share/aerie/auto-import/<library>` are imported asynchronously after they finish copying and then removed from that watch folder. Use “Auto-import folder…” to open the folder for the active library.

## Neural AI search

Type an `ai:` query in the desktop search field, for example `ai: rainbow stripes video test pattern`, or click the toolbar AI button after entering a query. Results are ranked by local CLIP image/text similarity. The end-to-end search also remains available through `/api/v2/aiSearch/searchByText`, `searchByItemId` and `searchByBase64`.

Aerie does not download the CLIP models automatically. If the cache is absent, choose **Library tools → Enable AI model download…** in the desktop app. The consent text identifies the payload before download: OpenAI CLIP ViT-B/32 text and vision ONNX models, approximately 580 MB, MIT license, fetched from the Qdrant FastEmbed Hugging Face repositories into `~/.local/share/aerie/models`. Embedding inference and indexing then run locally; image vectors are cached inside the active library. `/api/sync/full` precomputes pending neural embeddings.

Without consent, or if the download/model initialization fails, Aerie remains offline and uses a deterministic mock embedding model. Mock search is intentionally degraded and is labelled as `deterministic-offline-mock-v1` in AI-search status rather than being presented as CLIP. Existing complete caches can be used without a new download.

## Custom shortcuts

Use the sidebar “Keyboard shortcuts…” editor to browse actions, edit GPUI keystroke syntax, save live shortcuts, or reset defaults. Overrides persist in `~/.local/share/aerie/shortcuts.json` as a JSON object keyed by action name. Example:

```json
{
  "QuickSearchOpen": "ctrl-k",
  "TogglePreview": "ctrl-space",
  "UndoImageEdit": "ctrl-u"
}
```

Available action names are `NextAsset`, `PreviousAsset`, `TogglePreview`, `ToggleSlideshow`, `ClosePreview`, `TrashSelection`, `SelectAllAssets`, `FocusSearch`, `QuickSearchOpen`, `PasteImport`, `DuplicateAsset`, `ToggleFilterPanel`, `ResetFilterPanel`, `CopyTagsShortcut`, `PasteTagsShortcut`, `LayoutGridMode`, `LayoutJustifiedMode`, `LayoutWaterfallMode`, `LayoutListMode`, `ViewAllMode`, `ViewUnfiledMode`, `ViewUntaggedMode`, `ViewRecentMode`, `ViewRandomMode`, `ViewTrashMode`, `ZoomInShortcut`, `ZoomOutShortcut`, `ZoomActualSize`, `OpenSelectedAsset`, `ToggleSidebarPanel`, `ToggleInspectorPanel`, `ToggleAllPanels`, `UndoImageEdit` and `RedoImageEdit`. Invalid entries fall back to the default binding.

## Local API and security

The API listener is loopback-only, but loopback is not treated as authorization. It is disabled by default for a new installation; enable it explicitly from **Library tools → Local API: Off**. Minimal health and isolated static plugin shells remain available while disabled. When enabled, Aerie uses `~/.local/share/aerie/security.json` (mode `0600`) with separate installation-bound read and mutate tokens plus origin-associated extension tokens. Tokens are accepted only in `Authorization: Bearer` or `X-Aerie-Token` headers, never in query strings. Exact `Host`, allowed browser `Origin`, JSON content type, JSON object shape, body-size limits, strict schemas for high-risk sensitive routes, read/mutate scope checks, per-minute rate limits and a bounded active-request queue are enforced. Browser-plugin origins are capped to read scope. Sensitive local-file import, file replacement, custom thumbnail updates and filesystem reveal routes require the master admin token rather than a browser-extension token; MCP tools enforce the same per-tool scope (`aerie_import_paths`/`aerie_replace_file` require admin, `aerie_update_asset` mutate). API custom-thumbnail updates only accept non-symlink image files inside the library root and re-encode them as validated PNG thumbnails.

Folder passwords are stored as salted PBKDF2-HMAC-SHA256 verifiers (legacy Base64 values are migrated once on open), are never serialized by folder APIs, and locked-folder assets are filtered from item/query/file/thumbnail/search/plugin endpoints, aggregate counts/tags/folders and every mutating item route (comments, duplicate, transforms, rename, replacement, thumbnails) until the calling token unlocks the nearest locked ancestor for a 30-minute session. Nested folders resolve the nearest locked ancestor in both desktop and API unlock flows. This is access control, not file encryption; locked files remain readable on disk.

Read example:

```bash
TOKEN=$(python3 -c 'import json,os;print(json.load(open(os.path.expanduser("~/.local/share/aerie/security.json")))["read_token"])')
curl -H "Authorization: Bearer $TOKEN" \
  'http://127.0.0.1:41595/api/v2/item/get?limit=20'
```

Implemented route groups include app/library info/history/switch, item get/query/count/add/update/replaceFile/file/thumbnail/comments/trash/batch operations, folder/tag/tag-group CRUD and aggregation, smart-folder CRUD/items/rules, AI-search status/similarity and import-from-path/URL/base64. HTTPS URL imports reject credentials, non-HTTPS public URLs, private/internal IP literals and private DNS resolutions; loopback test fixtures require `AERIE_ALLOW_LOCAL_URL_IMPORT=1`. Redirects are bounded and revalidated. The exact API is still evolving toward broader compatibility. Implemented POST routes, including MCP JSON-RPC tool arguments, have bounded top-level payload schemas that reject unsupported fields and wrong types; nested Eagle smart-rule dialects are normalized at the boundary.

## Plugins

Aerie can serve explicitly enabled Eagle-style web plugins from `~/.local/share/aerie/plugins`. Use the sidebar “Plugins…” button or open `http://localhost:41595/plugins/` while the app is running. The index links each plugin to a separate `<plugin>.localhost` subdomain origin while API access uses `127.0.0.1`; responses include a restrictive CSP, nosniff and no-referrer headers. HTML pages automatically receive `/plugin-host.js`, which implements a practical read-oriented subset of the browser-side `eagle` object using a per-plugin read-only session token rather than the installation master token: plugin lifecycle callbacks, library info/history, item query/get/file helpers, folder/tag reads, notifications, clipboard helpers and CLIP/mock AI text search. Plugin session tokens are stored in `security.json`, are origin-bound when the browser supplies `Origin`, and can be revoked independently by removing that plugin's token entry and restarting Aerie.

Plugin execution is opt-in and policy-controlled in `~/.local/share/aerie/plugin-security.json` (mode `0600`). Policy keys are plugin installation directory names; legacy manifest-ID keys are migrated so one plugin cannot inherit another directory's approval. A plugin must be enabled explicitly; thumbnail hooks additionally require both the policy flag and a manifest capability declaration (`thumbnail-hook` or `thumbnailHook`). Manifest paths are canonicalized and symlinks escaping the plugin directory are rejected. On Linux, Node.js thumbnail hooks execute through bubblewrap by default: all namespaces are unshared (including networking), the host filesystem is not broadly mounted, only the runtime system directories needed to execute Node.js are read-only, home/run/proc/sys are hidden or empty, the plugin and single input file are read-only, output goes to an isolated staging directory, per-file and total staged output are size-limited, CPU/open-file/core-file resource limits are applied before exec, stdout/stderr are bounded and concurrently drained, deadlines clean up the child process group, output must decode as a bounded-dimension image and is normalized when its bytes do not match the destination image format, and only then is a validated regular output file copied back. If bubblewrap is unavailable the hook is refused. `AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS=1` is an explicit unsafe compatibility opt-in and should never be used for untrusted plugins. Browser plugin pages rely on browser/CSP plus per-plugin origin isolation; they are not operating-system sandboxes.

Independent example plugins live in `examples/plugins/library-summary` (window/AI search) and `examples/plugins/text-preview` (viewer/inspector plus file access):

```bash
mkdir -p ~/.local/share/aerie/plugins
cp -r examples/plugins/library-summary ~/.local/share/aerie/plugins/
cp -r examples/plugins/text-preview ~/.local/share/aerie/plugins/
```

After copying examples, enable exactly the intended plugin directory keys and capabilities in `plugin-security.json`. The host is a compatibility layer, not Electron: general Node.js filesystem APIs inside browser pages, native modules, embedded in-app preview/inspector rendering and the full Eagle window/context-menu API are not implemented.

## Library format

Aerie uses an open directory format:

```text
default.aerielib/
  library.db       SQLite index
  objects/         managed asset copies
  thumbnails/      generated thumbnails
  metadata/        per-asset JSON sidecars
```

Managed object, thumbnail and image-edit history references in SQLite and JSON sidecars are portable root-relative paths inside `objects/`, `thumbnails/` and `history/`; opening a library validates and rebases them to the current root. Legacy absolute paths are migrated only when they are contained managed references or recognizable objects/thumbnails/history paths, while traversal, symlinks and outside-root managed paths fail closed. `originalPath` remains external source metadata and is intentionally not forced into the library. The JSON sidecars are redundant exports of database metadata intended for sync, inspection and future interoperability. SQLite is the authoritative index.

## Backup, restore and cache limits

Use **Library tools → Backup library…** to create a timestamped backup. Backup copying rejects the library itself or nested destinations before creating anything, stages into an incomplete directory, excludes live WAL/cache state, preflights available disk space, supports cooperative cancellation through the library API and toolbar cancel control, uses SQLite online backup rather than plain database copying, verifies `PRAGMA integrity_check`, verifies database-referenced object hashes, writes a v2 per-file size/SHA-256 manifest and atomically renames the result. **Restore backup…** requires a second explicit click labelled as destructive; restore validates the v2 manifest bytes and database integrity, stages the replacement, uses recovery markers for interruption reconciliation and replaces the active library directory only after validation. Portable references are rebased on open, so a backup restored to a separate root does not read, edit or delete the source library; regression coverage includes cross-root undo history and source-sentinel preservation.

Generated preview caches (video streams, animation frames, grayscale images and Office/PDF conversion cache) have an explicit disk budget. **Library tools → Cache budget** cycles 256 MiB, 1 GiB and 4 GiB; least-recently-modified generated cache files are evicted without touching managed originals, thumbnails, metadata or the SQLite database.

## Roadmap

The active parity matrix lives in [docs/parity.md](docs/parity.md), with research context in [docs/reverse-engineering.md](docs/reverse-engineering.md) and capture instructions in [browser-extension/README.md](browser-extension/README.md). Major remaining areas are deeper application-specific Eagle state compatibility, in-process native audio/video demux/decode, full physically based 3D materials/animation, interactive plugin/API mutation approval and deeper sandbox resource confinement, true drawer-style overlay inspector behavior, compact filter-chip popups, comprehensive localization/accessibility, real 1k/10k/50k input-to-paint benchmarks and reducer-level tests around the extracted GPUI modules. This is not yet full Eagle parity.

## Platforms, dependencies and quality gate

Linux is the tested development platform. macOS and Windows are not claimed as supported until they are built and tested. Required build dependencies are the normal Rust/GPUI Linux toolchain and system font/Windowing libraries. Optional runtime dependencies improve format coverage: FFmpeg/FFprobe for video/audio metadata and streaming frames, ImageMagick for additional image/design delegates, Poppler for PDF pages, LibreOffice for Office layout rendering, Node.js plus bubblewrap for explicitly enabled sandboxed plugin thumbnail hooks, and fontconfig for font activation. Missing optional tools degrade only the affected previews; desktop fallback messages identify the missing capability and exact install command, and **Library tools → Dependencies…** shows live recovery guidance. They are not network services.

`rust-toolchain.toml` pins Rust 1.101.0 with rustfmt and Clippy. `.github/workflows/ci.yml` is a real runnable Linux workflow for `cargo fmt --check`, `cargo clippy --locked --all-targets` and `cargo test --locked`, with failure propagation through the log pipeline and the test log uploaded as an artifact. Clippy currently runs with warnings visible rather than `-D warnings`; do not interpret the workflow as a zero-warning gate or as a hosted green result until GitHub has actually run it.

## License

MIT. See [LICENSE](LICENSE).
