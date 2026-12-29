# Third-party notices

Aerie is licensed under the MIT License (see [LICENSE](LICENSE)). It depends on open-source Rust crates and optionally invokes system tools at runtime. Those components remain under their own licenses and copyrights.

## Direct Rust dependencies

Resolved versions are pinned by `Cargo.lock`. License identifiers below are from each crate's published package metadata at the time of this snapshot; consult the crate sources and `Cargo.lock` for the complete transitive dependency graph and warranty disclaimers.

| Crate | Version | License |
|---|---:|---|
| `gpui-kit` | 1.1.0 | Apache-2.0 |
| `gpui-component` | 1.1.0 | Apache-2.0 |
| `gpui-base` | 1.1.0 | Apache-2.0 |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `rusqlite` | 0.37.0 | MIT (bundles SQLite, public domain) |
| `walkdir` | 2.5.1 | Unlicense OR MIT |
| `wait-timeout` | 0.2.1 | MIT OR Apache-2.0 |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 |
| `hex` | 0.4.3 | MIT OR Apache-2.0 |
| `image` | 0.25.10 | MIT OR Apache-2.0 |
| `chrono` | 0.4.46 | MIT OR Apache-2.0 |
| `uuid` | 1.30.0 | Apache-2.0 OR MIT |
| `url` | 2.5.9 | MIT OR Apache-2.0 |
| `dirs` | 6.0.0 | MIT OR Apache-2.0 |
| `mime_guess` | 2.0.5 | MIT |
| `libc` | 0.2.192 | MIT OR Apache-2.0 |
| `base64` | 0.22.1 | MIT OR Apache-2.0 |
| `regex` | 1.13.2 | MIT OR Apache-2.0 |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 |
| `kamadak-exif` | 0.6.2 | BSD-2-Clause |
| `rodio` | 0.21.1 | MIT OR Apache-2.0 |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |
| `zip` | 6.0.0 | MIT |
| `tiny_http` | 0.12.0 | MIT OR Apache-2.0 |
| `ureq` | 3.6.1 | MIT OR Apache-2.0 |
| `fastembed` | 8.1.2 | Apache-2.0 |
| `cc` (build dependency) | 1.16.0 | MIT OR Apache-2.0 |

The lockfile also includes transitive dependencies under MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, Unlicense, and MPL-2.0 licenses. If you redistribute Aerie binaries, retain the applicable license and notice files supplied by those crates. The optional CLIP model download is not part of this repository; its license/source is shown in the in-app consent text before download.

## Optional runtime tools

Aerie can call the following external tools when present; they are not bundled with Aerie and are governed by their own licenses:

- FFmpeg / FFprobe (video/audio thumbnails, streams, and playback support)
- ImageMagick `convert` (design/RAW/document fallbacks)
- Poppler `pdftoppm` (PDF page previews)
- LibreOffice headless (Office layout previews)
- Node.js and bubblewrap (explicitly enabled sandboxed plugin thumbnail hooks)

## Clean-room statement

Aerie is an independent project and is not affiliated with, endorsed by, or sponsored by Eagle or its developers. Eagle is referenced only for interoperability and clean-room behavior research. No Eagle proprietary code, icons, or protected media assets are included in this repository.
