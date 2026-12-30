[简体中文](README.md) | **English**

# BloatCodec

**The "compression" algorithm that makes files bigger — and the output is still standard gzip / zip that any extractor can restore byte-for-byte.**

Most compressors try to save space. BloatCodec "compresses" to **waste** it.

> A 1-byte source file → a 512 MiB `.gz` (536,870,912×) → `gzip -d` → the same 1 byte, not a single bit lost.

**v2.0.0: rewritten in Rust** — a single native executable of about 1.2 MB (the v1 PyInstaller bundle was 8.5 MB), zero runtime dependencies, instant startup. The algorithm (BC-1), HTTP API and web UI remain compatible.

**v2.1.0: files of any size + no target/ratio caps** — source size, target size and bloat ratio all have no fixed limit: upload, compression, verification and extraction are fully streamed and bounded only by free disk space; ZIP mode switches to ZIP64 automatically for sources ≥ 4 GiB.

**v2.1.3: native desktop window (Rust and Python unified on 2.1.3)** — double-clicking opens a native window owned by BloatCodec's own `.exe` / `.app` (embedded WebView2 on Windows, WKWebView on macOS). **No Edge / Chrome / Safari browser process is launched.** Closing the window stops the local server and exits the process.

**v2.1.4: restrained interface motion** — the result ratio now rolls like an odometer, and buttons, drop prompts and result settling use short, locally bundled animation with a reduced-motion and static fallback. Same paper-white and orange design; no algorithm or HTTP API changes.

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

- Desktop app: a single Windows `.exe` and a macOS `BloatCodec.app` — the window is created by the app's own process (embedded WebView2 / WKWebView), no browser is launched, and closing the window quits the app
- Native Rust implementation: one executable embeds the engine, HTTP server, front-end assets and native window (tao + wry); no Python / Node / runtime required
- Ships with a `bloatcodec` CLI for scripting

## Download & quick start

| Platform | File | How to use |
|---|---|---|
| Windows 10/11 x64 (Rust 2.1.3 release binary; build 2.1.4 from source for the preview) | [`release/BloatCodec-Windows-x64.exe`](release/BloatCodec-Windows-x64.exe) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Windows-x64.exe) | Double-click (no console window); the exe opens its own native window (embedded WebView2, no browser launched). Close the window or click Quit in the top-right corner to exit completely |
| Windows 10/11 x64 (CLI) | [`release/bloatcodec-cli-windows-x64.exe`](release/bloatcodec-cli-windows-x64.exe) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/bloatcodec-cli-windows-x64.exe) | Run `bloatcodec-cli-windows-x64.exe compress ...` and other subcommands in a terminal |
| Windows 10/11 x64 (Python 2.1.3 desktop) | [`python/release/BloatCodec-Python-Windows-x64.exe`](python/release/BloatCodec-Python-Windows-x64.exe) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Python-Windows-x64.exe) | Python 2.1.3 single-file exe (PyInstaller `--windowed` + pywebview, no console), opens its own native window (embedded WebView2) on double-click; no local Python needed. Accepts `--no-browser` and other flags |
| macOS 11+ (Rust 2.1.3 universal binary, arm64 + x86_64) | [`release/BloatCodec-macOS.zip`](release/BloatCodec-macOS.zip) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-macOS.zip) | Native `.app` assembled with `lipo` by GitHub Actions on `macos-26-intel` (runs natively on both Intel and Apple Silicon). The `.app` creates its own window (embedded WKWebView); unsigned, so on first launch right-click → Open. Output goes to `~/BloatCodec/output` |
| macOS 11+ (Python 2.1.3 native `.app`) | [`python/release/BloatCodec-Python-macOS-native.zip`](python/release/BloatCodec-Python-macOS-native.zip) · [Release download](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Python-macOS-native.zip) | Native `.app` built with PyInstaller + pywebview (x86_64, runs on Apple Silicon via Rosetta 2); the `.app` creates its own window (embedded WKWebView); bundled Python runtime included, no local Python required |
| Any platform (Rust source) | Repository source | `cargo build --release` (requires a stable Rust toolchain; Windows / macOS use the system embedded WebView, no browser is launched) |
| Any platform (Python source) | `python/` | `pip install pywebview`, then `python python/app.py`; or `python python/bloatcodec.py compress ...` (engine uses only the standard library; Python 3.9+) |

