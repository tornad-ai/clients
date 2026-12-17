//! Catalog metadata and shared frontend contract verification.
use std::path::Path;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/src/generated");
    match std::env::args().nth(1).as_deref() {
        None => tornad_client::bindings::export(&directory),
        Some("--check") => tornad_client::bindings::check(&directory),
        Some(_) => Err("usage: export_types [--check]".into()),
    }
}
