# Eagle parity matrix

Aerie is being built as a clean-room analog. This matrix distinguishes implemented behavior from compatibility targets and remaining work.

| Area | Status | Notes |
|---|---:|---|
| Local asset library | Implemented | `.aerielib`, managed copies, SQLite/FTS5, JSON sidecars |
| Import files/folders | Implemented | Recursive folder scan; asynchronous multi-worker UI import with parallel thumbnail/metadata generation; Eagle-style per-library auto-import watch folders; Eagle/Aerie library directories detected and merged |
| Raster thumbnails | Implemented | PNG/JPEG/JPE/JFIF/GIF/WebP/BMP/ICO/TIFF decoding through `image` with EXIF orientation normalization, plus ImageMagick fallback coverage for additional Eagle-supported image/RAW/design extensions where system delegates exist |
| Video thumbnails | Implemented | FFmpeg frame extraction and FFprobe dimensions across the broad Eagle video extension set supported by FFmpeg |
| Color palette extraction/filter | Implemented | Hue-bucketed palettes with Eagle-compatible ratio metadata roundtrips, CIEDE2000 color matching and palette filter bar |
| Search | Partial | Structured tokens (`tag:`, `folder:`, `ext:`, `rating:`, `type:`, `url:`, dimensions, size, duration, BPM, camera and EXIF numeric fields), multi-term matching, compact local semantic embeddings, one-click visually-similar filtering and FTS-backed persistence; no neural embedding model yet |
| Folder passwords | Partial | Eagle-compatible password/passwordTips metadata imports/exports; UI can protect, unlock and remove locks, stronger encrypted protection remains missing |
| Image editing | Partial | Lossless-style rotate/flip operations plus interactive freeform rectangle crop and center-aspect cropping through library/API/UI; persistent undo/redo history restores pixels, metadata and conversion format; the desktop runtime also orders cross-asset metadata edits and image edits in one persistent undo/redo stack, while folder/smart-folder/order-direction operations remain missing |
| Rating/tags/folders/notes | Implemented | Single and multi-select batch editing with tokenized batch rename plus Eagle-style asset duplication, editable badges, copy/paste/clear organization workflows plus copying managed files, paths and image data to the system clipboard, folder/tag catalogs, explicit folder/smart-folder/tag delete controls, reorderable tags/tag groups, folder auto-tags and renaming |
| Comments | Partial | API-backed item comments with inspector add/edit/delete UI; Eagle rectangular/video annotation metadata imports/exports; thumbnails can be regenerated or replaced from clipboard image data; quick preview supports interactive rectangle drawing, moving, resizing and text editing; audio and embedded-video comments capture the current playback timestamp |
| Font activation | Implemented | Linux user-font activation/deactivation through fontconfig and smart-rule activation state |
| Trash/restore/delete | Implemented | Batch-aware |
| Duplicate detection | Implemented | SHA-256 exact grouping plus cached Eagle-style perceptual pHash similar-image grouping, duplicate scan banner and keep-newest/keep-oldest resolution |
| Quick preview | Partial | Full images with F5 auto-advance slideshow plus generated video/audio/font/PDF/RAW/design/Office/3D thumbnails where renderers exist; grid, list and justified modes use GPUI uniform-list row virtualization; waterfall uses GPUI variable-height list virtualization with positional masonry bands |
| Advanced quick filters | Partial | Visual shape/aspect-ratio/duration/size/BPM/camera/width/height/import-date/modified-date/annotation-state filters plus structured tokens; per-filter include/exclude inversion plus `!`-negated numeric/date/camera rules are implemented; mixed per-shape/per-annotation combinations remain partial |
| Grid sizing/sorting/type filters | Implemented | Zoom slider, global sorting, per-folder/smart-folder Eagle `orderBy`/`sortIncrease` modes, single and multi-select drag-based manual item ordering, folder-scoped pin/unpin priority ordering, broad kind filters, persistent preferences and advanced filter state |
| Local HTTP API | Partial | Broad v2/legacy application, item, folder/unlock/recent, tag, smart-folder, comments, thumbnail/palette, library/icon and AI-search surface on 41595, including legacy AI status/health/full-sync plus text/item-ID/multipart-image search routes |
| Import Eagle `.library` | Partial | Originals, original item IDs/thumbnails, core metadata, folder hierarchy/password/cover/order/direction plus tag-group color/starred-tag/quick-access metadata with visible sidebar covers, nested smart conditions, EXIF/audio metadata and trash state imported; manual item order values, folder-scoped pinned ordering and unknown vendor-specific item metadata are preserved, while other unrelated application state is not complete |
| Smart folders | Implemented | Visual nested-condition editor with TRUE/FALSE groups, parent selection/editing, Eagle condition groups, parent inheritance, regex/date/between/set/type/shape/color/duration/font/camera rules; Eagle 4:3/3:4/16:9/9:16 ratio filters are implemented; some camera edge cases remain partial |
| List/waterfall/justified layouts | Implemented | Grid/list/justified/waterfall virtualized layouts implemented |
| Context menus | Partial | Asset right-click menu covers open, duplicate, copy file/path/image, similar search and trash/restore; full Eagle context-menu surface remains missing |
| Keyboard shortcuts | Partial | Eagle-inspired navigation, layout, panel, filter, zoom, random/view and organization shortcuts; global JSON shortcut overrides are implemented, while a visual shortcut editor remains missing; Ctrl+J quick-search palette with keyboard/click result selection is implemented |
| Clipboard/drag/drop import | Implemented | Ctrl+V handles files/URLs/images; operating-system file drops import recursively; asset drags can organize directly onto sidebar folders/tags |
| Browser extension/URL capture | Implemented | Unpacked Chromium extension with popup, context menus, configurable Alt+Shift+E keyboard capture, notifications, image/link/page capture, visible-tab and stitched full-page screenshots and clipboard URLs; loaded-extension capture was validated end-to-end against the local app |
| Font previews | Implemented | ImageMagick/FreeType sample-card thumbnails |
| Audio playback/waveforms | Partial | FFmpeg waveform thumbnails plus embedded pure-Rust audio pause/resume, seek, volume and clickable live progress through `rodio`; embedded video now plays FFmpeg-decoded frame sequences in quick preview with optional decoded audio plus quick-preview overlay play/pause, frame-based ±5s, clickable timeline seeking and volume controls where supported, with audio-clock frame synchronization when decoded audio is available; continuous native demux/decode playback remains missing |
| RAW/PDF/Office/design-file previews | Partial | PDF, EPUB cover extraction, Sketch/XD archive preview extraction, embedded Office package image extraction, OOXML document/sheet/slide text fallback previews plus catdoc/xls2csv/catppt legacy Office text extraction and ImageMagick RAW/design fallbacks |
| 3D model previews | Partial | Pure-Rust OBJ, STL, COLLADA, ASCII/binary FBX, ASCII PLY, 3DS, 3MF, basic IFC polyloop and indexed GLB wireframe thumbnails; material rendering remains missing |
| Library switching/merge/backup | Implemented | Library switching/history/preferences/icons, recursive backup and `.aerielib` merge import preserving asset metadata, comments, catalogs, quick access and icons |
| Image conversion | Implemented | Raster assets can be converted in place to WebP/PNG/JPEG through UI and API |
| Export/Eaglepack/CSV | Implemented | Batch export of managed originals, `metadata.csv`, Eagle-compatible `.library` export, and Eaglepack export/import roundtrip preserving item IDs, comments, smart folders, folder IDs, covers, ordering metadata, folder locks and unknown Eagle metadata fields |
| Plugin API/MCP | Partial | Streamable-HTTP MCP endpoint exposes library search/import/update/info tools; browser/plugin manifest hooks remain missing |
| AI semantic search | Partial | Compact local vector embeddings with synonym/color-aware text ranking and visual embeddings; no neural CLIP-class model yet |
| Cloud sync/sharing | Not planned as a backend | Open file format is intended to be sync-tool friendly |

## Evidence-derived interoperability targets

The Eagle desktop format uses a `.library` directory, library-level `metadata.json`, and per-item `images/<id>.info/` directories. Item metadata includes fields such as `id`, `name`, `ext`, `tags`, `folders`, `isDeleted`, `url`, `annotation`, `modificationTime` `star` and rectangular/video `comments`; originals are stored beside item metadata and generated thumbnails use a `_thumbnail.png` naming convention. Eagle exposes a local API commonly bound to port 41595 with item, folder, smart-folder, tag, library, application and AI-search route groups.

Aerie implements these as interoperability facts with independently written Rust code.
