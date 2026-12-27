//! One task owns the tornad client for the whole app run. It shares the store in the
//! background and answers the window's requests.
//!
//! Reads (search, lists) are answered while sharing or a download runs. A download, a sync or
//! a removal opens the store, so sharing pauses during it. Configuration changes wait for the
//! running download, then apply. Cancel stops a running download or drops a queued one.
use crate::links::official;
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot};
use tornad_client::{
    Client, DownloadOptions, Event, Installed, ModelDetail, Paths, Removed, SearchHit, SourceView,
};

/// Name written in the home lock, so the CLI can say who holds it.
const OWNER: &str = "tornad studio";
/// Window event carrying every client [`Event`].
pub const EVENT: &str = "tornad://event";
/// Window event carrying the new [`Status`] whenever it changes.
pub const STATUS: &str = "tornad://status";

type Reply<T> = oneshot::Sender<Result<T, String>>;

/// A request from a window command.
pub enum Request {
    Repository(String, Reply<crate::publishing::Repository>),
    Publish(
        String,
        std::path::PathBuf,
        String,
        Reply<crate::publishing::Repository>,
    ),
    Connect(Reply<String>),
    Submit(String, String, Reply<tornad_client::Published>),
    Search(String, Option<String>, Reply<Vec<SearchHit>>),
    Info(String, Reply<ModelDetail>),
    Release(tornad_client::ContentId, Reply<ModelDetail>),
    Installed(Reply<Vec<Installed>>),
    Sources(Reply<Vec<SourceView>>),
    SeederUrls(Reply<Vec<String>>),
    Status(Reply<Status>),
    Remove(String, Reply<Removed>),
    /// The model, whether only the official source can name it, and the files to get.
    Install(String, bool, Vec<String>, Reply<Installed>),
    /// Free what a stopped download left. Installed files stay.
    Discard(tornad_client::ContentId, Reply<Removed>),
    Cancel(String, Reply<()>),
    Sync(Reply<()>),
    AddSource(String, String, Reply<()>),
    EnableSource(String, bool, Reply<()>),
    PrioritizeSource(String, u32, Reply<()>),
    SetSharing(bool, Reply<()>),
    SetModelSharing(tornad_client::ContentId, bool, Reply<()>),
}

/// What the tray and the window show about the background work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    /// Sharing is switched on.
    pub sharing: bool,
    /// Whether public iroh discovery and relays are disabled.
    pub local_only: bool,
    /// Endpoint id while the node is online and serving.
    pub serving: Option<String>,
    /// Why the client cannot run, such as the home being used by the CLI.
    pub error: Option<String>,
    /// What the last sharing run left out, or why it stopped by itself.
    pub problems: Vec<String>,
}

/// Whether a seeder event says what this run leaves out. The seeder says so before it serves.
/// Later warnings, such as a missed report, are about the network.
fn leaves_out(status: &Status, event: &Event) -> bool {
    status.serving.is_none() && matches!(event, Event::Warning { .. })
}

/// Status once sharing stopped by itself: the reason first, then what this run left out.
fn status_stopped(status: &Status, reason: String, left_out: Vec<String>) -> Status {
    let known = match status.serving {
        Some(_) => status.problems.clone(),
        None => left_out,
    };
    Status {
        sharing: false,
        serving: None,
        problems: std::iter::once(reason).chain(known).collect(),
        ..status.clone()
    }
}

/// Status after a change that may repair what was left out. The next run lists what remains.
/// When sharing stopped, no run follows, so the reason stays. It comes first.
fn status_changed(status: &Status) -> Status {
    let mut next = status.clone();
    next.problems.truncate(if next.sharing { 0 } else { 1 });
    next
}

/// Status after a seeder event. Pure, so the mapping is tested without a window. `left_out`
/// holds what this run leaves out until the list is complete.
pub fn status_after(status: &Status, left_out: &mut Vec<String>, event: &Event) -> Status {
    let mut next = status.clone();
    match event {
        Event::Serving { id, .. } => {
            next.serving = Some(id.clone());
            next.problems = std::mem::take(left_out);
        }
        Event::Warning { message } if leaves_out(status, event) => left_out.push(message.clone()),
        Event::Warning { .. }
        | Event::Started { .. }
        | Event::Progress { .. }
        | Event::Cached { .. }
        | Event::Finished { .. }
        | Event::Synced { .. }
        | Event::Published { .. } => {}
    }
    next
}

