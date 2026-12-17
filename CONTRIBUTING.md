# Contributing

Keep domain rules pure in tornad-core. Put filesystem, SQLite, and transport work
in the outer crates. Client use cases emit typed events; only the CLI prints.
Use small modules, document public APIs, and include tests for behavior and failure
boundaries. Do not check in binary fixtures or private keys.

Before opening a PR, run:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo +1.91.0 check --locked --workspace
cargo deny check
```

Each implementation milestone is a separate PR. Contributions are licensed under
MIT OR Apache-2.0. Studio and the CLI share tornad-client. Include a regression test when changing shared behavior.
