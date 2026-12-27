#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Installing a part of a model, adding to it later, and sharing what is there.
use std::{collections::BTreeMap, path::Path, time::Duration};
use tornad_client::{
    Client, ContentId, DownloadOptions, Error, Event, Installed, Manifest, ModelFile, Paths,
};
use tornad_net::Node;

const README: &str = "README.md";
const Q4: &str = "model-Q4_K_M.gguf";
const Q6: &str = "model-Q6_K.gguf";
const CONFIG: &str = "vae/config.json";

/// A peer that offers one model with two builds of the same weights.
struct Origin {
    node: Option<Node>,
    _home: tempfile::TempDir,
    id: ContentId,
    contents: BTreeMap<&'static str, Vec<u8>>,
}
impl Origin {
    async fn new(large: usize) -> Self {
        let home = tempfile::tempdir().unwrap();
        let node = Node::open(home.path(), true).await.unwrap();
        let contents = BTreeMap::from([
            (README, b"# Demo".to_vec()),
            (Q4, vec![4; 128 * 1024]),
            (Q6, vec![6; large]),
            (CONFIG, b"{}".to_vec()),
        ]);
        let mut files = Vec::new();
        for (path, bytes) in &contents {
            files.push(ModelFile {
                path: (*path).into(),
                size: bytes.len() as u64,
                hash: node.import_bytes(bytes).await.unwrap(),
            });
        }
        let manifest = Manifest {
            v: 1,
            name: "Demo/Model".parse().unwrap(),
            version: "1".into(),
            license: "MIT".into(),
            description: String::new(),
            files,
            upstream: None,
        };
        let id = node.import_bytes(&manifest.bytes().unwrap()).await.unwrap();
        Self {
            node: Some(node),
            _home: home,
            id,
            contents,
        }
    }
    fn address(&self) -> String {
        self.node.as_ref().unwrap().address().unwrap()
    }
    async fn leave(&mut self) {
        self.node.take().unwrap().shutdown().await.unwrap();
    }
    fn hash(&self, path: &str) -> ContentId {
        ContentId::of(&self.contents[path])
    }
    async fn get(
        &self,
        client: &Client,
        files: Option<&[&str]>,
        output: Option<&Path>,
    ) -> Result<Installed, Error> {
        let files: Option<Vec<_>> = files.map(|f| f.iter().map(ToString::to_string).collect());
        let options = DownloadOptions {
            from: &[self.address()],
            output,
            files: files.as_deref(),
            ..DownloadOptions::default()
        };
        let id = self.id.share_id();
        let work = client.download(&id, options, std::future::pending(), |_| {});
        tokio::time::timeout(Duration::from_secs(60), work)
            .await
            .expect("the download never ends")
    }
    /// The folder has exactly these files, whole, and the registry says so.
    fn assert_files(&self, client: &Client, folder: &Path, expected: &[&str]) {
        for (path, bytes) in &self.contents {
            let found = std::fs::read(folder.join(path)).ok();
            let expected = expected.contains(path).then(|| bytes.clone());
            assert!(found == expected, "{path}");
        }
        let entries = client.list().unwrap();
        let entry = entries.iter().find(|entry| entry.path == folder).unwrap();
        let present: Vec<_> = entry.present().map(|file| file.path.as_str()).collect();
        assert_eq!(present, expected);
        let complete = expected.len() == self.contents.len();
        assert_eq!(entry.files.is_none(), complete);
    }
}
fn open(home: &Path) -> Client {
    Client::open(Paths::at(home), true).unwrap()
}
async fn stored(home: &Path, id: ContentId) -> bool {
    let node = Node::open(&home.join("data/node"), true).await.unwrap();
    let has = node.has(id).await.unwrap();
    node.shutdown().await.unwrap();
    has
}

#[tokio::test]
async fn a_part_of_a_model_grows_until_it_is_complete() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let registry = |name: &str| std::fs::read_to_string(home.path().join("data").join(name));

    let wrong = origin.get(&client, Some(&["*Q8*"]), None).await;
    assert!(wrong.unwrap_err().to_string().contains("matches *Q8*"));
    assert!(client.list().unwrap().is_empty());

    let entry = origin.get(&client, Some(&["*q4*"]), None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[Q4]);
    assert!(!stored(home.path(), origin.hash(Q6)).await);
    // A client up to 0.3.0 refuses the whole registry for a field that it does not know.
    let saved: serde_json::Value =
        serde_json::from_str(&registry("installed.json").unwrap()).unwrap();
    assert!(saved[0].get("path").is_some() && saved[0].get("files").is_none());
    assert_eq!(
        registry("installed-files.json")
            .unwrap()
            .matches(Q4)
            .count(),
        1
    );

    // Nothing chosen, as with `get --no-seed`: this must not start a large download.
    let entry = origin.get(&client, None, None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[Q4]);

    let added = [README, "vae/*"];
    let entry = origin.get(&client, Some(&added), None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[README, Q4, CONFIG]);

    let entry = origin.get(&client, Some(&["*"]), None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[README, Q4, Q6, CONFIG]);
    assert_eq!(client.list().unwrap().len(), 1);
    assert_eq!(registry("installed-files.json").unwrap(), "[]");
    origin.leave().await;
}

