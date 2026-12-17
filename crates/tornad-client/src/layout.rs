//! Pure, portable names for managed installations.
use std::path::PathBuf;
use tornad_core::{ContentId, Manifest, validate_path};

pub(crate) fn relative(manifest: &Manifest, id: ContentId, collision: bool) -> PathBuf {
    let mut path = PathBuf::new();
    for part in manifest.name.key().split('/') {
        path.push(component(part));
    }
    let version = component(&manifest.version);
    path.push(if collision {
        format!("{version}--{id}")
    } else {
        version
    });
    path
}
fn component(label: &str) -> String {
    let mut encoded = String::new();
    for byte in label.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    if validate_path(&encoded).is_err() {
        // Escape all dots and the first byte for reserved names (CON, NUL, etc.).
        let first = encoded.as_bytes()[0];
        encoded = format!("%{first:02X}{}", &encoded[1..]).replace('.', "%2E");
    }
    if encoded.len() > 160 {
        encoded = format!("{}-{}", &encoded[..80], ContentId::of(label.as_bytes()));
    }
    encoded
}
#[cfg(test)]
mod tests {
    use super::*;
    macro_rules! cases { ($($name:ident: $input:expr => $output:expr),* $(,)?) => {$(
        #[test] fn $name() { assert_eq!(component($input), $output); }
    )*}; }
    cases!(
        normal_version: "v1.0-Q4_K_M" => "v1.0-Q4_K_M",
        slash_version: "refs/main" => "refs%2Fmain",
        parent_version: ".." => "%2E%2E",
        reserved_version: "CON" => "%43ON",
        percent_version: "refs%2Fmain" => "refs%252Fmain",
        trailing_dot: "v1." => "%761%2E",
        unicode_version: "é" => "%C3%A9",
    );
    #[test]
    fn long_dot_components_remain_portable() {
        validate_path(&component(&".".repeat(128))).unwrap();
    }
    #[test]
    fn long_encoded_versions_remain_portable_and_distinct() {
        let a = component(&"é".repeat(64));
        let b = component(&format!("{}è", "é".repeat(63)));
        assert_ne!(a, b);
        validate_path(&format!("{a}--{}", ContentId::of(b"model"))).unwrap();
    }
}
