# Preview status

The Rust CLI and desktop Studio use the same client. The CLI currently has the
most complete publishing tools. The protocol is experimental.

## What you can try

- Start with the default catalog, disable it or add an independent signed source.
  Team publication takes a directory of models or a Hugging Face mirror report.
- Search a local SQLite snapshot, select a source explicitly and install files
  verified against a canonical manifest. Reuse partially downloaded data on retry.
- Seed a dedicated cache with [CLI background sharing](../README.md#keep-sharing) or Studio’s tray. On catalogs with an HTTPS indexer, recent verified peers
  can opt in to sharing their endpoint ids. A team can serve a catalog from its
  own peer without an indexer.
- Publish metadata to a compatible website using its browser approval flow.
  Site accounts, moderation and discussions are separate from source signatures.

## Limits to plan for

A source key identifies a signer. Verify it independently before the first sync.
Availability depends on someone serving the data. A hash by itself does not
locate peers globally. Use a known catalog or a provider supplied via `--from`.
The first HTTPS indexer can see a requested content id. A peer can see your
network address. New downloads share by default. Exclude a version with
`get --no-seed` or in Studio’s Library. Identical files used by another shared
model remain available. Use a
separate home for publishing. Only one process can own a given store at a time.

## Evidence and remaining work

Automated tests cover signed snapshots, rollback checks, local iroh transfers,
team publishing and download without the official source, interrupted downloads,
cache validation and CLI output. These local tests do not establish throughput
across networks. See [network validation](network-testing.md) for what to measure
before a public release. Test each packaged installer on a clean host as well.

See [storage](architecture.md), the [disk comparison](disk-usage-review.md),
the [protocol](protocol.md) and [security reporting](../SECURITY.md).