**About the native window**: on Windows the window belongs to the `BloatCodec-Windows-x64.exe` / `BloatCodec-Python-Windows-x64.exe` process itself and renders through the system **WebView2 Runtime** (built into Windows 11; if missing on a trimmed Windows 10, the app shows a prompt to install Microsoft Edge WebView2 Runtime and never opens a browser automatically). On macOS the window belongs to the `.app` and renders through the system **WKWebView**. No Edge / Chrome / Safari process is launched, and there is no address bar or tab strip. In native mode, the Download button copies the output straight into the system Downloads folder (auto-numbering duplicates); "Open output folder" still reveals `output/`. Pass `--browser` to explicitly use a regular browser tab, or `--no-browser` for server-only mode.

> **About the macOS builds**: the Rust `BloatCodec-macOS.zip` contains a real Mach-O universal binary (runs natively on both Intel and Apple Silicon); the Python edition ships a native `.app` (PyInstaller + pywebview, x86_64, bundled Python runtime). CI macOS jobs use `macos-26-intel`: GitHub retired all macOS 14 images on 2026-11-02, and on free-plan accounts the Arm64 labels (`macos-15` / `macos-26` / `macos-latest`) queue indefinitely while Intel labels schedule normally. All macOS packages are unsigned and unnotarized: on first launch, right-click → Open, or run `xattr -dr com.apple.quarantine BloatCodec.app`.
>
> **Older releases**: available on the Releases page. Starting with v2.1.2, the Rust and Python editions share the same version number and release tag; starting with v2.1.3 the window is the app's own native window (no browser involved). v2.1.4 is a front-end interaction update: the `v2.1.3` binaries in the download table remain the previous build. Rebuild from source to see 2.1.4 inside a packaged desktop app; the Python build bundles the updated `web/` folder including the new scripts.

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
- **No target/ratio caps**: the 512 MiB default target cap, the 8 GiB hard cap, the UI unlock panel and the `/api/config` endpoint are gone; target size and ratio accept any value, bounded only by free disk space (compression checks `2 × source + target + 256 MiB` up front). Size presets now span 1 MB–8 GB plus a dynamic "disk limit" button, and ratio presets go up to 1,000,000×.
- **UI**: the "single file ≤ 512 MB" hint and all unlock UI are removed, replaced by "unlimited file size / no size or ratio cap"; the version badge is v2.1.0.
- **Python 1.1.0**: the Python edition under `python/` is upgraded to 1.1.0 (streaming engine, ZIP64, no caps, shared front end); its single-file exe is about 9.8 MB, and `bloatcodec.py` / `app.py` mirror the Rust CLI and HTTP API.
- **Shared front end**: the version badge and engine name (Rust / Python) are filled dynamically from `/api/status`, so the same `web/` directory serves both Rust and Python editions.

### What's new in 2.1.1 (UI refresh)

A visual redesign of the shared front end — same features and API, calmer and cleaner: neutral off-white background, hairline 1px borders instead of shadows, monospace numerals, a single restrained accent color. Removed the dotted grid, glow gradients, `01/02/03` step badges, decorative pills and the dark high-drama result card.

### What's new in 2.1.2 (standalone window & unified versioning — superseded by 2.1.3)

- **Standalone app window**: no longer opens a default browser tab by default. Uses Edge/Chrome `--app=` with an isolated temporary user-data directory (no browser profile pollution or tab merging), window title `BloatCodec`, and app icon.
- **Close window to quit**: the backend watches the app-window process and stops the local server and cleans the temporary profile as soon as the window closes. The top-right Quit button closes the window and stops the service too.
- **Window polish**: added `manifest.webmanifest` (`display: standalone`), PNG icon and a compact `favicon.ico`; explicit `download` attributes on download links, and best-effort `window.close()` after quitting.
- **No Python console + unified versions**: Python `APP_VERSION` is now `2.1.2` (same as Rust), PyInstaller uses `--windowed` (`runw.exe` bootloader, no black console), `--browser` opens a classic browser tab, and missing Edge/Chrome falls back to the default browser.
- **CI fix**: macOS 14 runner images were retired and Arm64 labels queue indefinitely on free-plan accounts, so both macOS jobs now use `macos-26-intel`; the Rust universal `.app` and Python native `.app` build normally again.

### What's new in 2.1.3 (native desktop window, no browser)

