#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s -m)" = 'Linux x86_64' ] || { echo 'Build on x86_64 Linux.' >&2; exit 1; }

mkdir -p dist
stage=$(mktemp -d "${TMPDIR:-/tmp}/AgentVille.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/AgentVille"
mkdir -p "$app/lib"
install -m 755 packaging/linux-launcher.sh "$app/agentville"
# winit loads these at runtime on X11, even in the GTK-free build.
usr=${AGENTVILLE_USR:-/usr}
for lib in libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    install -m 644 "$usr/lib/x86_64-linux-gnu/$lib" "$app/lib/$lib"
done
for package in libxkbcommon-x11-0 libxcb-xkb1; do
    install -m 644 "$usr/share/doc/$package/copyright" "$app/lib/$package.txt"
done

cargo build --locked --release --bin agentville --target-dir target
install -m 755 target/release/agentville "$app/agentville-3d"
cargo build --locked --release --bin agentville --no-default-features --target-dir target
install -m 755 target/release/agentville "$app/agentville-2d"
python3 packaging/vendor.py linux "$app" "$app"
version=$("$app/agentville-3d" --version)
test "$(AGENTVILLE_2D=1 "$app/agentville" --version)" = "$version"
test "$("$app/agentville" --version)" = "$version"
archive="AgentVille-${version#AgentVille }-linux-x86_64.tar.gz"
tar -C "$stage" -czf "$stage/$archive" AgentVille
mv "$stage/$archive" dist/
echo "dist/$archive"
