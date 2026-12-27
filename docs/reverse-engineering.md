# Clean-room reverse-engineering notes

This document records the independent interoperability findings used while building Aerie. It is a high-level summary of shipped-artifact evidence, not a copy of Eagle implementation code or assets.

## Evidence acquisition

The macOS Eagle installer was downloaded from the public Eagle website and the bundled Electron `app.asar` was analyzed locally with REA. The REA evidence file is retained in the private research archive rather than in this open-source repository.

REA's JavaScript application analysis examined 5,339 relevant files, read about 44.6 MB of text, parsed 4,445 JavaScript files, visited about 4.45 million AST nodes, and reported 17,157 findings. Static analysis has limits: dynamic requires, generated code, native behavior and runtime server state remain unknown unless separately observed.

## Library format observations

An Eagle library is a directory whose name ends in `.library`. Important observed structures are:

- library-level `metadata.json` describing folder and smart-folder catalogs;
- per-item directories under `images/`, normally named `<item-id>.info`;
- per-item `metadata.json` beside the original file;
- generated preview files using a `_thumbnail.png` naming convention;
- item fields including `id`, `name`, `ext`, `tags`, `folders`, `isDeleted`, `url`, `annotation`, `modificationTime` and `star`;
- folder IDs in item metadata resolved through the library folder catalog, with folder/smart-folder `coverId`/`orderBy`/`sortIncrease` metadata and per-item `order` fractional manual-order values and `pinned` timestamp priority values keyed by folder ID;
- smart-folder rule objects using property/method/value triples, condition groups with AND/OR matching and boolean inversion, plus parent smart-folder inheritance;
- Eaglepack packages as zip archives containing `pack.json` plus per-item `<id>.info` directories;
- media metadata for duration/BPM and camera fields such as camera model, ISO, aperture, focal length, shutter and capture timestamp.

Aerie intentionally uses a different `.aerielib` layout and schema. Its Eagle importer treats these facts as compatibility input and maps them into Aerie's own model.

## Local API observations

The shipped application contains a local HTTP API commonly bound to port `41595`. Route families observed in the artifact include:

- application and library information/history/switching;
- item add, query, update, thumbnail, comments, trash and batch operations;
- folder, tag, tag-group and smart-folder CRUD/query operations;
- AI-search status and text/image/item similarity routes;
- older non-`v2` routes used by browser capture and integrations.

Aerie implements a compatibility-inspired subset and legacy aliases with independently written Rust handlers. Responses use the same broad `{ status, data }` / `{ status, message }` envelope shape for interoperability.

## Feature inventory used as parity targets

The artifact and public product materials indicate these major product areas:

- managed local libraries with multiple-library switching and history;
- recursive import, browser capture, clipboard and drag-and-drop ingestion;
- grid, waterfall, list and preview-oriented browsing;
- tags, nested folders, ratings, annotations, comments and smart folders;
- duplicate detection, batch rename and batch export;
- thumbnails and previews for images, videos, audio, fonts, PDFs, RAW and design files;
- local integrations through HTTP APIs, browser extensions and AI-assisted search.

The parity matrix tracks Aerie's implementation status against those targets without copying Eagle's proprietary implementation.