- **Rust native window (tao + wry)**: Windows uses the system-embedded **WebView2**; macOS uses the system **WKWebView**. The window, taskbar / Dock icon and title bar all belong to the BloatCodec process itself. No Edge / Chrome / Safari is launched and there is no `--app` browser mode any more.
- **Python native window (pywebview)**: WebView2 (`edgechromium`) on Windows, WKWebView (`cocoa`) on macOS; PyInstaller keeps `--windowed` (no console) and the window is owned by the exe / `.app` itself.
- **Close window to quit**: closing the window ends the main event loop, stops the local server and exits the process; the top-right Quit button calls `/api/shutdown`, destroys the native window and exits.
- **Native downloads**: in native mode the Download button calls `/api/save`, which copies the file directly into the system Downloads folder (auto-numbering duplicates) instead of relying on browser download behaviour; browser mode still uses plain download links.
- **macOS app behaviour**: `LSUIElement` is removed so the `.app` shows its icon in the Dock; macOS builds continue to use `macos-26-intel` runners (Rust universal binary + Python native `.app`).
- **Packaging**: the Python-based macOS lightweight launcher was removed; macOS ships the two native `.app` builds, and the Python edition bundles `pywebview` inside its exe / `.app`.

### What's new in 2.1.4 (motion and rolling numbers)

- **Feedback where the result is**: a completed ratio rolls into place as an accessible number display while preserving `×` and the original ratio label; ∞ remains static. Actions, drop targets, and newly rendered history and result panels only move around the instant that needs confirmation.
- **Interruptible choreography**: 185 ms touch press, 340 ms click ink fade, 240 ms settle for the result header, and a 620 ms ratio layout with 560 ms digit spin and 160 ms opacity. Pointer clicks, links, download order, and native HTML drag-and-drop are unchanged.
- **Reduced motion**: `prefers-reduced-motion: reduce` suppresses decorative motion; missing Web Animations or custom-element support falls back to static, correct values and accessible labels.
- **Fully local**: Rust serves the bundled scripts through `include_bytes!`; Python serves `web/` from disk. No CDN, React runtime, or new engine network dependency. Docs describe the available static front end rather than adding a React stack.

## Features

- **Drag & drop**: drop any file, pick GZ or ZIP output, "compress" by target size or bloat ratio
- **Live estimate**: shows the expected output size and ratio as soon as a file is selected
- **Result panel**: big ratio counter, size comparison bars, member breakdown, elapsed time, SHA-256 verification
- **Extract & verify**: drop the generated archive back on the right to restore it with the standard decoder and preview text files
- **No size or ratio caps**: enter any target size or ratio — only free disk space limits it (presets: 1 MB–8 GB, 100×–1,000,000×, and a dynamic "disk limit" button)
- **History**: recent outputs with download and "show in folder" actions
- **Any file size**: upload, compression, verification and extraction are fully streamed; the source size is limited only by free disk space; ZIP64 kicks in automatically at ≥ 4 GiB
- **Streaming engine**: writing, read-back verification and extraction are all streamed; memory use is independent of both source and target size
- **Empty files are ∞**: a 0-byte source can "bloat" to any size and still extracts to 0 bytes
- **Two editions**: Rust 2.1.4 (single executable with bundled motion scripts) and Python 2.1.4 (`python/`, standard library only) sharing the same version number, front end and standalone window
- **Single-file distribution**: double-click on Windows; one `.app` on macOS

## How to use

1. Open the app and drop a file into the "01 选择文件" (Choose file) area, or click to pick one
2. Choose the output format:
   - **GZ (pure compliance, default)**: 1 data member + N empty members — cleanest structure; opens directly in 7-Zip / WinRAR / gzip
   - **ZIP (most compatible)**: a prefix bloat zone in front of a standard zip; double-click extraction in Windows Explorer
3. Set the bloat target:
   - **By size**: enter any number and pick KB / MB / GB, or click the `1 MB`–`8 GB` presets and the dynamic "disk limit" preset
   - **By ratio**: enter any ratio, or click the `100×`, `1,000×`, `10,000×`, `100,000×`, `1,000,000×` presets
4. Click "开始膨胀压缩" (Start bloat compression). Output is saved to `output/` (next to the exe on Windows; `~/BloatCodec/output` on macOS; override the data directory with the `BLOATCODEC_DATA` environment variable)
5. Drop the generated `.gz` / `.zip` into "03 解压验证" (Extract & verify) on the right, or extract it with any standard tool

