#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo 'Build this package on macOS.' >&2; exit 1; }
cargo build --locked --release --bin agentville --target-dir target
version=$(target/release/agentville --version | cut -d ' ' -f 2)
mkdir -p dist
stage=$(mktemp -d "${TMPDIR:-/tmp}/AgentVille.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/AgentVille.app"
mkdir -p "$app/Contents/MacOS"
install -m 755 target/release/agentville "$app/Contents/MacOS/agentville"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>agentville</string>
  <key>CFBundleIdentifier</key><string>com.agentville.desktop</string>
  <key>CFBundleName</key><string>AgentVille</string>
  <key>CFBundleDisplayName</key><string>AgentVille</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname AgentVille -srcfolder "$stage" -format UDZO -ov dist/AgentVille.dmg
hdiutil verify dist/AgentVille.dmg
ditto "$app" dist/AgentVille.app
