# Contributing to Aerie

Thanks for helping improve Aerie. Aerie is an early-stage, local-first desktop asset manager built with Rust and GPUI. Please keep changes focused, measured, and safe for real local libraries.

## Ground rules

- Use only synthetic fixtures for development, tests, screenshots, and benchmarks. Do not commit personal files, real libraries, credentials, API tokens, or protected media.
- Keep the library format and preferences backwards-compatible unless a change is explicitly documented and tested as a migration.
- Preserve the local-first and offline-first defaults. The local HTTP API is disabled by default and must stay loopback-only with explicit token/origin checks.
- Do not weaken locked-folder authorization, path containment, archive validation, or plugin sandboxing to make a test pass.
- Do not claim Eagle parity beyond what is covered by tests or live evidence.

## Development setup

Aerie is currently developed and tested on Linux.

1. Install the pinned Rust toolchain (see `rust-toolchain.toml`): Rust 1.101.0 with `rustfmt` and `clippy`.
2. Install the Linux build dependencies used by GPUI and the optional renderers:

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
  ffmpeg imagemagick poppler-utils nodejs bubblewrap \
  libasound2-dev libssl-dev libdbus-1-dev libreoffice-writer
```

FFmpeg, ImageMagick, Poppler, LibreOffice, Node.js, and bubblewrap are optional at runtime for related previews and sandboxed plugin hooks; missing tools degrade only the affected capability and are reported in **Library tools → Dependencies…**.

## Build and test

Use `--locked` so dependency resolution matches `Cargo.lock`. For heavy builds/tests, avoid running multiple Cargo jobs in parallel on small machines (`CARGO_BUILD_JOBS=2` is a reasonable default).

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets
cargo test --locked
cargo build --locked --release --bin aerie
```

The GitHub Actions workflow in `.github/workflows/ci.yml` runs format, Clippy, and tests on Ubuntu. Clippy is currently visible as advisory warnings; do not add `-D warnings` unless the existing warning backlog has been addressed in a separate focused change.

For a quick synthetic smoke launch:

```bash
cargo run --locked --bin aerie
```

Use a temporary `HOME`/`XDG_DATA_HOME` directory if you do not want to create a library in your normal profile. The example importer and benchmark binaries are:

```bash
cargo run --locked --bin aerie-import -- /path/to/synthetic/files
cargo run --locked --bin aerie-bench -- 100
```

## What to test

Add targeted regression tests where behavior can regress. High-value areas:

- locked-folder visibility and authorization on desktop and API;
- URL/import/path/archive safety and atomic cleanup;
- folder/tag renames and reparenting, including nested folders and tag groups;
- preferences/smart-folder corruption recovery and library switching;
- backup/restore integrity and cache budget accounting;
- keyboard/focus behavior and compact/light/dark layouts when changing UI.

Do not include live external network requests in automated tests. Local loopback fixtures are acceptable where a policy check explicitly opts into fixture mode.

## Code style

- Run `cargo fmt --all`.
- Keep modules aligned with their existing responsibilities (`app_*`, `library.rs`, `api.rs`, `plugins.rs`, etc.).
- Prefer small helpers and state transitions over duplicating preference or library-switch logic.
- Avoid panics on user-controlled or file-controlled strings; use checked slicing or byte/character-safe parsing.
- Keep error messages actionable and do not print secrets or password material.

## Pull requests

A good pull request describes:

- the problem and user impact;
- the exact behavior change and any compatibility notes;
- tests or synthetic evidence run locally;
- known limitations or follow-ups.

Do not force-push, rewrite shared history, or merge to `main` without maintainer approval. Do not commit generated evidence, build outputs, or personal screenshots; keep sample screenshots synthetic and small.

## Security reports

Please do not open a public issue for vulnerabilities. Follow [SECURITY.md](SECURITY.md).
