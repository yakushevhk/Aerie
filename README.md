# Aerie

Aerie is an open-source visual asset and reference manager built with Rust and GPUI. It is designed as a clean-room, local-first analog of Eagle: a fast desktop library for images, videos, audio, fonts, documents, bookmarks and design references.

The project is independent and is not affiliated with Eagle. Compatibility notes are based on inspection of publicly distributed artifacts and interoperability formats; Aerie does not reuse Eagle's proprietary code or assets.

## Current features

- Native Rust/GPUI desktop interface
- Local `.aerielib` library with SQLite metadata and FTS5 search index
- Import files and recursive folders without moving the originals, plus a per-library auto-import watch folder
- Raster thumbnails, dimensions and automatic color palettes
- Video thumbnails and dimensions through FFmpeg/FFprobe
- Search by filename, notes, tags, folders and extension, plus neural cross-modal `ai:` search in the desktop search field
- Filter by kind (including bookmarks), rating, color, shape, duration, file size, dimensions, dates, annotation state, BPM, camera, folder, tag, trash and duplicates
- Sidebar counts, smart built-ins, inspector, quick preview and zoomable card size
- Rating, tags, folders, notes, tag/folder copy-paste-clear workflows, trash/restore and permanent deletion
- Multi-select with Ctrl/Super-click, Shift ranges and batch metadata operations
- Grid, waterfall, justified and row-virtualized grid/list layouts with global/per-folder/smart-folder ordering and direction, multi-select drag-based manual ordering, folder-scoped pinning and persistent view preferences
- Eagle-inspired keyboard shortcuts for navigation, layouts, panels, filters, zoom and organization, plus quick preview, Ctrl+J quick-search palette, clipboard import and drag-and-drop import
- Persistent Auto, Light, LightGray, Gray, Dark, Blue and Purple desktop colorways covering native controls and the custom library interface
- Batch export, image-to-WebP conversion, rotate/flip, interactive freeform/center-crop editing with persistent undo/redo and removable tag/folder badges
- Visual smart-folder editor with nested condition groups, TRUE/FALSE inversion, parent selection, any/all matching, regex/date/between/set rules and Eagle nested-condition import
- Folder/tag catalogs, nested folder display, folder auto-tags, batch rename and exact/perceptual duplicate resolution
- Playback-timestamped audio comments plus inspector add/edit/delete UI, Eagle rectangular/video annotation metadata compatibility with interactive quick-preview rectangle drawing, moving and resizing, custom thumbnails, thumbnail refresh, responsive embedded text/code quick preview, webpage screenshot capture and browser capture extension
- Library backup, `.aerielib` merge import, CSV metadata export and Eaglepack export/import roundtrip
- Local CLIP neural text/image embedding search endpoints with cached vectors, plus compact fallback visual similarity
- Audio waveform/BPM metadata plus embedded pure-Rust playback controls, and font preview/activation; multi-page PDF and LibreOffice-rendered Office quick previews plus PDF/RAW/design previews, embedded archive previews for Sketch/XD/iWork/mindmap-style formats, text fallbacks for legacy Office plus shaded material-aware thumbnails across supported 3D formats
- Library switching, local library history and per-library preferences
- Eagle `.library` import for originals with original item IDs/thumbnails, tags, folder hierarchy/covers/order metadata, visible sidebar folder covers, nested smart folders, annotations, ratings, URLs, EXIF/audio metadata and trash state
- Local HTTP API on port 41595 (fallback 41695/41795) with an Eagle-inspired v2 surface, a streamable-HTTP MCP endpoint at `/mcp`, and a local Eagle-style web plugin host
- CLI importer: `cargo run --bin aerie-import -- <paths...>`

## Run

Linux system dependencies for GPUI include fontconfig, wayland/x11 development packages, FFmpeg for video thumbnails and optional renderer utilities such as ImageMagick plus Poppler (`pdftoppm`) for design/RAW/PDF previews. LibreOffice is optional and enables real multi-page layout rendering for Office documents. Node.js is optional and enables Eagle-style JavaScript thumbnail hooks supplied by preview plugins.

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