### No size or ratio caps

- Enter any target size (or click the `1 MB`–`8 GB` presets / the dynamic "disk limit" button) and any ratio (or click the `100×`–`1,000,000×` presets)
- There is no 512 MiB default cap, no 8 GiB hard cap, and no "unlock" step
- The only limit is free disk space: compression checks `2 × source + target + 256 MiB` up front, and the estimate bar warns and disables the button when space is insufficient
- A 0-byte source in "by size" mode has ratio ∞
- The current free disk space is shown live in the note at the bottom of the settings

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
bloatcodec serve --browser       # explicitly open in a regular default-browser tab
bloatcodec serve --no-browser    # start server only, do not open a window/browser
```

Equivalent commands with the Windows release builds: `BloatCodec-Windows-x64.exe serve --no-browser`, `bloatcodec-cli-windows-x64.exe compress ...`.

Python 2.1.4 commands (inside `python/`):

```bash
python bloatcodec.py compress input.txt -o input.txt.gz --size 8M
python bloatcodec.py compress input.txt -o input.txt.zip --format zip --ratio 5000
python bloatcodec.py decompress input.txt.gz -o restored.txt
python bloatcodec.py demo
python app.py                    # install the native window dependency once: pip install pywebview
# start the Python native window
```

Packaged Python build: `BloatCodec-Python-Windows-x64.exe serve --no-browser`.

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

**The format itself has no limit (∞), and the app imposes no fixed cap either**: gzip members can be concatenated indefinitely, the ZIP prefix has no length field, and gzip's FNAME / FCOMMENT fields are unbounded too. Target size and ratio are bounded only by free disk space (compression checks `2 × source + target + 256 MiB` up front):

| Scenario | Output size | Ratio |
|---|---:|---:|
| 0-byte source | Any size (extracts to 0 bytes) | **∞** |
| 1 byte → 1 GiB | 1,073,741,824 B | **1,073,741,824×** |
| 1 byte → 8 GiB | 8,589,934,592 B | **8,589,934,592×** |
| 1 byte → 9 GiB (measured) | 9,663,676,416 B | **9,663,676,416×** |
| 1 byte → free-disk limit | Depends on free disk space | No fixed cap |

- Size presets: `1 MB`, `8 MB`, `64 MB`, `256 MB`, `512 MB`, `1 GB`, `2 GB`, `4 GB`, `8 GB`, plus a dynamic `disk limit` preset derived from free disk space
- Ratio presets: `100×`, `1,000×`, `10,000×`, `100,000×`, `1,000,000×`; the input accepts any ratio
- Source size is unlimited too: the web upload is streamed to disk and limited only by free space; ZIP mode uses ZIP64 for sources ≥ 4 GiB, and the extraction upload cap is derived from free disk space as well
- CLI `--size` / `--ratio` have no fixed caps either (disk-bound only)

### Why it can really reach the cap

The engine is fully streaming (`src/engine.rs`):

- `write_gz_stream` / `write_gz_file`: stream the source through `GzEncoder` into the data member, then append empty members 1 MiB at a time; memory use is independent of both source and target size
- `write_zip_stream` / `write_zip_file`: stream-deflate the archive (local header written with placeholders, then seek back to patch CRC and sizes), then shift it in place to make room for the prefix bloat zone; ZIP64 is enabled automatically at ≥ 4 GiB
- Web upload: the request body is streamed to a temp file while SHA-256 is computed, never buffered in memory; `maxSource` / `maxUpload` are derived from free disk space
- `verify_file` / `decode_file`: stream the archive back through `flate2`'s standard gzip / zip decoding logic (the ZIP parser handles arbitrary prefixes, stored / deflate and ZIP64)
- The pseudo-random filler is a ChaCha20 keystream (seed = `SHA-256("BloatCodec/BC-1" + SHA-256(source))`), so no large buffers proportional to the target size are allocated

## Benchmarks

Measured on Windows x64 (Rust 1.100.1, release build; Python 3.13 with zlib):

| Scenario | Result |
|---|---|
| 1 B → 512 MiB `.gz` | 536,870,912×, 8,190 empty members, **~1.0 s** (including read-back SHA-256 verification); `gzip -t` passes, `gzip -dc` matches byte-for-byte |
| 1 B → 512 MiB `.zip` | 536,870,912×, **~0.9 s**; Windows `bsdtar -xOf` outputs 1 byte, `unzip` verifies cleanly |
| 1 B → 1 GiB `.gz` (web API, uncapped) | 1,073,741,824×, 16,379 empty members, **~2.1 s** (including read-back verification) |
| 1 B → 9 GiB `.gz` (CLI, uncapped) | 9,663,676,416×, 147,409 empty members, ~97 s (9 GiB written + read-back verification); `gzip -t` passes |
| 0 B → 4 MiB `.gz` | Displays ∞×; `gzip -dc` yields 0 bytes; verification passes |
| 17 B → 8 MiB `.gz` / `.zip` | 493,447.5×; GNU gzip / Info-ZIP unzip verify cleanly |
| Full UI flow (headless Chrome) | Select → 1 GB preset compress (no unlock) → 1,000,000× ratio compress → extract & verify → disk-limit preset → quit; no JS errors, no horizontal overflow at 390 px |
| 600 MiB source → 8 MiB `.gz` (web API streaming upload) | ~4 s end to end (1.3 s compress + verify); `gzip -t` passes, `gzip -dc` restores 629,145,600 B |
| 600 MiB source → 8 MiB `.zip` (web API streaming upload) | ~4 s end to end (1.7 s compress + verify); `unzip -t` / `bsdtar -xOf` agree |
| 4.4 GB source → 8 MiB `.gz` (CLI) | ~11.7 s including read-back verification; `gzip -t` passes, `gzip -dc` restores 4,400,000,000 B |
| 4.4 GB source → 8 MiB `.zip` (CLI, ZIP64) | ~11 s; `bsdtar` / `unzip -t` / Python `zipfile` all read 4,400,000,000 B; web API extraction restores 4.4 GB (~30 s, disk-write bound) |
| Full UI flow with a 600 MiB file (headless Chrome) | Select 600 MiB → compress to 8 MiB → extract back to 600 MiB in the UI; no JS errors, no horizontal overflow at 390 px |
| Python 1.1.1: 1 B → 1 GiB `.gz` (web API) | 1,073,741,824×, ~4.7 s (including read-back verification) |
| Python 1.1.1: 600 MiB → 8 MiB (web API streaming upload) | gz compress+verify 3.7 s, zip 4.0 s; gzip / unzip / bsdtar agree |
| Python 1.1.1: 4.4 GB → 8 MiB (CLI) | gz ~52 s, ZIP64 zip ~35 s (including verification); `gzip -t` / `bsdtar` / `unzip -t` / Python `zipfile` all read 4,400,000,000 B |
| Full UI flow (headless Chrome, Python 1.1.1) | Badge v1.1.1, Python engine pill, 1 GB preset, 1,000,000×, extract & verify, disk-limit preset — all pass, no JS errors |
| Binary size | Rust `BloatCodec-Windows-x64.exe` **1.2 MB**; Python `BloatCodec-Python-Windows-x64.exe` **9.8 MB** (bundled Python runtime) |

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
├── Cargo.toml / Cargo.lock     # Rust package (version 2.1.4) and locked dependencies
├── build.rs                    # Embeds icon and version resources on Windows
├── src/
│   ├── lib.rs                  # Shared constants, human/parse_size helpers
│   ├── engine.rs               # BC-1 engine: streaming write_gz_stream / write_zip_stream / decode_file / verify_file (incl. ZIP64) + 12 unit tests
│   ├── server.rs               # Local HTTP server (127.0.0.1) and all API routes
│   ├── cli.rs                  # CLI: serve / compress / decompress / demo
│   ├── app_window.rs           # Native app window (tao + wry: WebView2 on Windows / WKWebView on macOS)
│   └── bin/
│       ├── bloatcodec.rs       # Console build (CLI + server)
│       └── bloatcodec-gui.rs   # Windows GUI-subsystem build (no console on double-click)
├── python/                     # Python 2.1.4 edition (feature parity with Rust)
│   ├── bloatcodec.py           # BC-1 engine + CLI (streaming gz/zip, ZIP64)
│   ├── app.py                  # Local web server (streaming uploads, dynamic disk limits)
│   ├── run.bat                 # Quick start from source (Windows)
│   ├── scripts/                # build_windows.bat
│   └── release/                # BloatCodec-Python-Windows-x64.exe / BloatCodec-Python-macOS.zip
├── web/                        # Shared front end (Rust / Python, dynamic version badge and engine name)
│   ├── index.html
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
├── .github/workflows/build.yml # CI: Rust (Windows MSVC + macOS universal .app) and Python (PyInstaller) builds
├── LICENSE
├── README.md                   # 简体中文
└── README.en.md                # English (this file)
```

