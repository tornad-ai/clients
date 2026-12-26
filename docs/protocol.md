# tornad protocol v1 (experimental)

## Identity and names

A model is a canonical UTF-8 JSON manifest, hashed with BLAKE3. The content id is
`tornad:` followed by 64 lowercase hexadecimal characters. Hexadecimal prefixes of
12–63 characters resolve only against enabled local catalogs and installed models;
ambiguous prefixes fail. Complete ids require a known provider, a cached manifest,
or `--from`; there is no global hash-to-provider discovery in v1.

Names are `namespace/model`, with 1–128 ASCII characters per component from
`[A-Za-z0-9._-]`. Empty components, `.` and `..` are rejected. Names are matched
case-insensitively and retain publisher display case. Names belong to sources.
Sources sort by ascending numeric priority, then alias. The first source defining
a name owns all its versions; there is no fallback to a lower-priority source for
a missing version. `--source` explicitly selects a source. Content ids bypass name
shadowing. Disabled sources are excluded.

Versions are 1–128 byte labels, with no whitespace, controls, or `@`; they are not
interpreted as SemVer. Latest is the greatest `published` catalog order within the
winning source, with a hash tie-breaker. Publishers should assign increasing orders.

## Manifest

Required fields: `v` (1), `name`, `version`, `license`, `description`, and `files`.
Optional `upstream` contains `repo` and `revision`. Unknown fields are rejected.
Each file contains `path`, `size` and `hash` (64 lowercase hex). Providers, source
aliases, popularity counters and publication times do not enter the manifest.

Sort files by their bytewise path, then apply RFC 8785 canonical JSON. Store and
serve exactly those canonical bytes: the manifest content id must also be its iroh
blob hash. Metadata changes, including changing display case, change the identity.

Manifest size is limited to 16 MiB; file count is 1–100000. Sizes must be exact JSON
integers at most 2^53-1. Total size cannot overflow u64. File paths are currently
portable ASCII, relative forward-slash paths of at most 1024 bytes with components
at most 255 bytes. Absolute paths, dot components, controls, Windows device names,
trailing dots/spaces, separators and reserved characters are rejected. File paths
must be unique under ASCII case folding and cannot also be parent directories.
A downloaded model is never executed.

The unit tests pin the canonical bytes of a Qwen/Test fixture. The standard BLAKE3
vector is also asserted: `abc` hashes to
`6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85`.
`cargo run -p xtask -- fixture DIRECTORY` generates a complete signed SQLite fixture
and canonical manifest; no binary database or signing secret is checked in.

## Source pointer

A source consists of a locally chosen alias and a trusted Ed25519 public key
(encoded as lowercase hex). No trust-on-first-use or HTTPS key substitution occurs.
A new client trusts the official source `tornad`, key
`3e42d498a520e0ab649e6735a54ab0f6dac09309bb40a3d050b3bd35feb9f74e`, at priority 0.
Its secret is generated offline; the indexer holds a copy. Never use the developer
fixture key for the official source.

Pkarr 8.1 publishes a signed DNS packet with exactly one `_tornad` TXT record. Its
concatenated TXT strings contain canonical JSON:

```json
{"v":1,"seq":1,"catalog":"<64 hex>","providers":["<iroh endpoint key in hex>"]}
```

`stats` is an optional separate BLAKE3 hash. The client preserves its authenticated
reference but does not currently download or display popularity statistics.
`mirrors` is an optional list of up to four `https://` base URLs ending in `/`. A mirror
serves the snapshot at `<url><catalog hex>`; the client checks its BLAKE3 hash against the
signed `catalog`, so a mirror needs no trust. Clients try mirrors first, then providers.
An indexer can then publish with no iroh node, as tornad.ai does. The field is omitted when
empty, so earlier pointers keep their exact bytes.
Pointers are at most 800 JSON bytes with 1–8 providers or at least one mirror.

Sequence is at most 2^53-1 and **must equal the pkarr timestamp** (microsecond integer).
Publishers should use an increasing microsecond timestamp. This binds application rollback
checks to DHT ordering. `tornad source publish` uses the current time in microseconds, or
the last accepted sequence plus one when the clock is behind it, and saves the new pointer
before announcing it. The serialized DNS packet must also fit pkarr's 1000-byte payload
bound.

The cached wire packet is `<public key:32><signature:64><timestamp:8 big endian><DNS>`.
The client verifies the packet through pkarr before parsing the TXT record. It
rejects a lower sequence or different content at an equal sequence. Equal records
are idempotent. Source history is persisted by public key, surviving alias removal
and re-addition. Changing a source key is an explicit remove/add trust decision.
Key rotation has no implicit delegation in v1.

