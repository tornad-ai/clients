//! Named domain boundary cases and generated round trips.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use proptest::prelude::*;
use tornad_core::{ContentId, Manifest, ModelFile, ModelName, ModelRef, Pointer, validate_path};

macro_rules! cases {
    ($check:expr; $( $name:ident: $input:expr => $valid:expr ),* $(,)?) => { $(
        #[test] fn $name() { assert_eq!(($check)($input), $valid); }
    )* };
}
cases!(|s: &str| s.parse::<ModelName>().is_ok();
    name_hugging_face: "Qwen/Qwen-Image" => true,
    name_punctuation: "org.name/model_v2-4" => true,
    name_missing_namespace: "model" => false,
    name_empty_namespace: "/model" => false,
    name_empty_model: "org/" => false,
    name_nested: "org/model/part" => false,
    name_parent: "../model" => false,
    name_current: "org/." => false,
    name_unicode_lookalike: "qwеn/model" => false,
    name_space: "org/my model" => false,
    name_length_limit: &format!("{}/{}", "a".repeat(128), "b".repeat(128)) => true,
    name_too_long: &format!("org/{}", "a".repeat(129)) => false,
);
cases!(|v: &str| format!("org/model@{v}").parse::<ModelRef>().is_ok();
    version_commit: "a1b2c3d" => true,
    version_semver: "v1.2.3-rc.1" => true,
    version_publisher_label: "Q4_K_M" => true,
    version_unicode: "édition-1" => true,
    version_slash: "refs/main" => true,
    version_maximum: &"a".repeat(128) => true,
    version_empty: "" => false,
    version_long: &"a".repeat(129) => false,
    version_at: "a@b" => false,
    version_space: "a b" => false,
    version_newline: "a\nb" => false,
    version_control: "a\0b" => false,
);
fn kind(s: &str) -> &'static str {
    match s.parse::<ModelRef>() {
        Ok(ModelRef::Name(_, None)) => "name",
        Ok(ModelRef::Name(_, Some(_))) => "version",
        Ok(ModelRef::Id(_)) => "id",
        Ok(ModelRef::Prefix(_)) => "prefix",
        Err(_) => "error",
    }
}
cases!(kind;
    reference_name: "Qwen/Model" => "name",
    reference_version: "Qwen/Model@commit" => "version",
    reference_complete_id: &format!("tornad:{}", "ab".repeat(32)) => "id",
    reference_min_prefix: "tornad:012345abcdef" => "prefix",
    reference_max_prefix: &format!("tornad:{}", "a".repeat(63)) => "prefix",
    reference_short: "tornad:123456789ab" => "error",
    reference_long: &format!("tornad:{}", "a".repeat(65)) => "error",
    reference_uppercase: "tornad:ABCDEF123456" => "error",
    reference_bad_hex: "tornad:abcdef12345g" => "error",
    reference_bare_hash: &"a".repeat(64) => "error",
    reference_empty: "" => "error",
    reference_missing_version: "org/model@" => "error",
);
cases!(|p: &str| validate_path(p).is_ok();
    path_sharded_transformer: "transformer/diffusion_pytorch_model-00001-of-00003.safetensors" => true,
    path_text_encoder: "text_encoder/config.json" => true,
    path_gitattributes: ".gitattributes" => true,
    path_tokenizer: "tokenizer/vocab.json" => true,
    path_deep: "a/b/c/d/e/f/g/h/i/j/weights/model.safetensors" => true,
    path_spaces: "model notes.txt" => true,
    path_max_component: &"a".repeat(255) => true,
    path_long_component: &"a".repeat(256) => false,
    path_total_too_long: &format!("{}file", "dir/".repeat(256)) => false,
    path_parent: "../weights" => false,
    path_absolute: "/weights" => false,
    path_current: "a/./b" => false,
    path_empty: "" => false,
    path_empty_component: "a//b" => false,
    path_backslash: "a\\b" => false,
    path_drive: "C:weights" => false,
    path_reserved: "CON.txt" => false,
    path_reserved_nested: "weights/lpt9.bin" => false,
    path_trailing_dot: "a." => false,
    path_trailing_space: "a " => false,
    path_control: "a\0b" => false,
);
fn manifest(paths: &[&str]) -> Manifest {
    Manifest {
        v: 1,
        name: "Qwen/Test".parse().unwrap(),
        version: "commit".into(),
        license: "MIT".into(),
        description: "fixture".into(),
        upstream: None,
        files: paths
            .iter()
            .map(|p| ModelFile {
                path: (*p).into(),
                size: 3,
                hash: ContentId::of(b"abc"),
            })
            .collect(),
    }
}
cases!(|paths: &[&str]| manifest(paths).validate().is_ok();
    manifest_hf_layout: &["transformer/diffusion_pytorch_model-00001-of-00003.safetensors", "text_encoder/config.json", ".gitattributes", "tokenizer/vocab.json", "a/b/c/d/e/f/g/h/i/j/model.bin"] => true,
    manifest_no_files: &[] => false,
    manifest_case_collision: &["config.json", "CONFIG.json"] => false,
    manifest_duplicate: &["config.json", "config.json"] => false,
    manifest_file_parent: &["weights", "weights/model.bin"] => false,
    manifest_unsafe_path: &["../model.bin"] => false,
);
#[test]
fn manifest_three_hundred_files() {
    let paths: Vec<_> = (1..=300)
        .map(|i| format!("transformer/model-{i:05}-of-00300.safetensors"))
        .collect();
    let m = manifest(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    m.validate().unwrap();
    assert_eq!(
        Manifest::parse(&m.bytes().unwrap()).unwrap().files.len(),
        300
    );
}
cases!(|paths: &[&str]| manifest(paths).bytes().unwrap() == manifest(&["a.bin", "b.bin"]).bytes().unwrap();
    canonical_sorted_files: &["a.bin", "b.bin"] => true,
    canonical_reversed_files: &["b.bin", "a.bin"] => true,
    canonical_changed_path: &["a.bin", "c.bin"] => false,
);
#[test]
fn canonical_exact_bytes() {
    assert_eq!(
        String::from_utf8(manifest(&["model.bin"]).bytes().unwrap()).unwrap(),
        r#"{"description":"fixture","files":[{"hash":"6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85","path":"model.bin","size":3}],"license":"MIT","name":"Qwen/Test","v":1,"version":"commit"}"#
    );
}
fn pointer() -> Pointer {
    Pointer {
        v: 1,
        seq: 1,
        catalog: ContentId::of(b"catalog"),
        stats: None,
        providers: vec![ContentId::of(b"peer")],
        mirrors: Vec::new(),
    }
}
fn pointer_json(field: &str, value: serde_json::Value) -> String {
    let mut json = serde_json::to_value(pointer()).unwrap();
    json[field] = value;
    json.to_string()
}
cases!(|text: &str| text.parse::<Pointer>().is_ok();
    pointer_valid: &pointer().to_string() => true,
    pointer_bad_json: "{" => false,
    pointer_unknown_field: &pointer_json("unknown", 1.into()) => false,
    pointer_wrong_version: &pointer_json("v", 2.into()) => false,
    pointer_negative_sequence: &pointer_json("seq", (-1).into()) => false,
    pointer_unsafe_sequence: &pointer_json("seq", 9_007_199_254_740_992u64.into()) => false,
    pointer_no_providers: &pointer_json("providers", serde_json::json!([])) => false,
    pointer_too_many_providers: &pointer_json("providers", serde_json::json!(vec![ContentId::of(b"peer");9])) => false,
    pointer_bad_hash: &pointer_json("catalog", "xyz".into()) => false,
    pointer_oversize: &" ".repeat(801) => false,
);
proptest! {
    #[test] fn id_display_roundtrip(bytes in any::<[u8;32]>()) {
        let id = ContentId::from_bytes(bytes);
        prop_assert_eq!(id.to_string().parse::<ContentId>().unwrap(), id);
    }
    #[test] fn name_display_roundtrip(a in "[A-Za-z0-9][A-Za-z0-9._-]{0,127}", b in "[A-Za-z0-9][A-Za-z0-9._-]{0,127}") {
        let name: ModelName = format!("{a}/{b}").parse().unwrap();
        prop_assert_eq!(name.to_string().parse::<ModelName>().unwrap(), name);
    }
    #[test] fn pointer_display_roundtrip(seq in 0..=9_007_199_254_740_991u64, catalog in any::<[u8;32]>(), stats in proptest::option::of(any::<[u8;32]>()), providers in proptest::collection::vec(any::<[u8;32]>(),1..=8)) {
        let p = Pointer {v:1,seq,catalog:ContentId::from_bytes(catalog),stats:stats.map(ContentId::from_bytes),providers:providers.into_iter().map(ContentId::from_bytes).collect(),mirrors:Vec::new()};
        prop_assert_eq!(p.to_string().parse::<Pointer>().unwrap(),p);
    }
}
