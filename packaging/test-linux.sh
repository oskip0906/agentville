#!/bin/sh
# Exercise the archive exactly as shipped, without a display or a provider.
set -eu
cd "$(dirname "$0")/.."
stage=$(mktemp -d "${TMPDIR:-/tmp}/AgentVille.XXXXXX")
trap 'rm -rf "$stage"' EXIT
tar -xzf "$1" -C "$stage"
app="$stage/AgentVille"
python3 packaging/vendor.py linux "$app" "$app" --verify-only
test -s "$app/THIRD-PARTY-NOTICES.txt"
test -x "$app/codex-app-server-x86_64-unknown-linux-musl"
for lib in libxkbcommon-x11.so.0 libxcb-xkb.so.1; do test -s "$app/lib/$lib"; done
version=$("$app/agentville-3d" --version)
test "$("$app/agentville" --version)" = "$version"
if ldd "$app/agentville-2d" | grep -Ei 'gtk|webkit|not found'; then exit 1; fi

# Simulate an unloadable WebView build, then check forced and automatic selection.
mv "$app/agentville-3d" "$stage/original"
test "$("$app/agentville" --version)" = "$version"
cat >"$app/agentville-3d" <<'EOF'
#!/bin/sh
if [ "$1" = --version ]; then echo '3D'; exit 0; fi
test "$#" = 1 && test "$1" = 'path with spaces' || exit 1
exit 42
EOF
chmod 755 "$app/agentville-3d"
test "$(AGENTVILLE_2D=1 "$app/agentville" --version)" = "$version"
test "$("$app/agentville" --version)" = '3D'
# A failed real invocation must never be replayed against the fallback.
status=0
"$app/agentville" 'path with spaces' || status=$?
test "$status" = 42

# Tampered executables and unavailable offline inputs must stop packaging.
printf 'tampered' > "$app/codex-app-server-x86_64-unknown-linux-musl"
if python3 packaging/vendor.py linux "$app" "$app" --verify-only 2>"$stage/error"; then exit 1; fi
grep -q 'SHA-256 mismatch for codex-app-server' "$stage/error"
mkdir "$stage/bad"
cp "$app/OpenAI-Codex/"* "$stage/bad/"
printf 'tampered' > "$stage/bad/codex-app-server-x86_64-unknown-linux-musl.tar.gz"
if AGENTVILLE_VENDOR_DIR="$stage/bad" python3 packaging/vendor.py linux "$app" "$app" 2>"$stage/error"; then exit 1; fi
grep -q 'SHA-256 mismatch for .*tar.gz' "$stage/error"
echo "$version Linux package checks passed"