`SignedPointer` in tornad-core is a separate offline Ed25519 JSON envelope used by
publisher integrations. It is not the pkarr wire packet. Production source lookup
and CLI offline sync both require the pkarr packet format described above.

## Optional provider hints

The signed seeder payload can include `discoverable: true`. Absence means false.
Only nodes opting in may be listed by `GET /v1/seeders/<version-id>/providers`.
The response is `{"providers":["<endpoint-id>"]}` with up to eight recently
verified endpoints. Clients treat these keys as hints. They check the manifest and
files exactly as for catalog peers. No IP prefixes appear in the response.

A client resolving a mirrored catalog entry without explicit providers may
consult the first signed HTTPS mirror origin. This reveals the requested id to
that indexer. The lookup is skipped for direct, local-only, unrecognized hash
and peer-only source downloads. Failure or timeout falls back to existing peers.
This extension does not implement global provider discovery.

## Seeder reports

An indexer that serves mirrors counts seeders at `/v1/seeders` on the origin of its
first mirror. While `seed` runs, every 5 minutes, a node posts
`{"payload": "<JSON>", "signature": "<hex>"}`. The payload is
`{"v":1,"node":"<endpoint id>","versions":[ids],"ts":<ms>,"proofs":[...]}`, and the
signature is the node key's Ed25519 signature over the exact payload bytes, so nobody can
report for another node. `versions` lists only the versions of that indexer's catalog of
which the node serves every file. The answer carries up to 8 challenges
`{"id","version","hash","size","block"}`. The next report proves each one with
`{"challenge":"<id>","bytes":"<hex>"}`: block `block` (16 KiB) of file `hash`, encoded as
iroh exports it (the 8-byte little-endian size, then the BLAKE3 tree nodes and the leaf in
pre-order). The indexer checks it with the hash and size alone, so it needs no weights,
and a node cannot claim a file it does not hold. Indexers should count one seeder per
public address (an IPv4 address, an IPv6 /64) and only for versions proved recently.

## Catalog snapshots and activation

A snapshot is SQLite with `PRAGMA user_version=1` and tables `publishers`, `models`,
`versions`, `files`, plus FTS5 `search`. Each version carries its canonical manifest,
id, provider list and publication order. Snapshot bytes are authenticated by the
catalog hash in the signed pointer; there is no second signature on the SQLite file.

Before activation, check the blob hash, 256 MiB limit, SQLite integrity, schema
version, all manifests and their ids. Snapshots are immutable hash-named files.
Activate by atomically replacing the cached signed packet, which contains both the
new catalog hash and accepted sequence. A failed or interrupted update leaves the
old packet usable; an unreferenced snapshot can remain in cache. One process holds
an advisory lock per tornad home to prevent conflicting local mutations.

## Transport and persistence

Iroh 1.7.0 establishes QUIC connections; iroh-blobs 0.103.1 transfers verified BLAKE3
blobs. One persisted endpoint key per home is created atomically with mode 0600 on
Unix. Malformed or broadly readable Unix keys are rejected rather than replaced.
Windows key protection relies on the current user's application-directory ACLs.

Partial downloads have durable tags, so retrying can resume verified ranges. The
receiver exports into a fresh temporary directory, checks each file's length, then
renames the complete model and records the installation. The hashes were checked as
the bytes arrived. Existing output directories are not intentionally overwritten.
Power loss between directory rename and registry update may leave an unregistered
complete directory; move it aside or remove it before retrying. Custom output
directories remain user-owned.

`seed` serves an explicit list of blobs and refuses every other hash, even one its
store holds: the manifests and files of installed models that are shared, the saved
catalogs of enabled sources, and the complete versions of a catalog signed here with
`source publish` or of a mirror report given with `--report`. It checks installed files
against their hashes first, because people can edit them, and published files with a
later date than their publication. Optional model ids narrow the installed models.
Setting a model private leaves out its files, unless another shared model uses them.
`seed` also republishes the packets of enabled sources every 30 minutes.
`remove` deletes the blobs that no other installation uses and that this home does not
publish. Still, never import private content into a node that will be seeded publicly.

