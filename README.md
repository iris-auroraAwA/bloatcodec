**简体中文** | [English](README.en.md)

# BloatCodec

**越压越大的「压缩」算法 —— 输出仍是标准 gzip / zip，任何解压软件都能原样还原。**

别人压缩是为了省空间，BloatCodec 压缩是为了**占空间**。

> 1 字节的源文件 → 512 MiB 的 `.gz`（536,870,912×）→ 用 `gzip -d` 解压 → 还是那 1 字节，一个字节不差。

**v2.0.0：Rust 原生重写** —— 单文件可执行程序约 1.2 MB（v1 的 PyInstaller 包为 8.5 MB），零运行时依赖，启动即用；算法（BC-1）、HTTP API 与前端界面保持兼容。

**v2.1.0：任意大小文件** —— 源文件不再有 512 MiB 上限：上传、压缩、校验、解压全程流式，源文件大小只受磁盘剩余空间限制；ZIP 模式源文件 ≥ 4 GiB 时自动启用 ZIP64。

![界面截图](docs/screenshot.png)

## 目录

- [这是什么](#这是什么)
- [下载与快速开始](#下载与快速开始)
- [2.0 有什么变化](#20-有什么变化)
- [2.1 有什么变化](#21-有什么变化)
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

- 桌面应用：Windows 单文件 `exe`、macOS 通用 `BloatCodec.app`（双击启动本地服务并打开浏览器界面）
- 原生 Rust 实现：单个可执行文件内置引擎、HTTP 服务与前端页面，不依赖 Python / Node / 运行库
- 附带命令行工具 `bloatcodec`，可脚本化调用

## 下载与快速开始

| 平台 | 文件 | 使用方式 |
|---|---|---|
| Windows 10/11 x64（图形界面） | [`release/BloatCodec-Windows-x64.exe`](release/BloatCodec-Windows-x64.exe) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/BloatCodec-Windows-x64.exe) | 双击运行（无黑色控制台窗口），自动打开浏览器界面；点界面右上角「退出应用」即可退出 |
| Windows 10/11 x64（命令行） | [`release/bloatcodec-cli-windows-x64.exe`](release/bloatcodec-cli-windows-x64.exe) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/bloatcodec-cli-windows-x64.exe) | 在终端里执行 `bloatcodec-cli-windows-x64.exe compress ...` 等子命令 |
| macOS 11+（通用二进制 arm64 + x86_64） | [`release/BloatCodec-macOS.zip`](release/BloatCodec-macOS.zip) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.0/BloatCodec-macOS.zip) | 由 GitHub Actions 在 `macos-latest` 上用 `lipo` 合成的原生 `.app`；解压后双击，未签名首次打开请右键 →「打开」；输出目录 `~/BloatCodec/output` |
| 任意平台（源码） | 仓库源码 | `cargo build --release`（需要 stable Rust 工具链），产物在 `target/release/` |

> **macOS 版说明**：`BloatCodec-macOS.zip` 内含真正的 Mach-O 通用二进制（Intel 与 Apple Silicon 都能原生运行），不再需要本机安装 Python。未做 Apple 公证 / 签名，首次打开若被 Gatekeeper 拦截：右键 →「打开」，或执行 `xattr -dr com.apple.quarantine BloatCodec.app`。
>
> **v1.0.0（Python 版）**：仍可在 [v1.0.0 Release](https://github.com/iris-auroraAwA/bloatcodec/releases/tag/v1.0.0) 下载，源码见 git 标签 `v1.0.0`。

## 2.0 有什么变化

| | v1.0.0（Python） | v2.0.0（Rust） |
|---|---|---|
| 实现语言 | Python 3.9+ 标准库 | Rust（stable，edition 2021） |
| Windows 可执行文件 | PyInstaller 单文件，8.5 MB | 原生 PE，**1.2 MB**（含图标与版本信息） |
| 运行时依赖 | 打包版内置 Python 运行时 | **无**（只依赖系统 DLL） |
| macOS | PyInstaller 包（单架构）/ 启动脚本 | **通用二进制 `.app`**（arm64 + x86_64） |
| 前端资源 | `web/` 目录外置 | `include_bytes!` 内嵌进二进制，单文件即完整应用 |
| 1 B → 512 MiB `.gz` | 约 2.2 s | 约 **1.0 s** |
| 1 B → 1 GiB `.gz`（解锁） | — | 约 **1.9 s** |
| 膨胀填充 | Python `random.Random`（MT19937） | ChaCha20 密钥流（同样确定性：同输入 → 同输出） |
| HTTP API / 前端 | — | 路径、参数、JSON 字段完全不变，前端仅更新版本号与引擎标识 |

> 说明：BC-1 的格式（空成员布局、ZIP 前缀结构）完全一致；由于压缩器由 zlib 换成 miniz_oxide、填充字节由 MT19937 换成 ChaCha20，v1 与 v2 对同一输入生成的**字节流不同**，但都是标准 gzip / zip，解压结果相同。v2 生成的归档 v1 也能正常解压（反之亦然）。

## 2.1 有什么变化

- **任意大小文件**：`/api/compress` 上传改为流式写入临时文件并同步计算 SHA-256，引擎新增流式 `write_gz_stream` / `write_zip_stream` / `write_zip_file`，不再把源文件读入内存；源文件大小只受磁盘剩余空间限制（v2.0.0 固定 512 MiB）。
- **ZIP64**：ZIP 模式在源文件 ≥ 4 GiB（阈值 4 GiB − 16 MiB，覆盖 deflate 最坏膨胀）时自动启用 ZIP64：本地头与中央目录带 0x0001 extra field，中央目录偏移/大小真正超出 32 位时再写 ZIP64 EOCD + locator；解压同样支持 ZIP64。
- **ZIP 前缀原地搬移**：先流式写出 zip 归档，再在输出文件内把归档倒序后移 `pad` 字节、开头写入填充区，不需要在内存或临时文件里拼出整个归档。
- **动态磁盘检查**：压缩前检查 `2 × 源文件 + 目标 + 256 MiB` 可用空间；`maxSource` / `maxUpload` 改为按磁盘可用空间动态计算；磁盘写满时返回明确提示。
- **命令行同步流式**：`bloatcodec compress` 不再 `fs::read` 整个源文件。
- **前端**：移除“单个文件 ≤ 512 MB”的固定限制提示，改为“不限文件大小（仅受磁盘剩余空间限制）”；版本徽标 v2.1.0。

## 功能特性

- **拖拽即用**：拖入任意文件，选择 GZ / ZIP 输出格式，按目标体积或膨胀倍率“压缩”
- **实时预估**：选完文件立即显示预计输出体积与倍率
- **结果面板**：大号倍率数字、体积对比条、成员构成、耗时、SHA-256 校验结果
- **解压验证**：把生成的压缩包拖回右侧，用标准解码器还原并预览文本内容
- **解锁上限**：默认目标上限 512 MiB，前端可一键解锁到 1 / 2 / 4 / 8 GiB 或自定义（硬顶 8 GiB，受磁盘空间约束）
- **历史记录**：最近生成的文件列表，支持下载与「在文件夹中显示」
- **任意大小文件**：上传、压缩、校验、解压全程流式，源文件大小只受磁盘剩余空间限制；ZIP 模式 ≥ 4 GiB 自动 ZIP64
- **流式引擎**：写出、回读校验、解压全部流式处理，内存占用与源文件大小、目标体积都无关
- **空文件倍率 ∞**：0 字节源文件可以“膨胀”到任意体积，解压后仍是 0 字节
- **单文件分发**：Windows 双击即用；macOS 一个 `.app` 搞定

## 使用说明

1. 打开应用后，把文件拖进「01 选择文件」区域（或点击选择）
2. 选择输出格式：
   - **GZ 纯合规**（默认）：1 个数据成员 + N 个空成员，结构最干净，7-Zip / WinRAR / gzip 直接解
   - **ZIP 最兼容**：标准 zip 前加一段前缀膨胀区，Windows 资源管理器双击即可解压
3. 设置膨胀目标：
   - **按体积**：输入数值并选择 KB / MB / GB，或点 `1 MB`、`8 MB`、`64 MB`、`256 MB`、`512 MB 极限` 等预设
   - **按倍率**：输入 100×、1,000×、10,000× 等
4. 点击「开始膨胀压缩」，结果保存在 `output/` 目录（Windows 在 exe 同级的 `output/`；macOS 在 `~/BloatCodec/output`；可用环境变量 `BLOATCODEC_DATA` 覆盖数据目录）
5. 把生成的 `.gz` / `.zip` 拖进右侧「03 解压验证」，或直接用任意解压软件解压

### 解锁上限

在「膨胀参数」底部的上限提示条里点击 **解锁上限**：

- 快捷档位：`1 GiB` / `2 GiB` / `4 GiB` / `8 GiB`，点一下立即生效
- 自定义：输入 0.5–8 GiB 之间的数值后点「解锁」
- 「恢复默认 512 MiB」可随时回到默认上限
- 解锁后体积预设会自动增加 `1 GB`、`2 GB`……以及 `N GB 极限` 按钮，倍率上限提示同步更新
- 解锁状态保存在内存中，重启应用后恢复默认；启动时也可用 `--max-target` 指定初始上限

## 命令行用法

同一个可执行文件同时是命令行工具（Windows 上图形版为 `BloatCodec-Windows-x64.exe`，命令行版为 `bloatcodec-cli-windows-x64.exe`；macOS / Linux 上就是 `bloatcodec`）：

```bash
# 把 8 MiB 作为目标体积（gz）
bloatcodec compress input.txt -o input.txt.gz --size 8M

# 按 5000 倍膨胀，输出 zip（Windows 资源管理器可直接解压）
bloatcodec compress input.txt -o input.txt.zip --format zip --ratio 5000

# 解压（自动识别 gz / zip）
bloatcodec decompress input.txt.gz -o restored.txt

# 生成演示文件并做端到端校验（默认每个包 8 MiB）
bloatcodec demo
bloatcodec demo --size 2M

# 查看版本 / 帮助
bloatcodec --version
bloatcodec --help
```

启动图形界面（不带子命令时默认就是它）：

```bash
bloatcodec                       # 启动本地服务并自动打开浏览器 http://127.0.0.1:8765/
bloatcodec serve                 # 同上（显式写法）
bloatcodec serve --port 9000     # 指定起始端口（被占用时自动顺延）
bloatcodec serve --max-target 2G # 启动时直接把上限设为 2 GiB（前端仍可继续调整）
bloatcodec serve --no-browser    # 不自动打开浏览器
```

Windows 发布版对应命令：`BloatCodec-Windows-x64.exe serve --no-browser`、`bloatcodec-cli-windows-x64.exe compress ...`。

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
    A["源文件<br/>1 B"] --> B["数据成员 ×1<br/>正常 DEFLATE 压缩<br/>含 CRC 校验"]
    B --> C["空成员 #1<br/>65557 B → 解压 0 B"]
    C --> D["空成员 #2<br/>65557 B → 解压 0 B"]
    D --> E["… 空成员 #N"]
    E --> F[".gz 文件<br/>536,870,912 B"]
    F --> G["gzip -d / 7-Zip<br/>标准解压器"]
    G --> H["还原文件<br/>1 B · SHA-256 一致"]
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
- 也可以用 `bloatcodec serve --max-target 2G` 修改启动时的默认上限
- 源文件大小不限：Web 端上传流式落盘，只受磁盘剩余空间限制（压缩前会检查 2 × 源文件 + 目标 + 256 MiB 可用空间）；ZIP 模式源文件 ≥ 4 GiB 自动启用 ZIP64，解压上传上限同样按磁盘可用空间动态计算

### 为什么能真正写到上限

引擎全部为流式实现（`src/engine.rs`）：

- `write_gz_stream` / `write_gz_file`：源文件 → `GzEncoder` 流式写出数据成员，再逐空成员、逐 1 MiB 块写盘；内存占用与源文件大小、目标体积都无关
- `write_zip_stream` / `write_zip_file`：流式 deflate 写出归档（本地头先占位、压完 seek 回填 CRC 与大小），再原地后移腾出前缀膨胀区；≥ 4 GiB 自动 ZIP64
- Web 上传：请求体流式落临时文件并同步计算 SHA-256，不读进内存；`maxSource` / `maxUpload` 按磁盘剩余空间动态计算
- `verify_file` / `decode_file`：用 `flate2` 的标准 gzip / zip 解码逻辑流式回读校验 / 还原（ZIP 解析支持任意前缀、stored / deflate、ZIP64）
- 伪随机填充由 ChaCha20 密钥流生成（种子 = `SHA-256("BloatCodec/BC-1" + SHA-256(源文件))`），不分配与目标体积相关的大块内存

## 实测数据

以下数据在 Windows x64（Rust 1.100.1，release 构建）实测：

| 场景 | 结果 |
|---|---|
| 1 B → 512 MiB `.gz` | 536,870,912×，8,190 个空成员，**约 1.0 s**（含回读 SHA-256 校验）；`gzip -t` 通过、`gzip -dc` 逐字节一致 |
| 1 B → 512 MiB `.zip` | 536,870,912×，**约 0.9 s**；Windows `bsdtar -xOf` 输出 1 字节、`unzip` 校验通过 |
| 1 B → 1 GiB `.gz`（解锁后） | 1,073,741,824×，16,379 个空成员，**约 1.9 s** |
| 0 B → 4 MiB `.gz` | 显示 ∞×，`gzip -dc` 得到 0 字节，校验通过 |
| 17 B → 8 MiB `.gz` / `.zip` | 493,447.5×，GNU gzip / Info-ZIP unzip 校验通过 |
| 界面全流程（无头 Chrome） | 选择 → 压缩 → 下载 → 解压验证 → 解锁 1 GiB → 恢复默认 → ZIP 压缩 → 退出，无 JS 报错，390px 移动端无横向溢出 |
| 600 MiB 源文件 → 8 MiB `.gz`（Web API 流式上传） | 端到端约 4 s（压缩 + 校验 1.3 s）；`gzip -t` 通过、`gzip -dc` 还原 629,145,600 B |
| 600 MiB 源文件 → 8 MiB `.zip`（Web API 流式上传） | 端到端约 4 s（压缩 + 校验 1.7 s）；`unzip -t` / `bsdtar -xOf` 一致 |
| 4.4 GB 源文件 → 8 MiB `.gz`（CLI） | 约 11.7 s（含回读校验）；`gzip -t` 通过、`gzip -dc` 还原 4,400,000,000 B |
| 4.4 GB 源文件 → 8 MiB `.zip`（CLI，ZIP64） | 约 11 s；`bsdtar` / `unzip -t` / Python `zipfile` 均读出 4,400,000,000 B；Web API 解压还原 4.4 GB（约 30 s，磁盘写入受限） |
| 界面全流程（无头 Chrome，600 MiB 大文件） | 选择 600 MiB 文件 → 压成 8 MiB → 界面解压还原 600 MiB，无 JS 报错，390px 移动端无横向溢出 |
| 二进制体积 | `BloatCodec-Windows-x64.exe` **1.2 MB**（含图标、版本信息与内嵌前端） |

## 兼容性

| 工具 | GZ（多成员 + FEXTRA） | ZIP（前缀膨胀） |
|---|---|---|
| GNU gzip | ✅ `gzip -t` / `gzip -dc` 通过 | — |
| Info-ZIP unzip | — | ✅ 通过（会提示 `extra bytes at beginning`，自解压包同样如此） |
| Windows `bsdtar` | — | ✅ 可列出并解压 |
| 7-Zip / WinRAR / Bandizip | ✅ | ✅ |
| Windows 资源管理器 | ❌ 不原生支持 `.gz` | ✅ 右键「全部解压缩」 |
| Python 标准库 `gzip` / `zipfile` | ✅ | ✅ |
| BloatCodec 自带解压验证 | ✅ | ✅ |

> 提示：`gzip -l` 会显示一个巨大的**负压缩率**（例如 `-2723474.0%`），这是正常现象。

## 项目结构

```
.
├── Cargo.toml / Cargo.lock     # Rust 包定义（版本 2.1.0）与依赖锁定
├── build.rs                    # Windows 下嵌入图标与版本信息资源
├── src/
│   ├── lib.rs                  # 公共常量、human/parse_size 等小工具
│   ├── engine.rs               # BC-1 引擎：流式 write_gz_stream / write_zip_stream / decode_file / verify_file（含 ZIP64）+ 12 个单元测试
│   ├── server.rs               # 本地 HTTP 服务（127.0.0.1）与全部 API
│   ├── cli.rs                  # 命令行：serve / compress / decompress / demo
│   └── bin/
│       ├── bloatcodec.rs       # 控制台版（CLI + 服务）
│       └── bloatcodec-gui.rs   # Windows GUI 子系统版（双击不弹控制台）
├── web/
│   ├── index.html              # 前端界面（编译时内嵌进二进制）
│   ├── style.css
│   └── app.js
├── assets/                     # 应用图标（png / ico / icns）
├── scripts/
│   ├── build_windows.bat       # 一键构建并复制 Windows 发布二进制
│   └── bundle_macos.sh         # 把二进制打包成 BloatCodec.app 并压缩为 zip
├── release/
│   ├── BloatCodec-Windows-x64.exe
│   ├── bloatcodec-cli-windows-x64.exe
│   └── BloatCodec-macOS.zip
├── docs/screenshot.png
├── .github/workflows/build.yml # CI：Windows (MSVC) 与 macOS (通用二进制 .app) 原生构建
├── LICENSE
├── README.md                   # 简体中文（本文件）
└── README.en.md                # English
```

### HTTP API（本地 127.0.0.1）

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/api/status` | 版本、引擎（`"engine": "rust"`）、当前上限、硬顶、磁盘可用空间、动态 `maxSource` / `maxUpload` |
| `POST` | `/api/compress?name=&format=gz\|zip&size=\|ratio=` | 请求体为源文件字节；流式写出并校验 |
| `POST` | `/api/decompress?name=` | 请求体为归档字节；流式解压 |
| `POST` | `/api/config` | `{"maxTarget": 字节数}` 解锁 / 调整上限 |
| `GET` | `/api/jobs` | 最近生成记录 |
| `GET` | `/api/download/<id>` | 下载产物 |
| `POST` | `/api/reveal` | `{"id": ...}` 在文件夹中显示 |
| `POST` | `/api/clear` | 清空历史记录 |
| `POST` | `/api/shutdown` | 退出应用 |

## 开发与构建

需要 stable Rust 工具链（[rustup.rs](https://rustup.rs)，实测 1.100.1）。运行时零依赖，依赖仅 7 个纯 Rust crate：`flate2`（rust_backend）、`crc32fast`、`sha2`、`serde_json`、`fs2`、`chrono`，以及 Windows 构建期的 `winresource`。

```bash
# 1. 直接运行（默认启动 Web 应用）
cargo run --release
cargo run --release -- serve --no-browser --port 8765

# 2. 单元测试（空成员布局、目标对齐、zip 前缀 + 中文文件名、确定性输出等）
cargo test

# 3. 构建发布二进制
cargo build --release --locked
# 产物：target/release/bloatcodec.exe / bloatcodec-gui.exe（Windows）
#       target/release/bloatcodec（macOS / Linux）

# 4. Windows 打包（复制到 release/）
scripts\build_windows.bat

# 5. macOS .app 打包（需在 macOS 上执行）
lipo -create -output dist/bloatcodec \
  target/aarch64-apple-darwin/release/bloatcodec \
  target/x86_64-apple-darwin/release/bloatcodec
bash scripts/bundle_macos.sh dist/bloatcodec dist/BloatCodec-macOS.zip
```

> **Windows GNU 工具链提示**：如果本机使用 `x86_64-pc-windows-gnu` 工具链且没有安装 MinGW，编译 `chrono`（raw-dylib）需要 PATH 中有 `dlltool.exe`（可来自 w64devkit / MSYS2）；使用默认的 MSVC 工具链（Visual Studio Build Tools）则无需额外配置。GitHub Actions 的 `windows-latest` 使用 MSVC 工具链。

### GitHub Actions

`.github/workflows/build.yml` 会在 `v*` 标签推送或手动触发时：

- **windows-latest**：`cargo test --locked` → `cargo build --release --locked`（MSVC）→ 上传 `BloatCodec-Windows-x64`（GUI exe + CLI exe）
- **macos-latest**：`cargo test --locked` → 分别构建 `aarch64-apple-darwin` 与 `x86_64-apple-darwin` 并用 `lipo` 合成通用二进制 → `scripts/bundle_macos.sh` 打包 `.app` → 上传 `BloatCodec-macOS`

## 常见问题

**为什么解压软件不会报错？**
因为每个空成员都是完全合规的 gzip 成员：FEXTRA 是规范要求跳过的字段，`0x03 0x00` 是合法空块，CRC32 和 ISIZE 与解压输出（空）一致。ZIP 模式则利用了规范允许的自解压式前缀。

**理论上能膨胀到多大？**
格式层面无上限。实际受目标体积上限（默认 512 MiB，可解锁到 8 GiB）和磁盘剩余空间限制。0 字节源文件的倍率是 ∞。

**支持多大的源文件？**
任意大小，只受磁盘剩余空间限制。Web 端上传会流式写入临时文件并同步计算 SHA-256，不会把源文件读进内存；压缩前会检查 `2 × 源文件 + 目标 + 256 MiB` 的可用空间。ZIP 模式源文件 ≥ 4 GiB 自动启用 ZIP64，解压也支持 ZIP64。

**为什么不用 gzip 的 FNAME / FCOMMENT 来塞数据？**
这两个字段没有长度上限，单个空成员就能携带任意多字节（实测 1 MB + 1 MB 字段可被 GNU gzip 和 Python 解压）。但它不会提高倍率（填充字节本身就计入输出体积），而且 Python 的 gzip 会逐字节读取 FNAME，速度慢、兼容性不如 64 KiB FEXTRA 多成员稳妥，所以没有设为默认。

**会修改或损坏源文件吗？**
不会。源文件只读，所有产物都写入 `output/` 目录。

**Windows 提示“未知发布者”/ SmartScreen 拦截？**
发布二进制未做代码签名，首次运行 SmartScreen 可能提示“更多信息 → 仍要运行”。也可以直接 `cargo build --release` 自行构建。Rust 原生 exe 不再有 PyInstaller 自解压带来的杀毒误报问题。

**macOS 打不开 / 提示无法验证开发者？**
右键点击 `BloatCodec.app` →「打开」→ 再点「打开」；或在终端执行 `xattr -dr com.apple.quarantine /Applications/BloatCodec.app`。v2 的 macOS 包是原生通用二进制，不再需要 Python。

**会占用很多磁盘吗？**
产物就是你设定的目标体积。测试 8 GiB 上限前请确认磁盘空间，生成后可在界面「打开输出文件夹」中手动删除。

## License

[MIT](LICENSE) © 2026 iris-auroraAwA

---

<sub>BloatCodec BC-1 · v2.1.0（Rust）· 仅供娱乐与学习：它是一份关于「压缩格式冗余可以有多大」的工程玩笑，请勿用于任何恶意目的。</sub>
