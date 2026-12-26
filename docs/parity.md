# Eagle parity matrix

Aerie is being built as a clean-room analog. This matrix distinguishes implemented behavior from compatibility targets and remaining work.

| Area | Status | Notes |
|---|---:|---|
| Local asset library | Implemented | `.aerielib`, managed copies, SQLite/FTS5, JSON sidecars |
| Import files/folders | Implemented | Recursive folder scan; asynchronous UI import |
| Raster thumbnails | Implemented | PNG/JPEG/GIF/WebP/BMP/ICO/TIFF decoding through `image` |
| Video thumbnails | Implemented | FFmpeg frame extraction and FFprobe dimensions |
| Color palette extraction/filter | Implemented | Hue-bucketed palettes, palette filter bar |
| Search | Partial | FTS index exists; UI currently performs flexible local matching |
| Rating/tags/folders/notes | Implemented | Single and multi-select batch editing |
| Trash/restore/delete | Implemented | Batch-aware |
| Duplicate detection | Partial | SHA-256 grouping and sidebar filter; batch trash/export can resolve groups manually |
| Quick preview | Partial | Full images plus generated video/audio/font/PDF/RAW/design thumbnails where renderers exist |
| Grid sizing/sorting/type filters | Implemented | Zoom slider, newest/oldest/name/size/rating, broad kind filters, persistent preferences |
| Local HTTP API | Partial | Eagle-inspired v2 subset on 41595 |
| Import Eagle `.library` | Partial | Originals, core metadata, folder paths and approximated smart folders; original IDs/hierarchy metadata not preserved exactly |
| Smart folders | Implemented | Editable rules in UI/API, imported Eagle rules approximated; advanced Eagle rule types incomplete |
| List/waterfall/justified layouts | Partial | Grid, waterfall and list implemented; justified layout missing |
| Clipboard/drag/drop import | Implemented | Ctrl+V handles files/URLs/images; operating-system file drops import recursively |
| Browser extension/URL capture | Partial | UI/API URL import and clipboard URLs; no extension or bookmark renderer yet |
| Font previews | Implemented | ImageMagick/FreeType sample-card thumbnails |
| Audio playback/waveforms | Partial | FFmpeg waveform thumbnails; no in-app playback transport yet |
| RAW/PDF/Office/design-file previews | Partial | PDF plus ImageMagick RAW/design fallbacks; Office previews missing |
| 3D model previews | Missing | Requires a 3D renderer |
| Library switching/merge/backup | Partial | Library switching/history/preferences implemented; merge/backup missing |
| Export/Eaglepack/CSV | Partial | Batch export of managed originals; Eaglepack/CSV missing |
| Plugin API/MCP | Missing | Local HTTP API is the first integration surface |
| AI semantic search | Missing | Endpoint reports not installed; no bundled model yet |
| Cloud sync/sharing | Not planned as a backend | Open file format is intended to be sync-tool friendly |

## Evidence-derived interoperability targets

The Eagle desktop format uses a `.library` directory, library-level `metadata.json`, and per-item `images/<id>.info/` directories. Item metadata includes fields such as `id`, `name`, `ext`, `tags`, `folders`, `isDeleted`, `url`, `annotation`, `modificationTime` and `star`; originals are stored beside item metadata and generated thumbnails use a `_thumbnail.png` naming convention. Eagle exposes a local API commonly bound to port 41595 with item, folder, smart-folder, tag, library, application and AI-search route groups.

Aerie implements these as interoperability facts with independently written Rust code.