#[tokio::test]
async fn whole_models_leave_no_trace_of_a_choice() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let entry = origin.get(&client, None, None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[README, Q4, Q6, CONFIG]);
    assert!(!home.path().join("data/installed-files.json").exists());
    origin.leave().await;
}

#[tokio::test]
async fn a_chosen_folder_grows_and_never_loses_a_file_of_its_owner() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let folder = home.path().join("mine");
    let get = async |files: &[&str]| origin.get(&client, Some(files), Some(&folder)).await;
    let entry = get(&[Q4]).await.unwrap();
    assert!(!entry.managed);

    std::fs::write(folder.join(Q6), "notes").unwrap();
    let refused = get(&["*"]).await.unwrap_err().to_string();
    assert!(refused.contains("move it away"), "{refused}");
    assert_eq!(std::fs::read(folder.join(Q6)).unwrap(), b"notes");
    std::fs::remove_file(folder.join(Q6)).unwrap();
    origin.assert_files(&client, &folder, &[Q4]);

    // A crash after the move and before the registry. No one offers the file any more.
    std::fs::write(folder.join(Q6), &origin.contents[Q6]).unwrap();
    origin.leave().await;
    let options = DownloadOptions {
        output: Some(&folder),
        files: Some(&[Q6.into()]),
        ..DownloadOptions::default()
    };
    let id = origin.id.share_id();
    let entry = client.download(&id, options, std::future::pending(), |_| {});
    assert!(!entry.await.unwrap().managed);
    origin.assert_files(&client, &folder, &[Q4, Q6]);
}

#[tokio::test]
async fn a_partial_model_shares_what_it_has() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    origin.get(&client, Some(&["*Q4*"]), None).await.unwrap();
    origin.leave().await;

    let (ready, address) = tokio::sync::oneshot::channel();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (mut ready, mut warnings) = (Some(ready), Vec::new());
    let serving = client.seed(
        &[],
        None,
        async { drop(stopped.await) },
        |event| match event {
            Event::Serving { address, .. } => ready.take().unwrap().send(address).unwrap(),
            Event::Warning { message } => warnings.push(message),
            _ => {}
        },
    );
    let reading = async {
        let from = [address.await.unwrap()];
        let folder = tempfile::tempdir().unwrap();
        let reader = open(folder.path());
        let options = |files| DownloadOptions {
            from: &from,
            files: Some(files),
            ..DownloadOptions::default()
        };
        let id = origin.id.share_id();
        let (q4, q6) = ([Q4.to_string()], [Q6.to_string()]);
        let got = reader.download(&id, options(&q4), std::future::pending(), |_| {});
        let entry = got.await.unwrap();
        origin.assert_files(&reader, &entry.path, &[Q4]);
        let missing = reader.download(&id, options(&q6), std::future::pending(), |_| {});
        let refused = tokio::time::timeout(Duration::from_secs(1), missing).await;
        assert!(!matches!(refused, Ok(Ok(_))));
        origin.assert_files(&reader, &entry.path, &[Q4]);
        drop(stop);
    };
    let (served, ()) = tokio::join!(serving, reading);
    served.unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[tokio::test]
async fn stopping_an_addition_keeps_the_model_and_discard_frees_the_rest() {
    let (mut origin, home) = (
        Origin::new(64 * 1024 * 1024).await,
        tempfile::tempdir().unwrap(),
    );
    let client = open(home.path());
    let entry = origin.get(&client, Some(&[Q4]), None).await.unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let mut stop = Some(stop);
    let options = DownloadOptions {
        from: &[origin.address()],
        files: Some(&["*".into()]),
        ..DownloadOptions::default()
    };
    let id = origin.id.share_id();
    let adding = client.download(&id, options, async { drop(stopped.await) }, |event| {
        if let Event::Progress { name, bytes } = event
            && name == Q6
            && bytes > 0
            && let Some(stop) = stop.take()
        {
            stop.send(()).unwrap();
        }
    });
    assert!(matches!(adding.await, Err(Error::Cancelled)));
    origin.assert_files(&client, &entry.path, &[Q4]);

    assert!(stored(home.path(), origin.hash(README)).await);
    assert!(client.discard(origin.id).await.unwrap().models.is_empty());
    assert!(!stored(home.path(), origin.hash(README)).await);
    for kept in [origin.id, origin.hash(Q4)] {
        assert!(stored(home.path(), kept).await);
    }
    origin.assert_files(&client, &entry.path, &[Q4]);
    // Still whole, and it can still grow.
    let entry = origin.get(&client, Some(&["*"]), None).await.unwrap();
    origin.assert_files(&client, &entry.path, &[README, Q4, Q6, CONFIG]);
    origin.leave().await;
}

