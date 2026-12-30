**简体中文** | [English](README.en.md)

# BloatCodec

**越压越大的「压缩」算法 —— 输出仍是标准 gzip / zip，任何解压软件都能原样还原。**

别人压缩是为了省空间，BloatCodec 压缩是为了**占空间**。

> 1 字节的源文件 → 512 MiB 的 `.gz`（536,870,912×）→ 用 `gzip -d` 解压 → 还是那 1 字节，一个字节不差。

**v2.0.0：Rust 原生重写** —— 单文件可执行程序约 1.2 MB（v1 的 PyInstaller 包为 8.5 MB），零运行时依赖，启动即用；算法（BC-1）、HTTP API 与前端界面保持兼容。

**v2.1.0：任意大小文件 + 体积/倍率不设上限** —— 源文件、目标体积、倍率都没有固定上限：上传、压缩、校验、解压全程流式，只受磁盘剩余空间限制；ZIP 模式源文件 ≥ 4 GiB 时自动启用 ZIP64。

**v2.1.3：原生桌面窗口（Rust 与 Python 统一 2.1.3）** —— 双击后由 BloatCodec 自己的 exe / `.app` 直接弹出原生窗口（Windows 内嵌 WebView2，macOS 内嵌 WKWebView），**不启动 Edge / Chrome / Safari 等浏览器**；关闭窗口即自动停止本地服务并退出进程。

**v2.1.4：有节制的界面反馈** —— 倍率结果改用数字滚动，按钮、拖入提示和结果归位使用本地内嵌的短动画，支持减弱动态和降级；沿用现有纸白与橙色，不改算法和 HTTP API。

![界面截图](docs/screenshot.png)

## 目录

