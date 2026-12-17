# ADR 0001: discover providers from a content id

Status: **Accepted on 2026-10-28.** Index operators: n0's index by default plus
one run by tornad.ai, and the list stays user-configurable.
Date: 2026-10-27

## Problem and acceptance criterion

Today `tornad:<64 lowercase hex>` identifies canonical manifest bytes, but a new
client still needs a catalog provider or `--from`. Endpoint address lookup
answers “where is this public key?”, not “who has this manifest?”. Signed pkarr
source pointers solve a different problem and remain unchanged.

A fresh client should accept only the full id, find an unrelated online seeder,
verify the manifest and every referenced file, and install the model with all
tornad.ai services unavailable. This requires someone to retain and announce the
bytes; an id cannot resurrect data after the last copy disappears. Discovery is
best effort and separate from content integrity, publisher trust and licensing.

## Options

### A. Mainline announcements keyed by content hash

BEP 5 supports multiple peers under a 20-byte infohash using `announce_peer` and
`get_peers`. It returns socket addresses, not iroh endpoint keys. Its token binds
an announcement to the querying IP, without checking content possession.
A single BEP 44 mutable record is not a multi-writer provider set: assigning an
owner key would reintroduce an authority for each model. See [BEP 5](https://www.bittorrent.org/beps/bep_0005.html).

For compatibility with n0's current convention, map the **raw 32-byte BLAKE3
hash** to `SHA1(raw_hash)`. This is a rendezvous key only; the original 256-bit
BLAKE3 value remains the integrity root. Do not treat a returned socket as an
iroh address: NAT reachability and the missing EndpointId still need solving.
An extra signed address-to-key lookup or a reachable custom handshake is needed;
the latter excludes many NATed seeders. The [n0 design article](https://www.iroh.computer/blog/iroh-global-content-discovery)
explains this mismatch and the address-index approach.

A custom implementation gives protocol control but makes tornad responsible for
NAT mapping, replay protection and bootstrap infrastructure. It can work without
tornad.ai, but “DHT only” is insufficient for general iroh peers.

### B. One iroh-gossip topic per content id, bootstrapped from the DHT

A domain-separated topic could be derived from the full manifest id. Peers would
exchange short-lived provider claims and reconnect when membership changes.
However, a topic id does not discover its first participant: the API takes
bootstrap endpoint keys. See the [iroh-gossip example](https://github.com/n0-computer/iroh-gossip#readme).

Consequently this still needs option A's socket-to-key bridge. It adds ongoing
connections, membership state and amplification opportunities for every watched
model. Signatures authenticate speakers, not their availability claims. It is
useful later for active swarms or partial-file inventories, but unnecessary to
find a few providers for an immutable download. With zero tornad.ai servers it
works only when bootstrap discovery and at least one swarm member remain live.

### C. Reuse n0's discovery or tracker packages

These names refer to two different designs:

- The published [`iroh-content-discovery` 0.3.0 manifest](https://docs.rs/crate/iroh-content-discovery/0.3.0/source/Cargo.toml.orig)
  describes a tracker protocol. A tracker offers a simple registry of providers,
  but needs configured, reachable operators. Multiple community trackers could
  run without tornad.ai; one built-in tracker creates an availability dependency.
  Its API/dependency compatibility with our iroh 1.4.1 must be checked before use.
- The current [n0 repository](https://github.com/n0-computer/iroh-content-discovery)
  contains the experimental Mainline-based `iroh-mainline-endpoint-discovery`
  and `udp-addr-index` family. This is a different integration target, not an
  assumed drop-in upgrade of the older tracker crate.

The [endpoint-discovery README](https://raw.githubusercontent.com/n0-computer/iroh-content-discovery/main/iroh-mainline-endpoint-discovery/README.md)
describes signed records binding EndpointId to the observed UDP socket. Readers
verify that binding and receive candidate endpoint keys. Announcements and index
records expire/refresh independently; the publisher shares the Mainline UDP
socket with the index client. The default index list is maintained by n0; callers
can select their own list, rendezvous or explicit servers. Without a usable index,
new socket-to-key resolutions fail even if Mainline itself is healthy.

This avoids inventing the bridge, but requires an explicit infrastructure policy,
a pinned compatible release, and outage tests. Zero tornad.ai servers is feasible
using community/n0 indexes, public DHT peers, and configured iroh relays. Zero
servers anywhere is not promised, especially behind restrictive NATs.

### D. Provider hints embedded in a share ticket

A versioned optional ticket could carry a bounded set of EndpointIds and relay
hints alongside the canonical content id. Hints improve cold starts and bypass
DHT outages when one listed peer remains reachable. They become stale, expose
provider relationships, and do not discover later seeders automatically. A forum
post containing only the hash would still fail, so this cannot be the primary
solution. Preserve `tornad:<hash>` unchanged; retain `--from` as the explicit
fallback. Any richer ticket requires a separate parser/versioning decision.

## What counts as possession?

Proposed tornad policy, independent of the lookup mechanism:

1. Treat every record as a claim. A valid endpoint signature or DHT token is not
   proof that the manifest or weights exist. Never elevate it to publisher trust.
2. Dial the claimed identity over authenticated iroh, then retrieve and verify the
   bounded canonical manifest against the full id. A size response alone is not
   possession evidence for the weights.
3. Prefer useful verified transfers over an elaborate new proof protocol. An
   optional availability probe requests unpredictable ranges of selected blobs,
   with Bao proofs checked against the hashes in the verified manifest. Choose
   fresh offsets per probe and keep the observation tied to this connection and
   a short lifetime. Rate-limit probes so a small manifest cannot induce a scan
   of thousands of files or an amplification attack.
4. Sampled ranges demonstrate recent ability to serve those ranges, not all
   bytes, exclusive local storage or future durability. A provider can proxy
   someone else's bytes; do not claim otherwise. Only the completed verified
   transfer establishes receipt of the entire model.

A complete seeder should announce the manifest only while it can serve the
manifest and all its files. Partial peers must advertise individual blob ids or
an explicitly partial inventory, never count as complete model replicas.
Clients may try the manifest provider for each file, then discover that blob's
providers independently. Content hashes do not assert a publisher's authority.

## Spam, Sybil attacks, privacy and failure handling

Proposed initial budgets: at most 32 retained candidates per lookup, four active
probes, four concurrent file transfers, a 30-second discovery deadline, and
bounded retry backoff. Exact defaults need WAN measurements before stabilization.
Deduplicate EndpointIds; diversify candidates by observed network when possible;
apply local short-lived penalties for timeouts and invalid proofs. Do not turn
unverified reports into a permanent global blacklist.

Reject oversized/malformed records and expired claims before dialing. Refresh
announcements with jitter, stop when content is removed, and expire local cache
entries. Limit per-peer/topic traffic if gossip is later introduced. Never allow
a discovered record to choose local file paths, execute code, or change sources.

Cheap identities remain cheap: signatures, rate limits, diversity and challenges
reduce resource waste but cannot eliminate Sybil/eclipse attacks. A malicious
DHT neighborhood or index can withhold every honest provider and cause failure;
it cannot make verified bytes match the wrong full BLAKE3 hash. Preserve explicit
providers and allow alternative index operators. Avoid misleading global seeder
counts or hard availability guarantees.

Public announcements expose interest in a hash and network metadata. Transport
encryption does not make public discovery anonymous. Query only requested models
and do not automatically announce every cached file. Seed mode is the user's
explicit publication action.

## Recommendation

Adopt **option C's Mainline + signed address-index adapter** as the first design
candidate, keeping optional explicit provider hints. Reuse the upstream mapping
instead of implementing a new DHT bridge. Defer per-model gossip and any tracker
requirement. Keep content ids and catalog signing independent of discovery.

The intended flow is: explicit/cached providers first, then streamed discovery
for the manifest, canonical verification, bounded file downloads with per-blob
lookup on misses. Seeder publication refreshes while serving and stops on
cancellation. Put network adaptation in tornad-net, resource policy in
client orchestration, and pure claim validation/encoding in core. The GUI should
consume the same events as the CLI.

Before implementation, review the upstream release and its dependency graph,
record the bootstrap/index/relay operator policy, and approve this ADR. Proposed
validation gates for that future work:

- Fresh, independent homes obtain a multi-file model from only its hash; no
  source catalog or tornad.ai host is reachable.
- Replace the default index with an independently operated one; exercise cold
  start, stale records, IP changes, restart and expiry.
- Test both peers behind different NATs, direct transport and relay fallback.
  DHT bootstrap, index lookup, endpoint lookup and relays are separate outages.
- Wrong signatures, wrong socket bindings, replayed records, false possession,
  malicious ranges, many Sybils and exhausted budgets fail within bounded time
  and memory without corrupting an installation.
- With all indexes unavailable, hash-only discovery reports its limitation;
  a supplied reachable `--from` still works. No offline model is claimed live.

No dependency, announcement loop, ticket parser or network protocol is added by
this document. The current CLI continues to require a known provider or `--from`.