Files dropped into `~/.local/share/aerie/auto-import/default` are imported after they finish copying and then removed from that watch folder. Use the sidebar “Auto-import folder…” button to open the folder for the active library.

## Neural AI search

Type an `ai:` query in the desktop search field, for example `ai: rainbow stripes video test pattern`, or click the toolbar AI button after entering a query. Results are ranked by local CLIP image/text similarity. The end-to-end search also remains available through `/api/v2/aiSearch/searchByText`, `searchByItemId` and `searchByBase64`.

On first use Aerie downloads the FastEmbed CLIP vision/text ONNX models into `~/.local/share/aerie/models` (roughly 580 MB). Embedding inference and indexing then run locally; image vectors are cached inside the active library. `/api/sync/full` precomputes pending neural embeddings.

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

## Local API

When the desktop app is running:

```bash
curl http://127.0.0.1:41595/api/v2/app/info
curl 'http://127.0.0.1:41595/api/v2/item/get?limit=20'
curl -X POST http://127.0.0.1:41595/api/v2/item/query \
  -H 'content-type: application/json' \
  -d '{"query":"red","limit":20}'
curl -X POST http://127.0.0.1:41595/api/v2/item/update \
  -H 'content-type: application/json' \
  -d '{"id":"asset-id","rating":5,"tags":["moodboard"],"folders":["project"]}'
```

Implemented route groups include app/library info/history/switch, item get/query/count/add/update/file/thumbnail/comments/trash/batch operations, folder/tag/tag-group CRUD and aggregation, smart-folder CRUD/items/rules, AI-search status/similarity and import-from-path/URL/base64. The exact API is still evolving toward broader compatibility.

## Plugins

Aerie can serve Eagle-style web plugins from `~/.local/share/aerie/plugins`. Use the sidebar “Plugins…” button or open `http://127.0.0.1:41595/plugins/` while the app is running. HTML pages are served locally and automatically receive `/plugin-host.js`, which implements a practical subset of the browser-side `eagle` object: plugin lifecycle callbacks, library info/history, item query/get/add/save helpers, folder/tag reads, notifications, clipboard helpers and CLIP AI text search. Manifest `preview` thumbnail hooks are executed through Node.js with Eagle-style `{ src, dest, item }` arguments and can update thumbnail dimensions; matching viewer/inspector pages can be opened for the selected asset from the inspector “Plugin view” button. Browser-side plugin items expose managed file data through `item.text()`, `item.blob()` and `item.arrayBuffer()` in addition to Eagle-like paths.

Independent example plugins live in `examples/plugins/library-summary` (window/AI search) and `examples/plugins/text-preview` (viewer/inspector plus file access):

```bash
mkdir -p ~/.local/share/aerie/plugins
cp -r examples/plugins/library-summary ~/.local/share/aerie/plugins/
cp -r examples/plugins/text-preview ~/.local/share/aerie/plugins/
```

The host is a compatibility layer, not Electron: general Node.js filesystem APIs inside browser pages, native modules, embedded in-app preview/inspector rendering and the full Eagle window/context-menu API are not implemented.

## Library format

Aerie uses an open directory format:

```text
default.aerielib/
  library.db       SQLite index
  objects/         managed asset copies
  thumbnails/      generated thumbnails
  metadata/        per-asset JSON sidecars
```

The JSON sidecars are redundant exports of database metadata intended for sync, inspection and future interoperability. SQLite is the authoritative index.

## Roadmap

The active parity matrix lives in [docs/parity.md](docs/parity.md), with research context in [docs/reverse-engineering.md](docs/reverse-engineering.md) and capture instructions in [browser-extension/README.md](browser-extension/README.md). Major remaining areas are neural semantic models, true Office/design-file layout rendering, deeper plugin hooks, in-process native audio/video decode, full physically based 3D materials/textures and the deepest application-specific Eagle state compatibility.

## License

MIT. See [LICENSE](LICENSE).
