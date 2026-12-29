# Aerie library format

A library is a plain directory whose suffix is `.aerielib`. It is designed to be portable, inspectable, backup-friendly, and sync-tool friendly.

```text
name.aerielib/
  library.db
  objects/
    <uuid>.<extension>
  thumbnails/
    <uuid>.jpg or <uuid>.png
    custom-<uuid>.png
    video-stream-v3/       generated video frame cache
    office-pdf/            generated Office PDF cache
    pdf-pages/             generated PDF page cache
  metadata/
    <uuid>.json
  history/
    <uuid>.<extension>     image-edit snapshots
  cache/
    grayscale-<uuid>-*.png
    gif-frames/<uuid>/     generated animation frames
  preferences.json
  smartfolders.json
  operation-history.json
  quick-search-history.json
```

Additional optional files such as `icon.png`, backup/restore markers, or temporary atomic-write files may appear while Aerie is running. Temporary files are cleaned up or reconciled on open.

## SQLite

`library.db` is the authoritative index (WAL journal mode). It contains an `assets` table and an FTS5 `asset_search` table, plus comments, folder/tag catalogs, quick access, tag groups, image-edit history, source metadata, perceptual hashes, and visual/neural embedding tables. `PRAGMA user_version` records the current schema/migration version. Assets store names, managed and original paths, dimensions, MIME/type information, rating, notes, tags, folders, ordering/pinning metadata, extracted palette colors and ratios, SHA-256, timestamps, source URL, attribution/license metadata, trash state, and media metadata.

Managed paths in SQLite (`objects/...`, `thumbnails/...`, `history/...`) are root-relative. On open Aerie validates containment, rejects traversal/outside-root references, migrates recognized legacy absolute paths fail-closed, and supports portable backup/restore across roots. `originalPath` is external provenance metadata and is not required to be inside the library.

## Objects

Source files are copied into `objects/` using a UUID and normalized lowercase extension. Copies are streamed with disk-space preflight, size/SHA-256 checks, cancellation support, and staged cleanup on failure. Existing bytes can be reused for duplicate imports when requested.

## Thumbnails and caches

Raster thumbnails are bounded-size images: transparent sources preserve alpha as PNG; opaque sources may use JPEG. Video/audio/font/PDF/Office/design/3D previews and custom thumbnails are generated where the matching renderer is available. Plugin thumbnail hooks are opt-in and sandboxed separately.

Generated caches (video streams, animation frames, grayscale images, Office/PDF conversions, and PDF pages) count toward the configurable cache budget and may be evicted. Originals, metadata sidecars, custom thumbnails, the database, and edit history are never evicted as cache.

## Sidecars

Every asset has a pretty-printed JSON sidecar in `metadata/`. Sidecars are portable metadata exports intended for inspection, sync, and recovery. They are rewritten atomically when editable metadata changes; SQLite remains authoritative.

## Preferences and recovery

Per-library `preferences.json` stores UI layout, theme, language, filters, saved filters, recent tags, and similar preferences. `smartfolders.json` stores smart-folder definitions; operation history and quick-search history are bounded JSON files. Writes are atomic (temporary file plus rename). If a JSON file is malformed, Aerie quarantines the original as `<name>.corrupt-<timestamp>` beside it and continues with defaults instead of silently overwriting the evidence.