- [这是什么](#这是什么)
- [下载与快速开始](#下载与快速开始)
- [2.0 有什么变化](#20-有什么变化)
- [2.1 有什么变化](#21-有什么变化)
- [2.1.3 原生桌面窗口](#213-原生桌面窗口不调用浏览器)
- [2.1.4 轻量反馈与数字滚动](#214-轻量反馈与数字滚动)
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

- 桌面应用：Windows 单文件 `exe`、macOS `BloatCodec.app`——窗口由应用自身进程创建（内嵌 WebView2 / WKWebView），不调用浏览器；关闭窗口即退出
- 原生 Rust 实现：单个可执行文件内置引擎、HTTP 服务、前端页面与原生窗口（tao + wry），不依赖 Python / Node / 运行库
- 附带命令行工具 `bloatcodec`，可脚本化调用

## 下载与快速开始

| 平台 | 文件 | 使用方式 |
|---|---|---|
| Windows 10/11 x64（Rust 2.1.3 发布包；2.1.4 预览由源码构建） | [`release/BloatCodec-Windows-x64.exe`](release/BloatCodec-Windows-x64.exe) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Windows-x64.exe) | 双击运行（无控制台窗口），由 exe 自己弹出原生窗口（内嵌 WebView2，不启动浏览器）；关闭窗口或点右上角「退出」即完全退出 |
| Windows 10/11 x64（命令行） | [`release/bloatcodec-cli-windows-x64.exe`](release/bloatcodec-cli-windows-x64.exe) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/bloatcodec-cli-windows-x64.exe) | 在终端里执行 `bloatcodec-cli-windows-x64.exe compress ...` 等子命令 |
| Windows 10/11 x64（Python 2.1.3 桌面版） | [`python/release/BloatCodec-Python-Windows-x64.exe`](python/release/BloatCodec-Python-Windows-x64.exe) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Python-Windows-x64.exe) | Python 2.1.3 单文件 exe（PyInstaller `--windowed` + pywebview，无控制台），双击弹出原生窗口（内嵌 WebView2），无需本机安装 Python；也可加 `--no-browser` 等参数 |
| macOS 11+（Rust 2.1.3 通用二进制 arm64 + x86_64） | [`release/BloatCodec-macOS.zip`](release/BloatCodec-macOS.zip) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-macOS.zip) | GitHub Actions 在 `macos-26-intel` 上用 `lipo` 合成的原生 `.app`（Intel 与 Apple Silicon 都能原生运行）；窗口由 `.app` 自己创建（内嵌 WKWebView），未签名首次打开请右键 →「打开」；输出目录 `~/BloatCodec/output` |
| macOS 11+（Python 2.1.3 原生 `.app`） | [`python/release/BloatCodec-Python-macOS-native.zip`](python/release/BloatCodec-Python-macOS-native.zip) · [Release 下载](https://github.com/iris-auroraAwA/bloatcodec/releases/download/v2.1.3/BloatCodec-Python-macOS-native.zip) | PyInstaller + pywebview 构建的原生 `.app`（x86_64，Apple Silicon 经 Rosetta 2 运行），窗口由 `.app` 自己创建（内嵌 WKWebView），内置 Python 运行时，无需本机 Python |
| 任意平台（Rust 源码） | 仓库源码 | `cargo build --release`（需要 stable Rust 工具链；Windows / macOS 使用系统内嵌 WebView，不启动浏览器） |
| 任意平台（Python 源码） | `python/` | `pip install pywebview` 后 `python python/app.py`，或 `python python/bloatcodec.py compress ...`（引擎只用标准库，需要 Python 3.9+） |

**原生窗口说明**：Windows 上窗口属于 `BloatCodec-Windows-x64.exe` / `BloatCodec-Python-Windows-x64.exe` 进程自己，内部通过系统自带的 **WebView2 Runtime** 渲染界面（Win11 内置；Win10 若缺失会提示安装 Microsoft Edge WebView2 Runtime，不会自动打开浏览器）；macOS 上窗口属于 `.app` 自己，内部通过系统 **WKWebView** 渲染。全程不会启动 Edge / Chrome / Safari 进程，也没有地址栏和标签页。界面里的「下载」按钮在原生模式下会把文件直接复制到系统「下载」文件夹（重名自动加序号）；「打开输出文件夹」仍直接定位到 `output/`。若确实想用普通浏览器标签页，可显式加 `--browser`；`--no-browser` 只启动本地服务。

> **macOS 版说明**：Rust 版 `BloatCodec-macOS.zip` 内含真正的 Mach-O 通用二进制（Intel 与 Apple Silicon 都能原生运行）；Python 版提供原生 `.app`（PyInstaller + pywebview，x86_64，内置 Python 运行时）。CI 的 macOS job 使用 `macos-26-intel`（GitHub 已于 2026-11-02 退役 macOS 14 镜像；免费账号下 Arm64 标签 `macos-15` / `macos-26` / `macos-latest` 会长时间排队，Intel 标签可正常调度）。所有 macOS 包都未做 Apple 公证 / 签名，首次打开若被 Gatekeeper 拦截：右键 →「打开」，或执行 `xattr -dr com.apple.quarantine BloatCodec.app`。
>
> **历史版本**：旧版可在 Releases 页面下载；v2.1.1（Rust）与 Python 1.1.1 源码分别对应标签 `v2.1.1` / `v1.1.1`。从 v2.1.2 起 Rust 版与 Python 版统一使用同一版本号、同一个 Release；v2.1.3 起窗口改为应用自身的原生窗口（不再调用浏览器）。v2.1.4 是前端交互更新，下载表中的 `v2.1.3` 二进制仍是上一版；要在打包应用里体验 2.1.4，请从源码构建，Python 打包目录会随 `web/` 一并带上新增脚本。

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
- **体积 / 倍率不设上限**：移除 512 MiB 默认目标上限、8 GiB 硬顶、前端「解锁上限」面板与 `/api/config` 接口；目标体积与倍率可任意填写，只受磁盘剩余空间限制（压缩前检查 `2 × 源文件 + 目标 + 256 MiB`）。体积预设扩展为 1 MB–8 GB + 动态「磁盘极限」，倍率预设扩展到 1,000,000×。
- **前端**：移除“单个文件 ≤ 512 MB”与“解锁上限”相关 UI，改为“不限文件大小 / 没有体积倍率上限”；版本徽标由 `/api/status` 动态填充。
- **Python 1.1.0**：`python/` 下的 Python 版同步升级到 1.1.0（流式引擎、ZIP64、无上限、共享前端），单文件 exe 约 9.8 MB；`bloatcodec.py` 与 `app.py` 的命令行/接口与 Rust 版保持一致。
- **共享前端**：版本徽标与引擎名称（Rust / Python）由 `/api/status` 动态填充，同一份 `web/` 同时服务 Rust 与 Python 两个版本。

### 2.1.1 / Python 2.1.3 界面更新

重做了共享前端的视觉：中性米白底、发丝级 1px 边框代替阴影、等宽数字、单一克制的橙色点缀，去掉波点背景、光晕渐变、`01/02/03` 步骤徽章、装饰性胶囊标签和深色大结果卡；文案收敛（去掉营销式描述），预设与加载提示更朴素。功能与 API 完全不变。

### 2.1.2 独立窗口与双版统一更新（历史，已被 2.1.3 原生窗口取代）

- **独立应用窗口**：默认不再调起默认浏览器，而是启动 Edge / Chrome `--app=` 窗口，配独立临时用户配置（不污染个人浏览器配置、不与已打开浏览器窗口合并），窗口标题为 `BloatCodec` 并带应用图标。
- **关窗即退出**：后端进程监视独立窗口进程，关闭窗口后自动停止本地服务、清理临时配置目录；点击界面右上角「退出」也会先关闭窗口再停止服务。
- **前端窗口化细节**：新增 `manifest.webmanifest`（`display: standalone`）、PNG 图标与紧凑 `favicon.ico`；下载链接显式使用 `download` 属性，退出成功后尝试自动关闭窗口。
- **Python 无控制台 + 版本统一**：Python 版 `APP_VERSION` 升级为 `2.1.2`（与 Rust 版一致），PyInstaller 打包加入 `--windowed`（`runw.exe` 引导器，不再出现黑色控制台），`--browser` 参数可切换回传统浏览器标签页，找不到 Edge/Chrome 时自动回退默认浏览器。
- **CI 修复**：macOS 14 runner 镜像退役、Arm64 标签在免费账号下长时间排队，macOS 构建 job 改用 `macos-26-intel`，Rust 通用二进制 `.app` 与 Python 原生 `.app` 恢复正常产出。
### 2.1.3 原生桌面窗口（不调用浏览器）

- **Rust 原生窗口（tao + wry）**：Windows 使用系统内嵌 **WebView2**，macOS 使用系统 **WKWebView**；窗口、任务栏 / Dock 图标、标题栏都属于 BloatCodec 进程自己，不启动 Edge / Chrome / Safari，不再依赖 `--app` 模式。
- **Python 原生窗口（pywebview）**：Windows 走 WebView2（`edgechromium`），macOS 走 WKWebView（`cocoa`）；PyInstaller 打包继续使用 `--windowed` 无控制台，窗口由 exe / `.app` 自身拥有。
- **关窗即退出**：窗口关闭后主事件循环结束，本地服务随之停止、进程退出；界面右上角「退出」通过 `/api/shutdown` 销毁原生窗口并退出。
- **原生下载**：原生模式下点「下载」由后端 `/api/save` 直接复制到系统「下载」文件夹（自动处理重名），不依赖浏览器下载行为；浏览器模式仍走普通下载链接。
- **macOS 应用形态**：移除 `LSUIElement`，`.app` 在 Dock 中正常显示应用图标；macOS 构建继续使用 `macos-26-intel` runner（Rust 通用二进制 + Python 原生 `.app`）。
- **打包**：移除需要本机 Python 的 macOS 轻量启动包，macOS 只提供两个原生 `.app`；Python 版依赖 `pywebview`（已随 exe / `.app` 打包）。

### 2.1.4 轻量反馈与数字滚动

- **只给结果反馈，不装饰整页**：压缩完成后的倍率以数字位滚动显示，保留 `×` 和供读屏读出的原始比率；历史区可读地显示最新条数，空文件仍显示 `∞`。
- **局部而动，且能被打断**：触屏按下为 185 ms 的微压缩，指针点击的波纹在 340 ms 内淡出；文件拖入只强调落点，打包结果写入后才让结论区归位。不动文件选择、按钮名称、下载顺序或原有用例行为。
- **固定节奏**：短位移使用 `cubic-bezier(0.22, 1, 0.36, 1)`，数字布局为 620 ms，位内旋转 560 ms，透明度 160 ms；按钮波纹采用 `cubic-bezier(0.40, 0, 0.80, 0.60)`，结果区移动 240 ms。
- **减弱动态和静态降级**：遵守系统 `prefers-reduced-motion`，不播放装饰动画；禁用 Web Animations 或自定义元素时保留原有的提交、压缩、校验、下载和 `aria` 文本终值。
- **无新运行时所需网络**：Rust 服务直接内嵌附加 JS，Python 服务从本地 `web/` 提供；不调用 CDN，也不需要 Node 或 React 运行。切换页面或开启减弱动态时会停止未完成动画。
- **参考的组件**：`motion` 的 `animate` / 曲线编排，`number-flow` 的独立 Web Component，`bezier-easing` 的三次贝塞尔求解。为匹配纯静态前端，没有引入 React 专用组件、dnd 拖拽框架或整页特效；原有原生文件拖放仍在使用。

## 功能特性

- **拖拽即用**：拖入任意文件，选择 GZ / ZIP 输出格式，按目标体积或膨胀倍率“压缩”
- **实时预估**：选完文件立即显示预计输出体积与倍率
- **结果面板**：大号倍率数字、体积对比条、成员构成、耗时、SHA-256 校验结果
- **解压验证**：把生成的压缩包拖回右侧，用标准解码器还原并预览文本内容
- **体积 / 倍率不设上限**：目标体积与倍率想填多大就多大，只受磁盘剩余空间限制（预设含 1 MB–8 GB、100×–1,000,000× 与动态「磁盘极限」）
- **历史记录**：最近生成的文件列表，支持下载与「在文件夹中显示」
- **任意大小文件**：上传、压缩、校验、解压全程流式，源文件大小只受磁盘剩余空间限制；ZIP 模式 ≥ 4 GiB 自动 ZIP64
- **流式引擎**：写出、回读校验、解压全部流式处理，内存占用与源文件大小、目标体积都无关
- **空文件倍率 ∞**：0 字节源文件可以“膨胀”到任意体积，解压后仍是 0 字节
- **双版本**：Rust 2.1.4（前端增加内嵌动效脚本）与 Python 2.1.4（`python/`，引擎标准库零依赖），统一版本号、共享同一份前端与独立应用窗口
- **单文件分发**：Windows 双击即用；macOS 一个 `.app` 搞定

## 使用说明

1. 打开应用后，把文件拖进「01 选择文件」区域（或点击选择）
2. 选择输出格式：
   - **GZ 纯合规**（默认）：1 个数据成员 + N 个空成员，结构最干净，7-Zip / WinRAR / gzip 直接解
   - **ZIP 最兼容**：标准 zip 前加一段前缀膨胀区，Windows 资源管理器双击即可解压
3. 设置膨胀目标：
   - **按体积**：输入任意数值并选择 KB / MB / GB，或点 `1 MB`–`8 GB` 预设与动态「磁盘极限」
   - **按倍率**：输入任意倍率，或点 `100×`、`1,000×`、`10,000×`、`100,000×`、`1,000,000×` 预设
4. 点击「开始膨胀压缩」，结果保存在 `output/` 目录（Windows 在 exe 同级的 `output/`；macOS 在 `~/BloatCodec/output`；可用环境变量 `BLOATCODEC_DATA` 覆盖数据目录）
5. 把生成的 `.gz` / `.zip` 拖进右侧「03 解压验证」，或直接用任意解压软件解压

### 体积 / 倍率不设上限

- 目标体积可直接输入任意值（或点 `1 MB`–`8 GB` 预设、动态「磁盘极限」按钮），倍率可直接输入任意值（或点 `100×`–`1,000,000×` 预设）
- 没有 512 MiB 默认上限、没有 8 GiB 硬顶，也没有「解锁上限」步骤
- 唯一限制是磁盘剩余空间：压缩前检查 `2 × 源文件 + 目标 + 256 MiB` 可用空间，空间不足时预估条会提示并禁用按钮
- 0 字节源文件在「按体积」模式下倍率为 ∞
- 界面底部会实时显示当前磁盘可用空间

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
bloatcodec                       # 启动原生桌面窗口（内嵌 WebView，不启动浏览器）
bloatcodec serve                 # 同上（显式写法）
bloatcodec serve --port 9000     # 指定起始端口（被占用时自动顺延）
bloatcodec serve --browser       # 显式改用默认浏览器标签页打开
bloatcodec serve --no-browser    # 只启动本地服务，不打开窗口/浏览器
```

Windows 发布版对应命令：`BloatCodec-Windows-x64.exe serve --no-browser`、`bloatcodec-cli-windows-x64.exe compress ...`。

Python 2.1.4 版命令（`python/` 目录）：

```bash
python bloatcodec.py compress input.txt -o input.txt.gz --size 8M
python bloatcodec.py compress input.txt -o input.txt.zip --format zip --ratio 5000
python bloatcodec.py decompress input.txt.gz -o restored.txt
python bloatcodec.py demo
python app.py                    # 启动 Python 版原生窗口（需 pip install pywebview；加 --browser 改用浏览器标签页）
```

Python 打包版：`BloatCodec-Python-Windows-x64.exe serve --no-browser`。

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

**格式层面没有上限（∞），应用里也没有固定上限**：gzip 多成员可以无限拼接，ZIP 前缀没有长度字段，甚至 gzip 的 FNAME / FCOMMENT 也是无长度限制字段。目标体积与倍率只受磁盘剩余空间约束（压缩前检查 `2 × 源文件 + 目标 + 256 MiB`）：

| 场景 | 输出体积 | 倍率 |
|---|---:|---:|
| 0 字节源文件 | 任意大小（解压得 0 字节） | **∞** |
| 1 字节 → 1 GiB | 1,073,741,824 B | **1,073,741,824×** |
| 1 字节 → 8 GiB | 8,589,934,592 B | **8,589,934,592×** |
| 1 字节 → 9 GiB（实测） | 9,663,676,416 B | **9,663,676,416×** |
| 1 字节 → 磁盘可用上限 | 取决于磁盘剩余空间 | 无固定上限 |

- 体积预设：`1 MB`、`8 MB`、`64 MB`、`256 MB`、`512 MB`、`1 GB`、`2 GB`、`4 GB`、`8 GB` 以及按当前磁盘可用空间动态生成的 `磁盘极限`
- 倍率预设：`100×`、`1,000×`、`10,000×`、`100,000×`、`1,000,000×`，输入框可填任意倍率
- 源文件大小同样不限：Web 端上传流式落盘，只受磁盘剩余空间限制；ZIP 模式源文件 ≥ 4 GiB 自动启用 ZIP64，解压上传上限同样按磁盘可用空间动态计算
- 命令行 `--size` / `--ratio` 同样没有固定上限（只受磁盘限制）

### 为什么能真正写到上限

引擎全部为流式实现（`src/engine.rs`）：

- `write_gz_stream` / `write_gz_file`：源文件 → `GzEncoder` 流式写出数据成员，再逐空成员、逐 1 MiB 块写盘；内存占用与源文件大小、目标体积都无关
- `write_zip_stream` / `write_zip_file`：流式 deflate 写出归档（本地头先占位、压完 seek 回填 CRC 与大小），再原地后移腾出前缀膨胀区；≥ 4 GiB 自动 ZIP64
- Web 上传：请求体流式落临时文件并同步计算 SHA-256，不读进内存；`maxSource` / `maxUpload` 按磁盘剩余空间动态计算
- `verify_file` / `decode_file`：用 `flate2` 的标准 gzip / zip 解码逻辑流式回读校验 / 还原（ZIP 解析支持任意前缀、stored / deflate、ZIP64）
- 伪随机填充由 ChaCha20 密钥流生成（种子 = `SHA-256("BloatCodec/BC-1" + SHA-256(源文件))`），不分配与目标体积相关的大块内存

## 实测数据

以下数据在 Windows x64（Rust 1.100.1，release 构建；Python 为 3.13 + zlib）实测：

| 场景 | 结果 |
|---|---|
| 1 B → 512 MiB `.gz` | 536,870,912×，8,190 个空成员，**约 1.0 s**（含回读 SHA-256 校验）；`gzip -t` 通过、`gzip -dc` 逐字节一致 |
| 1 B → 512 MiB `.zip` | 536,870,912×，**约 0.9 s**；Windows `bsdtar -xOf` 输出 1 字节、`unzip` 校验通过 |
| 1 B → 1 GiB `.gz`（Web API，无上限） | 1,073,741,824×，16,379 个空成员，**约 2.1 s**（含回读校验） |
| 1 B → 9 GiB `.gz`（CLI，无上限） | 9,663,676,416×，147,409 个空成员，约 97 s（含 9 GiB 落盘与回读校验）；`gzip -t` 通过 |
| 0 B → 4 MiB `.gz` | 显示 ∞×，`gzip -dc` 得到 0 字节，校验通过 |
| 17 B → 8 MiB `.gz` / `.zip` | 493,447.5×，GNU gzip / Info-ZIP unzip 校验通过 |
| 界面全流程（无头 Chrome） | 选择 → 1 GB 预设压缩（无解锁）→ 按倍率 1,000,000× 压缩 → 解压验证 → 磁盘极限预设 → 退出，无 JS 报错，390px 移动端无横向溢出 |
| 600 MiB 源文件 → 8 MiB `.gz`（Web API 流式上传） | 端到端约 4 s（压缩 + 校验 1.3 s）；`gzip -t` 通过、`gzip -dc` 还原 629,145,600 B |
| 600 MiB 源文件 → 8 MiB `.zip`（Web API 流式上传） | 端到端约 4 s（压缩 + 校验 1.7 s）；`unzip -t` / `bsdtar -xOf` 一致 |
| 4.4 GB 源文件 → 8 MiB `.gz`（CLI） | 约 11.7 s（含回读校验）；`gzip -t` 通过、`gzip -dc` 还原 4,400,000,000 B |
| 4.4 GB 源文件 → 8 MiB `.zip`（CLI，ZIP64） | 约 11 s；`bsdtar` / `unzip -t` / Python `zipfile` 均读出 4,400,000,000 B；Web API 解压还原 4.4 GB（约 30 s，磁盘写入受限） |
| 界面全流程（无头 Chrome，600 MiB 大文件） | 选择 600 MiB 文件 → 压成 8 MiB → 界面解压还原 600 MiB，无 JS 报错，390px 移动端无横向溢出 |
| Python 2.1.3：1 B → 1 GiB `.gz`（Web API） | 1,073,741,824×，约 4.7 s（含回读校验） |
| Python 2.1.3：600 MiB → 8 MiB（Web API 流式上传） | gz 压缩+校验 3.7 s、zip 4.0 s；gzip / unzip / bsdtar 校验一致 |
| Python 2.1.3：4.4 GB → 8 MiB（CLI） | gz 约 52 s、ZIP64 zip 约 35 s（含校验）；`gzip -t` / `bsdtar` / `unzip -t` / Python `zipfile` 读取 4,400,000,000 B 一致 |
| 界面全流程（无头 Chrome，Python 1.1.1 历史实测） | 徽标 v1.1.1、Python 引擎在线、1 GB 预设、1,000,000×、解压验证、磁盘极限预设全部通过，无 JS 报错 |
| 二进制体积 | Rust `BloatCodec-Windows-x64.exe` **1.2 MB**；Python `BloatCodec-Python-Windows-x64.exe` **9.8 MB**（内置 Python 运行时） |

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
├── Cargo.toml / Cargo.lock     # Rust 包定义（版本 2.1.4）与依赖锁定
├── build.rs                    # Windows 下嵌入图标与版本信息资源
├── src/
│   ├── lib.rs                  # 公共常量、human/parse_size 等小工具
│   ├── engine.rs               # BC-1 引擎：流式 write_gz_stream / write_zip_stream / decode_file / verify_file（含 ZIP64）+ 12 个单元测试
│   ├── server.rs               # 本地 HTTP 服务（127.0.0.1）与全部 API
│   ├── cli.rs                  # 命令行：serve / compress / decompress / demo
│   ├── app_window.rs           # 原生应用窗口（tao + wry：Windows WebView2 / macOS WKWebView）
│   └── bin/
│       ├── bloatcodec.rs       # 控制台版（CLI + 服务）
│       └── bloatcodec-gui.rs   # Windows GUI 子系统版（双击不弹控制台）
├── python/                     # Python 2.1.4 版（与 Rust 版功能对齐）
│   ├── bloatcodec.py           # BC-1 引擎 + CLI（流式 gz/zip、ZIP64）
│   ├── app.py                  # 原生桌面窗口 + 本地服务（pywebview，流式上传、动态磁盘限制）
│   ├── run.bat                 # 源码方式启动（Windows）
│   ├── scripts/                # build_windows.bat
│   └── release/                # BloatCodec-Python-Windows-x64.exe / BloatCodec-Python-macOS.zip
├── web/                        # 共享前端（Rust / Python 共用，动态版本徽标与引擎名称）
│   ├── index.html
│   ├── style.css
│   ├── app.js
│   ├── motion.js               # 本地内嵌的 Motion / NumberFlow / bezier-easing 运行时代码
│   ├── motion-controller.js    # 反馈节奏与可中断控制
│   └── THIRD_PARTY_NOTICES.md  # 第三方许可见闻
├── assets/                     # 应用图标（png / ico / icns）
├── scripts/
│   ├── build_windows.bat       # 一键构建并复制 Windows 发布二进制
│   └── bundle_macos.sh         # 把二进制打包成 BloatCodec.app 并压缩为 zip
├── release/
│   ├── BloatCodec-Windows-x64.exe
│   ├── bloatcodec-cli-windows-x64.exe
│   └── BloatCodec-macOS.zip
├── docs/screenshot.png
├── .github/workflows/build.yml # CI：Rust（Windows MSVC + macOS 通用 .app）与 Python（PyInstaller）原生构建
├── LICENSE
├── README.md                   # 简体中文（本文件）
└── README.en.md                # English
```

### HTTP API（本地 127.0.0.1）

| 方法 | 路径 | 说明 |
|---|---|---|
| `GET` | `/api/status` | 版本、引擎（`"engine": "rust"` / `"python"`）、算法、磁盘可用空间、动态 `maxSource` / `maxUpload`、预留余量 `reserve` |
| `POST` | `/api/compress?name=&format=gz\|zip&size=\|ratio=` | 请求体为源文件字节；流式写出并校验 |
| `POST` | `/api/decompress?name=` | 请求体为归档字节；流式解压 |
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

### Python 2.1.4 版

需要 Python 3.9+；桌面窗口依赖 `pywebview`（`pip install pywebview`），打包 exe 时需要 PyInstaller：

```bash
# 1. 直接运行
cd python
pip install pywebview                      # 原生窗口依赖
python app.py                              # 启动 Python 版原生窗口
python bloatcodec.py compress input.txt -o input.txt.gz --size 8M
python bloatcodec.py decompress input.txt.gz -o restored.txt
python bloatcodec.py demo

# 2. 构建 Windows 单文件 exe（输出 python/release/BloatCodec-Python-Windows-x64.exe）
scripts\build_windows.bat
```

### GitHub Actions

`.github/workflows/build.yml` 会在 `v*` 标签推送或手动触发时：

- **windows-latest（Rust）**：`cargo test --locked` → `cargo build --release --locked`（MSVC）→ 上传 `BloatCodec-Windows-x64`（GUI exe + CLI exe）
- **macos-26-intel（Rust）**：`cargo test --locked` → 分别构建 `aarch64-apple-darwin` 与 `x86_64-apple-darwin` 并用 `lipo` 合成通用二进制 → `scripts/bundle_macos.sh` 打包 `.app` → 上传 `BloatCodec-macOS`
- **windows-latest（Python）**：安装 `pywebview` 后用 PyInstaller 打包 `BloatCodec-Python-Windows-x64.exe`（原生窗口、无控制台）→ 上传 artifact `BloatCodec-Python-Windows-x64`
- **macos-26-intel（Python）**：安装 `pywebview` 后用 PyInstaller 打包原生 `.app`（`BloatCodec-Python-macOS-native.zip`，WKWebView 窗口）→ 上传 artifact `BloatCodec-Python-macOS`

## 常见问题

**窗口是用浏览器打开的吗？**
不是。v2.1.3 起 Windows 上窗口由 BloatCodec 的 exe 进程自己创建（WinForms / tao 窗口 + 内嵌 WebView2 控件），macOS 上由 `.app` 进程自己创建（NSWindow + WKWebView），不会启动 Edge / Chrome / Safari 浏览器进程，也没有地址栏、标签页。Windows 10/11 一般自带 WebView2 Runtime；若精简系统缺失，会弹窗提示安装 WebView2 Runtime。只有显式传入 `--browser` 时才会用默认浏览器打开。

**为什么解压软件不会报错？**
因为每个空成员都是完全合规的 gzip 成员：FEXTRA 是规范要求跳过的字段，`0x03 0x00` 是合法空块，CRC32 和 ISIZE 与解压输出（空）一致。ZIP 模式则利用了规范允许的自解压式前缀。

**理论上能膨胀到多大？**
格式层面无上限，应用里也没有固定上限：目标体积和倍率可以任意填，只受磁盘剩余空间限制（压缩前检查 `2 × 源文件 + 目标 + 256 MiB`）。0 字节源文件的倍率是 ∞。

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
产物就是你设定的目标体积（加上上传时的源文件临时副本，压缩完成后会自动删除）。填很大的目标体积前请确认磁盘空间，生成后可在界面「打开输出文件夹」中手动删除。

**Rust 2.1.4 和 Python 2.1.4 有什么区别？**
功能一致：同一套 BC-1 格式、流式任意大小、ZIP64、体积/倍率不设上限、同一份前端界面。Rust 版是单文件 1.2 MB 原生程序、零运行时、速度更快（1 B → 1 GiB 约 2.1 s，Python 版约 4.7 s）；Python 版在 `python/` 目录、只依赖标准库，便于阅读和修改，打包 exe 约 9.8 MB。

## License

[MITNC-1.1](LICENSE) © 2026 iris-auroraAwA

---

<sub>BloatCodec BC-1 · Rust v2.1.3 / Python v2.1.3 · 仅供娱乐与学习：它是一份关于「压缩格式冗余可以有多大」的工程玩笑，请勿用于任何恶意目的。</sub>
