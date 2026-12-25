#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
打包 macOS 轻量应用包（python/release/BloatCodec-Python-macOS.zip）
==================================================================
在任意系统上都能运行（纯 Python 标准库 + zipfile 保留 Unix 权限位）。
.app 内是启动脚本 + 源码（共享仓库根目录的 web/ 前端），双击时调用系统
python3 启动本地服务并默认打开独立应用窗口（Edge / Chrome --app 模式），输出目录为 ~/BloatCodec/output。

    python scripts/build_macos_bundle.py
"""

from __future__ import annotations

import os
import shutil
import stat
import zipfile

PY_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(PY_DIR)
BUILD = os.path.join(PY_DIR, "build", "mac")
APP = os.path.join(BUILD, "BloatCodec.app")
RELEASE = os.path.join(PY_DIR, "release")
ZIP_PATH = os.path.join(RELEASE, "BloatCodec-Python-macOS.zip")
import sys
sys.path.insert(0, PY_DIR)
from bloatcodec import APP_VERSION as VERSION  # noqa: E402

LAUNCHER = """#!/bin/bash
# BloatCodec macOS 启动器（Python 版）：调用 python3 启动本地服务并打开独立应用窗口
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"
RES="$(cd "$(dirname "$0")/../Resources" && pwd)"
PY="$(command -v python3 || true)"
if [ -z "$PY" ]; then
  osascript -e 'display alert "需要 Python 3" message "BloatCodec 需要 Python 3 才能运行。请先安装 Python 3（https://www.python.org/downloads/ 或执行 xcode-select --install），然后重新打开本应用。" as critical' >/dev/null 2>&1
  exit 1
fi
exec "$PY" "$RES/app.py"
"""

INFO_PLIST = f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>BloatCodec</string>
  <key>CFBundleDisplayName</key><string>BloatCodec</string>
  <key>CFBundleIdentifier</key><string>com.bloatcodec.app</string>
  <key>CFBundleVersion</key><string>{VERSION}</string>
  <key>CFBundleShortVersionString</key><string>{VERSION}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>BloatCodec</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSUIElement</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHumanReadableCopyright</key><string>MIT License · BloatCodec BC-1 (Python {VERSION})</string>
</dict>
</plist>
"""

README_MAC = f"""BloatCodec macOS 版（Python {VERSION}）使用说明
================================================

1. 解压后把 BloatCodec.app 拖到「应用程序」文件夹（或任意位置）。
2. 双击 BloatCodec.app，稍等片刻会弹出独立的 BloatCodec 应用窗口（优先使用 Edge / Chrome 的独立窗口模式，无地址栏）。
   若系统未安装 Edge / Chrome，则回退到默认浏览器打开 http://127.0.0.1:8765/。
3. 首次打开如果提示“无法验证开发者”（Gatekeeper 拦截未签名应用）：
   - 右键点击 BloatCodec.app → 选择「打开」→ 在弹窗里再点「打开」；或
   - 在终端执行：xattr -dr com.apple.quarantine /Applications/BloatCodec.app
4. 本应用需要 Python 3（macOS 自带的 python3 或 Homebrew 安装的均可）。
   如果系统没有 python3，会弹出提示；可执行 xcode-select --install 或到
   https://www.python.org/downloads/ 安装。
5. 生成的压缩包保存在 ~/BloatCodec/output/（界面右上角「打开输出文件夹」可直接打开）。
6. 退出应用：直接关闭 BloatCodec 窗口（本地服务会自动停止），或点击界面右上角「退出」。

说明：本包是启动器 + 源码形式的 .app。仓库的 GitHub Actions 工作流可以在
macOS 运行器上用 PyInstaller 构建原生可执行文件（无需本机 Python）。
"""


def build_app_tree() -> None:
    if os.path.exists(BUILD):
        shutil.rmtree(BUILD)
    os.makedirs(os.path.join(APP, "Contents", "MacOS"))
    os.makedirs(os.path.join(APP, "Contents", "Resources", "web"))

    with open(os.path.join(APP, "Contents", "Info.plist"), "w", encoding="utf-8", newline="\n") as f:
        f.write(INFO_PLIST)

    launcher_path = os.path.join(APP, "Contents", "MacOS", "BloatCodec")
    with open(launcher_path, "w", encoding="utf-8", newline="\n") as f:
        f.write(LAUNCHER)

    for name in ("app.py", "bloatcodec.py"):
        shutil.copyfile(os.path.join(PY_DIR, name), os.path.join(APP, "Contents", "Resources", name))
    web_src = os.path.join(ROOT, "web")
    for name in sorted(os.listdir(web_src)):
        src = os.path.join(web_src, name)
        if os.path.isfile(src):
            shutil.copyfile(src, os.path.join(APP, "Contents", "Resources", "web", name))
    icns = os.path.join(ROOT, "assets", "icon.icns")
    if os.path.exists(icns):
        shutil.copyfile(icns, os.path.join(APP, "Contents", "Resources", "AppIcon.icns"))


def _zip_add(zf: zipfile.ZipFile, arcname: str, data: bytes, mode: int) -> None:
    info = zipfile.ZipInfo(arcname)
    info.date_time = (2026, 1, 1, 0, 0, 0)
    info.create_system = 3  # Unix，保证外部属性里的权限位被 macOS 归档工具识别
    info.external_attr = mode << 16
    info.compress_type = zipfile.ZIP_DEFLATED
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def build_zip() -> None:
    os.makedirs(RELEASE, exist_ok=True)
    if os.path.exists(ZIP_PATH):
        os.remove(ZIP_PATH)
    with zipfile.ZipFile(ZIP_PATH, "w") as zf:
        for dirpath, dirnames, _ in os.walk(APP):
            dirnames.sort()
            rel = os.path.relpath(dirpath, BUILD).replace("\\", "/")
            _zip_add(zf, rel.rstrip("/") + "/", b"", 0o040755 | stat.S_IFDIR)
        for dirpath, dirnames, filenames in os.walk(APP):
            dirnames.sort()
            for name in sorted(filenames):
                full = os.path.join(dirpath, name)
                rel = os.path.relpath(full, BUILD).replace("\\", "/")
                with open(full, "rb") as f:
                    data = f.read()
                is_launcher = rel.endswith("Contents/MacOS/BloatCodec")
                _zip_add(zf, rel, data, 0o100755 if is_launcher else 0o100644)
        _zip_add(zf, "README-macOS.txt", README_MAC.encode("utf-8"), 0o100644)


def main() -> int:
    build_app_tree()
    build_zip()
    size = os.path.getsize(ZIP_PATH)
    print(f"已生成 {ZIP_PATH}（{size / 1024:.1f} KiB）")
    with zipfile.ZipFile(ZIP_PATH) as zf:
        for info in zf.infolist():
            mode = (info.external_attr >> 16) & 0o777
            print(f"  {mode:o}  {info.file_size:>7}  {info.filename}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
