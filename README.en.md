[简体中文](README.md) | **English**

# BloatCodec

**The "compression" algorithm that makes files bigger — and the output is still standard gzip / zip that any extractor can restore byte-for-byte.**

Most compressors try to save space. BloatCodec "compresses" to **waste** it.

> A 1-byte source file → a 512 MiB `.gz` (536,870,912×) → `gzip -d` → the same 1 byte, not a single bit lost.

**v2.0.0: rewritten in Rust** — a single native executable of about 1.2 MB (the v1 PyInstaller bundle was 8.5 MB), zero runtime dependencies, instant startup. The algorithm (BC-1), HTTP API and web UI remain compatible.

**v2.1.0: files of any size** — the 512 MiB source limit is gone: upload, compression, verification and extraction are all streamed, so the source size is bounded only by free disk space; ZIP mode switches to ZIP64 automatically for sources ≥ 4 GiB.

![Screenshot](docs/screenshot.png)

## Contents

- [What is this?](#what-is-this)
- [Download & quick start](#download--quick-start)
- [What's new in 2.0](#whats-new-in-20)
- [What's new in 2.1](#whats-new-in-21)
- [Features](#features)
- [How to use](#how-to-use)
- [Command-line usage](#command-line-usage)
- [How it works](#how-it-works)
- [Ratio limits](#ratio-limits)
- [Benchmarks](#benchmarks)
- [Compatibility](#compatibility)
- [Project layout](#project-layout)
- [Development & build](#development--build)
- [FAQ](#faq)
- [License](#license)

## What is this?

BloatCodec (algorithm codename **BC-1**) is a tool that deliberately makes a file **bigger** when "compressing" it, while guaranteeing that the result is a **100% spec-compliant standard archive**. `gzip`, 7-Zip, WinRAR, Bandizip, Windows Explorer and the Python standard library can all extract it normally, and the restored output is **byte-for-byte identical** to the source.

- Desktop app: a single Windows `.exe`, and a universal macOS `BloatCodec.app` (starts a local server and opens the browser UI)
- Native Rust implementation: one executable embeds the engine, HTTP server and front-end assets; no Python / Node / runtime required
- Ships with a `bloatcodec` CLI for scripting

## Download & quick start

| Platform | File | How to use |
|---|---|---|
| Windows 10/11 x64 (GUI) | [`release/BloatCodec-Windows-x64.exe`](release/BloatCodec-Windows-x64.exe) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/BloatCodec-Windows-x64.exe) | Double-click (no console window opens); the browser UI opens automatically. Click "退出应用" (Quit) in the top-right corner to exit |
| Windows 10/11 x64 (CLI) | [`release/bloatcodec-cli-windows-x64.exe`](release/bloatcodec-cli-windows-x64.exe) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/bloatcodec-cli-windows-x64.exe) | Run `bloatcodec-cli-windows-x64.exe compress ...` and other subcommands in a terminal |
| macOS 11+ (universal binary, arm64 + x86_64) | [`release/BloatCodec-macOS.zip`](release/BloatCodec-macOS.zip) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/BloatCodec-macOS.zip) | Native `.app` assembled with `lipo` by GitHub Actions on `macos-latest`. Unzip and double-click; it is unsigned, so on first launch right-click → Open. Output goes to `~/BloatCodec/output` |
| Any platform (source) | Repository source | `cargo build --release` (requires a stable Rust toolchain); binaries land in `target/release/` |

> **About the macOS build**: `BloatCodec-macOS.zip` contains a real Mach-O universal binary (runs natively on both Intel and Apple Silicon) and no longer needs Python installed. It is not notarized or signed by Apple; if Gatekeeper blocks the first launch, right-click → Open, or run `xattr -dr com.apple.quarantine BloatCodec.app`.
>
> **v1.0.0 (Python edition)**: still available from the [v1.0.0 Release](https://github.com/iris-auroraAwA/bloatcodec/releases/tag/v1.0.0); its source is under the `v1.0.0` git tag.

## What's new in 2.0

| | v1.0.0 (Python) | v2.0.0 (Rust) |
|---|---|---|
| Language | Python 3.9+ standard library | Rust (stable, edition 2021) |
| Windows executable | PyInstaller one-file, 8.5 MB | Native PE, **1.2 MB** (icon and version info included) |
| Runtime dependencies | Bundled Python runtime | **None** (system DLLs only) |
| macOS | PyInstaller bundle (single arch) / launcher script | **Universal `.app`** (arm64 + x86_64) |
| Front-end assets | External `web/` directory | Embedded via `include_bytes!` — one file is the whole app |
| 1 B → 512 MiB `.gz` | ~2.2 s | **~1.0 s** |
| 1 B → 1 GiB `.gz` (unlocked) | — | **~1.9 s** |
| Bloat filler | Python `random.Random` (MT19937) | ChaCha20 keystream (equally deterministic: same input → same output) |
| HTTP API / UI | — | Identical paths, parameters and JSON fields; UI only bumps the version badge and engine label |

> Note: the BC-1 format (empty-member layout, ZIP prefix structure) is unchanged. Because the compressor switched from zlib to miniz_oxide and the filler from MT19937 to ChaCha20, v1 and v2 produce **different bytes** for the same input — but both are standard gzip / zip and decompress to the same data. Archives produced by v2 can be extracted by v1 and vice versa.

## What's new in 2.1

- **Files of any size**: `/api/compress` now streams the upload into a temporary file while computing SHA-256; new streaming engine functions `write_gz_stream` / `write_zip_stream` / `write_zip_file` never load the source into memory. The source size is limited only by free disk space (v2.0.0 capped it at 512 MiB).
- **ZIP64**: ZIP mode enables ZIP64 automatically for sources ≥ 4 GiB (threshold: 4 GiB − 16 MiB, covering worst-case deflate expansion): the local header and central directory carry a 0x0001 extra field, and a ZIP64 EOCD record + locator are written when the central-directory offset/size truly exceeds 32 bits. Extraction supports ZIP64 too.
- **In-place ZIP prefix shift**: the zip archive is written first as a stream, then moved backwards by `pad` bytes inside the output file to make room for the prefix filler — no in-memory archive and no temporary copy.
- **Dynamic disk checks**: compression checks for `2 × source + target + 256 MiB` free space up front; `maxSource` / `maxUpload` are derived from free disk space; disk-full conditions return clear error messages.
- **Streaming CLI**: `bloatcodec compress` no longer `fs::read`s the whole source file.
- **UI**: the fixed "single file ≤ 512 MB" hint is replaced by "unlimited file size (limited only by free disk space)"; the version badge is v2.1.0.

## Features

- **Drag & drop**: drop any file, pick GZ or ZIP output, "compress" by target size or bloat ratio
- **Live estimate**: shows the expected output size and ratio as soon as a file is selected
- **Result panel**: big ratio counter, size comparison bars, member breakdown, elapsed time, SHA-256 verification
- **Extract & verify**: drop the generated archive back on the right to restore it with the standard decoder and preview text files
- **Unlock the limit**: default target cap is 512 MiB; one click in the UI unlocks 1 / 2 / 4 / 8 GiB or a custom value (hard cap 8 GiB, subject to free disk space)
- **History**: recent outputs with download and "show in folder" actions
- **Any file size**: upload, compression, verification and extraction are fully streamed; the source size is limited only by free disk space; ZIP64 kicks in automatically at ≥ 4 GiB
- **Streaming engine**: writing, read-back verification and extraction are all streamed; memory use is independent of both source and target size
- **Empty files are ∞**: a 0-byte source can "bloat" to any size and still extracts to 0 bytes
- **Single-file distribution**: double-click on Windows; one `.app` on macOS

## How to use

1. Open the app and drop a file into the "01 选择文件" (Choose file) area, or click to pick one
2. Choose the output format:
   - **GZ (pure compliance, default)**: 1 data member + N empty members — cleanest structure; opens directly in 7-Zip / WinRAR / gzip
   - **ZIP (most compatible)**: a prefix bloat zone in front of a standard zip; double-click extraction in Windows Explorer
3. Set the bloat target:
   - **By size**: enter a number and pick KB / MB / GB, or click presets such as `1 MB`, `8 MB`, `64 MB`, `256 MB`, `512 MB 极限` (max)
   - **By ratio**: enter 100×, 1,000×, 10,000×, etc.
4. Click "开始膨胀压缩" (Start bloat compression). Output is saved to `output/` (next to the exe on Windows; `~/BloatCodec/output` on macOS; override the data directory with the `BLOATCODEC_DATA` environment variable)
5. Drop the generated `.gz` / `.zip` into "03 解压验证" (Extract & verify) on the right, or extract it with any standard tool

### Unlocking the limit

Click **解锁上限** (Unlock limit) in the limit bar at the bottom of the bloat settings:

- Quick presets: `1 GiB` / `2 GiB` / `4 GiB` / `8 GiB`, applied immediately with one click
- Custom: enter a value between 0.5 and 8 GiB and click "解锁" (Unlock)
- "恢复默认 512 MiB" (Restore default) returns to the default cap at any time
- After unlocking, the size presets automatically gain `1 GB`, `2 GB`, … and an `N GB 极限` button, and the ratio limit note updates
- The unlocked state lives in memory and resets on restart; use `--max-target` at startup to set the initial cap

## Command-line usage

The same executable is also the CLI (on Windows the GUI build is `BloatCodec-Windows-x64.exe` and the CLI build is `bloatcodec-cli-windows-x64.exe`; on macOS / Linux it is simply `bloatcodec`):

```bash
# Target an 8 MiB output (gzip)
bloatcodec compress input.txt -o input.txt.gz --size 8M

# Bloat by 5000× into a zip (extractable by Windows Explorer)
bloatcodec compress input.txt -o input.txt.zip --format zip --ratio 5000

# Decompress (auto-detects gzip / zip)
bloatcodec decompress input.txt.gz -o restored.txt

# Generate demo files and run an end-to-end check (8 MiB per archive by default)
bloatcodec demo
bloatcodec demo --size 2M

# Version / help
bloatcodec --version
bloatcodec --help
```

Start the GUI (the default when no subcommand is given):

```bash
bloatcodec                       # start the local server and open http://127.0.0.1:8765/
bloatcodec serve                 # same, explicit form
bloatcodec serve --port 9000     # starting port (auto-increments if busy)
bloatcodec serve --max-target 2G # start with a 2 GiB target cap (still adjustable in the UI)
bloatcodec serve --no-browser    # do not open a browser automatically
```

Equivalent commands with the Windows release builds: `BloatCodec-Windows-x64.exe serve --no-browser`, `bloatcodec-cli-windows-x64.exe compress ...`.

## How it works

gzip (RFC 1952) allows **multiple members** to be concatenated back-to-back; decompressors process each member in order and concatenate their output. Each member is laid out as:

```
┌───────────────┬──────┬─────────────────────────┬───────────────┬──────────┬──────────┐
│ fixed header  │ XLEN │ FEXTRA extra field ≤64K │ DEFLATE data  │ CRC32 4B │ ISIZE 4B │
│ 10 B          │ 2 B  │                         │               │          │          │
└───────────────┴──────┴─────────────────────────┴───────────────┴──────────┴──────────┘
```

BC-1 constructs an **empty member**: FEXTRA is filled with 65,535 bytes of pseudo-random data, the DEFLATE payload is just a valid empty block `0x03 0x00` (fixed Huffman, BFINAL=1, immediate EOB), and both CRC32 and ISIZE are 0.

| Field | Bytes | Description |
|---|---:|---|
| Fixed header | 10 | ID1 ID2 CM FLG MTIME XFL OS |
| XLEN | 2 | FEXTRA length, max 65535 |
| FEXTRA | 65535 | Pseudo-random filler; decompressors skip it per spec |
| DEFLATE data | 2 | `0x03 0x00`, a valid empty block |
| CRC32 | 4 | 0 (CRC of empty output) |
| ISIZE | 4 | 0 |
| **Total** | **65557** | **Extracts to 0 bytes** |

To encode, the source is compressed normally into one standard gzip member placed first, followed by N empty members appended until the target size is reached:

```mermaid
flowchart LR
    A["Source<br/>1 B"] --> B["Data member ×1<br/>normal DEFLATE<br/>with CRC"]
    B --> C["Empty member #1<br/>65557 B → 0 B out"]
    C --> D["Empty member #2<br/>65557 B → 0 B out"]
    D --> E["… empty member #N"]
    E --> F[".gz file<br/>536,870,912 B"]
    F --> G["gzip -d / 7-Zip<br/>standard decoder"]
    G --> H["Restored file<br/>1 B · SHA-256 match"]
```

- Decompressed output = source + 0 + 0 + … = **the source**
- File size = normal compressed size + N × 65557, where N is determined by the target size
- Not a single byte is "out-of-spec junk": FEXTRA is skipped per the spec, the empty block is valid, checksums are correct

**ZIP compatibility mode**: the ZIP spec allows arbitrary data in front of an archive (that is exactly how self-extracting SFX archives work), so a 1 MiB-chunked bloat zone is written before a standard zip; Windows Explorer, 7-Zip and WinRAR all open and extract it normally.

## Ratio limits

Ratio = output bytes ÷ source bytes.

**The format itself has no limit (∞)**: gzip members can be concatenated indefinitely, the ZIP prefix has no length field, and gzip's FNAME / FCOMMENT fields are unbounded too. The only limit in the app is the **target size cap** we impose:

| Scenario | Output size | Ratio |
|---|---:|---:|
| 0-byte source | Any size (extracts to 0 bytes) | **∞** |
| 1 byte → 512 MiB (default cap) | 536,870,912 B | **536,870,912×** |
| 1 byte → 1 GiB (unlocked) | 1,073,741,824 B | **1,073,741,824×** |
| 1 byte → 2 GiB (unlocked) | 2,147,483,648 B | **2,147,483,648×** |
| 1 byte → 8 GiB (hard cap) | 8,589,934,592 B | **8,589,934,592×** |

- Default cap **512 MiB**: the highest finite ratio for a non-empty file is 512 MiB ÷ 1 B = **536,870,912×**
- The UI's "Unlock limit" can raise it to **1 / 2 / 4 / 8 GiB** (hard cap 8 GiB, and free disk space must be ≥ 2 × new cap + 256 MiB)
- `bloatcodec serve --max-target 2G` changes the initial cap at startup
- Source size is unlimited: the web upload is streamed to disk and limited only by free space (compression checks for 2 × source + target + 256 MiB free first); ZIP mode uses ZIP64 for sources ≥ 4 GiB, and the extraction upload cap is derived from free disk space as well

### Why it can really reach the cap

The engine is fully streaming (`src/engine.rs`):

- `write_gz_stream` / `write_gz_file`: stream the source through `GzEncoder` into the data member, then append empty members 1 MiB at a time; memory use is independent of both source and target size
- `write_zip_stream` / `write_zip_file`: stream-deflate the archive (local header written with placeholders, then seek back to patch CRC and sizes), then shift it in place to make room for the prefix bloat zone; ZIP64 is enabled automatically at ≥ 4 GiB
- Web upload: the request body is streamed to a temp file while SHA-256 is computed, never buffered in memory; `maxSource` / `maxUpload` are derived from free disk space
- `verify_file` / `decode_file`: stream the archive back through `flate2`'s standard gzip / zip decoding logic (the ZIP parser handles arbitrary prefixes, stored / deflate and ZIP64)
- The pseudo-random filler is a ChaCha20 keystream (seed = `SHA-256("BloatCodec/BC-1" + SHA-256(source))`), so no large buffers proportional to the target size are allocated

## Benchmarks

Measured on Windows x64 (Rust 1.100.1, release build):

| Scenario | Result |
|---|---|
| 1 B → 512 MiB `.gz` | 536,870,912×, 8,190 empty members, **~1.0 s** (including read-back SHA-256 verification); `gzip -t` passes, `gzip -dc` matches byte-for-byte |
| 1 B → 512 MiB `.zip` | 536,870,912×, **~0.9 s**; Windows `bsdtar -xOf` outputs 1 byte, `unzip` verifies cleanly |
| 1 B → 1 GiB `.gz` (unlocked) | 1,073,741,824×, 16,379 empty members, **~1.9 s** |
| 0 B → 4 MiB `.gz` | Displays ∞×; `gzip -dc` yields 0 bytes; verification passes |
| 17 B → 8 MiB `.gz` / `.zip` | 493,447.5×; GNU gzip / Info-ZIP unzip verify cleanly |
| Full UI flow (headless Chrome) | Select → compress → download → extract & verify → unlock 1 GiB → restore default → ZIP compress → quit; no JS errors, no horizontal overflow at 390 px |
| 600 MiB source → 8 MiB `.gz` (web API streaming upload) | ~4 s end to end (1.3 s compress + verify); `gzip -t` passes, `gzip -dc` restores 629,145,600 B |
| 600 MiB source → 8 MiB `.zip` (web API streaming upload) | ~4 s end to end (1.7 s compress + verify); `unzip -t` / `bsdtar -xOf` agree |
| 4.4 GB source → 8 MiB `.gz` (CLI) | ~11.7 s including read-back verification; `gzip -t` passes, `gzip -dc` restores 4,400,000,000 B |
| 4.4 GB source → 8 MiB `.zip` (CLI, ZIP64) | ~11 s; `bsdtar` / `unzip -t` / Python `zipfile` all read 4,400,000,000 B; web API extraction restores 4.4 GB (~30 s, disk-write bound) |
| Full UI flow with a 600 MiB file (headless Chrome) | Select 600 MiB → compress to 8 MiB → extract back to 600 MiB in the UI; no JS errors, no horizontal overflow at 390 px |
| Binary size | `BloatCodec-Windows-x64.exe` **1.2 MB** (icon, version info and embedded front end included) |

## Compatibility

| Tool | GZ (multi-member + FEXTRA) | ZIP (prefix bloat) |
|---|---|---|
| GNU gzip | ✅ `gzip -t` / `gzip -dc` pass | — |
| Info-ZIP unzip | — | ✅ passes (warns `extra bytes at beginning`, as with any SFX archive) |
| Windows `bsdtar` | — | ✅ lists and extracts |
| 7-Zip / WinRAR / Bandizip | ✅ | ✅ |
| Windows Explorer | ❌ no native `.gz` support | ✅ right-click → Extract All |
| Python stdlib `gzip` / `zipfile` | ✅ | ✅ |
| BloatCodec's built-in extract & verify | ✅ | ✅ |

> Tip: `gzip -l` reports a huge **negative** compression ratio (e.g. `-2723474.0%`). That is expected.

## Project layout

```
.
├── Cargo.toml / Cargo.lock     # Rust package (version 2.1.0) and locked dependencies
├── build.rs                    # Embeds icon and version resources on Windows
├── src/
│   ├── lib.rs                  # Shared constants, human/parse_size helpers
│   ├── engine.rs               # BC-1 engine: streaming write_gz_stream / write_zip_stream / decode_file / verify_file (incl. ZIP64) + 12 unit tests
│   ├── server.rs               # Local HTTP server (127.0.0.1) and all API routes
│   ├── cli.rs                  # CLI: serve / compress / decompress / demo
│   └── bin/
│       ├── bloatcodec.rs       # Console build (CLI + server)
│       └── bloatcodec-gui.rs   # Windows GUI-subsystem build (no console on double-click)
├── web/
│   ├── index.html              # Front end (embedded into the binary at compile time)
│   ├── style.css
│   └── app.js
├── assets/                     # App icons (png / ico / icns)
├── scripts/
│   ├── build_windows.bat       # One-step Windows build + copy into release/
│   └── bundle_macos.sh         # Bundle the binary into BloatCodec.app and zip it
├── release/
│   ├── BloatCodec-Windows-x64.exe
│   ├── bloatcodec-cli-windows-x64.exe
│   └── BloatCodec-macOS.zip
├── docs/screenshot.png
├── .github/workflows/build.yml # CI: native Windows (MSVC) and macOS (universal .app) builds
├── LICENSE
├── README.md                   # 简体中文
└── README.en.md                # English (this file)
```

### HTTP API (local 127.0.0.1)

| Method | Path | Description |
|---|---|---|
| `GET` | `/api/status` | Version, engine (`"engine": "rust"`), current cap, hard cap, free disk space, dynamic `maxSource` / `maxUpload` |
| `POST` | `/api/compress?name=&format=gz\|zip&size=\|ratio=` | Request body is the source bytes; streams output and verifies it |
| `POST` | `/api/decompress?name=` | Request body is the archive bytes; streams extraction |
| `POST` | `/api/config` | `{"maxTarget": bytes}` unlock / adjust the cap |
| `GET` | `/api/jobs` | Recent jobs |
| `GET` | `/api/download/<id>` | Download an output file |
| `POST` | `/api/reveal` | `{"id": ...}` reveal in file manager |
| `POST` | `/api/clear` | Clear history |
| `POST` | `/api/shutdown` | Quit the app |

## Development & build

Requires a stable Rust toolchain ([rustup.rs](https://rustup.rs), tested with 1.100.1). Zero runtime dependencies; only 7 pure-Rust crates: `flate2` (rust_backend), `crc32fast`, `sha2`, `serde_json`, `fs2`, `chrono`, plus `winresource` as a Windows build dependency.

```bash
# 1. Run directly (starts the web app by default)
cargo run --release
cargo run --release -- serve --no-browser --port 8765

# 2. Unit tests (empty-member layout, target alignment, zip prefix + non-ASCII names, deterministic output, ...)
cargo test

# 3. Build release binaries
cargo build --release --locked
# Outputs: target/release/bloatcodec.exe / bloatcodec-gui.exe (Windows)
#          target/release/bloatcodec (macOS / Linux)

# 4. Windows packaging (copies into release/)
scripts\build_windows.bat

# 5. macOS .app packaging (run on macOS)
lipo -create -output dist/bloatcodec \
  target/aarch64-apple-darwin/release/bloatcodec \
  target/x86_64-apple-darwin/release/bloatcodec
bash scripts/bundle_macos.sh dist/bloatcodec dist/BloatCodec-macOS.zip
```

> **Windows GNU toolchain note**: if you use `x86_64-pc-windows-gnu` without MinGW installed, compiling `chrono` (raw-dylib) needs `dlltool.exe` on `PATH` (e.g. from w64devkit or MSYS2). The default MSVC toolchain (Visual Studio Build Tools) needs no extra setup, and GitHub Actions `windows-latest` uses MSVC.

### GitHub Actions

`.github/workflows/build.yml` runs on `v*` tag pushes or manual dispatch:

- **windows-latest**: `cargo test --locked` → `cargo build --release --locked` (MSVC) → uploads `BloatCodec-Windows-x64` (GUI exe + CLI exe)
- **macos-latest**: `cargo test --locked` → builds `aarch64-apple-darwin` and `x86_64-apple-darwin` separately and combines them with `lipo` → `scripts/bundle_macos.sh` packages the `.app` → uploads `BloatCodec-macOS`

## FAQ

**Why don't extractors complain?**
Every empty member is a fully valid gzip member: FEXTRA is a field the spec requires decoders to skip, `0x03 0x00` is a valid empty block, and CRC32 / ISIZE match the (empty) output. ZIP mode relies on the spec-sanctioned SFX-style prefix.

**How big can it theoretically get?**
No format-level limit. In practice you are bounded by the target size cap (512 MiB by default, unlockable to 8 GiB) and free disk space. A 0-byte source has ratio ∞.

**How large can the source file be?**
Any size — only free disk space limits it. The web upload is streamed to a temporary file while SHA-256 is computed, so the source is never loaded into memory; compression checks for `2 × source + target + 256 MiB` free space up front. ZIP mode enables ZIP64 automatically for sources ≥ 4 GiB, and extraction supports ZIP64 as well.

**Why not use gzip FNAME / FCOMMENT to stuff data?**
Those fields have no length limit, so a single empty member could carry arbitrarily many bytes (1 MB + 1 MB fields were verified with GNU gzip and Python). But it does not improve the ratio (the filler itself counts toward output size), and Python's gzip reads FNAME byte by byte, which is slower and less portable than 64 KiB FEXTRA members — so it is not the default.

**Will it modify or damage my source file?**
No. The source is opened read-only; every output goes into `output/`.

**Windows shows "Unknown publisher" / SmartScreen blocks it?**
The release binaries are not code-signed, so SmartScreen may warn on first launch ("More info → Run anyway"). You can also build from source with `cargo build --release`. The native Rust exe avoids the antivirus false positives caused by PyInstaller's self-extracting stub.

**macOS won't open it / "cannot verify the developer"?**
Right-click `BloatCodec.app` → Open → Open again; or run `xattr -dr com.apple.quarantine /Applications/BloatCodec.app`. The v2 macOS package is a native universal binary and no longer needs Python.

**Will it eat a lot of disk space?**
The output is exactly the target size you set. Check your free space before trying the 8 GiB cap, and delete outputs via "Open output folder" in the UI when done.

## License

[MIT](LICENSE) © 2026 iris-auroraAwA

---

<sub>BloatCodec BC-1 · v2.1.0 (Rust) · For fun and learning: it is an engineering joke about how much redundancy compression formats can carry. Please do not use it for anything malicious.</sub>
