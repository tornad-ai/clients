# Two-machine release validation

Local automated tests establish real QUIC connections between independent iroh
endpoints and stores, without DHT or relay dependencies. They cover content hashes,
cache reuse, hash-only manifests, installation, and failure cleanup. They do not
prove NAT traversal or real-world large-file throughput.

On macOS or Linux, run a reproducible loopback preflight with Python 3 and a
release build. This generates a disposable 256 MiB safetensors file, imports
the signed catalog offline and interrupts a real CLI download at 96 MiB. On
retry it checks that progress starts at or above 64 MiB and compares every
byte by SHA-256. It uses two temporary homes. Allow 2 GB of free disk space.

```sh
cargo build --locked --release -p tornad-cli
python3 scripts/test-resume.py ./target/release/tornad
```

Use a publisher and a reader on separate networks. Start with a small test file,
then repeat with a model of roughly 20 GB that you can redistribute.

1. On the publisher, put the model in `models/tiny/` with a licensed README.
   Follow [team catalog setup](../README.md#publish-a-team-catalog) using an
   isolated home. Keep the publisher running. Record the public key and content id.
2. On the reader, start with a fresh home. Disable the official source, verify
   the team's key out of band and run the printed add command with `--sync`.
   Confirm `tornad --source studio search tiny` resolves the expected id.
3. Run `tornad --source studio get studio/tiny`. In another fresh home repeat
   with `tornad get tornad:<full-hash> --from <publisher-id>`. Keep the publisher
   endpoint id separate from the catalog signing key.
4. Record model hash, exact bytes, versions, OS/CPU, elapsed seconds, throughput,
   disk usage, direct versus relayed connection, and relay identity.
5. Interrupt halfway, restart, and record reused bytes and completion time.
6. Repeat with UDP traversal blocked to exercise relay fallback. Do not block
   administrative access on the remote host. Verify every exported file after each run.
7. Reverse the seeder/receiver roles, then repeat signed-source sync and packet
   republication after the original publisher is offline.

No WAN throughput, hole-punching, or relay-fallback result is claimed yet. The
fixture workflow in README can validate setup on two machines with a tiny blob
before transferring large weights. `xtask serve DIRECTORY --public` enables normal
endpoint discovery for that fixture. The deterministic fixture key is public test
material and must never be used as a production publisher identity.

## Browser downloads (experimental)

Since 0.1.2, public CLI and Studio seeders accept browser requests by default.
Set `TORNAD_WEBRTC=0` for native sharing only. Local-only nodes and unrestricted
stores never expose this protocol. The same file permissions apply to both transports.

For a browser negotiation the seeder uses `stun:stun.cloudflare.com:3478` to
discover its public address. This exposes the UDP source address to the STUN
service. Model data travels over the authenticated peer connection. Override
`TORNAD_STUN_URL` to use your own STUN service or set it to an empty string
to disable STUN.

Restart the running seeder after an upgrade. For a service, restart it with
its existing home, flags and mirror report. For a detached CLI worker, run
`tornad seed --stop`, replace the binary, then run `tornad seed --background`
from the same home. Preserve `--discoverable` if you previously enabled it.

A browser can negotiate one unordered data channel via an authenticated
`/tornad/rtc/1` bidirectional stream. The offer and answer are each capped
at 16 KiB. Both sides filter out private addresses and restrict ICE to UDP
ports 1024 and above. Public IPv4 candidates use STUN behind NAT. Peers can
learn each other's public addresses. The seeder permits eight browser sessions
at once.

On a private IPv4 interface the seeder can also answer with one temporary
mDNS name. This allows peers on the same LAN to connect even when their router
does not support NAT loopback. The browser checks that name against its own
ephemeral identity before resolving it locally. The seeder never resolves names
from incoming offers. Networks that block multicast may still require TURN.
Test with a browser on the same LAN and repeat from another network.

The browser and seeder reuse their respective signaling identities on a
separate iroh endpoint bound only to the channel. The regular blob handler
checks each request against the active sharing set. Native downloads and
source discovery remain independent of this protocol and of website accounts.

Test from two networks with a compatible browser reader. Verify the same
content hash, reject a second unshared blob, cancel a transfer and pause
sharing. Repeat with the browser using a TURN allocation and with outbound
UDP blocked on the seeder. Monitor model traffic separately from signaling.
Never record SDP, site credentials or network addresses in test reports.

### Direct channel packet size

A direct offer can end with the signaling attribute `a=x-tornad-probe:1200`.
Both peers strip this attribute before passing SDP to WebRTC. An upgraded
seeder echoes the attribute and sets the SCTP packet budget to 1,228 bytes.
Before QUIC starts, the browser sends one zero byte. The seeder replies
with 1,200 zero bytes. This tests the download direction on the selected path.
The browser can ask again if the reply was lost.
Only then does the browser open the authenticated iroh connection. The seeder
limits QUIC datagrams to 1,200 bytes so each fits in one SCTP DATA chunk.

On this path the seeder asks QUIC to acknowledge every eight packets or
after 5 ms, whichever comes first. Loss and reordering can trigger earlier
acknowledgements. Compare return datagrams and verified throughput with
and without controlled loss. Keep the same payload and route across trials.

Test an older browser and an older seeder separately. Both should transfer using
the default packet sizes. For a failed probe, drop the reply in a test worker
and verify one new direct negotiation without the attribute before any TURN
request or file write. A cancelled download must not reconnect. TURN uses the
original settings. Test tunnel paths separately and record the result if the
path changes after the probe.

### Transfer rate

QUIC alone sets the rate of a browser download, with BBR3. The pacer of noq 1.7 drops
what a sender that wakes up late could not send, and BBR3 then takes the line for a
slower one. On a busy computer, a page would crawl
([noq issue 939](https://github.com/n0-computer/noq/issues/939)). The seeder therefore
sends at once what it is late with, up to BBR3's window.

BBR3 in noq 1.7 also stays 10 % below the line. The seeder makes up for it until the
round trip grows by a quarter, the sign that data waits in the line. When two pages
download at once, BBR3 still favors the one with the longer round trip.

SCTP has a congestion window too. Under QUIC it would shrink for the same losses, then
grow back by one packet per round trip. The seeder therefore never lets that window
fall below its 8 MiB send buffer. The browser's own receive window still applies.

QUIC must see each loss for this to be safe. The seeder closes a session whose data
channel is ordered or resends messages.

Two changes to the `rtc` crate make this possible. They come from a fork until a
release of webrtc-rs contains both:

- the minimum congestion window, which stock `rtc` cannot set;
- one FORWARD TSN for all the packets given up on. The stock crate skips one per
  round trip, which cannot keep up with a few losses in each.

Compare two builds on the same simulated line, in turns and more than once. Cover a
home uplink with a short queue (20 Mbit/s, 40 ms round trip, 50 ms of queue), a long
line (200 Mbit/s, 80 ms), one packet lost in a thousand, packets out of order, a seeder
on a busy computer, and two pages at different distances (50 Mbit/s, 20 and 60 ms, 100 ms
of queue). Run each case in Chrome, Firefox and Safari. A page can also be the limit:
compare the packets the line delivered with those the browser reports.

### Browser QUIC cipher preference

The Wasm content endpoint offers TLS 1.3 ChaCha20-Poly1305 first. All other
suites keep their relative order. Signaling and native endpoints keep the
iroh defaults. Test with both a default seeder and an AES-only test peer.
Compare verified bytes and elapsed time after setup on the same path,
alternating builds. Check disk writes separately from an in-memory sink.

### Browser upload statistics

Use the same home, report and listing flags as the existing service. Add
`--verbose` to the foreground seeder or to the command that starts the worker.
A running worker needs a restart to enable recording. For a detached seeder
already listed publicly, use the following sequence after updating the binary.

```sh
tornad seed --stop
tornad seed --background --discoverable --verbose
tornad seed --status --verbose
```

Omit `--discoverable` for an unlisted worker. Repeat the status command during
the browser transfer. The worker keeps only the last sample for up to eight
recent sessions in its local status file. A new worker starts empty. Status
reads leave transfers running. In the foreground, `tornad seed --verbose` prints
one line on authentication, every two seconds and on close. Samples are best
effort. A slow reader can miss updates. Share only lines beginning with
`WebRTC #`. Other output can contain peer addresses, especially with `-vv`.

- `session` is local to this process. `probed` signals a successful direct
  packet probe. Legacy settings also apply to TURN. `setup_ms` includes signaling
  and authentication. `elapsed_ms` starts at authentication. A closed connection
  does not prove a successful file download.
- `quic_bytes` includes protocol traffic and retransmissions. The sampled
  `bytes_per_second` uses the last interval, printed in decimal MB/s.
  Compare with verified file bytes divided by browser transfer time.
- `sent`, `lost` and `acks` count sent packets, packets QUIC declared lost
  and received ACK frames since connection start. Loss can include reordering.
  `tx_drops` and `rx_drops` count local datagrams discarded by full queues.
- `rtt_us` is the smoothed QUIC round trip. `cwnd` and `mtu` are the congestion
  window and QUIC datagram limit in bytes. `sctp_pending` samples outstanding
  WebRTC bytes against an 8,388,608-byte send budget. Unavailable readings appear
  as `-` or JSON null.
