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
