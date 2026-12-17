#!/usr/bin/env bash
# Install only the pinned cargo-dist executable in an isolated CI directory.
set -euo pipefail
target=$1
case "$target" in
  x86_64-unknown-linux-musl) sha=0d9dc001b0e937e9cc18e0dc11784aa7a3fd566656b07828d5e1d10ce1c1c48c ;;
  aarch64-unknown-linux-musl) sha=16d4394af9b91366ca92cb4601a72dd0a209a49301ef535749e2141039e26ed6 ;;
  x86_64-apple-darwin) sha=6243464a8389e006b9256ee548bc795638f1a17113c1b6669c0e05ce89fd05c5 ;;
  aarch64-apple-darwin) sha=aa343b2ff78ec2981f17a65140250c5ad6062c74072163f68c5c2686d94763a7 ;;
  x86_64-pc-windows-msvc) sha=26e845cabff12a92911ce960af73a86c8f9b2b2d9072b01dfe5b662acf044fa3 ;;
  *) exit 1 ;;
esac
mkdir -p "$RUNNER_TEMP/cargo-dist"
cd "$RUNNER_TEMP/cargo-dist"
archive="cargo-dist-$target.tar.xz"
if [[ "$RUNNER_OS" == Windows ]]; then archive="cargo-dist-$target.zip"; fi
curl -fsSL --retry 3 "https://github.com/axodotdev/cargo-dist/releases/download/v0.32.0/$archive" -o "$archive"
if [[ "$RUNNER_OS" == macOS ]]; then
  printf '%s  %s\n' "$sha" "$archive" | shasum -a 256 -c -
else
  printf '%s  %s\n' "$sha" "$archive" | sha256sum -c -
fi
if [[ "$RUNNER_OS" == Windows ]]; then
  unzip -q "$archive" dist.exe
  cygpath -w "$PWD" >> "$GITHUB_PATH"
else
  tar -xJf "$archive" --strip-components=1 "cargo-dist-$target/dist"
  echo "$PWD" >> "$GITHUB_PATH"
fi
