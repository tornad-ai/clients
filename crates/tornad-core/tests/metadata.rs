//! Catalog metadata and shared frontend contract verification.
#![allow(clippy::unwrap_used)]
use tornad_core::{
    ContentId, Manifest, ModelFile, ModelMetadata, PublisherInfo, PublisherKind, SourceInfo, Task,
};
fn manifest() -> Manifest {
    Manifest {
        v: 1,
        name: "Qwen/Image".parse().unwrap(),
        version: "v1".into(),
        license: "MIT".into(),
        description: String::new(),
        files: vec![
            ModelFile {
                path: "docs/README.MD".into(),
                size: 1,
                hash: ContentId::of(b"x"),
            },
            ModelFile {
                path: "weights.gguf".into(),
                size: 1,
                hash: ContentId::of(b"y"),
            },
        ],
        upstream: None,
    }
}
fn metadata(value: serde_json::Value) -> bool {
    serde_json::from_value::<ModelMetadata>(value).is_ok_and(|m| m.validate(&manifest()).is_ok())
}
macro_rules! rule {
    ($name:ident, $field:literal, $valid:expr, $invalid:expr) => {
        #[test]
        fn $name() {
            let mut value = serde_json::to_value(ModelMetadata::default()).unwrap();
            value[$field] = serde_json::json!($valid);
            assert!(metadata(value.clone()), "valid boundary");
            value[$field] = serde_json::json!($invalid);
            assert!(!metadata(value), "invalid boundary");
        }
    };
}
rule!(tags_unique, "tags", ["a", "b"], ["a", "a"]);
rule!(
    tags_count,
    "tags",
    (0..64).map(|n| format!("tag{n}")).collect::<Vec<_>>(),
    (0..65).map(|n| format!("tag{n}")).collect::<Vec<_>>()
);
rule!(tags_length, "tags", ["a".repeat(64)], ["a".repeat(65)]);
rule!(tags_first_character, "tags", ["0_tag"], ["_tag"]);
rule!(tags_charset, "tags", ["abc-1_x"], ["abc.x"]);
rule!(tags_ascii_lowercase, "tags", ["a"], ["A"]);
rule!(tags_nonempty, "tags", ["a"], [""]);
rule!(formats_unique, "formats", ["gguf", "mlx"], ["gguf", "gguf"]);
rule!(
    formats_count,
    "formats",
    (0..16).map(|n| format!("fmt{n}")).collect::<Vec<_>>(),
    (0..17).map(|n| format!("fmt{n}")).collect::<Vec<_>>()
);
rule!(
    formats_length,
    "formats",
    ["a".repeat(64)],
    ["a".repeat(65)]
);
rule!(
    formats_charset,
    "formats",
    ["new_format-9"],
    ["Safetensors"]
);
rule!(formats_first_character, "formats", ["9-x"], ["-x"]);
rule!(formats_nonempty, "formats", ["gguf"], [""]);
rule!(parameters_lower_bound, "parameters", 1, 0);
rule!(
    parameters_upper_bound,
    "parameters",
    9_007_199_254_740_991u64,
    9_007_199_254_740_992u64
);
rule!(memory_lower_bound, "min_memory_bytes", 1, 0);
rule!(
    memory_upper_bound,
    "min_memory_bytes",
    9_007_199_254_740_991u64,
    9_007_199_254_740_992u64
);
rule!(
    readme_same_manifest,
    "readme_path",
    "docs/README.MD",
    "README.md"
);
rule!(
    readme_markdown_extension,
    "readme_path",
    "docs/README.MD",
    "weights.gguf"
);
rule!(task_closed_enum, "task", "vision-language", "embedding");
rule!(tags_json_array, "tags", ["a"], "a");
rule!(formats_json_array, "formats", ["gguf"], "gguf");
#[test]
fn all_tasks_roundtrip() {
    for task in [
        Task::TextGeneration,
        Task::Image,
        Task::Video,
        Task::Speech,
        Task::VisionLanguage,
        Task::Other,
    ] {
        assert_eq!(
            serde_json::from_value::<Task>(task.as_str().into()).unwrap(),
            task
        );
    }
}
#[test]
fn unknown_metadata_is_nullable() {
    assert!(ModelMetadata::default().validate(&manifest()).is_ok());
}
#[test]
fn normalization_sorts_both_sets_without_changing_identity() {
    let manifest = manifest();
    let id = manifest.id().unwrap();
    let original = ModelMetadata {
        tags: vec!["z".into(), "a".into()],
        formats: vec!["onnx".into(), "gguf".into()],
        ..Default::default()
    };
    let sorted = original.normalized(&manifest).unwrap();
    assert_eq!(sorted.tags, ["a", "z"]);
    assert_eq!(sorted.formats, ["gguf", "onnx"]);
    assert_eq!(original.tags, ["z", "a"]);
    assert_eq!(id, manifest.id().unwrap());
}
#[test]
fn publisher_name_unicode_length() {
    for (length, valid) in [(64, true), (65, false)] {
        assert_eq!(
            PublisherInfo {
                display_name: Some("é".repeat(length)),
                kind: PublisherKind::Org
            }
            .validate()
            .is_ok(),
            valid
        );
    }
}
#[test]
fn publisher_name_no_controls() {
    for control in ['\n', '\0', '\u{85}'] {
        assert!(
            PublisherInfo {
                display_name: Some(format!("name{control}")),
                kind: PublisherKind::User
            }
            .validate()
            .is_err()
        );
    }
}
#[test]
fn publisher_kind_closed_enum() {
    for value in ["user", "org", "mirror"] {
        assert!(serde_json::from_value::<PublisherKind>(value.into()).is_ok());
    }
    assert!(serde_json::from_value::<PublisherKind>("official".into()).is_err());
}
#[test]
fn ping_requires_https() {
    endpoint(true);
}
#[test]
fn takedown_requires_https() {
    endpoint(false);
}
fn endpoint(ping: bool) {
    for (url, valid) in [
        ("https://example.org/a", true),
        ("http://example.org", false),
        ("/relative", false),
        ("https://", false),
        ("https://exa mple.org", false),
    ] {
        let mut info = SourceInfo::default();
        if ping {
            info.ping_url = Some(url.into());
        } else {
            info.takedown_url = Some(url.into());
        }
        assert_eq!(info.validate().is_ok(), valid, "{url}");
    }
}
#[test]
fn source_readers_ignore_unknown_keys_and_writers_emit_only_known_keys() {
    let info: SourceInfo = serde_json::from_str(r#"{"name":"Demo","future":42}"#).unwrap();
    assert_eq!(info.rows(), [("name", "Demo")]);
    assert!(serde_json::to_value(info).unwrap().get("future").is_none());
}
#[test]
fn protocol_vectors() {
    let doc = include_str!("../../../docs/protocol.md");
    let block = doc.split("<!-- metadata-vectors -->").nth(1).unwrap();
    let json = block
        .split("```json\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let vectors: serde_json::Value = serde_json::from_str(json).unwrap();
    for case in vectors.as_array().unwrap() {
        let mut value = serde_json::to_value(ModelMetadata::default()).unwrap();
        for (key, item) in case["fields"].as_object().unwrap() {
            value[key] = item.clone();
        }
        assert_eq!(
            metadata(value),
            case["valid"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn publisher_and_source_protocol_vectors() {
    let doc = include_str!("../../../docs/protocol.md");
    let json = doc
        .split("<!-- info-vectors -->")
        .nth(1)
        .unwrap()
        .split("```json\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let vectors: Vec<serde_json::Value> = serde_json::from_str(json).unwrap();
    for case in vectors {
        let valid = match case["kind"].as_str().unwrap() {
            "publisher" => serde_json::from_value::<PublisherInfo>(case["value"].clone())
                .is_ok_and(|v| v.validate().is_ok()),
            "source" => serde_json::from_value::<SourceInfo>(case["value"].clone())
                .is_ok_and(|v| v.validate().is_ok()),
            other => panic!("unknown vector kind: {other}"),
        };
        assert_eq!(valid, case["valid"].as_bool().unwrap(), "{case}");
    }
}

#[test]
fn publisher_name_rejects_unicode_format_characters() {
    for character in [
        '\u{ad}',
        '\u{200b}',
        '\u{202e}',
        '\u{2066}',
        '\u{feff}',
        '\u{e0001}',
    ] {
        let info = PublisherInfo {
            display_name: Some(format!("name{character}")),
            kind: PublisherKind::User,
        };
        assert!(info.validate().is_err(), "U+{:04X}", character as u32);
    }
    assert!(
        PublisherInfo {
            display_name: Some("Café 東京".into()),
            kind: PublisherKind::User
        }
        .validate()
        .is_ok()
    );
}
#[test]
fn sequence_upper_bound_is_exact_in_typescript() {
    let mut pointer = tornad_core::Pointer {
        v: 1,
        seq: 9_007_199_254_740_991,
        catalog: ContentId::of(b"catalog"),
        stats: None,
        providers: vec![ContentId::of(b"node")],
        mirrors: Vec::new(),
    };
    assert!(pointer.validate().is_ok());
    pointer.seq += 1;
    assert!(pointer.validate().is_err());
}