/// The client reports progress every 8 KiB, about 12,000 events a second on a LAN, which
/// floods the window until it stops repainting. A file's progress passes ten times a second;
/// every other event passes, and `finished` marks the file complete whatever was dropped.
#[derive(Default)]
pub struct Throttle(HashMap<String, Instant>);
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
impl Throttle {
    /// Whether `event` should reach the window.
    pub fn pass(&mut self, event: &Event, now: Instant) -> bool {
        match event {
            Event::Progress { name, .. } => match self.0.get(name) {
                Some(last) if now.duration_since(*last) < PROGRESS_EVERY => false,
                _ => {
                    self.0.insert(name.clone(), now);
                    true
                }
            },
            Event::Finished { name } | Event::Cached { name } => {
                self.0.remove(name);
                true
            }
            _ => true,
        }
    }
}

/// Handle held by the window commands.
pub struct Daemon(mpsc::Sender<Request>);
impl Daemon {
    /// Send a request and wait for its answer.
    pub async fn ask<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Result<T, String> {
        let (tx, rx) = oneshot::channel();
        self.0
            .send(request(tx))
            .await
            .map_err(|_| "tornad studio is shutting down".to_string())?;
        rx.await
            .map_err(|_| "the request was dropped".to_string())?
    }
}

/// Start the task on its own thread and runtime. Read the preference under the home lock.
pub fn start(app: AppHandle) -> std::io::Result<Daemon> {
    let (tx, rx) = mpsc::channel(32);
    // block_on, unlike spawn, does not need the future to be Send: the client futures hold
    // borrows that rustc cannot prove Send for every lifetime (rust-lang/rust#102211).
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("tornad-daemon".into())
        .spawn(move || runtime.block_on(run(app, rx)))?;
    Ok(Daemon(tx))
}

struct State {
    last_link_sync: std::cell::Cell<Option<Instant>>,
    app: AppHandle,
    status: Arc<Mutex<Status>>,
    /// What the current sharing run leaves out, until it serves.
    left_out: std::cell::RefCell<Vec<String>>,
}
impl State {
    fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
    fn update(&self, change: impl FnOnce(&Status) -> Status) {
        let next = match self.status.lock() {
            Ok(mut status) => {
                let next = change(&status);
                if next == *status {
                    return;
                }
                *status = next.clone();
                next
            }
            Err(_) => return,
        };
        crate::tray::show_status(&self.app, &next);
        let _ = self.app.emit(STATUS, &next);
    }
    /// Client event callback: forward to the window.
    fn emitter(&self) -> impl FnMut(Event) + use<> {
        let app = self.app.clone();
        let mut throttle = Throttle::default();
        move |event| {
            if throttle.pass(&event, Instant::now()) {
                let _ = app.emit(EVENT, &event);
            }
        }
    }
    /// Seeder event callback: fold into the status and forward the rest. What a run leaves out
    /// stays in the status. As a notice, it would come back each time sharing resumes.
    fn seeder_emitter(&self) -> impl FnMut(Event) {
        let mut forward = self.emitter();
        self.left_out.take();
        move |event| {
            self.update(|s| status_after(s, &mut self.left_out.borrow_mut(), &event));
            if !leaves_out(&self.status(), &event) {
                forward(event);
            }
        }
    }
}