#[tokio::test]
async fn removing_frees_a_file_that_another_folder_does_not_have() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let part = origin.get(&client, Some(&["*Q4*"]), None).await.unwrap();
    // Another version with the same files, complete.
    let mut manifest = part.manifest.clone();
    manifest.version = "2".into();
    let bytes = manifest.bytes().unwrap();
    let node = origin.node.as_ref().unwrap();
    let second = node.import_bytes(&bytes).await.unwrap().share_id();
    let from = [origin.address()];
    let whole = client.get(&second, None, &from, None, |_| {});
    whole.await.unwrap();
    origin.leave().await;

    client.remove(&second).await.unwrap();
    assert!(!stored(home.path(), origin.hash(Q6)).await);
    assert!(stored(home.path(), origin.hash(Q4)).await);
    origin.assert_files(&client, &part.path, &[Q4]);
    client.remove(&origin.id.share_id()).await.unwrap();
    assert!(!stored(home.path(), origin.hash(Q4)).await);
    assert!(client.list().unwrap().is_empty());
    assert!(!part.path.exists());
}

#[tokio::test]
async fn an_unreadable_choice_is_an_error_and_an_old_one_is_ignored() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let entry = origin.get(&client, Some(&["*Q4*"]), None).await.unwrap();
    origin.leave().await;
    let path = home.path().join("data/installed-files.json");
    let saved = std::fs::read_to_string(&path).unwrap();
    for damaged in ["", "{}", &saved.replace(Q4, "other.gguf")] {
        std::fs::write(&path, damaged).unwrap();
        assert!(client.list().is_err(), "{damaged}");
    }
    // An older client removed the model and does not know this file.
    let other = saved.replace(&origin.id.to_string(), &ContentId::of(b"gone").to_string());
    std::fs::write(&path, other).unwrap();
    assert!(client.list().unwrap()[0].files.is_none());
    std::fs::write(&path, saved).unwrap();
    origin.assert_files(&client, &entry.path, &[Q4]);
}

/// An export takes the file out of the store before the model is installed.
#[tokio::test]
async fn an_addition_that_fails_at_the_end_can_be_freed() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let folder = origin.get(&client, Some(&[Q4]), None).await.unwrap().path;
    let options = DownloadOptions {
        from: &[origin.address()],
        files: Some(&[Q6.into()]),
        ..DownloadOptions::default()
    };
    let id = origin.id.share_id();
    let adding = client.download(&id, options, std::future::pending(), |event| {
        if matches!(event, Event::Finished { name } if name == Q6) {
            std::fs::write(folder.join(Q6), "notes").unwrap();
        }
    });
    let refused = adding.await.unwrap_err().to_string();
    assert!(refused.contains("created during the download"), "{refused}");
    origin.leave().await;
    let anchor = |path| {
        let hash = origin.hash(path).to_string();
        home.path().join("data/node/exports").join(hash)
    };
    assert!(anchor(Q6).exists());

    client.discard(origin.id).await.unwrap();
    assert!(!anchor(Q6).exists() && !stored(home.path(), origin.hash(Q6)).await);
    assert!(anchor(Q4).exists() && stored(home.path(), origin.hash(Q4)).await);
    assert_eq!(std::fs::read(folder.join(Q6)).unwrap(), b"notes");
    let left = std::fs::read_dir(home.path().join("data/node/unclaimed")).unwrap();
    assert_eq!(left.count(), 0);
}

#[tokio::test]
async fn an_addition_goes_to_the_same_folder_each_time() {
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let first = origin.get(&client, Some(&[Q4]), None).await.unwrap().path;
    let second = home.path().join("second");
    let other = origin.get(&client, Some(&[Q4]), Some(&second)).await;
    other.unwrap();
    for _ in 0..2 {
        let entry = origin.get(&client, Some(&[Q6]), None).await.unwrap();
        assert_eq!(entry.path, first);
        assert_eq!(client.list().unwrap()[0].path, first);
    }
    origin.assert_files(&client, &first, &[Q4, Q6]);
    origin.assert_files(&client, &second, &[Q4]);
    origin.leave().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_in_the_folder_is_refused_but_the_folder_can_be_one() {
    use std::os::unix::fs::symlink;
    let (mut origin, home) = (Origin::new(256 * 1024).await, tempfile::tempdir().unwrap());
    let client = open(home.path());
    let folder = origin.get(&client, Some(&[Q4]), None).await.unwrap().path;
    let (moved, shared) = (home.path().join("moved"), home.path().join("shared"));
    std::fs::rename(&folder, &moved).unwrap();
    symlink(&moved, &folder).unwrap();
    std::fs::create_dir(&shared).unwrap();
    symlink(&shared, folder.join("vae")).unwrap();

    let refused = origin.get(&client, Some(&["vae/*"]), None).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("is not a folder"), "{refused}");
    assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 0);
    origin.assert_files(&client, &folder, &[Q4]);

    std::fs::remove_file(folder.join("vae")).unwrap();
    origin.get(&client, Some(&["*"]), None).await.unwrap();
    origin.assert_files(&client, &folder, &[README, Q4, Q6, CONFIG]);
    assert!(folder.is_symlink());
    assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 4);
    origin.leave().await;
}
