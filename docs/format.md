# Aerie library format

The library is a plain directory whose suffix is `.aerielib`.

```text
name.aerielib/
  library.db
  objects/
    <uuid>.<extension>
  thumbnails/
    <uuid>.jpg
  metadata/
    <uuid>.json
```

## SQLite

`library.db` is the authoritative index. It contains an `assets` table and an FTS5 `asset_search` table. Assets carry names, managed and original paths, dimensions, MIME/type information, rating, notes, tags, folders, extracted palette colors, SHA-256, timestamps, source URL and trash state.

## Objects

Files are copied into `objects/` using a UUID and normalized lowercase extension. This keeps the library self-contained and makes deduplication independent of source filename.

## Thumbnails

Raster images are resized to bounded JPEG thumbnails. Videos use a frame extracted by FFmpeg. Other file kinds currently use type placeholders in the UI.

## Sidecars

Every asset has a pretty-printed JSON sidecar in `metadata/`. Sidecars are rewritten when editable metadata changes. They are intentionally easy to inspect in Git, sync tools and backup systems.