### HTTP API (local 127.0.0.1)

| Method | Path | Description |
|---|---|---|
| `GET` | `/api/status` | Version, engine (`"engine": "rust"` / `"python"`), algorithm, free disk space, dynamic `maxSource` / `maxUpload`, disk reserve |
| `POST` | `/api/compress?name=&format=gz\|zip&size=\|ratio=` | Request body is the source bytes; streams output and verifies it |
| `POST` | `/api/decompress?name=` | Request body is the archive bytes; streams extraction |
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

### Python 2.1.4 edition

Requires Python 3.9+; the desktop window depends on `pywebview` (`pip install pywebview`), and PyInstaller is needed only for packaging:

```bash
# 1. Run directly
cd python
python app.py                              # install the native window dependency once: pip install pywebview
# start the Python native window
python bloatcodec.py compress input.txt -o input.txt.gz --size 8M
python bloatcodec.py decompress input.txt.gz -o restored.txt
python bloatcodec.py demo

# 2. Build the Windows single-file exe (outputs python/release/BloatCodec-Python-Windows-x64.exe)
scripts\build_windows.bat
```

### GitHub Actions

`.github/workflows/build.yml` runs on `v*` tag pushes or manual dispatch:

- **windows-latest (Rust)**: `cargo test --locked` → `cargo build --release --locked` (MSVC) → uploads `BloatCodec-Windows-x64` (GUI exe + CLI exe)
- **macos-26-intel (Rust)**: `cargo test --locked` → builds `aarch64-apple-darwin` and `x86_64-apple-darwin` separately and combines them with `lipo` → `scripts/bundle_macos.sh` packages the `.app` → uploads `BloatCodec-macOS`
- **windows-latest (Python)**: installs `pywebview`, then PyInstaller builds `BloatCodec-Python-Windows-x64.exe` (native window, no console) → uploads artifact `BloatCodec-Python-Windows-x64`
- **macos-26-intel (Python)**: installs `pywebview`, then PyInstaller builds the native `.app` (`BloatCodec-Python-macOS-native.zip`, WKWebView window) → uploads artifact `BloatCodec-Python-macOS`