async fn run(app: AppHandle, mut rx: mpsc::Receiver<Request>) {
    let state = State {
        last_link_sync: std::cell::Cell::new(None),
        left_out: std::cell::RefCell::default(),
        app,
        status: Arc::new(Mutex::new(Status::default())),
    };
    let mut client: Option<Client> = None;
    let mut queue: VecDeque<Request> = VecDeque::new();
    loop {
        if client.is_none() {
            client = open(&state);
        }
        let Some(open_client) = client.as_mut() else {
            // The home is busy or broken: answer with the reason until a retry succeeds.
            match rx.recv().await {
                Some(Request::Status(reply)) => drop(reply.send(Ok(state.status()))),
                Some(request) => refuse(request, &state.status().error.unwrap_or_default()),
                None => return,
            }
            continue;
        };
        let next = match queue.pop_front() {
            Some(request) => request,
            None => {
                let sharing = state.status().sharing;
                let (stop, stopped) = oneshot::channel::<()>();
                let emit = state.seeder_emitter();
                let shared: &Client = open_client;
                let seeding = async move {
                    if sharing {
                        shared
                            .seed(
                                &[],
                                None,
                                async {
                                    let _ = stopped.await;
                                },
                                emit,
                            )
                            .await
                    } else {
                        let _ = stopped.await;
                        Ok(())
                    }
                };
                match busy(
                    shared,
                    &state,
                    seeding,
                    Some(stop),
                    None,
                    &mut rx,
                    &mut queue,
                )
                .await
                {
                    Busy::Closed => return,
                    Busy::Done(Err(e)) => {
                        let message = format!("Sharing stopped: {e}");
                        let left_out = state.left_out.take();
                        state.update(|s| status_stopped(s, message.clone(), left_out));
                        let _ = state.app.emit(EVENT, &Event::Warning { message });
                    }
                    Busy::Done(Ok(())) | Busy::Interrupted => {}
                }
                state.update(|s| Status {
                    serving: None,
                    ..s.clone()
                });
                continue;
            }
        };
        if !write(open_client, next, &state, &mut rx, &mut queue).await {
            return;
        }
    }
}

fn open(state: &State) -> Option<Client> {
    let home = std::env::var_os("TORNAD_HOME")
        .filter(|p| !p.is_empty())
        .map_or_else(Paths::platform, |p| Ok(Paths::at(std::path::Path::new(&p))));
    let local = std::env::args().any(|a| a == "--local-only");
    let result = home
        .and_then(|paths| Client::open_as(paths, local, OWNER))
        .map_err(|e| e.to_string());
    let sharing = result.as_ref().is_ok_and(|client| {
        client.background_sharing().unwrap_or_else(|_| {
            tracing::warn!("Sharing paused because the saved preference could not be read");
            false
        })
    });
    state.update(|s| Status {
        sharing,
        error: result.as_ref().err().cloned(),
        local_only: local,
        ..s.clone()
    });
    // Also initialize the menu when the saved state already matches the default.
    crate::tray::show_status(&state.app, &state.status());
    result.ok()
}

enum Busy<T> {
    Done(T),
    Interrupted,
    Closed,
}

/// Drive `work` while answering reads. Other requests are queued; when `stop` is given, the
/// first one also stops `work`, which is then awaited so its node shuts down cleanly.
/// `cancel` names the model `work` installs; a Cancel for it stops `work` the same way.
async fn busy<T>(
    client: &Client,
    state: &State,
    work: impl Future<Output = T>,
    mut stop: Option<oneshot::Sender<()>>,
    mut cancel: Option<(&str, oneshot::Sender<()>)>,
    rx: &mut mpsc::Receiver<Request>,
    queue: &mut VecDeque<Request>,
) -> Busy<T> {
    tokio::pin!(work);
    loop {
        tokio::select! {
            result = &mut work => return Busy::Done(result),
            request = rx.recv() => {
                let Some(request) = request else {
                    if let Some(stop) = stop.take() {
                        let _ = stop.send(());
                        let _ = (&mut work).await;
                    }
                    return Busy::Closed;
                };
                let request = match request {
                    // A transfer already has exclusive use of the store. A pause must
                    // survive a restart even if that transfer is still running.
                    Request::SetSharing(on, reply) if stop.is_none() => {
                        set_sharing(client, state, on, reply);
                        continue;
                    }
                    Request::Cancel(model, reply) => {
                        if cancel.as_ref().is_some_and(|(running, _)| *running == model) {
                            if let Some((_, fire)) = cancel.take() {
                                let _ = fire.send(());
                            }
                        } else {
                            drop_queued(queue, &model);
                        }
                        let _ = reply.send(Ok(()));
                        continue;
                    }
                    other => other,
                };
                if let Some(request) = read(client, state, request) {
                    queue.push_back(request);
                    if let Some(stop) = stop.take() {
                        let _ = stop.send(());
                        let _ = (&mut work).await;
                        return Busy::Interrupted;
                    }
                }
            }
        }
    }
}

