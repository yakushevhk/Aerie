# Aerie

Aerie is an open-source visual asset and reference manager built with Rust and GPUI. It is designed as a clean-room, local-first analog of Eagle: a fast desktop library for images, videos, audio, fonts, documents, bookmarks and design references.

The project is independent and is not affiliated with Eagle. Compatibility notes are based on inspection of publicly distributed artifacts and interoperability formats; Aerie does not reuse Eagle's proprietary code or assets.

## Current features

- Native Rust/GPUI desktop interface
- Local `.aerielib` library with SQLite metadata and FTS5 search index
- Import files and recursive folders without moving the originals
- Raster thumbnails, dimensions and automatic color palettes
- Video thumbnails and dimensions through FFmpeg/FFprobe
- Search by filename, notes, tags, folders and extension
- Filter by kind, rating, color, folder, tag, trash and duplicates
- Sidebar counts, smart built-ins, inspector, quick preview and zoomable card size
- Rating, tags, folders, notes, trash/restore and permanent deletion
- Multi-select with Ctrl/Super-click, Shift ranges and batch metadata operations
- Grid, waterfall and list layouts with persistent view preferences
- Keyboard navigation, quick preview, clipboard import and drag-and-drop import
- Batch rename, batch export and removable tag/folder badges
- Editable smart folders with a compact rule builder
- Audio waveform and font preview thumbnails; PDF/RAW/design-file preview fallbacks
- Library switching, local library history and per-library preferences
- Eagle `.library` import for originals, tags, folder hierarchy, smart folders, annotations, ratings, URLs and trash state
- Local HTTP API on port 41595 (fallback 41695/41795) with an Eagle-inspired v2 surface
- CLI importer: `cargo run --bin aerie-import -- <paths...>`

## Run

Linux system dependencies for GPUI include fontconfig, wayland/x11 development packages and FFmpeg for video thumbnails.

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

Implemented route groups include app/library info/history/switch, item get/query/count/add/update/thumbnail, folder/tag aggregation, smart-folder listing/creation/items/rules and import-from-path/URL. The exact API is still evolving toward broader compatibility.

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

The active parity matrix lives in [docs/parity.md](docs/parity.md). Major upcoming areas are editable smart folders, richer layout modes, browser capture, clipboard/drag import, font/audio/design-file previews, library switching/merge/export, background indexing, plugin hooks and optional semantic search.

## License

MIT. See [LICENSE](LICENSE).
