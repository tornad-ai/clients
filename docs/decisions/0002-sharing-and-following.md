# ADR 0002: share per model, follow models, limit uploads

Status: **Sharing and `upload_limit` implemented. Following and `share_hours` proposed.**
Date: 2026-11-05

## Problem

The studio is a model synchroniser that stays open in the tray and shares what it
holds. Three things are missing for that, in the CLI as much as in the studio:

1. **Sharing was all or nothing.** The original seeder served the whole blob
   store, including partial downloads and removed models.
2. **Nothing keeps a model current.** A new version needs a manual `sync` and `get`.
3. **Nothing bounds the upload.** On the NAS we stopped the service by hand for the
   night. Users on home connections need a rate limit and quiet hours.

## What iroh-blobs 0.103 allows

Checked in `iroh-blobs-0.103.1/src/provider/events.rs` and `examples/limit.rs`:

- The provider intercepts single-blob reads and observations. It rejects
  batch reads and hash sequences, so a shared root cannot grant access to children.
- `ThrottleMode::Intercept` calls the handler before each chunk (usually 16 KiB) of
  a transfer, so the handler can delay it.
- `push` stays `Disabled`, as today.

So a request filter works without touching the store. The alternative, untagging
unshared models so the store garbage-collects them, would delete bytes the user
still wants and lose deduplication between models. Rejected.

## Decision

**Sharing.** The node serves a hash only if it is in the *shared set*:

- the manifest and files of every installed model whose `shared` flag is on;
- complete local publications and entries of a `seed --report` mirror report;
- the catalog snapshot of every enabled source.

Everything else is refused with `Permission`: partial downloads, removed models,
models switched off. A blob used by two models is served while either is shared;
that is the price of deduplication and it is stated in the UI. The shared set is
rebuilt when an installation changes, not per request.

`shared` is saved with each installation and defaults to true for new downloads.
Older records remain off until selected or downloaded again. A CLI download
starts the worker after successful installation. Use `get --no-seed` or
`get --seed` to override the choice for a content ID, or use the Library switch
in Studio. An explicit `seed --stop` pauses subsequent CLI downloads until
`seed --background` or an explicit request to share.

**Following.** `tornad follow <name>` records `namespace/model` (and the source
that owns the name). `seed` already wakes every 30 minutes to re-announce
source pointers, and the studio will run the same loop. At that point it also syncs, and for each followed name
whose latest version is not installed, download it and share it. When the new
version is verified, the previous one is removed unless `keep_versions` is above 1
(default 1, because models are large). `tornad unfollow <name>` stops updates and
keeps what is installed. Following is how the studio "synchronises".

**Upload limits.** Two settings in the config file, used by `seed` and the studio:

- `upload_limit`: bytes per second for all transfers together, enforced in the
  throttle handler with one token bucket. Unset means unlimited. Set it with
  `tornad upload-limit`. It is stored in `config/upload-limit.json`, because older
  clients reject unknown fields in `sources.json`.
- `share_hours`: a local time window such as `08:00-23:00`. Outside it, new
  requests are refused with `RateLimited` and running transfers pause at the
  next chunk. Following still downloads.

This replaces stopping the NAS service by hand.

## Consequences

- `seed` stops exposing removed models and partial downloads. This closes the v1
  limitation and changes no wire format.
- One more channel per node: the handler task holding the shared set and the token
  bucket. Tested with two in-process nodes: a refused hash fails, a shared one
  transfers, the limit holds within 10 % on a 20 MiB transfer.
- The CLI daemon (`seed`) and the studio behave the same, so the NAS runs the same
  logic as a desktop.

## Order

1. Shared set and request filter, per-version controls and `shared` in `list --json`.
2. `follow`/`unfollow` and the update loop in `seed`.
3. `upload_limit` and `share_hours`.

Treat each step as a separate milestone.
