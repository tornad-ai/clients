#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Detached-process checks using temporary homes and real loopback iroh nodes.
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
    time::{Duration, Instant},
};

struct Home(tempfile::TempDir);
impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tornad"));
        command
            .current_dir(self.0.path())
            .env("TORNAD_HOME", "./home with spaces")
            .env_remove("TORNAD_SOURCE_KEY_FILE")
            .args(["--local-only", "--json"])
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "command {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr)
        );
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["v"], 1);
        result["data"].clone()
    }

    #[track_caller]
    fn ready(&self) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let status = self.ok(&["seed", "--status"]);
            if status["state"] == "sharing" {
                assert_eq!(status["local_only"], true);
                assert_eq!(status["discoverable"], false);
                return status;
            }
            assert_ne!(status["state"], "stopped");
            assert!(Instant::now() < deadline, "seeder did not become ready");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.run(&["seed", "--stop"]);
    }
}

/// A home that publishes and shares two small models, with their ids.
fn demo_source() -> (Home, [String; 2]) {
    let source = Home::new();
    for model in ["tiny", "small"] {
        let folder = source.0.path().join("models").join(model);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("config.json"),
            format!(r#"{{"name":"{model}"}}"#),
        )
        .unwrap();
        fs::write(folder.join("notes.txt"), model).unwrap();
    }
    source.ok(&[
        "source",
        "publish",
        "demo",
        "--directory",
        "models",
        "--license",
        "MIT",
    ]);
    let ids = ["demo/tiny", "demo/small"].map(|name| {
        let model = source.ok(&["info", name]);
        format!("tornad:{}", model["id"].as_str().unwrap())
    });
    source.ok(&["seed", "--background"]);
    (source, ids)
}

#[test]
fn two_downloads_are_reseeded_after_the_original_peer_stops() {
    let (source, ids) = demo_source();
    let origin = source.ready();
    let from = origin["address"].as_str().unwrap();
    let pod = Home::new();
    let first = pod.ok(&["get", &ids[0], "--from", from]);
    assert_eq!(first["manifest"]["name"], "demo/tiny");
    let worker = pod.ready();
    let same = pod.ok(&["seed", "--background"]);
    assert_eq!(same["pid"], worker["pid"]);
    pod.ok(&["get", &ids[1], "--from", from]);
    source.ok(&["seed", "--stop"]);
    assert_eq!(pod.ok(&["list"]).as_array().unwrap().len(), 2);
    assert!(!pod.run(&["get", "invalid"]).status.success());
    let resumed = pod.ready();
    assert_eq!(resumed["pid"], worker["pid"]);
    assert_eq!(resumed["endpoint"], worker["endpoint"]);
    let receiver = Home::new();
    let installed = receiver.ok(&[
        "get",
        &ids[1],
        "--no-seed",
        "--from",
        resumed["address"].as_str().unwrap(),
    ]);
    let file = Path::new(installed["path"].as_str().unwrap()).join("config.json");
    assert_eq!(fs::read_to_string(file).unwrap(), r#"{"name":"small"}"#);
    assert_eq!(receiver.ok(&["seed", "--status"])["state"], "stopped");
    assert_eq!(installed["shared"], false);
    assert_eq!(receiver.ok(&["get", &ids[1]])["shared"], false);
    assert_eq!(receiver.ok(&["seed", "--status"])["state"], "stopped");
    receiver.ok(&["get", &ids[1], "--seed"]);
    receiver.ready();
    pod.ok(&["get", &ids[0], "--no-seed"]);
    assert_eq!(pod.ok(&["get", &ids[0]])["shared"], false);
    pod.ready();
    assert_eq!(pod.ok(&["seed", "--stop"])["state"], "stopped");
    pod.ok(&["get", &ids[1]]);
    assert_eq!(pod.ok(&["seed", "--status"])["state"], "stopped");
    pod.ok(&["seed", "--background"]);
    pod.ready();
    assert_eq!(pod.ok(&["list"]).as_array().unwrap().len(), 2);
}

#[test]
fn chosen_files_add_to_an_installation() {
    let (source, ids) = demo_source();
    let origin = source.ready();
    let home = Home::new();
    let from = origin["address"].as_str().unwrap();
    let get = ["get", &ids[1], "--no-seed", "--from", from];
    let include = |pattern| [&get[..], &["--include", pattern]].concat();
    let wrong = home.run(&include("*.gguf"));
    assert!(!wrong.status.success());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("matches *.gguf"));

    let part = home.ok(&include("*.JSON"));
    assert_eq!(part["files"], serde_json::json!(["config.json"]));
    let folder = Path::new(part["path"].as_str().unwrap());
    assert!(folder.join("config.json").is_file() && !folder.join("notes.txt").exists());
    assert_eq!(home.ok(&["list"])[0]["files"], part["files"]);
    // Changing only the sharing choice must not download the rest.
    assert_eq!(home.ok(&get)["files"], part["files"]);

    let whole = home.ok(&include("*"));
    assert!(whole.get("files").is_none());
    assert_eq!(whole["path"], part["path"]);
    assert!(folder.join("notes.txt").is_file());
}

