# Eagle parity matrix

Aerie is being built as a clean-room analog. This matrix distinguishes implemented behavior from compatibility targets and remaining work.

| Area | Status | Notes |
|---|---:|---|
| Local asset library | Implemented | `.aerielib`, managed copies, SQLite/FTS5, JSON sidecars |
| Import files/folders | Implemented | Recursive folder scan; asynchronous UI import; Eagle/Aerie library directories detected and merged |
| Raster thumbnails | Implemented | PNG/JPEG/GIF/WebP/BMP/ICO/TIFF decoding through `image` |
| Video thumbnails | Implemented | FFmpeg frame extraction and FFprobe dimensions |
| Color palette extraction/filter | Implemented | Hue-bucketed palettes, palette filter bar |
| Search | Partial | Structured tokens (`tag:`, `folder:`, `ext:`, `rating:`, `type:`, `url:`), multi-term matching and FTS-backed persistence; no semantic embedding model yet |
| Rating/tags/folders/notes | Implemented | Single and multi-select batch editing, editable badges, folder/tag catalogs and renaming |
| Comments | Partial | API-backed item comments; no inspector UI yet |
| Font activation | Partial | Linux user-font activation/deactivation through fontconfig |
| Trash/restore/delete | Implemented | Batch-aware |
| Duplicate detection | Implemented | SHA-256 grouping, duplicate scan banner and keep-newest/keep-oldest resolution |
| Quick preview | Partial | Full images plus generated video/audio/font/PDF/RAW/design thumbnails where renderers exist; large libraries render incrementally |
| Grid sizing/sorting/type filters | Implemented | Zoom slider, newest/oldest/name/size/rating, broad kind filters, persistent preferences |
| Local HTTP API | Partial | Broad v2/legacy item, folder, tag, smart-folder, comments, thumbnail, library and AI-search surface on 41595 |
| Import Eagle `.library` | Partial | Originals, core metadata, folder paths and approximated smart folders; original IDs/hierarchy metadata not preserved exactly |
| Smart folders | Implemented | Editable rules in UI/API, imported Eagle rules approximated; advanced Eagle rule types incomplete |
| List/waterfall/justified layouts | Partial | Grid, waterfall and list implemented; justified layout missing |
| Clipboard/drag/drop import | Implemented | Ctrl+V handles files/URLs/images; operating-system file drops import recursively |
| Browser extension/URL capture | Implemented | Minimal unpacked Chromium extension, page screenshot capture, image/link capture, visible-tab screenshot and clipboard URLs |
| Font previews | Implemented | ImageMagick/FreeType sample-card thumbnails |
| Audio playback/waveforms | Partial | FFmpeg waveform thumbnails plus external `ffplay` playback control; no embedded transport yet |
| RAW/PDF/Office/design-file previews | Partial | PDF plus ImageMagick RAW/design fallbacks; Office previews missing |
| 3D model previews | Missing | Requires a 3D renderer |
| Library switching/merge/backup | Implemented | Library switching/history/preferences, recursive backup and `.aerielib` merge import |
| Export/Eaglepack/CSV | Partial | Batch export of managed originals plus `metadata.csv`; Eaglepack missing |
| Plugin API/MCP | Missing | Local HTTP API is the first integration surface |
| AI semantic search | Partial | Local heuristic text and palette-similarity endpoints; no semantic embedding model yet |
| Cloud sync/sharing | Not planned as a backend | Open file format is intended to be sync-tool friendly |

## Evidence-derived interoperability targets

The Eagle desktop format uses a `.library` directory, library-level `metadata.json`, and per-item `images/<id>.info/` directories. Item metadata includes fields such as `id`, `name`, `ext`, `tags`, `folders`, `isDeleted`, `url`, `annotation`, `modificationTime` and `star`; originals are stored beside item metadata and generated thumbnails use a `_thumbnail.png` naming convention. Eagle exposes a local API commonly bound to port 41595 with item, folder, smart-folder, tag, library, application and AI-search route groups.

Aerie implements these as interoperability facts with independently written Rust code.
