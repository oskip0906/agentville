#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo 'Build this package on macOS.' >&2; exit 1; }
for target in x86_64-apple-darwin aarch64-apple-darwin; do
    cargo build --locked --release --bin agentville --target-dir target --target "$target"
done
mkdir -p dist
stage=$(mktemp -d "${TMPDIR:-/tmp}/AgentVille.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/AgentVille.app"
bin="$app/Contents/MacOS"
resources="$app/Contents/Resources"
mkdir -p "$bin" "$resources"
lipo -create target/x86_64-apple-darwin/release/agentville \
    target/aarch64-apple-darwin/release/agentville -output "$bin/agentville"
lipo "$bin/agentville" -verify_arch x86_64 arm64
chmod 755 "$bin/agentville"
version=$("$bin/agentville" --version | cut -d ' ' -f 2)
test -n "$version"
python3 packaging/vendor.py macos "$bin" "$resources"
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
# Sign only the outer application. Preserve the upstream helper signatures.
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
python3 packaging/vendor.py macos "$bin" "$resources" --verify-only
ln -s /Applications "$stage/Applications"
image="dist/AgentVille-$version-macos-universal.dmg"
hdiutil create -volname AgentVille -srcfolder "$stage" -format UDZO -ov "$image"
hdiutil verify "$image"
echo "$image"
