# Phase 1 disk measurement — 2026-10-27

Measured locally on macOS arm64/APFS, Rust 1.95, iroh-blobs 0.103.1. The fixture
contains four distinct, deterministic, non-sparse 256 MiB files: exactly
1,073,741,824 bytes (1 GiB). A separate local iroh node serves them; sender storage
is excluded. The receiver starts empty. Measurements follow successful `get`
and store shutdown. Both runs use the same fixture generator and debug profile.

| Receiver measurement | Before (`273260e`) | After (review fixes) |
| --- | ---: | ---: |
| Unique file lengths, bytes | 2,151,744,516 | 1,078,993,879 |
| Allocated blocks reported by `stat`, bytes | 2,151,751,680 | 1,080,737,792 |
| `get` wall time, seconds | 39.200 | 9.465 |

The unique-length reduction is 1,072,750,637 bytes (49.86%). The remaining overhead
is the blob database, Bao outboards, manifest, identity and installation registry.
The timings are single loopback samples, include the concurrency change, and are
not a WAN benchmark or an isolated measurement of the export optimization.

Before: `data/node` contained 1,078,001,440 bytes and the output another
1,073,741,824 bytes. After: `data/node` (including stable export anchors) contains
1,078,992,672 bytes, and the output names the same four payload inodes. **Do not
add separately measured cache and output totals:** hard links would be counted
twice. The combined traversal deduplicates by `(st_dev, st_ino)`; metadata adds
1,207 bytes to the after total. The regression test independently checks inode
identity, the absence of full payloads in iroh's owned store, and readability
following rename, removal and restart.

APFS may share extents between the old implementation's reflink clones, while
`stat.st_blocks` accounts for each clone separately. These figures are filesystem
accounting measurements, not a claim that APFS freed exactly 1 GiB of unique
physical NAND blocks. Hard-link identity, unlike clone extent sharing, is directly
verified. Tiny inline blobs can still exist in both the database and output.

Reproduce the after measurement:

```sh
cargo run --locked -p tornad-client --example disk_usage
```

The example creates and removes its own temporary sender/receiver directories,
uses no public network, and prints byte counts. On Unix it deduplicates hard
links; its non-Unix fallback reports file lengths without inode deduplication.
Allow several GiB of free space for the fixture and sender cache. To compare the
old implementation, run the same example against local commit `273260e` in a
separate checkout; that commit is retained in the local review backup reference.

Fresh exports use `TryReference`, a stable anchor and hard links. The caller no
longer re-hashes verified downloads. Existing installations are still hashed
when reused or seeded, because users can modify them between commands; the
same-size modification test exercises that failure. Cross-volume outputs retain
one payload per volume and use iroh's fallback. See [architecture](architecture.md).