const MISSING_RELEASE: &str =
    "This version is missing from the signed catalog. New releases can take a few minutes.";

// Check the cooldown before interrupting the seeder for a network operation.
fn may_refresh(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(30))
}

fn cached_release(
    client: &Client,
    id: tornad_client::ContentId,
) -> Result<Option<ModelDetail>, String> {
    let alias = official(client.sources())?;
    match client.info(&id.share_id(), Some(&alias)) {
        Ok(detail) => Ok(Some(detail)),
        Err(tornad_client::Error::Domain(_)) => Ok(None),
        Err(_) => Err("Cannot read the Tornad catalog. Try updating it.".into()),
    }
}

/// Answer a read at once, or hand the request back.
fn read(client: &Client, state: &State, request: Request) -> Option<Request> {
    match request {
        Request::Status(reply) => drop(reply.send(Ok(state.status()))),
        Request::Repository(name, reply) => {
            answer(reply, crate::publishing::repository_info(client, &name))
        }
        Request::Search(query, source, reply) => {
            answer(reply, client.search(&query, source.as_deref()))
        }
        Request::Info(model, reply) => answer(reply, client.info(&model, None)),
        Request::Release(id, reply) => match cached_release(client, id) {
            Ok(None) if state.status().local_only => {
                drop(reply.send(Err("This version is unavailable offline.".into())))
            }
            Ok(None) if may_refresh(state.last_link_sync.get(), Instant::now()) => {
                return Some(Request::Release(id, reply));
            }
            Ok(None) => drop(reply.send(Err(MISSING_RELEASE.into()))),
            Ok(Some(detail)) => drop(reply.send(Ok(detail))),
            Err(e) => drop(reply.send(Err(e))),
        },
        Request::Installed(reply) => answer(reply, client.list()),
        Request::Sources(reply) => answer(reply, client.source_views()),
        Request::SeederUrls(reply) => answer(reply, client.seeder_urls()),
        other => return Some(other),
    }
    None
}

