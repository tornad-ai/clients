#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Process-level CLI contract checks, without public network access.
use std::process::Command;
#[test]
fn version_and_json_results_work_without_a_network() {
    let out = Command::new(env!("CARGO_BIN_EXE_tornad"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        concat!("tornad ", env!("CARGO_PKG_VERSION"), "\n")
    );
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tornad"))
        .args(["--home", home.path().to_str().unwrap(), "--json", "list"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value, serde_json::json!({"v":1,"data":[]}));
    assert!(out.stderr.is_empty());
}
#[test]
fn invalid_model_has_machine_readable_error_and_nonzero_exit() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tornad"))
        .args([
            "--home",
            home.path().to_str().unwrap(),
            "--json",
            "info",
            "not-a-name",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(value["v"], 1);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("namespace/model")
    );
}

#[test]
fn team_cli_shows_a_copyable_command_and_requires_one_input() {
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tornad"))
            .current_dir(tmp.path())
            .args(["--local-only", "--home", "./data", "source"])
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["keygen", "--out", "team.key"]).status.success());
    std::fs::create_dir_all(tmp.path().join("models/demo")).unwrap();
    std::fs::write(tmp.path().join("models/demo/config.json"), "{}").unwrap();
    let out = run(&[
        "publish",
        "studio",
        "--directory",
        "models",
        "--key-file",
        "team.key",
        "--license",
        "MIT",
    ]);
    assert!(out.status.success(), "{:?}", out);
    let msg = String::from_utf8(out.stdout).unwrap();
    assert!(msg.contains("tornad source add studio ") && msg.contains("--sync"));
    assert!(
        !run(&["publish", "studio", "--key-file", "team.key"])
            .status
            .success()
    );
    assert!(
        !run(&[
            "publish",
            "studio",
            "--key-file",
            "team.key",
            "--directory",
            "models",
            "--report",
            "r"
        ])
        .status
        .success()
    );
}
