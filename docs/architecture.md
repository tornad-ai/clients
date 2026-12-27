# Architecture

Dependencies flow from CLI to client, from client to catalog and net, and from
those crates to core. The client may use core directly. No lower layer imports a
frontend. Core has no filesystem access, sockets, async runtime, or terminal API.

- tornad-core: identifiers, canonical manifests, signatures, source rules.
- tornad-catalog: SQLite snapshots, search and durable catalog replacement.
- tornad-net: iroh endpoint and blob store, pkarr source discovery.
- tornad-client: use cases, configuration, installation registry, typed events.
- tornad-cli: arguments, interactive choices, progress and JSON rendering.

Tornad Studio is the Tauri client for the shared Rust use cases. Cancellation belongs to the
caller; transport and storage objects provide explicit graceful shutdown.

## Background seeding

Both Studio and the CLI call the same cancellable client service. Closing the
Studio window leaves its Rust task running. A verified CLI download starts
or reuses the background seeder by default. It detaches from the
terminal, uses the same home and network mode and holds the normal client lock
while serving. Studio and the CLI worker are alternative owners of a store.

The CLI coordinates via OS file locks in `data/seeder`. The control lock
serializes starts and stops. A worker lock establishes liveness even when a
stale status file survives a crash. Status is atomically replaced, and its PID
never authorizes a signal. A foreground operation holds the request lock,
waits for the worker to flush iroh and release the turn lock, then takes
that lock before opening the client. A crash releases the locks. The worker
watches the stop lock both while sharing and while waiting for a turn.
Inspection of the atomic installation registry bypasses this handoff.

The registry stores the sharing choice in the same atomic write as each
installation. Every export of an ID uses the same choice. A missing flag
means a legacy download. It stays out of automatic seeding until selected or
downloaded again. The CLI pause marker in `data/seeder/paused` survives worker
shutdown. Explicit resume clears it after startup. Studio keeps its own
application pause in the home configuration.

The client opens iroh nodes with an empty incoming allowlist. Seeding verifies
selected installations, adds complete publications signed by this home,
explicit mirror reports and enabled catalog snapshots, then activates the
allowed hashes once. Remote catalog entries alone grant no access to blobs.
The provider rejects batch requests and hash sequences, checks individual
reads and observations and limits seeder proofs to authorized hashes. The
registry and catalogs are never queried in the request handler.

## Installation storage

Managed paths are `data/models/<namespace>/<model>/<version>/`. Namespace and
model use the case-folded lookup spelling. Version labels retain case; unsafe
bytes use percent encoding, device names/trailing dots are escaped, and long
encoded labels get a BLAKE3 suffix. A conflicting path (including a case-only
version difference) receives `--<full-content-id>`. The registry retains the id,
manifest and exact path. Existing hash-only installations remain removable.

An installation can hold a part of the files. Their paths are in `data/installed-files.json`,
apart from the registry, because clients up to 0.3.0 refuse a registry with an unknown field.
They ignore this file: they list such a model like any other, do not share it, and call it
damaged. If one of them installs the whole version there again, `get --include "*"` finds the
files and counts the model as complete. The file is written before the registry,
so nobody reads a new partial model as a complete one, and an entry without installation counts
for nothing. A later choice adds files: they are verified in a hidden folder inside, then moved to their
place. A link inside the folder is refused, but the folder itself can be one.
A file that is already in their place is kept if it has the right bytes, and otherwise stops
the download. `get` without a choice keeps the files of an installation, because it is also
how the CLI changes the sharing choice.

A partial model shares its manifest and the files it has, but it is not in the seeder
reports. Indexers count a version, prove its largest file only, and send readers to that
seeder for any file. Listing partial seeders needs a change of the report and of the site.

An export leaves its anchor before the model is installed. Until then an empty file in
`data/node/unclaimed/` marks it, so that `remove` and `discard` can free what an unfinished
download left, and still keep the files that a publication shares.

The filesystem store exports with iroh-blobs `ExportMode::TryReference` into a
stable `data/node/exports/<blob-hash>` anchor, then hard-links that inode into the
staging tree. Thus atomic directory rename, removal and restart do not invalidate
iroh's external reference, and the store and installation do not contain two
payload copies. Hard links require a filesystem supporting them (APFS, ext4, NTFS);
in-place edits affect the cache too, so model weights must be treated as immutable.
iroh-blobs has its own copy of files up to 16 KiB in its database. Their exports are
copies too, because people do edit a configuration in place.

An output on another volume is a plain copy that the store does not know: it would
read from there even once the drive is gone, and exFAT has no hard links. This case
necessarily retains one copy per volume. Versions up to 0.2.0 put a second anchor
there, in `<output-parent>/.tornad-blobs/`, which their blobs can still use.

`remove` deletes the blobs and `exports/` anchors that no remaining installation uses
and that this home does not publish. A release kept private does not count as
published. iroh-blobs deletes only through garbage collection, so one run protects
every other blob. No manual fallback silently doubles same-volume storage, and a copy
from another volume leaves 1 GB free, like a download.

The same kind of run forgets a linked file that changed in place: `seed` does this for
the installations it shares before it opens the store, and `get` before it uses a stored
file again. An intact installation or a new download then replaces the file. A crash can
leave the old anchor, and the system can refuse to delete it, so retaining a file
checks an anchor that leads elsewhere. A publication can be too large to read at each
start: `seed` reads only the files with a later date than the publication, and leaves
out a release with a changed one until it is published again. A program that keeps the
old date hides its change. Peers still refuse the bytes.

Providers are tried in catalog order, then live hints. One that fails, or stays silent for
30 seconds, before it brings a new verified byte goes behind the others for five minutes.
One that was sending keeps its place. None is ever excluded, so a lone provider is still
retried.

Four blobs download concurrently. Each progress event names its file; events
for that file follow `started`, monotonic `progress` or `cached`, then `finished`.
`finished` means transport verification completed; the installation is published
only after all exports pass size checks. Fresh verified exports are not rehashed.
Reusing an existing user-visible installation still hashes it: this catches
same-size in-place edits since the preceding command. Seeding also validates
user-visible files before serving them, and the anchors that the store reads.
On the home's volume both are one file, which is read once. A model on another
volume has its own copy in the store, so the first start reads twice as much.

Studio restarts sharing after every change, so an open client reads a file again
only if it has changed since it last matched. It knows the file by its volume,
its number there and the date of its last change. Some edits show later, at the
latest at the next launch. One is by a program that puts the old date back, on
Windows and on a FAT or exFAT drive. Another is by a program that keeps the file
open or writes through a memory map: the date can move only once it closes the
file, and on some drives not at all. Until then peers reject the bytes, because
they check every block.

Third-party logs default to `error`, tornad diagnostics to `warn`; `-v` enables
third-party `info`/`warn` diagnostics and `-vv` enables `debug`.