/// Run a request that needs the store or the configuration. Returns false once the app quits.
async fn write(
    client: &mut Client,
    request: Request,
    state: &State,
    rx: &mut mpsc::Receiver<Request>,
    queue: &mut VecDeque<Request>,
) -> bool {
    let request = match read(client, state, request) {
        Some(request) => request,
        None => return true,
    };
    match request {
        Request::Release(id, reply) => {
            let work = async {
                let alias = official(client.sources())?;
                state.last_link_sync.set(Some(Instant::now()));
                client
                    .sync(Some(&alias), state.emitter())
                    .await
                    .map_err(|_| "Could not update the Tornad catalog. Check your connection.")?;
                state.update(status_changed);
                cached_release(client, id)?.ok_or_else(|| MISSING_RELEASE.to_string())
            };
            match busy(client, state, work, None, None, rx, queue).await {
                Busy::Done(result) => drop(reply.send(result)),
                Busy::Closed => return false,
                Busy::Interrupted => {}
            }
        }
        Request::Install(model, pinned, files, reply) => {
            let source = if pinned {
                match official(client.sources()) {
                    Ok(alias) => Some(alias),
                    Err(e) => {
                        let _ = reply.send(Err(e));
                        return true;
                    }
                }
            } else {
                None
            };
            let (fire, fired) = oneshot::channel::<()>();
            let until = async {
                let _ = fired.await;
            };
            let options = DownloadOptions {
                only: source.as_deref(),
                files: Some(&files),
                ..DownloadOptions::default()
            };
            let work = client.download(&model, options, until, state.emitter());
            match busy(client, state, work, None, Some((&model, fire)), rx, queue).await {
                Busy::Done(result) => answer(reply, result),
                Busy::Interrupted => {}
                Busy::Closed => return false,
            }
        }
        Request::Repository(..) => {}
        Request::Publish(alias, root, license, reply) => {
            let result = async {
                let key = client.publisher_key(&alias, true)?;
                client
                    .publish_directory(&alias, &key, &root, Some(&license), state.emitter())
                    .await?;
                crate::publishing::repository_info(client, &alias)
            }
            .await;
            changed(state, reply, result);
        }
        Request::Connect(reply) => {
            let work = crate::publishing::login(client, &state.app);
            match busy(client, state, work, None, None, rx, queue).await {
                Busy::Done(result) => answer(reply, result),
                Busy::Closed => return false,
                Busy::Interrupted => {}
            }
        }
        Request::Submit(alias, id, reply) => {
            answer(reply, crate::publishing::send(client, &alias, &id).await);
        }
        Request::Remove(model, reply) => changed(state, reply, client.remove(&model).await),
        Request::Discard(id, reply) => answer(reply, client.discard(id).await),
        Request::Cancel(model, reply) => {
            drop_queued(queue, &model);
            let _ = reply.send(Ok(()));
        }
        Request::Sync(reply) => {
            let work = client.sync(None, state.emitter());
            match busy(client, state, work, None, None, rx, queue).await {
                Busy::Done(result) => changed(state, reply, result),
                Busy::Interrupted => {}
                Busy::Closed => return false,
            }
        }
        Request::AddSource(name, key, reply) => {
            let result = key
                .parse()
                .map_err(tornad_client::Error::from)
                .and_then(|key| {
                    tornad_client::invite(&name, key)?;
                    client.add_source(tornad_client::Source {
                        name,
                        public_key: key,
                        enabled: true,
                        priority: 100,
                    })
                });
            answer(reply, result);
        }
        Request::EnableSource(name, enabled, reply) => {
            changed(state, reply, client.enable_source(&name, enabled));
        }
        Request::PrioritizeSource(name, priority, reply) => {
            answer(reply, client.prioritize_source(&name, priority));
        }
        Request::SetModelSharing(id, on, reply) => {
            changed(state, reply, client.set_model_sharing(id, on));
        }
        Request::SetSharing(on, reply) => set_sharing(client, state, on, reply),
        Request::Search(..)
        | Request::Status(..)
        | Request::Info(..)
        | Request::Installed(..)
        | Request::Sources(..)
        | Request::SeederUrls(..) => {}
    }
    true
}

fn set_sharing(client: &Client, state: &State, on: bool, reply: Reply<()>) {
    let saved = client.set_background_sharing(on);
    // Pause now even on a full disk. Never resume if we cannot persist the change.
    if !on || saved.is_ok() {
        state.update(|s| Status {
            sharing: on,
            problems: Vec::new(),
            ..s.clone()
        });
    }
    answer(reply, saved);
}

/// Answer queued installs of `model` as stopped and forget them.
fn drop_queued(queue: &mut VecDeque<Request>, model: &str) {
    let mut kept = VecDeque::with_capacity(queue.len());
    for request in queue.drain(..) {
        match request {
            Request::Install(queued, _, _, reply) if queued == model => {
                let _ = reply.send(Err(tornad_client::Error::Cancelled.to_string()));
            }
            other => kept.push_back(other),
        }
    }
    *queue = kept;
}

/// Answer a request that may have repaired what sharing left out. A download can come before
/// the next run, and would keep the repaired model on the list until it ends.
fn changed<T>(state: &State, reply: Reply<T>, result: Result<T, tornad_client::Error>) {
    if result.is_ok() {
        state.update(status_changed);
    }
    answer(reply, result);
}

fn answer<T>(reply: Reply<T>, result: Result<T, tornad_client::Error>) {
    let _ = reply.send(result.map_err(|e| e.to_string()));
}

