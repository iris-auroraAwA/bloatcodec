# BloatCodec 鸿蒙版（HarmonyOS）

**简体中文** | [English](README.en.md)

把「越压越大」的 BC-1 算法带到了 HarmonyOS：纯 ArkTS 原生应用，用 ArkUI 构建界面，引擎与 Rust / Python 版完全同构 —— 输出仍是标准 gzip / zip，任何普通解压软件都能原样还原。

> 版本：**1.0.0**（鸿蒙版首个版本）· 算法：**BC-1** · 目标 SDK：**HarmonyOS API 12+**
>
> 1 字节文件 → 8 MiB `.gz`（8,388,608×）→ `gzip -d` → 还是那 1 个字节，一个 bit 不差。

---

## 功能（完整对齐桌面版）

- **任意大小文件**：上传、压缩、校验、解压全程流式，源文件大小只受磁盘剩余空间限制
- **体积 / 倍率自选、无上限**：目标体积与倍率想填多大就多大；预设 1 MB–8 GB、100×–1,000,000×，还有按当前磁盘空间动态生成的「磁盘极限」按钮
- **GZ / ZIP 双格式**：GZ 用多成员 + FEXTRA 空成员；ZIP 用前缀膨胀区（SFX 合法用法），源文件 ≥ 4 GiB 自动 ZIP64
- **解压验证**：用自带的完整 DEFLATE 解码器（stored / fixed / dynamic Huffman）还原，逐成员校验 CRC32 / SHA-256
- **历史记录**：最近 40 条输出，含倍率、体积、校验状态
- **保存到文件**：用系统文件选择器把结果导出到用户指定位置
- **零第三方依赖**：引擎（SHA-256 / ChaCha20 / DEFLATE / ZIP）全部是纯 TS 实现，不依赖任何 npm 包或 native 库
- **后台线程执行**：文件复制、压缩、解压、保存全部在 `CodecWorker` 工作线程完成，UI 线程只负责交互，处理大文件也不会卡死或触发系统「应用无响应」

界面会自动显示版本 `v1.0.0` 与算法代号 `BC-1`。

---

## 目录结构

```
harmony/
├── AppScope/
│   ├── app.json5                       # 应用标识：bundleName / 版本 1.0.0
│   └── resources/base/                 # 应用名、图标
├── build-profile.json5                 # 工程构建配置（API 12, HarmonyOS）
├── hvigorfile.ts / oh-package.json5
├── entry/
│   ├── src/main/
│   │   ├── ets/
│   │   │   ├── entryability/EntryAbility.ets   # 应用入口
│   │   │   ├── engine/
│   │   │   │   ├── types.ets          # ByteSource / ByteSink / RandomSink 抽象
│   │   │   │   ├── crypto.ets         # SHA-256 / ChaCha20 / CRC32 / UTF-8 / hex
│   │   │   │   ├── deflate.ets        # DEFLATE stored 压缩 + 完整 inflate 解压
│   │   │   │   ├── engine.ets         # BC-1 引擎：gzip / zip 编解码 + 校验
│   │   │   │   └── fileio.ets         # 鸿蒙 @ohos.file.fs 适配层
│   │   │   ├── workers/CodecWorker.ets # 后台工作线程（复制/压缩/解压/保存）
│   │   ├── model/store.ets        # 任务编排、格式化、文件选择/保存
│   │   │   └── pages/Index.ets        # ArkUI 主界面
│   │   └── resources/                 # 字符串、颜色、图标、页面配置
│   └── build-profile.json5 / hvigorfile.ts / oh-package.json5
├── tools/verify-engine.ts              # Node.js 交叉验证脚本
└── README.md / README.en.md
```

---

## 用 DevEco Studio 编译运行

本机已安装 DevEco Studio 26.0。由于命令行工具链（hvigor / ohpm）不在 PATH 中，请用 IDE 打开工程。

> **重要**：DevEco Studio **不支持含空格的项目路径**。请用无空格路径 `C:/Users/huazi/DevEcoProjects/BloatCodec` 打开工程（即本目录的副本）；直接打开带空格的 `WorkBuddy AI/.../harmony` 会报「路径无效」。

