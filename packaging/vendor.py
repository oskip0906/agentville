"""Stage pinned, unmodified desktop dependencies. Runs on the build host only."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
from urllib.request import urlopen


TAG = "rust-v0.180.0"
RELEASE = f"https://github.com/openai/codex/releases/download/{TAG}"
SOURCE = f"https://raw.githubusercontent.com/openai/codex/{TAG}"
# Official archive SHA-256, then SHA-256 of the executable used by AgentVille.
HELPERS = {
    "x86_64-unknown-linux-musl": (
        "b753c409f23441075a02d01a30903f6f81297e85af0a2e53c6caed366800ce2b",
        "05cae16f659b69f0e5f2c485c332f7b10e93bb4bc055cb7bf82d7f2dc1f0c313",
    ),
    "x86_64-pc-windows-msvc.exe": (
        "f184b8212ab60f6e9c392e1c4f821cf1303cc5de807bfa46b6aaddad9f78e9ba",
        "18a9ac0a102050885511ed79ddf52617c18343a04a10887230f542ab410a4ccc",
    ),
    "x86_64-apple-darwin": (
        "3feef37932dac756babee8fd44d63cbf497d3d79de472a18e2c4d6b722c74f99",
        "67249598fc74328daf84ebfb9a9565a483f0ae2a608f87691900ec059e458eec",
    ),
    "aarch64-apple-darwin": (
        "a3e24bf28f46ec8f3db82a2a3aa64d1325da4134091a47f7b1c09fe12be28e5e",
        "8144612c4c284301bc974923af803078b97d13a98a84ae0c326e2bd34752ed89",
    ),
}
NOTICES = {
    "LICENSE": "d17f227e4df5da1600391338865ce0f3055211760a36688f816941d58232d8dc",
    "NOTICE": "9d71575ecfd9a843fc1677b0efb08053c6ba9fd686a0de1a6f5382fd3c220915",
}
LOADER = "86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5"
TARGETS = {
    "linux": ["x86_64-unknown-linux-gnu"],
    "windows-msvc": ["x86_64-pc-windows-msvc"],
    "windows-gnu": ["x86_64-pc-windows-gnu"],
    "macos": ["aarch64-apple-darwin", "x86_64-apple-darwin"],
}


def verify(path, expected):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    if digest.hexdigest() != expected:
        raise ValueError(f"SHA-256 mismatch for {path.name}")


def fetch(base, destination, expected):
    # With an explicit offline source, never fall through to the network.
    vendor = os.environ.get("AGENTVILLE_VENDOR_DIR")
    if vendor:
        shutil.copyfile(Path(vendor) / destination.name, destination)
    else:
        with urlopen(f"{base}/{destination.name}", timeout=120) as src, destination.open("xb") as out:
            shutil.copyfileobj(src, out)
    verify(destination, expected)


def install_helper(suffix, bindir):
    archive_hash, binary_hash = HELPERS[suffix]
    name = f"codex-app-server-{suffix}"
    with tempfile.TemporaryDirectory(dir=bindir) as tmp:
        binary = Path(tmp) / name
        archive = Path(tmp) / (name + ".tar.gz")
        fetch(RELEASE, archive, archive_hash)
        with tarfile.open(archive, "r:gz") as bundle:
            member = bundle.getmember(name)
            if not member.isfile():
                raise ValueError(f"Expected a regular file for {name}")
            with bundle.extractfile(member) as src, binary.open("xb") as out:
                shutil.copyfileobj(src, out)
        verify(binary, binary_hash)
        binary.chmod(0o755)
        binary.replace(bindir / name)


def rust_notices(targets, destination):
    packages = {}
    for target in targets:
        data = subprocess.check_output([
            "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target,
        ])
        for package in json.loads(data)["packages"]:
            if package["source"]:
                packages[package["id"]] = package

    texts = {}
    with destination.open("w", encoding="utf-8") as out:
        out.write(Path(__file__).with_name("NOTICES.txt").read_text(encoding="utf-8"))
        font_license = Path(__file__).resolve().parents[1] / "assets/fonts/OFL.txt"
        print("\n", font_license.read_text(encoding="utf-8"), sep="", file=out)
        out.write("\nRust dependencies (including build and optional packages)\n")
        for key in sorted(packages):
            package = packages[key]
            root = Path(package["manifest_path"]).parent
            label = f'{package["name"]} {package["version"]}'
            print(label, package["license"] or "see license file", file=out)
            files = [p for p in root.iterdir() if p.name.lower().startswith(
                ("license", "licence", "copying", "notice", "unlicense"))]
            if package["name"] == "epaint_default_fonts":
                files.extend((root / "fonts").glob("*.txt"))
            for path in sorted(files):
                if path.is_file():
                    text = path.read_text(encoding="utf-8", errors="replace").strip()
                    texts.setdefault(text, []).append(f"{label} ({path.name})")
        for text, labels in texts.items():
            print("\n", *labels, "", text, sep="\n", file=out)
    return packages.values()


def stage(platform, bindir, resources, verify_only=False):
    targets = TARGETS[platform]
    if platform == "linux":
        suffixes = ["x86_64-unknown-linux-musl"]
    elif platform.startswith("windows"):
        suffixes = ["x86_64-pc-windows-msvc.exe"]
    else:
        suffixes = targets

    licenses = resources / "OpenAI-Codex"
    if not verify_only:
        licenses.mkdir(parents=True, exist_ok=True)
        for name, digest in NOTICES.items():
            fetch(SOURCE, licenses / name, digest)
        packages = rust_notices(targets, resources / "THIRD-PARTY-NOTICES.txt")
        if platform == "windows-gnu":
            package, = [p for p in packages if p["name"] == "webview2-com-sys"]
            loader = Path(package["manifest_path"]).parent / "x64" / "WebView2Loader.dll"
            verify(loader, LOADER)
            shutil.copyfile(loader, bindir / loader.name)
        for suffix in suffixes:
            install_helper(suffix, bindir)

    for suffix in suffixes:
        verify(bindir / f"codex-app-server-{suffix}", HELPERS[suffix][1])
    for name, digest in NOTICES.items():
        verify(licenses / name, digest)
    if platform == "windows-gnu":
        verify(bindir / "WebView2Loader.dll", LOADER)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=TARGETS)
    parser.add_argument("bindir", type=Path)
    parser.add_argument("resources", type=Path)
    parser.add_argument("--verify-only", action="store_true")
    stage(**vars(parser.parse_args()))