fn refuse(request: Request, reason: &str) {
    let reason = reason.to_string();
    match request {
        Request::Publish(_, _, _, r) | Request::Repository(_, r) => drop(r.send(Err(reason))),
        Request::Connect(r) => drop(r.send(Err(reason))),
        Request::Submit(_, _, r) => drop(r.send(Err(reason))),
        Request::Search(_, _, r) => drop(r.send(Err(reason))),
        Request::Info(_, r) | Request::Release(_, r) => drop(r.send(Err(reason))),
        Request::Installed(r) => drop(r.send(Err(reason))),
        Request::Remove(_, r) | Request::Discard(_, r) => drop(r.send(Err(reason))),
        Request::Sources(r) => drop(r.send(Err(reason))),
        Request::SeederUrls(r) => drop(r.send(Err(reason))),
        Request::Status(r) => drop(r.send(Err(reason))),
        Request::Install(_, _, _, r) => drop(r.send(Err(reason))),
        Request::Sync(r)
        | Request::Cancel(_, r)
        | Request::AddSource(_, _, r)
        | Request::EnableSource(_, _, r)
        | Request::PrioritizeSource(_, _, r)
        | Request::SetModelSharing(_, _, r)
        | Request::SetSharing(_, r) => drop(r.send(Err(reason))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_link_refreshes_are_bounded() {
        let now = Instant::now();
        assert!(may_refresh(None, now));
        assert!(!may_refresh(Some(now), now + Duration::from_secs(29)));
        assert!(may_refresh(Some(now), now + Duration::from_secs(30)));
    }

    #[test]
    fn progress_passes_ten_times_a_second_per_file_and_endings_always_pass() {
        let mut throttle = Throttle::default();
        let start = Instant::now();
        let progress = |name: &str, bytes| Event::Progress {
            name: name.into(),
            bytes,
        };
        let passed = (0..1000u64)
            .filter(|n| {
                let at = start + Duration::from_micros(n * 1000);
                throttle.pass(&progress("a", n * 8192), at)
            })
            .count();
        assert_eq!(passed, 10, "one second of events");
        assert!(throttle.pass(&progress("b", 1), start + Duration::from_millis(999)));
        assert!(throttle.pass(&Event::Finished { name: "a".into() }, start));
        assert!(throttle.pass(&progress("a", 1), start + Duration::from_millis(999)));
    }
    #[test]
    fn a_seeding_run_reports_its_endpoint_and_what_it_left_out() {
        let warning = |message: &str| Event::Warning {
            message: message.into(),
        };
        let serving = Event::Serving {
            id: "abc".into(),
            address: "{}".into(),
        };
        let mut left_out = Vec::new();
        let idle = Status {
            sharing: true,
            problems: vec!["from the previous run".into()],
            ..Status::default()
        };
        // The previous list stays up while the files are checked again.
        let damaged = warning("team/A is damaged");
        let checking = status_after(&idle, &mut left_out, &damaged);
        assert_eq!(checking, idle);
        assert!(leaves_out(&checking, &damaged));
        let online = status_after(&checking, &mut left_out, &serving);
        assert_eq!(online.serving.as_deref(), Some("abc"));
        assert_eq!(online.problems, ["team/A is damaged"]);
        // These still reach the window as notices.
        for event in [
            warning("the indexer did not answer"),
            Event::Progress {
                name: "model.safetensors".into(),
                bytes: 10,
            },
        ] {
            assert_eq!(status_after(&online, &mut left_out, &event), online);
            assert!(!leaves_out(&online, &event));
        }
        // Once repaired, the next run clears the list.
        let next = status_after(&idle, &mut left_out, &serving);
        assert!(next.problems.is_empty());
    }
    #[test]
    fn a_repair_clears_the_list_but_not_the_reason_of_a_stop() {
        let list = |texts: &[&str]| texts.iter().map(ToString::to_string).collect::<Vec<_>>();
        let online = Status {
            sharing: true,
            serving: Some("abc".into()),
            problems: list(&["A is damaged"]),
            ..Status::default()
        };
        assert!(status_changed(&online).problems.is_empty());

        let stopped = status_stopped(&online, "disk full".into(), Vec::new());
        assert_eq!(stopped.problems, ["disk full", "A is damaged"]);
        assert!(!stopped.sharing && stopped.serving.is_none());
        // No run follows. Removing the damaged model must not hide why sharing is off.
        assert_eq!(status_changed(&stopped).problems, ["disk full"]);

        // It can also stop before it serves. The old list is then out of date.
        let checking = Status {
            serving: None,
            ..online
        };
        let stopped = status_stopped(&checking, "disk full".into(), list(&["B is damaged"]));
        assert_eq!(stopped.problems, ["disk full", "B is damaged"]);
    }
}