#[test]
fn a_part_of_a_model_says_when_the_running_worker_may_not_share_it() {
    let (source, ids) = demo_source();
    let origin = source.ready();
    let home = Home::new();
    home.ok(&["seed", "--background"]);
    let from = origin["address"].as_str().unwrap();
    let get = |pattern| {
        // The answer of a worker from before it said its version.
        let mut status = home.ready();
        status.as_object_mut().unwrap().remove("version");
        let file = home.0.path();
        let file = file.join("home with spaces/data/seeder/status.json");
        fs::write(&file, status.to_string()).unwrap();
        let got = home.run(&["get", &ids[1], "--from", from, "--include", pattern]);
        assert!(got.status.success());
        [got.stdout, got.stderr]
            .map(|text| String::from_utf8(text).unwrap())
            .concat()
            .contains("another version")
    };
    assert!(get("*.json"));
    assert!(!get("*"));
}

/// Replacing the program leaves the old worker running, and up to 0.2.0 it knows no limit.
#[test]
fn a_limit_says_when_the_running_worker_may_ignore_it() {
    let home = Home::new();
    home.ok(&["seed", "--background"]);
    home.ready();
    let set = home.ok(&["upload-limit", "2.5"]);
    assert_eq!(set, serde_json::json!({ "upload_limit": 2_500_000 }));

    let mut status = home.ready();
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    status.as_object_mut().unwrap().remove("version");
    let file = home
        .0
        .path()
        .join("home with spaces/data/seeder/status.json");
    assert!(file.is_file());
    fs::write(&file, status.to_string()).unwrap();
    let lifted = home.ok(&["upload-limit", "off"]);
    let expected = serde_json::json!({ "upload_limit": null, "restart_needed": true });
    assert_eq!(lifted, expected);
}

#[test]
fn a_damaged_model_is_left_out_and_named_in_the_status() {
    let (source, ids) = demo_source();
    let origin = source.ready();
    let from = origin["address"].as_str().unwrap();
    let pod = Home::new();
    let tiny = pod.ok(&["get", &ids[0], "--from", from]);
    pod.ok(&["get", &ids[1], "--from", from]);
    assert_eq!(pod.ready().get("problems"), None);

    pod.ok(&["seed", "--stop"]);
    let folder = std::path::Path::new(tiny["path"].as_str().unwrap());
    let file = tiny["manifest"]["files"][0]["path"].as_str().unwrap();
    fs::remove_file(folder.join(file)).unwrap();
    pod.ok(&["seed", "--background"]);
    let status = pod.ready();
    let problems = status["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{status}");
    let problem = problems[0].as_str().unwrap();
    assert!(problem.contains("demo/tiny is damaged"), "{problem}");
    let mut text = Command::new(env!("CARGO_BIN_EXE_tornad"));
    text.current_dir(pod.0.path())
        .env("TORNAD_HOME", "./home with spaces")
        .args(["--local-only", "seed", "--status"]);
    let text = String::from_utf8(text.output().unwrap().stdout).unwrap();
    assert!(text.contains(problem), "{text}");

    pod.ok(&["remove", &ids[0]]);
    assert_eq!(pod.ready().get("problems"), None);
}

