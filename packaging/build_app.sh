#!/bin/bash
# 打包成 dist/TaiwanSubtitle.app。
# .app 只含 gpui 執行檔與引擎程式碼；Python 3.13 由使用者系統安裝（brew install python@3.13），
# 虛擬環境、模型與暫存都在 ~/Library/Application Support/TaiwanSubtitle/。
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=dist/TaiwanSubtitle.app

cargo build --release

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/engine"
cp target/release/taiwan-subtitle-gpui "$APP/Contents/MacOS/"
cp engine/transcribe.py engine/requirements.lock "$APP/Contents/Resources/engine/"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>TaiwanSubtitle</string>
    <key>CFBundleDisplayName</key><string>字幕轉錄</string>
    <key>CFBundleIdentifier</key><string>local.taiwan-subtitle.gpui</string>
    <key>CFBundleVersion</key><string>${VERSION}</string>
    <key>CFBundleShortVersionString</key><string>${VERSION}</string>
    <key>CFBundleExecutable</key><string>taiwan-subtitle-gpui</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSArchitecturePriority</key><array><string>arm64</string></array>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# ad-hoc 簽章：讓 arm64 能執行，並讓後續修改 bundle 時能被偵測。未經 Apple 公證，首次開啟需右鍵 → 開啟。
codesign --force --sign - "$APP"
echo "完成：${APP}（版本 ${VERSION}）"
