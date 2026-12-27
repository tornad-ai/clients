<img src="docs/tornad.svg" alt="" width="56" height="56">

# Tornad

[Download Studio or CLI](https://github.com/tornad-ai/clients/releases) · [Get a model](#start-here) · [Keep sharing](#keep-sharing) · [Publish a catalog](#publish-a-team-catalog) · [Join a team](#join-a-team) · [Status](docs/implementation-status.md)

Search AI model catalogs, download verified files peer-to-peer over iroh, and seed
them to other users. Catalog sources are independently signed and replaceable;
a model's immutable identity is the BLAKE3 hash of its canonical manifest.

The CLI and [desktop Studio](apps/studio/README.md) share the same Rust client.
Protocol v1 is experimental pending [two-machine validation](docs/network-testing.md).

## Start here

[Install a native package](docs/releases.md) or build the CLI with Git and Rust.

```sh
cargo install --locked --git https://github.com/tornad-ai/clients tornad-cli
tornad --version
tornad sync
tornad search qwen
```

Choose a result, then run `tornad get namespace/model`. A named get in a fresh
home syncs first. Subsequent searches use local catalogs until you run
`tornad sync` again. You can disable the default source with
`tornad source disable tornad`. An account is only needed to push to a site.

## Keep sharing

**Studio** shares in the background by default. Close the window to keep
sharing. Pause or resume from the menu bar or system tray. Studio remembers a
pause across restarts. Start at login is optional in the packaged app.

**CLI** downloads seed automatically once verified, including models picked
from interactive search. The worker runs in the background. Sharing uses upload
bandwidth and direct peers may see your network address.
[Browser seeding over WebRTC](docs/network-testing.md#browser-downloads-experimental)
is enabled by default for public CLI and Studio seeders. It uses Cloudflare STUN
for address discovery and a temporary mDNS name on private IPv4 networks.
Set `TORNAD_WEBRTC=0` before
starting the seeder to keep native sharing only. Local-only mode never uses STUN.

| What you want | Command |
| --- | --- |
| Download and keep sharing | `tornad get namespace/model` |
| Get only some files, or add them later | `tornad get namespace/model --include "*Q4*"` |
| Exclude this version from sharing | `tornad get namespace/model --no-seed` |
| Re-enable this version and resume | `tornad get namespace/model --seed` |
| Check the worker | `tornad seed --status` |
| Pause automatic sharing for this CLI home | `tornad seed --stop` |
| Resume automatic sharing | `tornad seed --background` |
| Upload at most 2.5 MB/s, all peers together | `tornad upload-limit 2.5` |
| Lift the limit | `tornad upload-limit off` |

The upload limit counts model data, so allow a few percent more on the wire. A running
CLI worker restarts sharing to apply it, and first reads the shared files again, about a
second per gigabyte. Meanwhile, downloads continue from another provider. Without one
they wait two minutes, then stop, and resume when run again. For Studio, quit it from
its tray menu, set the limit on the same home, then open it again.

`--include` takes a path or a pattern in quotes, and you can repeat it. `*` is any text and
`?` one character; case does not count. `tornad info namespace/model` lists the files. What
is installed stays, so `--include "*"` gets the rest. Without the option, a model that is
partly installed stays as it is. It shares its files with peers that connect to it directly.
Catalogs list and count only complete models.

An exclusion persists for the same content ID across re-downloads and exports.
Choose versions in Studio’s Library or inspect the choices with `tornad list`.
Old installations remain off until selected or downloaded again. A blob used by
several models remains available while any one of them is shared. Incomplete
downloads are excluded. Use a separate home for private data.

### A terminal session on a GPU pod

Choose a dedicated directory on a filesystem that supports hard links and
file locks. Use the same `TORNAD_HOME` in every shell. Replace the model name
below with a result from your catalog.

```sh
export TORNAD_HOME=/workspace/tornad
tornad get namespace/model
tornad seed --status
```

The download completes first. The terminal returns once the detached worker
has opened the home. Status moves from preparation to sharing after verification.
Use `tornad get namespace/model --discoverable` on the first download if you
also want supported indexers to give your endpoint ID to other downloaders.
Without a public listing you can still give a peer the endpoint ID from
`seed --status` for `get --from`.

- Subsequent downloads use the same worker. It
  pauses while the CLI needs the store and resumes after the command exits.
  `list` and `seed --status` leave active transfers alone.
- `tornad seed --stop` keeps the CLI paused across downloads and restarts.
  Resume with `tornad seed --background`, adding `--discoverable` if desired.
  Stop before changing network mode or opening Studio on this home.
- No login hook, system service or extra control port is installed. The worker
  needs a running pod. It cannot survive container shutdown. Reuse a persistent
  home and run `seed --background` in the next session to start again.
  For a container dedicated to seeding, run `tornad seed` in the foreground
  so a supervisor can manage its lifetime and send SIGTERM directly.
- A failed download never starts a new worker. If the worker exits, check
  `tornad seed --status` and run `tornad seed` in the foreground for diagnostics.

For [browser transfer diagnostics](docs/network-testing.md#browser-upload-statistics),
run `tornad seed --verbose` with your usual options. For a detached worker,
start it with `tornad seed --background --verbose` and check
`tornad seed --status --verbose`. Keep the same home and listing preference.

## Publish a team catalog

Open **Sources → Publish a source** in [Studio](apps/studio/README.md), or put each model
under `./models/` and run the following command. Replace `studio` with your own name.
If you plan to submit to Tornad, choose a name you control there. A source alias is
lowercase and becomes part of the model name. Declare a license in each README.

```sh
tornad --home ./publisher source publish studio --directory ./models --serve
```

The first run creates `./publisher/config/publishers/studio.key`. Back it up offline.
Reusing this home signs updates with the same key. Publishing replaces the full
catalog. Keep the publisher online. Friends can check the public key independently,
then paste the link in Studio or run `tornad source join 'INVITATION_URL'`.
Invite links can include a signed preview of up to six model names, versions and sizes.
A direct `tornad://` link also works without the site. See [invitations](docs/push.md#invitations).

### Optional listing on Tornad

With the serving process stopped, sign in from the same home and submit one release.
This requires a site that supports signed submissions. The direct link is public
immediately. The Pending Team decides on official discovery.

```sh
tornad --home ./publisher login --site https://beta.tornad.ai
tornad --home ./publisher source submit studio studio/tiny
tornad --home ./publisher seed
```

### Using an external signing key

Put each model in a separate directory such as `./models/tiny/`. Include a
README with a YAML `license` field, or pass `--license` for directories without
one. Check that you can redistribute every included file. Use a dedicated home
on the same volume and keep the signing key outside the tree.

```sh
tornad source keygen --out ./studio.key
tornad --home ./publisher source publish studio --directory ./models --key-file ./studio.key --serve
```

The catalog lists `studio/tiny` under the publisher's key. This works without
a site, an account or a Hugging Face checkout. The command prints a reader command
and serves the signed catalog and eligible models until Ctrl-C. Back up the key offline.
Replace files atomically, never edit hard-linked weights in place. To update,
stop the command and rerun it with the same home and key. Each snapshot contains
one version per current directory. Removing a directory from a snapshot does
not erase previously shared files or other people's copies.

## Join a team

Check the full public key with the team over a second trusted channel. Replace
`PUBLIC_KEY` with that value. An alias alone proves nothing about the publisher.

```sh
tornad source add studio PUBLIC_KEY --sync
tornad --source studio search tiny
tornad --source studio get studio/tiny
```

The alias is local. Explicit `--source` selects that signer even when another
catalog lists the same name. To stop using it run `tornad source disable studio`.
An unreachable catalog can be retried with `tornad --source studio sync`.

## Build

Rust 1.91 minimum; development and CI use the pinned toolchain in rust-toolchain.toml.

```sh
cargo build --locked --release -p tornad-cli
./target/release/tornad --help
```

## Use

```sh
tornad source add community <ed25519-public-key-in-hex>
tornad sync
tornad search qwen
tornad info Qwen/Qwen-Image-2.1
tornad get Qwen/Qwen-Image-2.1@a1b2c3d -o ./my-model
tornad get tornad:<64-hex-manifest-hash> --from <iroh-endpoint-id>
tornad qwen
tornad list
tornad seed --status
tornad remove tornad:<64-hex-manifest-hash>
tornad login --site https://beta.tornad.ai
tornad push ./my-model
```

Use `--source community` to override source priority and `--json` for scripting.
Names are case-insensitive `namespace/model`; versions are publisher labels.
Short hashes require at least 12 hex characters and an unambiguous local match.
Downloads resume from verified cached ranges when retried. Search works offline.
`push` publishes a directory to the site you signed in to and shares it until Ctrl-C;
the files stay on your machine. See [push](docs/push.md).

## Publish a Hugging Face mirror

Anyone can sign a catalog of the models they mirror and announce it on the DHT:

```sh
tornad source keygen --out ~/tornad-source.key
tornad mirror ~/hf --report mirror.jsonl
tornad source publish mine --key-file ~/tornad-source.key --report mirror.jsonl
tornad seed --report mirror.jsonl
```

`publish` adds the source to this home as `mine`, and `seed` serves its catalog and
re-announces it every 30 minutes. Share the public key printed by `keygen`; others
run `tornad source add mine <key>` and `tornad sync`. Back up the key file offline:
losing it means a new key that every reader must add again. Publish from the home
that seeds, with seed stopped (one process per home). Publish again after each mirror
run.

A new home trusts one source, `tornad`: the catalog tornad.ai indexes and signs with
key `3e42d498a520e0ab649e6735a54ab0f6dac09309bb40a3d050b3bd35feb9f74e`. It lists models
and the nodes that hold them; tornad.ai does not host the weights. Nothing else depends
on the site: anyone can run their own source, share its key, and others add it
with `tornad source add`. `tornad source disable tornad` turns the default off. Homes
created before this release add it once with `tornad source add tornad <key>`.

Platform config/data locations come from `directories`. `--home PATH` isolates a
node (also `TORNAD_HOME`), including its key and blob store. One process owns
the store at a time. The CLI background seeder yields to foreground work,
including downloads, sync and source management.
Quit Studio or stop foreground seeding before using another client on that home.
Default downloads are managed beneath the data directory. Custom `-o` directories
are user-owned and never removed by `tornad remove`. Remove deletes managed exports,
registry entries and the stored files that no other installation uses and this home
does not publish, so the disk gets the space back. A release kept private does not
count as published. Remove also clears what a stopped download left. `get` refuses a
model that would leave less than 1 GB free.
`seed [ids...]` narrows the installations to verify and serve. Locally published
releases and enabled catalog snapshots can also be served.
The CLI never executes downloaded models.

When using a mirrored catalog, a download without explicit peers can ask the
catalog's first HTTPS indexer for additional peers. This discloses the version
ID to the indexer. Use `--from` for direct transfers. Run `tornad seed --discoverable`
to opt in to public listing of your endpoint ID for reported versions. Regular
`seed` still reports counts to supported indexers. Both modes enforce the same sharing choices.

## Local demonstration without a public service

Generate source material (the test signing key is intentionally public):

```sh
cargo run -p xtask -- fixture /tmp/tornad-demo
cargo run -p xtask -- serve /tmp/tornad-demo
```

Keep that server running. In another terminal:

```sh
cargo run -p tornad-cli -- --home /tmp/tornad-receiver source add demo "$(cat /tmp/tornad-demo/source-key.txt)"
cargo run -p tornad-cli -- --home /tmp/tornad-receiver --source demo sync --packet /tmp/tornad-demo/source.packet --catalog /tmp/tornad-demo/catalog.sqlite
cargo run -p tornad-cli -- --home /tmp/tornad-receiver search tiny
cargo run -p tornad-cli -- --home /tmp/tornad-receiver --local-only get Demo/Tiny --from "$(cat /tmp/tornad-demo/address.json)"
```

Use `xtask serve /tmp/tornad-demo --public` to enable public endpoint discovery.
`--local-only` disables public endpoint discovery and relays; online `sync` still
uses the mainline DHT. Use offline packet import to avoid public networking entirely.

## Architecture and validation

`CLI → client → {catalog, net} → core`. Core contains pure parsing, hashing,
signature validation, ranking, source precedence and version resolution. Libraries
emit typed progress and never print. Transport uses iroh 1.7.0 / iroh-blobs 0.103.1;
source discovery uses pkarr 8.1.0. SQLite includes bundled FTS5.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo +1.91.0 check --locked --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --locked --workspace --no-deps
cargo deny check
```

Tests generate signed fixtures in temporary directories and use two localhost
nodes for real transfers. See [protocol](docs/protocol.md), [JSON output](docs/cli-json.md),
[architecture](docs/architecture.md), [contributing](CONTRIBUTING.md), and [security](SECURITY.md).

CI checks formatting, Clippy, unit/integration tests, MSRV, rustdoc, dependencies,
and workflows. Native CLI and Studio checks run on Linux, macOS and Windows.
Tagged releases package five native builds of each client with SHA-256 checksums
and GitHub build attestations. See the [release procedure](docs/releases.md).

Licensed under **MIT OR Apache-2.0**. See LICENSE-MIT and LICENSE-APACHE.

Managed downloads use `data/models/<namespace>/<model>/<version>/`, with portable
escaping and a content-id suffix when labels collide. `tornad list` prints the
exact path. Up to four files transfer concurrently. Cache and installed weights
share hard links on the same volume; treat weights as immutable and copy them
before editing. See [storage and events](docs/architecture.md) and the
[1 GiB disk comparison](docs/disk-usage-review.md).

## Design system

See the [Coast brand kit](packages/ui/src/brand/README.md) for shared assets, visual rules and component behavior.
