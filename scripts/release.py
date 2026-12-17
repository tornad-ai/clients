"""Validate a Tornad release before it can reach the public download page."""

import hashlib
import json
from pathlib import Path
import re
import sys
import tomllib

STUDIO = {
    "linux-x86_64.deb", "linux-aarch64.deb",
    "macos-x86_64.dmg", "macos-aarch64.dmg", "windows-x86_64.exe",
}
CLI = {
    "x86_64-unknown-linux-musl.tar.xz", "aarch64-unknown-linux-musl.tar.xz",
    "x86_64-apple-darwin.tar.xz", "aarch64-apple-darwin.tar.xz",
    "x86_64-pc-windows-msvc.zip",
}
ARCHIVES = {"tornad-cli-" + target for target in CLI}
EXPECTED = ARCHIVES | {name + ".sha256" for name in ARCHIVES} | {
    "tornad-studio-" + target for target in STUDIO
} | {"tornad-cli-installer.sh", "tornad-cli-installer.ps1"}


def check_version(tag, rust, studio, package):
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Expected vMAJOR.MINOR.PATCH")
    if not rust == studio == package == tag[1:]:
        raise ValueError("Tag, Cargo, Tauri and Studio package versions must match")


def release_version(tag):
    rust = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
    studio = Path("apps/studio")
    config = json.loads((studio / "src-tauri/tauri.conf.json").read_text())
    package = json.loads((studio / "package.json").read_text())
    check_version(tag or "v" + rust, rust, config["version"], package["version"])


def verify_bundle(directory):
    files = {path.name for path in directory.iterdir()}
    if files != EXPECTED:
        raise ValueError(f"Unexpected or missing release files: {sorted(files ^ EXPECTED)}")
    checksums = []
    for name in sorted(files):
        path = directory / name
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Invalid asset: {name}")
        with path.open("rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        if name in ARCHIVES:
            sidecar = (directory / (name + ".sha256")).read_text().split()
            if not sidecar or digest != sidecar[0]:
                raise ValueError(f"Archive checksum mismatch: {name}")
        checksums.append(f"{digest}  {name}\n")
    return "".join(checksums)


if __name__ == "__main__":
    if sys.argv[1] == "--version":
        release_version(sys.argv[2])
    else:
        folder = Path(sys.argv[1])
        (folder / "SHA256SUMS").write_text(verify_bundle(folder))
