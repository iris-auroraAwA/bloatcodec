# BloatCodec

**越压越大的「压缩」算法 —— 输出仍是标准 gzip / zip，任何解压软件都能原样还原。**

别人压缩是为了省空间，BloatCodec 压缩是为了**占空间**。

> 308 字节的文本 → 8 MiB 的 `.gz`（27,235×）→ 用 `gzip -d` 解压 → 还是那 308 字节，一个字节不差。

![界面截图](docs/screenshot.png)

## 目录

- [这是什么](#这是什么)
- [下载与快速开始](#下载与快速开始)
- [功能特性](#功能特性)
- [使用说明](#使用说明)
- [命令行用法](#命令行用法)
- [算法原理](#算法原理)
- [倍率上限](#倍率上限)
- [实测数据](#实测数据)
- [兼容性](#兼容性)
- [项目结构](#项目结构)
- [开发与构建](#开发与构建)
- [常见问题](#常见问题)
- [License](#license)

## 这是什么

BloatCodec（算法代号 **BC-1**）是一个故意把文件“压缩”得更大的工具，同时保证产物是**完全合规的标准压缩包**，可以被 `gzip`、7-Zip、WinRAR、Bandizip、Windows 资源管理器、Python 标准库等普通工具正常解压，并且还原结果与源文件**逐字节一致**。

- 桌面应用：Windows 单文件 `exe`、macOS `BloatCodec.app`（双击打开浏览器界面）
- 零第三方依赖：运行时只用 Python 标准库
- 附带命令行工具 `bloatcodec.py`，可脚本化调用

## 下载与快速开始

| 平台 | 文件 | 使用方式 |
|---|---|---|
| Windows 10/11 x64 | [`release/BloatCodec-Windows-x64.exe`](release/BloatCodec-Windows-x64.exe) | 双击运行，自动打开浏览器界面；关闭黑色控制台窗口或点界面「退出应用」即可退出 |
| macOS 11+（原生，推荐） | [`BloatCodec-macOS-native.zip`](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v1.0.0/BloatCodec-macOS-native.zip) | GitHub Actions 在 macOS 运行器上用 PyInstaller 构建的原生 `.app`，内置 Python 运行时，**无需本机安装 Python**；解压后双击，未签名首次打开请右键 →「打开」 |
| macOS 11+（轻量启动包） | [`release/BloatCodec-macOS.zip`](release/BloatCodec-macOS.zip) | 启动脚本 + 源码的 `.app`（68 KB），需要系统有 `python3`；输出目录 `~/BloatCodec/output` |
| 任意平台（源码） | 仓库源码 | `python app.py`，需要 Python 3.9+ |

> **macOS 版说明**：Release 中的 `BloatCodec-macOS-native.zip` 由 GitHub Actions 在 `macos-latest` 上用 PyInstaller 构建，内含真正的 Mach-O 可执行文件与 Python 运行时，无需本机 Python；仓库里的 `release/BloatCodec-macOS.zip` 是可在任意系统生成的轻量启动包（`.app` 内为启动脚本 + 源码）。两者都未做 Apple 公证 / 签名，首次打开若被 Gatekeeper 拦截：右键 →「打开」，或执行 `xattr -dr com.apple.quarantine BloatCodec.app`。

## 功能特性

- **拖拽即用**：拖入任意文件，选择 GZ / ZIP 输出格式，按目标体积或膨胀倍率“压缩”
- **实时预估**：选完文件立即显示预计输出体积与倍率
- **结果面板**：大号倍率数字、体积对比条、成员构成、耗时、SHA-256 校验结果
- **解压验证**：把生成的压缩包拖回右侧，用标准解码器还原并预览文本内容
- **解锁上限**：默认目标上限 512 MiB，前端可一键解锁到 1 / 2 / 4 / 8 GiB 或自定义（硬顶 8 GiB，受磁盘空间约束）
- **历史记录**：最近生成的文件列表，支持下载与「在文件夹中显示」
- **流式引擎**：写出、回读校验、解压全部流式处理，生成 8 GiB 产物也只占用几 MiB 内存
- **空文件倍率 ∞**：0 字节源文件可以“膨胀”到任意体积，解压后仍是 0 字节

## 使用说明

1. 打开应用后，把文件拖进「01 选择文件」区域（或点击选择）
2. 选择输出格式：
   - **GZ 纯合规**（默认）：1 个数据成员 + N 个空成员，结构最干净，7-Zip / WinRAR / gzip 直接解
   - **ZIP 最兼容**：标准 zip 前加一段前缀膨胀区，Windows 资源管理器双击即可解压
3. 设置膨胀目标：
   - **按体积**：输入数值并选择 KB / MB / GB，或点 `1 MB`、`8 MB`、`64 MB`、`256 MB`、`512 MB 极限` 等预设
   - **按倍率**：输入 100×、1,000×、10,000× 等
4. 点击「开始膨胀压缩」，结果保存在 `output/` 目录（Windows exe 在 exe 同级的 `output/`；macOS 在 `~/BloatCodec/output`）
5. 把生成的 `.gz` / `.zip` 拖进右侧「03 解压验证」，或直接用任意解压软件解压

### 解锁上限

在「膨胀参数」底部的上限提示条里点击 **解锁上限**：

- 快捷档位：`1 GiB` / `2 GiB` / `4 GiB` / `8 GiB`，点一下立即生效
- 自定义：输入 0.5–8 GiB 之间的数值后点「解锁」
- 「恢复默认 512 MiB」可随时回到默认上限
- 解锁后体积预设会自动增加 `1 GB`、`2 GB`……以及 `N GB 极限` 按钮，倍率上限提示同步更新
- 解锁状态保存在内存中，重启应用后恢复默认；启动时也可用 `--max-target` 指定初始上限

## 命令行用法

```bash
# 把 8 MiB 作为目标体积（gz）
python bloatcodec.py compress input.txt -o input.txt.gz --size 8M

# 按 5000 倍膨胀，输出 zip（Windows 资源管理器可直接解压）
python bloatcodec.py compress input.txt -o input.txt.zip --format zip --ratio 5000

# 解压（自动识别 gz / zip）
python bloatcodec.py decompress input.txt.gz -o restored.txt

# 生成演示文件并做端到端校验
python bloatcodec.py demo
```

启动图形界面：

```bash
python app.py                    # 自动打开浏览器 http://127.0.0.1:8765/
python app.py --port 9000        # 指定起始端口（被占用时自动顺延）
python app.py --max-target 2G    # 启动时直接把上限设为 2 GiB（前端仍可继续调整）
python app.py --no-browser       # 不自动打开浏览器
```

## 算法原理

gzip（RFC 1952）允许**多个成员（member）首尾拼接**，解压器会依次解压每个成员并把输出拼接起来。每个成员的布局是：

```
┌──────────┬──────┬────────────────────┬──────────────┬─────────┬─────────┐
│ 固定头 10B│ XLEN │  FEXTRA 扩展区 ≤64K │ DEFLATE 数据 │ CRC32 4B│ ISIZE 4B│
└──────────┴──────┴────────────────────┴──────────────┴─────────┴─────────┘
```

BC-1 构造一种**空成员**：FEXTRA 里塞满 65535 字节伪随机填充，DEFLATE 段只放一个合法的空块 `0x03 0x00`（fixed Huffman、BFINAL=1、立即 EOB），CRC32 与 ISIZE 都是 0。

| 字段 | 字节数 | 说明 |
|---|---:|---|
| 固定头 | 10 | ID1 ID2 CM FLG MTIME XFL OS |
| XLEN | 2 | FEXTRA 长度，最大 65535 |
| FEXTRA | 65535 | 伪随机填充，解压器按规范跳过 |
| DEFLATE 数据 | 2 | `0x03 0x00` 合法空块 |
| CRC32 | 4 | 0（空输出的 CRC） |
| ISIZE | 4 | 0 |
| **合计** | **65557** | **解压产出 0 字节** |

编码时，把源文件正常压缩成 1 个标准 gzip 成员放在最前面，后面按目标体积拼接 N 个空成员：

```mermaid
flowchart LR
    A["源文件<br/>308 B"] --> B["数据成员 ×1<br/>正常 DEFLATE 压缩<br/>含 CRC 校验"]
    B --> C["空成员 #1<br/>65557 B → 解压 0 B"]
    C --> D["空成员 #2<br/>65557 B → 解压 0 B"]
    D --> E["… 空成员 #N"]
    E --> F[".gz 文件<br/>8,388,608 B"]
    F --> G["gzip -d / 7-Zip<br/>标准解压器"]
    G --> H["还原文件<br/>308 B · SHA-256 一致"]
```

- 解压输出 = 源文件 + 0 + 0 + … = **源文件**
- 文件体积 = 正常压缩结果 + N × 65557，N 由目标体积决定
- 整个文件没有一个字节是“格式外垃圾”：FEXTRA 按规范跳过，空块合法，校验和正确

**ZIP 兼容模式**：ZIP 规范允许归档前面带任意前缀数据（自解压 SFX 归档就是这么做的），因此在标准 zip 前写入一段 1 MiB 分块的膨胀区即可；Windows 资源管理器、7-Zip、WinRAR 都能正常打开并解压。

## 倍率上限

倍率 = 输出字节数 ÷ 源文件字节数。

**格式层面没有上限（∞）**：gzip 多成员可以无限拼接，ZIP 前缀没有长度字段，甚至 gzip 的 FNAME / FCOMMENT 也是无长度限制字段。应用里的上限只来自我们设定的**目标体积上限**：

| 场景 | 输出体积 | 倍率 |
|---|---:|---:|
| 0 字节源文件 | 任意大小（解压得 0 字节） | **∞** |
| 1 字节 → 512 MiB（默认上限） | 536,870,912 B | **536,870,912×** |
| 1 字节 → 1 GiB（解锁） | 1,073,741,824 B | **1,073,741,824×** |
| 1 字节 → 2 GiB（解锁） | 2,147,483,648 B | **2,147,483,648×** |
| 1 字节 → 8 GiB（硬顶） | 8,589,934,592 B | **8,589,934,592×** |

- 默认上限 **512 MiB**：非空文件最高 512 MiB ÷ 1 B = **536,870,912×**
- 前端「解锁上限」可调到 **1 / 2 / 4 / 8 GiB**（硬顶 8 GiB，且需要磁盘可用空间 ≥ 2 × 新上限 + 256 MiB）
- 也可以用 `python app.py --max-target 2G` 修改启动时的默认上限
- 源文件上传上限固定 512 MiB；解锁后解压上传上限随上限同步放宽

### 为什么能真正写到上限

早期版本把整个输出在内存里拼接，512 MiB 需要约 1.5 GiB 峰值内存。现在引擎全部改为流式：

- `write_gz` / `write_zip`：逐成员、逐 1 MiB 块写盘，内存占用与目标体积无关
- `verify_file`：流式回读校验 SHA-256
- `decode_file`：上传先流式落临时文件，再用标准解码器流式还原

实测写出 512 MiB 时 Python 峰值内存仅 **2.3 MiB**。

## 实测数据

| 场景 | 结果 |
|---|---|
| 308 B 演示文本 → 8 MiB `.gz` | 27,235.7×，1 个数据成员 + 128 个空成员，SHA-256 一致 |
| 1 B → 512 MiB `.gz` | 536,870,912×，8,190 个空成员，约 2.2 s，峰值内存 2.3 MiB |
| 1 B → 1 GiB `.gz`（解锁后） | 1,073,741,824×，16,379 个空成员，`gzip -t` 与 `gzip -dc` 逐字节一致 |
| 0 B → 8 MiB `.gz` | 显示 ∞×，`gzip -t` 通过，解压得到 0 字节 |
| 1 B → 64 MiB `.zip` | 67,108,864×，`unzip -p` 逐字节一致 |
| GitHub Actions | `windows-latest` 与 `macos-latest` 均构建成功；原生 macOS `.app` 已附在 Release 中 |

## 兼容性

| 工具 | GZ（多成员 + FEXTRA） | ZIP（前缀膨胀） |
|---|---|---|
| GNU gzip | ✅ `gzip -t` / `gzip -dc` 通过 | — |
| Info-ZIP unzip | — | ✅ 通过（会提示 `extra bytes at beginning`，自解压包同样如此） |
| 7-Zip / WinRAR / Bandizip | ✅ | ✅ |
| Windows 资源管理器 | ❌ 不原生支持 `.gz` | ✅ 右键「全部解压缩」 |
| Python 标准库 `gzip` / `zipfile` | ✅ | ✅ |
| Windows `bsdtar` | — | ✅ 可列出内容 |

> 提示：`gzip -l` 会显示一个巨大的**负压缩率**（例如 `-2723474.0%`），这是正常现象。

## 项目结构

```
.
├── app.py                      # 本地 Web 服务与 API（标准库 ThreadingHTTPServer）
├── bloatcodec.py               # BC-1 引擎 + 命令行工具
├── web/
│   ├── index.html              # 前端界面
│   ├── style.css
│   └── app.js
├── assets/                     # 应用图标（png / ico / icns）
├── scripts/
│   ├── build_macos_bundle.py   # 生成 release/BloatCodec-macOS.zip（.app 包）
│   └── build_windows.bat       # 一键 PyInstaller 打包 Windows exe
├── release/
│   ├── BloatCodec-Windows-x64.exe
│   └── BloatCodec-macOS.zip
├── docs/screenshot.png
├── .github/workflows/build.yml # CI：Windows / macOS 原生二进制构建
├── run.bat                     # 源码方式快速启动（Windows）
├── LICENSE
└── README.md
```

### HTTP API（本地 127.0.0.1）

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/api/status` | 引擎版本、当前上限、硬顶、磁盘可用空间 |
| `POST` | `/api/compress?name=&format=gz\|zip&size=\|ratio=` | 请求体为源文件字节；流式写出并校验 |
| `POST` | `/api/decompress?name=` | 请求体为归档字节；流式解压 |
| `POST` | `/api/config` | `{"maxTarget": 字节数}` 解锁 / 调整上限 |
| `GET` | `/api/jobs` | 最近生成记录 |
| `GET` | `/api/download/<id>` | 下载产物 |
| `POST` | `/api/reveal` | `{"id": ...}` 在文件夹中显示 |
| `POST` | `/api/shutdown` | 退出应用 |

## 开发与构建

运行时零依赖；只有打包成 exe 时需要 PyInstaller。

```bash
# 1. 直接运行
python app.py

# 2. 构建 Windows exe
python -m pip install pyinstaller
python -m PyInstaller --noconfirm --clean --onefile --name BloatCodec ^
  --icon assets/icon.ico --add-data "web;web" app.py
# 产物：dist/BloatCodec.exe（也可直接运行 scripts\build_windows.bat）

# 3. 构建 macOS .app 包（任意系统可执行，纯标准库）
python scripts/build_macos_bundle.py
# 产物：release/BloatCodec-macOS.zip
```

### GitHub Actions

`.github/workflows/build.yml` 会在 `v*` 标签推送或手动触发时：

- 在 `windows-latest` 上用 PyInstaller 构建 `BloatCodec.exe`
- 在 `macos-latest` 上构建原生 `BloatCodec.app` 并打包为 zip
- 两个产物都会作为 workflow artifact 上传

工作流已在两个平台上实际跑通；原生 macOS 构建产物（`BloatCodec-macOS-native.zip`）已作为附件上传到 [v1.0.0 Release](../../releases/tag/v1.0.0)。

## 常见问题

**为什么解压软件不会报错？**
因为每个空成员都是完全合规的 gzip 成员：FEXTRA 是规范要求跳过的字段，`0x03 0x00` 是合法空块，CRC32 和 ISIZE 与解压输出（空）一致。ZIP 模式则利用了规范允许的自解压式前缀。

**理论上能膨胀到多大？**
格式层面无上限。实际受目标体积上限（默认 512 MiB，可解锁到 8 GiB）和磁盘剩余空间限制。0 字节源文件的倍率是 ∞。

**为什么不用 gzip 的 FNAME / FCOMMENT 来塞数据？**
这两个字段没有长度上限，单个空成员就能携带任意多字节（实测 1 MB + 1 MB 字段可被 GNU gzip 和 Python 解压）。但它不会提高倍率（填充字节本身就计入输出体积），而且 Python 的 gzip 会逐字节读取 FNAME，速度慢、兼容性不如 64 KiB FEXTRA 多成员稳妥，所以没有设为默认。

**会修改或损坏源文件吗？**
不会。源文件只读，所有产物都写入 `output/` 目录。

**杀毒软件提示风险？**
PyInstaller 单文件 exe 偶尔会被误报。可以改为源码运行 `python app.py`，或按上面的命令自行构建。

**macOS 打不开 / 提示无法验证开发者？**
右键点击 `BloatCodec.app` →「打开」→ 再点「打开」；或在终端执行 `xattr -dr com.apple.quarantine /Applications/BloatCodec.app`。若提示需要 Python 3，请执行 `xcode-select --install` 或安装 Python 3。

**会占用很多磁盘吗？**
产物就是你设定的目标体积。测试 8 GiB 上限前请确认磁盘空间，生成后可在界面「打开输出文件夹」中手动删除。

## License

[MIT](LICENSE) © 2026 iris-auroraAwA

---

<sub>BloatCodec BC-1 · 仅供娱乐与学习：它是一份关于「压缩格式冗余可以有多大」的工程玩笑，请勿用于任何恶意目的。</sub>
