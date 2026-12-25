#!/usr/bin/env bash
# 把编译好的 macOS 二进制打包成 BloatCodec.app 并压缩成 zip。
#
# 用法（在仓库根目录执行）：
#   bash scripts/bundle_macos.sh <bloatcodec 二进制路径> [输出 zip 路径]
# 例：
#   bash scripts/bundle_macos.sh dist/bloatcodec dist/BloatCodec-macOS.zip
#
# 说明：二进制里已经内嵌了前端页面（include_bytes!），所以 .app 的 Resources 里
# 只需要放图标；数据目录会自动落在 ~/BloatCodec/output。
set -euo pipefail

BIN="${1:?用法: bundle_macos.sh <bloatcodec 二进制> [输出 zip]}"
OUT="${2:-dist/BloatCodec-macOS.zip}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"

mkdir -p "$(dirname "$OUT")"
OUT_DIR="$(cd "$(dirname "$OUT")" && pwd)"
OUT="$OUT_DIR/$(basename "$OUT")"

APP="$ROOT/build/mac/BloatCodec.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BIN" "$APP/Contents/MacOS/BloatCodec"
chmod 755 "$APP/Contents/MacOS/BloatCodec"
cp "$ROOT/assets/icon.icns" "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>BloatCodec</string>
	<key>CFBundleDisplayName</key>
	<string>BloatCodec</string>
	<key>CFBundleIdentifier</key>
	<string>com.bloatcodec.app</string>
	<key>CFBundleVersion</key>
	<string>${VERSION}</string>
	<key>CFBundleShortVersionString</key>
	<string>${VERSION}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleExecutable</key>
	<string>BloatCodec</string>
	<key>CFBundleIconFile</key>
	<string>icon.icns</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>LSMinimumSystemVersion</key>
	<string>10.15</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.utilities</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>LSUIElement</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>MIT License © 2026 iris-auroraAwA</string>
</dict>
</plist>
PLIST

rm -f "$OUT"
( cd "$(dirname "$APP")" && ditto -c -k --keepParent "BloatCodec.app" "$OUT" )
echo "已生成: $OUT"
unzip -l "$OUT" | tail -6