## FAQ

**Is the window just a browser?**
No. Starting with v2.1.3, on Windows the window is created by BloatCodec's own exe process (a tao / WinForms window hosting an embedded WebView2 control), and on macOS by the `.app` process (an NSWindow hosting WKWebView). No Edge / Chrome / Safari browser process is launched, and there is no address bar or tab strip. Windows 10/11 normally ships the WebView2 Runtime; if a trimmed system lacks it, the app shows a dialog asking to install the WebView2 Runtime. Only an explicit `--browser` flag opens the default browser.

**Why don't extractors complain?**
Every empty member is a fully valid gzip member: FEXTRA is a field the spec requires decoders to skip, `0x03 0x00` is a valid empty block, and CRC32 / ISIZE match the (empty) output. ZIP mode relies on the spec-sanctioned SFX-style prefix.

**How big can it theoretically get?**
No format-level limit, and the app has no fixed cap either: target size and ratio accept any value, bounded only by free disk space (compression checks `2 × source + target + 256 MiB` up front). A 0-byte source has ratio ∞.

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
The output is exactly the target size you set (plus a temporary copy of the source during upload, removed automatically once compression finishes). Check your free space before entering a huge target, and delete outputs via "Open output folder" in the UI when done.

**What is the difference between Rust 2.1.4 and Python 2.1.4?**
They are feature-equivalent: same BC-1 format, streaming for any size, ZIP64, no target/ratio caps, and the same front end. The Rust build is a 1.2 MB native executable with zero runtime and is faster (1 B → 1 GiB in ~2.1 s vs ~4.7 s for Python). The Python edition lives in `python/`, uses only the standard library, is easy to read and modify, and packages into an 9.8 MB single-file exe.

## License

[MITNC-1.1](LICENSE) © 2026 iris-auroraAwA

---

<sub>BloatCodec BC-1 · Rust v2.1.3 / Python v2.1.3 · For fun and learning: it is an engineering joke about how much redundancy compression formats can carry. Please do not use it for anything malicious.</sub>