#[test]
fn errors_do_not_enable_sharing_and_stale_status_is_ignored() {
    let pod = Home::new();
    for args in [
        &["get", "invalid"][..],
        &["get", "invalid", "--seed", "--no-seed"],
        &["get", "invalid", "--discoverable"],
        &["seed", "--stop", "--background"],
        &["seed", "--status", "--report", "missing"],
        &["seed", "--background", "demo/tiny"],
        &["seed", "--background", "--discoverable"],
    ] {
        assert!(!pod.run(args).status.success());
    }
    let dir = pod.0.path().join("home with spaces/data/seeder");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("status.json"), b"stale").unwrap();
    assert_eq!(pod.ok(&["seed", "--status"])["state"], "stopped");
    pod.ok(&["seed", "--background"]);
    pod.ready();
    pod.ok(&["seed", "--stop"]);
    assert_eq!(pod.ok(&["seed", "--stop"])["state"], "stopped");
}

#[test]
fn list_does_not_interrupt_a_peer_and_stop_works_during_a_handoff() {
    let home = Home::new();
    home.ok(&["seed", "--background"]);
    let ready = home.ready();
    assert_eq!(home.ok(&["list"]), serde_json::json!([]));
    let after = home.ok(&["seed", "--status"]);
    assert_eq!(after["state"], "sharing");
    assert_eq!(after["address"], ready["address"]);

    // Simulate a long-running CLI transfer waiting on the same home.
    let path = home
        .0
        .path()
        .join("home with spaces/data/seeder/request.lock");
    let request = fs::File::options()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    request.lock().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while home.ok(&["seed", "--status"])["state"] != "paused" {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(40));
    }
    home.ok(&["seed", "--stop"]);
    drop(request);
    assert_eq!(home.ok(&["seed", "--status"])["state"], "stopped");
}

#[test]
fn a_locked_home_refuses_to_launch_and_a_later_attempt_can_succeed() {
    let home = Home::new();
    let paths = tornad_client::Paths::at(&home.0.path().join("home with spaces"));
    let client = tornad_client::Client::open_as(paths, true, "test studio").unwrap();
    let output = home.run(&["seed", "--background"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(home.ok(&["seed", "--status"])["state"], "stopped");
    drop(client);
    home.ok(&["seed", "--background"]);
    home.ready();
}

#[test]
fn captured_output_closes_while_the_seeder_keeps_running() {
    let home = Home::new();
    let mut launch = home.command(&["seed", "--background"]);
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(launch.output());
    });
    let output = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("the background process kept the caller's output pipes open")
        .unwrap();
    assert!(output.status.success());
    let start: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(home.ready()["pid"], start["data"]["pid"]);
}

#[cfg(windows)]
#[test]
fn repeated_windows_handoffs() {
    for _ in 0..15 {
        two_downloads_are_reseeded_after_the_original_peer_stops();
    }
}

#[test]
fn verbose_worker_exposes_diagnostics_only_on_request() {
    let home = Home::new();
    let started = home.ok(&["seed", "--background", "--verbose"]);
    assert_eq!(started["webrtc"], serde_json::json!([]));
    let regular = home.ready();
    assert!(regular.get("webrtc").is_none());
    let verbose = home.ok(&["--verbose", "seed", "--status"]);
    assert_eq!(verbose["pid"], regular["pid"]);
    assert_eq!(verbose["webrtc"], serde_json::json!([]));
    home.ok(&["seed", "--stop"]);
    home.ok(&["seed", "--background"]);
    home.ready();
    let again = home.run(&["seed", "--background", "--verbose"]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("--stop"));
    assert!(
        home.ok(&["seed", "--status", "--verbose"])
            .get("webrtc")
            .is_none()
    );
}
