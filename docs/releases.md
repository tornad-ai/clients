# Install Tornad

[Download Studio or the CLI](https://github.com/tornad-ai/clients/releases) for
your operating system and CPU. All packages in a release come from the same
source revision. You can also build [Studio](../apps/studio/README.md)
or the [CLI](../README.md#start-here) yourself.

| Platform | Studio | CLI archive |
| --- | --- | --- |
| Apple silicon | macos-aarch64.dmg | aarch64-apple-darwin.tar.xz |
| Mac with Intel | macos-x86_64.dmg | x86_64-apple-darwin.tar.xz |
| Windows x64 | windows-x86_64.exe | x86_64-pc-windows-msvc.zip |
| Linux x64 | linux-x86_64.deb | x86_64-unknown-linux-musl.tar.xz |
| Linux ARM64 | linux-aarch64.deb | aarch64-unknown-linux-musl.tar.xz |

Look for the `tornad-studio-` or `tornad-cli-` prefix. Studio for Linux targets
Ubuntu 24.04 with WebKitGTK 4.1 and tray support. Use `sudo apt install ./FILE.deb`
to install it with dependencies. On macOS, drag the app to Applications. On
Windows, open the installer. This preview uses ad hoc signing on macOS and has
no Apple notarization or Windows publisher signature. Your OS may block it.
Build from source if you need to use a locally trusted binary.

For the CLI, extract the archive and place `tornad` or `tornad.exe` on your
PATH. The optional shell and PowerShell installers select the architecture
automatically. Review the script before running it. Run `tornad --version` and
`tornad sync` to check your install. See [sharing controls](../README.md#keep-sharing)
before your first download. New downloads share automatically after verification.

## Verify the download

Download `SHA256SUMS` from the same release. Compare your file with its row
using `shasum -a 256 FILE` on macOS, `sha256sum FILE` on Linux or
`Get-FileHash FILE -Algorithm SHA256` in PowerShell. Stop if they differ.
With GitHub CLI you can additionally verify which workflow produced the file.

```sh
gh attestation verify FILE --repo tornad-ai/clients --signer-workflow tornad-ai/clients/.github/workflows/release.yml
```

## Release procedure

1. Set matching versions in Cargo.toml, Cargo.lock, apps/studio/package.json
   and apps/studio/src-tauri/tauri.conf.json. Merge the reviewed PR into main.
2. Run **Release** manually for a rehearsal. Download the combined
   `release-bundle` artifact and test the installers on clean machines.
   A manual run cannot publish.
3. Tag the tested main commit with `vMAJOR.MINOR.PATCH`. Pushing the tag
   reruns CI and builds the packages without restoring CI caches. Every native
   CLI is extracted and started. Each Studio package is inspected. Missing,
   unexpected or invalid assets block publication.
4. The publish job attests the bundle contents and creates a GitHub Release.
   Verify a download and the public links before announcing. Never replace
   files under an existing version. Use a new patch version for corrections.
