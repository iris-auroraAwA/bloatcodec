# BloatCodec for HarmonyOS

[简体中文](README.md) | **English**

The "compression that makes files bigger" algorithm (BC-1) comes to HarmonyOS: a pure ArkTS native app built with ArkUI. The engine is structurally identical to the Rust / Python editions — output is still standard gzip / zip that any ordinary extractor restores byte-for-byte.

> Version: **1.0.0** (first HarmonyOS edition) · Algorithm: **BC-1** · Target SDK: **HarmonyOS API 12+**
>
> A 1-byte file → 8 MiB `.gz` (8,388,608×) → `gzip -d` → still that 1 byte, not a single bit lost.

---

## Features (full parity with desktop)

- **Any file size**: upload, compression, verification and extraction are all streamed; source size is bounded only by free disk space
- **Custom size & ratio, no caps**: enter any target size or ratio; presets 1 MB–8 GB and 100×–1,000,000×, plus a dynamic "disk limit" button derived from free space
- **GZ / ZIP formats**: GZ uses multi-member + FEXTRA empty members; ZIP uses a prefix bloat zone (legitimate SFX usage) with automatic ZIP64 for sources ≥ 4 GiB
- **Extract & verify**: a full in-house DEFLATE decoder (stored / fixed / dynamic Huffman) restores archives, checking CRC32 / SHA-256 per member
- **History**: last 40 outputs with ratio, size and verification status
- **Save to file**: export results to a user-chosen location via the system file picker
- **Zero third-party dependencies**: the engine (SHA-256 / ChaCha20 / DEFLATE / ZIP) is pure TypeScript — no npm packages, no native libs
- **Background thread**: file copy, compression, extraction and saving all run in a `CodecWorker` thread; the UI thread only handles interaction, so large files never freeze the app

The UI shows version `v1.0.0` and algorithm `BC-1` automatically.

---

## Layout

```
harmony/
├── AppScope/                    # app identity, version 1.0.0, icon
├── build-profile.json5          # API 12, HarmonyOS
├── entry/src/main/ets/
│   ├── entryability/EntryAbility.ets
│   ├── engine/
│   │   ├── types.ets            # ByteSource / ByteSink abstractions
│   │   ├── crypto.ets           # SHA-256 / ChaCha20 / CRC32 / UTF-8 / hex
│   │   ├── deflate.ets          # stored deflate + full inflate
│   │   ├── engine.ets           # BC-1 gzip / zip encode + decode + verify
│   │   └── fileio.ets           # @ohos.file.fs adapter
│   ├── model/store.ets          # orchestration, formatting, pickers
│   └── pages/Index.ets          # ArkUI main UI
└── tools/verify-engine.ts       # Node.js cross-verification
```

---

## Build with DevEco Studio

DevEco Studio 26.0 is installed on this machine. Since the CLI toolchain (hvigor / ohpm) is not on PATH, use the IDE.

> **Important**: DevEco Studio **rejects project paths containing spaces**. Open the space-free copy at `C:/Users/huazi/DevEcoProjects/BloatCodec`; opening the `WorkBuddy AI/.../harmony` path directly triggers an "invalid path" error.

1. Launch **DevEco Studio**
2. `File → Open`, select this `.../bloatcodec/harmony` directory
3. On first open, configure the HarmonyOS SDK (download API 12+ if prompted)
4. Connect a device or start an emulator (Phone / Tablet / 2in1)
5. Click **Run** (▶)
6. The installable `.hap` lands in `entry/build/default/outputs/default/entry-default-signed.hap`

> **Signing**: running on a real device requires signing in DevEco with a Huawei account (`File → Project Structure → Signing Configs` → Automatically generate signature). Emulator runs need no signature.

### Permissions

The app uses `DocumentViewPicker` to select / save files — a system picker grant, so **no storage permissions are required** (`requestPermissions` is empty). All temporary files live in the app sandbox (`filesDir/output`, `cacheDir/incoming`).

---

## How it works

Same as the desktop editions (see the root README):

- **gzip (RFC 1952)**: multiple members may be concatenated. BC-1 builds an "empty member": FEXTRA filled with 65,535 deterministic pseudo-random bytes, a valid empty DEFLATE block `0x03 0x00`, CRC32 / ISIZE = 0. It is fully compliant, extracts to 0 bytes, yet occupies 65,557 bytes. The source is compressed into one data member first, followed by N empty members up to the target size.
- **ZIP**: the spec allows arbitrary data before an archive (SFX archives do exactly this). A bloat prefix is written before a standard zip; Windows Explorer, 7-Zip and WinRAR all open it normally.
- **Deterministic filler**: ChaCha20 keystream, seed = `SHA-256("BloatCodec/BC-1" + source SHA-256)`. Same input always yields the same output.

### No caps

No format-level limit and no fixed cap in the app: target size and ratio accept any value, bounded only by free disk space (compression checks `2 × source + target + 256 MiB`). A 0-byte source has ratio ∞.

---

## Verification

The core algorithm is pure TS, so it was cross-verified in Node.js (`tools/verify-engine.ts`):

| Item | Result |
|---|---|
| SHA-256 vector | `abc` → `ba7816bf…15ad` ✓ |
| 1 B → 8 MiB `.gz` | exact 8,388,608 B, self-decompresses to 1 B ✓ |
| 0 B → 1 MiB `.gz` | exact size, extracts to 0 B ✓ |
| Text roundtrip | gzip then extract, byte-identical ✓ |
| Unicode-name ZIP → 4 MiB | exact size, correct inner name, roundtrip ✓ |
| Decompress system gzip | dynamic Huffman restored correctly ✓ |
| Decompress system zip | deflate restored correctly ✓ |
| System `gzip -t` / `unzip -t` | all pass ("extra bytes at beginning" is the expected prefix warning) ✓ |

> Note: this environment has no HarmonyOS SDK / hvigor CLI, so the `.hap` could not be compiled here. The project follows DevEco Studio Stage-model conventions; open it in the IDE to build.

---

## Relation to Rust / Python editions

| Edition | Form | Size | Engine |
|---|---|---|---|
| Rust 2.1.0 | Windows exe / macOS `.app` | 1.2 MB | Native Rust |
| Python 1.1.0 | Python source / PyInstaller exe | 8.6 MB | Python stdlib |
| **HarmonyOS 1.0.0** | HarmonyOS `.hap` | IDE-dependent | **Pure ArkTS** |

All three share the BC-1 format and algorithm: the same input extracts to the same data. Because the compressors differ (miniz_oxide / zlib / in-house stored deflate), the produced bytes may differ, but every output is standard gzip / zip.

---

## License

[MIT](../LICENSE) © 2026 iris-auroraAwA

<sub>BloatCodec BC-1 · HarmonyOS 1.0.0 · For fun and learning only; please do not use it for any malicious purpose.</sub>
