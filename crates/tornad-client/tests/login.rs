#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A config directory that cannot hold the token must fail before a code is shown: the site
//! hands the token out once, so failing after approval would lose it.
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use tornad_client::{Client, Paths};

#[tokio::test]
async fn login_refuses_an_unwritable_config_before_asking_the_site() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("tornad");
    let client = Client::open(Paths::at(&root), true).unwrap();
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o555)).unwrap();

    let mut shown = false;
    // Port 9 is closed, so reaching the network would fail with a different error.
    let result = client
        .login("http://127.0.0.1:9", "test", |_| shown = true)
        .await;
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o755)).unwrap();

    let error = result.unwrap_err().to_string();
    assert!(error.contains("cannot save the sign-in"), "{error}");
    assert!(!shown);
}