Browsers download from the same seeders over WebRTC, under the same list. See
[browser downloads](network-testing.md#browser-downloads-experimental).

Endpoint discovery uses iroh's N0 preset plus iroh-mainline-address-lookup 0.6.1.
Pkarr source lookup uses a separate mainline client: the two dependencies currently
use different implementations (`mainline` and `n0-mainline`). Local integration tests
use direct loopback addresses with no public discovery or relays. Public relay/hole
punching behavior is still subject to the two-machine validation in network-testing.md.

## Catalog metadata (schema 1, additive)

Editable metadata belongs to the authenticated snapshot, never the immutable manifest.
`user_version` remains 1. Missing tables (older snapshots), missing rows and optional keys
are accepted. Unknown tables and source-info keys are ignored.

```sql
CREATE TABLE metadata (version_id TEXT PRIMARY KEY REFERENCES versions(id), task TEXT,
  tags TEXT NOT NULL, parameters INTEGER, formats TEXT NOT NULL, min_memory_bytes INTEGER, readme_path TEXT);
CREATE TABLE publisher_info (namespace TEXT PRIMARY KEY REFERENCES publishers(namespace),
  display_name TEXT, kind TEXT NOT NULL);
CREATE TABLE source_info (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

- Tags: unique ASCII labels matching `[a-z0-9][a-z0-9_-]{0,63}`, at most 64.
- Formats: the same label rules, at most 16. An open vocabulary, never an enum.
- Writers sort both arrays lexicographically before encoding them as JSON. Readers normalize them.
- Task: writers accept only `text-generation`, `image`, `video`, `speech`,
  `vision-language`, `other`, or NULL. Readers map unknown task strings to NULL
  without rejecting the snapshot; the other metadata remains available.
- Parameters and minimum memory: integer 1 through 9007199254740991 inclusive, or NULL. Zero is invalid.
- README: exact path of a file in this manifest, with a case-insensitive `.md` suffix, or NULL.
- Publisher namespace is its lowercase catalog key. Display name is NULL or at most 64 Unicode
  scalar values with no Unicode control (Cc) or format (Cf) characters, including
  bidi overrides such as U+202E. Kind is `user`, `org`, or `mirror`.
- Source keys written: `name`, `homepage`, `ping_url`, `takedown_url`, all optional strings.
  The last two must be absolute HTTPS URLs with a host, without whitespace or controls.
  Readers ignore unknown keys. No endpoint is contacted by metadata validation or lookup.
- FTS5 indexes name, description, tags and task. Entries and files are inserted in stable order.

The following vectors use a manifest with `docs/README.MD` and `weights.gguf`. Omitted
fields start as NULL or an empty array. Tests read this block directly.

<!-- metadata-vectors -->
```json
[
  {
    "name": "nullable",
    "fields": {},
    "valid": true
  },
  {
    "name": "sorted-labels",
    "fields": {
      "tags": [
        "a",
        "z"
      ],
      "formats": [
        "gguf",
        "mlx"
      ],
      "task": "text-generation"
    },
    "valid": true
  },
  {
    "name": "unknown-format",
    "fields": {
      "formats": [
        "future_format-1"
      ]
    },
    "valid": true
  },
  {
    "name": "duplicate-tag",
    "fields": {
      "tags": [
        "x",
        "x"
      ]
    },
    "valid": false
  },
  {
    "name": "uppercase-tag",
    "fields": {
      "tags": [
        "X"
      ]
    },
    "valid": false
  },
  {
    "name": "duplicate-format",
    "fields": {
      "formats": [
        "gguf",
        "gguf"
      ]
    },
    "valid": false
  },
  {
    "name": "unknown-task",
    "fields": {
      "task": "embedding"
    },
    "valid": false
  },
  {
    "name": "zero-parameters",
    "fields": {
      "parameters": 0
    },
    "valid": false
  },
  {
    "name": "max-parameters",
    "fields": {
      "parameters": 9007199254740991
    },
    "valid": true
  },
  {
    "name": "overflow-parameters",
    "fields": {
      "parameters": 9007199254740992
    },
    "valid": false
  },
  {
    "name": "zero-memory",
    "fields": {
      "min_memory_bytes": 0
    },
    "valid": false
  },
  {
    "name": "max-memory",
    "fields": {
      "min_memory_bytes": 9007199254740991
    },
    "valid": true
  },
  {
    "name": "overflow-memory",
    "fields": {
      "min_memory_bytes": 9007199254740992
    },
    "valid": false
  },
  {
    "name": "uppercase-md",
    "fields": {
      "readme_path": "docs/README.MD"
    },
    "valid": true
  },
  {
    "name": "missing-readme",
    "fields": {
      "readme_path": "README.md"
    },
    "valid": false
  },
  {
    "name": "not-markdown",
    "fields": {
      "readme_path": "weights.gguf"
    },
    "valid": false
  },
  {
    "name": "tags-64",
    "fields": {
      "tags": [
        "t0",
        "t1",
        "t2",
        "t3",
        "t4",
        "t5",
        "t6",
        "t7",
        "t8",
        "t9",
        "t10",
        "t11",
        "t12",
        "t13",
        "t14",
        "t15",
        "t16",
        "t17",
        "t18",
        "t19",
        "t20",
        "t21",
        "t22",
        "t23",
        "t24",
        "t25",
        "t26",
        "t27",
        "t28",
        "t29",
        "t30",
        "t31",
        "t32",
        "t33",
        "t34",
        "t35",
        "t36",
        "t37",
        "t38",
        "t39",
        "t40",
        "t41",
        "t42",
        "t43",
        "t44",
        "t45",
        "t46",
        "t47",
        "t48",
        "t49",
        "t50",
        "t51",
        "t52",
        "t53",
        "t54",
        "t55",
        "t56",
        "t57",
        "t58",
        "t59",
        "t60",
        "t61",
        "t62",
        "t63"
      ]
    },
    "valid": true
  },
  {
    "name": "tags-65",
    "fields": {
      "tags": [
        "t0",
        "t1",
        "t2",
        "t3",
        "t4",
        "t5",
        "t6",
        "t7",
        "t8",
        "t9",
        "t10",
        "t11",
        "t12",
        "t13",
        "t14",
        "t15",
        "t16",
        "t17",
        "t18",
        "t19",
        "t20",
        "t21",
        "t22",
        "t23",
        "t24",
        "t25",
        "t26",
        "t27",
        "t28",
        "t29",
        "t30",
        "t31",
        "t32",
        "t33",
        "t34",
        "t35",
        "t36",
        "t37",
        "t38",
        "t39",
        "t40",
        "t41",
        "t42",
        "t43",
        "t44",
        "t45",
        "t46",
        "t47",
        "t48",
        "t49",
        "t50",
        "t51",
        "t52",
        "t53",
        "t54",
        "t55",
        "t56",
        "t57",
        "t58",
        "t59",
        "t60",
        "t61",
        "t62",
        "t63",
        "t64"
      ]
    },
    "valid": false
  },
  {
    "name": "formats-16",
    "fields": {
      "formats": [
        "f0",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
        "f13",
        "f14",
        "f15"
      ]
    },
    "valid": true
  },
  {
    "name": "formats-17",
    "fields": {
      "formats": [
        "f0",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
        "f13",
        "f14",
        "f15",
        "f16"
      ]
    },
    "valid": false
  },
  {
    "name": "tag-length-65",
    "fields": {
      "tags": [
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
      ]
    },
    "valid": false
  },
  {
    "name": "format-length-65",
    "fields": {
      "formats": [
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
      ]
    },
    "valid": false
  }
]
```

CLI search and info JSON share `SearchHit` fields (`source`, `id`, `entry`, `publisher`,
`source_info`). `entry.metadata` is nullable; `Manifest` and its canonical bytes are unchanged.
Source-list JSON retains configuration fields and adds `info` and nullable `sequence`.
Client contracts are exported with `cargo run -p tornad-client --features ts --example export_types`;
CI checks them with `-- --check`, without modifying the checkout.

Publisher/source vectors (tests read this block directly):

<!-- info-vectors -->
```json
[
  {
    "kind": "publisher",
    "value": {
      "display_name": "Qwen team",
      "kind": "org"
    },
    "valid": true
  },
  {
    "kind": "publisher",
    "value": {
      "display_name": "bad\nname",
      "kind": "user"
    },
    "valid": false
  },
  {
    "kind": "publisher",
    "value": {
      "display_name": null,
      "kind": "official"
    },
    "valid": false
  },
  {
    "kind": "source",
    "value": {
      "name": "Community",
      "future": "ignored"
    },
    "valid": true
  },
  {
    "kind": "source",
    "value": {
      "ping_url": "https://example.org/ping",
      "takedown_url": "https://example.org/report"
    },
    "valid": true
  },
  {
    "kind": "source",
    "value": {
      "ping_url": "http://example.org/ping"
    },
    "valid": false
  },
  {
    "kind": "source",
    "value": {
      "takedown_url": "/report"
    },
    "valid": false
  },
  {
    "kind": "publisher",
    "value": {
      "display_name": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      "kind": "user"
    },
    "valid": false
  },
  {
    "kind": "publisher",
    "value": {
      "display_name": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      "kind": "user"
    },
    "valid": true
  },
  {
    "kind": "publisher",
    "value": {
      "display_name": "name\u202e",
      "kind": "user"
    },
    "valid": false
  }
]
```

Publication order (`published`) and pointer sequence (`seq`, exposed as `sequence`
in source JSON) must be integers in 0..9007199254740991. Validation rejects larger
values before writing or accepting a snapshot/pointer, keeping TS `number` exact.
The `ts` Cargo feature is off by default. Only export tooling and CI enable it;
default CLI and node builds do not depend on ts-rs.
