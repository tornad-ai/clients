# tornad studio

Desktop model synchroniser: browse your catalogs, install models, and keep sharing
them from the tray after the window closes. Tauri 2 (`src-tauri`, crate
`tornad-studio`) with a Svelte 5 window built from `@tornad/ui`.

```sh
pnpm install
pnpm --filter @tornad/studio tauri dev     # run with hot reload
pnpm --filter @tornad/studio tauri build   # bundles in target/release/bundle
```

Linux needs `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev`.

- The studio uses the same home as the CLI and holds its lock while it runs. The CLI
  then says the home is in use by tornad studio; quit the studio from the tray, or
  pass `--home`.
- One task owns the client (`src-tauri/src/daemon.rs`). It shares the store in the
  background and answers the window. Searches and lists are answered while it shares
  or downloads; a download or a sync pauses sharing while it runs.
- Closing the window keeps the app in the menu bar or system tray. Pause and
  resume sharing there or in the sidebar. Both controls use the same Rust task.
  Studio remembers the switch in each home, including across login. A new home
  starts with sharing on. Invalid preferences leave it paused. Quit stops Studio.
- Start at login is opt-in in the tray of the packaged app. It launches hidden.
  Test builds, local-only runs and custom homes disable this option because
  the login item cannot preserve their environment.
- New downloads are shared automatically once verified. Use the share button
  in **Library** to exclude a version or enable an older installation. This
  choice also applies to the CLI in the same home. Identical files remain
  available while at least one model using them is shared.
- The tray switch pauses Studio as a whole. Stop the CLI worker with
  `tornad seed --stop` before opening Studio on the same home. The two apps
  remember their global pause independently.

Build the tray mark from Studio’s logo with
`rsvg-convert -w 36 -h 36 src/tornad.svg -o src-tauri/icons/tray.png` in this directory.
The app icons come from the site favicon:
`rsvg-convert -w 1024 -h 1024 favicon.svg -o icon.png && pnpm tauri icon icon.png -o src-tauri/icons`,
then keep only the desktop sizes listed in `tauri.conf.json`.


## Opening a release

**Open in Studio** on a model page or forum release opens `tornad://model/<id>`.
The ID is exactly 64 lowercase hexadecimal characters. The link carries no
publisher, provider, file path or other options. Only a source with the built-in
public key can resolve it, even if you renamed that source. Studio checks the
local signed catalog first. A miss can refresh that source once per 30 seconds
unless you disabled it or started in local-only mode.

Review the files, total size and sharing status, then select **Download**.
An existing installation opens its details. **Discussion** returns to the
version on the site. New approvals can take a few minutes to appear. A link
never trusts a source or starts a model transfer on its own.

## Exploring the app

- **Discover** combines enabled sources by priority. Select an individual catalog
  in the sidebar to see its own releases, including names shadowed in Discover.
  Type words, a license, format, or a full `tornad:<id>` to filter locally.
  Click a column heading to sort. Seeder counts require a reporting source.
- A model page lists its files with a box each. Everything is selected at first.
  Clear the ones you do not need, or come back later to add them. The selected
  files are what **Transfers** resumes. Installed files stay until you remove the
  model. Catalogs list and count only complete models as shared.
- **Get** installs the exact content ID, with all its files from the list. **Transfers** lists unfinished
  downloads and supports stopping, resuming and discarding partial files.
  A shortcut in the sidebar tracks the current download across views. The
  progress bars use transferred bytes and respect reduced motion.
  **Library** opens the installed folder and asks before removing a model.
- **Settings** controls the theme, row spacing and the saved sharing preference.
  Use **Cmd/Ctrl+F** to filter models, **Cmd/Ctrl+K** for global quick find
  and commands, and **Esc** to return from a model.
- **Publish** opens the folder workflow. Existing sources are managed from
  **Sources → View & share**.

To test with a separate store and public iroh discovery disabled, run this
from the repository root. Vite reloads the frontend and Tauri watches Rust.

```sh
TORNAD_HOME="$PWD/target/studio-local" pnpm --filter @tornad/studio tauri dev -- -- --local-only
```

Open the desktop window. The Vite URL alone has no native command bridge.
This mode still allows explicit site actions such as connecting to an account.

## Sharing a repository

In **Sources**, choose **Publish a source**. Select the parent directory containing
one subdirectory per model. The default license fills in missing README licenses.
The confirmation replaces the entire source. Check the directory for private files.
Back up the key in the Tornad config directory under `publishers/<name>.key`.
Only sources with their matching managed key offer publishing controls.

**View & share** shows the signed catalog, the public key and invitations.
A pasted link or a native link opens a review screen. Compare the entire key on
a second channel, then select **Trust and sync**. Keep sharing enabled while
people fetch the catalog. An HTTPS preview reflects the moment the link was made.

To submit a release to the official site, connect beta.tornad.ai from the source
panel, verify the code in the browser, then confirm **Submit to Tornad** for one
version. Connecting updates the CLI credential in the same home. The catalog
remains independent. The official site only lists approved releases.

For isolated development, launch with `TORNAD_HOME` pointing to a fresh directory
and pass `--local-only` to disable public iroh discovery and relays.