1. 启动 **DevEco Studio**
2. `File → Open`，选择本目录 `.../bloatcodec/harmony`
3. 首次打开会提示配置 HarmonyOS SDK（若未安装，按提示下载 API 12 及以上 SDK）
4. 连接真机或启动模拟器（Phone / Tablet / 2in1 均可）
5. 点击工具栏 **Run**（▶）即可编译安装
6. 生成的可安装包在 `entry/build/default/outputs/default/entry-default-signed.hap`

> **签名**：真机运行需在 DevEco 里登录华为账号并自动签名（`File → Project Structure → Signing Configs` 勾选 Automatically generate signature）。仅模拟器运行无需签名。

### 权限

应用使用 `DocumentViewPicker` 选择 / 保存文件，这是系统 Picker 授权机制，**无需申请存储权限**（`module.json5` 中 `requestPermissions` 为空）。所有中间文件都落在应用沙箱 `filesDir/output` 与 `cacheDir/incoming`。

---

## 算法原理

与桌面版一致（详见仓库根目录 README）：

- **gzip（RFC 1952）**：允许多个成员首尾拼接。BC-1 构造一个「空成员」——FEXTRA 塞满 65535 字节确定性伪随机数据，DEFLATE 段只放合法空块 `0x03 0x00`，CRC32 / ISIZE 均为 0。它完全合规、解压产出 0 字节，却占用 65557 字节。源文件压成 1 个数据成员放在最前，后面接 N 个空成员直到目标体积。
- **ZIP**：ZIP 规范允许归档前带任意前缀（SFX 自解压包正是如此）。在标准 zip 前写一段膨胀区即可，Windows 资源管理器 / 7-Zip / WinRAR 都能正常打开。
- **确定性填充**：ChaCha20 密钥流，种子 = `SHA-256("BloatCodec/BC-1" + 源文件 SHA-256)`，同一输入永远得到同一输出。

### 无上限

格式层面无上限，应用里也没有固定上限：目标体积和倍率任意填，只受磁盘剩余空间约束（压缩前检查 `2 × 源文件 + 目标 + 256 MiB`）。0 字节源文件的倍率是 ∞。

---

## 校验情况

核心算法用纯 TS 编写，因此在 Node.js 里做了交叉验证（`tools/verify-engine.ts`）：

| 项目 | 结果 |
|---|---|
| SHA-256 标准向量 | `abc` → `ba7816bf…15ad` ✓ |
| 1 B → 8 MiB `.gz` | 体积精确 8,388,608 B，自解压还原 1 B ✓ |
| 0 B → 1 MiB `.gz` | 体积精确，解压得 0 B ✓ |
| 文本往返 | gzip 压缩后再解压，逐字节一致 ✓ |
| 中文文件名 ZIP → 4 MiB | 体积精确、内部文件名正确、往返一致 ✓ |
| 解压系统生成的标准 gzip | dynamic Huffman 正确还原 ✓ |
| 解压系统生成的标准 zip | deflate 正确还原 ✓ |
| 系统 `gzip -t` / `unzip -t` | 全部通过（`unzip` 的 "extra bytes at beginning" 警告是前缀膨胀的预期行为）✓ |

> 说明：本机无鸿蒙 SDK / hvigor 命令行工具，无法在此环境直接编译 `.hap`；工程文件遵循 DevEco Studio Stage 模型规范，请用 IDE 打开编译。

---

## 与 Rust / Python 版的关系

| 版本 | 形态 | 大小 | 引擎 |
|---|---|---|---|
| Rust 2.1.0 | Windows exe / macOS `.app` | 1.2 MB | Rust 原生 |
| Python 1.1.0 | Python 源码 / PyInstaller exe | 8.6 MB 源码 | Python 标准库 |
| **HarmonyOS 1.0.0** | HarmonyOS `.hap` | 取决于 IDE 构建 | **纯 ArkTS** |

三版共享同一套 BC-1 格式与同一份算法思路：同一输入解压结果完全一致；由于压缩器实现不同（miniz_oxide / zlib / 自研 stored deflate），生成的字节流可能不同，但都是标准 gzip / zip。

---

## 许可

[MIT](../LICENSE) © 2026 iris-auroraAwA

<sub>BloatCodec BC-1 · HarmonyOS 1.0.0 · 仅供娱乐与学习，请勿用于任何恶意目的。</sub>
