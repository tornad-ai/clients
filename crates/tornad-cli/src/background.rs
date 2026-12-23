//! Per-home background seeding. The OS releases all locks on exit, including
//! after a crash. Status is diagnostic only: no PID is ever used for signalling.
use crate::{
    args::{Cli, Command},
    output, shutdown_signal,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, TryLockError},
    path::PathBuf,
    process,
    time::{Duration, Instant},
};
use tokio::time::sleep;
use tornad_client::{BrowserStats, Client, Event, Paths};

const POLL: Duration = Duration::from_millis(250);
const WAIT: Duration = Duration::from_secs(15);
const OWNER: &str = "the background seeder (tornad seed --stop)";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Starting,
    Sharing,
    Paused,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Status {
    state: Phase,
    pid: u32,
    // Replacing the program leaves the old worker running. Up to 0.2.0 it does not say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    local_only: bool,
    discoverable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    // Direct loopback transfers need a port. Never persist public network addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    webrtc: Option<Vec<BrowserStats>>,
    /// What sharing left out. The worker has no terminal to warn on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    problems: Vec<String>,
}

impl Status {
    pub fn print(mut self, json: bool, verbose: bool) -> Result<()> {
        if !verbose {
            self.webrtc = None;
        } else if !json {
            match &self.webrtc {
                Some(samples) if samples.is_empty() => eprintln!("No browser uploads recorded."),
                Some(samples) => {
                    for sample in samples {
                        output::browser(sample, false);
                    }
                }
                None => eprintln!("To record browser uploads, restart the worker with --verbose."),
            }
        }
        let state = match self.state {
            Phase::Starting => "Preparing shared models",
            Phase::Sharing => "Sharing eligible models",
            Phase::Paused => "Waiting for a foreground command",
        };
        let mode = if self.local_only {
            "local only"
        } else if self.discoverable {
            "public listing enabled"
        } else {
            "public listing off"
        };
        let endpoint = self
            .endpoint
            .as_ref()
            .map(|id| format!("Endpoint: {id}\n"))
            .unwrap_or_default();
        let problems: String = self.problems.iter().map(|p| format!("{p}\n")).collect();
        output::result(
            &self,
            &format!("{state} ({mode}).\n{endpoint}{problems}Stop with tornad seed --stop.\n"),
            json,
        )
    }

    fn check(&self, local_only: bool, discoverable: bool) -> Result<()> {
        ensure!(
            self.local_only == local_only && self.discoverable == discoverable,
            "background seeder has different network settings; run tornad seed --stop first"
        );
        Ok(())
    }
}

fn stopped(json: bool, paused: bool) -> Result<()> {
    let text = if paused {
        "Automatic sharing is paused. Resume with tornad seed --background.\n"
    } else {
        "No background seeder running. New downloads share automatically.\n"
    };
    output::result(
        &serde_json::json!({"state":"stopped", "auto_seed": !paused}),
        text,
        json,
    )
}

// A detached worker must never keep the caller's pipes open. Redirecting
// stdio alone on Windows still copies other inheritable handles to the child.
struct Worker {
    pid: u32,
    #[cfg(windows)]
    child: win_custody::Process,
    #[cfg(not(windows))]
    child: process::Child,
}

impl Worker {
    #[cfg(windows)]
    fn spawn(cmd: process::Command) -> Result<Self> {
        // No inherited handles. DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP.
        let child = win_custody::Launch::new(cmd.get_program())
            .args(cmd.get_args())
            .create_no_window(false)
            .creation_flags(0x0000_0008 | 0x0000_0200)
            .spawn()?;
        Ok(Self {
            pid: child.pid()?,
            child,
        })
    }

    #[cfg(not(windows))]
    fn spawn(mut cmd: process::Command) -> Result<Self> {
        use process::Stdio;
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            pid: child.id(),
            child,
        })
    }

    fn exited(&mut self) -> Result<bool> {
        #[cfg(windows)]
        let code = self.child.exit_code()?;
        #[cfg(not(windows))]
        let code = self.child.try_wait()?;
        Ok(code.is_some())
    }

    #[cfg(windows)]
    fn abort(self) {
        let _ = self.child.terminate(1);
        let _ = self.child.wait(Some(WAIT));
    }

    #[cfg(not(windows))]
    fn abort(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Windows can briefly deny MoveFileEx while a reader is closing the old
// snapshot. Reuse the completed temporary file so readers always see complete
// JSON. Even a permanent access denial costs at most 155 ms of backoff.
fn status_retry_delay(windows: bool, code: Option<i32>, attempt: usize) -> Option<Duration> {
    if !windows || !matches!(code, Some(5 | 32 | 33)) {
        return None;
    }
    [5, 10, 20, 40, 80]
        .get(attempt)
        .copied()
        .map(Duration::from_millis)
}

fn replace_status(
    mut pending: tempfile::TempPath,
    destination: &std::path::Path,
    mut wait: impl FnMut(Duration),
) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match pending.persist(destination) {
            Ok(()) => return Ok(()),
            Err(failure) => {
                let Some(delay) =
                    status_retry_delay(cfg!(windows), failure.error.raw_os_error(), attempt)
                else {
                    return Err(failure.error);
                };
                pending = failure.path;
                wait(delay);
                attempt += 1;
            }
        }
    }
}

pub(crate) struct Service(PathBuf);

// Keep the request visible until the foreground client and its store have dropped.
// The worker and the foreground command can never own the turn at the same time.
pub(crate) struct Access {
    /// The worker comes from another version of the program, which may ignore a new setting.
    pub other_version: bool,
    _turn: File,
    _request: File,
}

fn held(file: &File) -> Result<bool> {
    match file.try_lock_shared() {
        Ok(()) => {
            file.unlock()?;
            Ok(false)
        }
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

async fn wait_for(mut ready: impl FnMut() -> Result<bool>) -> Result<()> {
    let deadline = Instant::now() + WAIT;
    while !ready()? {
        ensure!(
            Instant::now() < deadline,
            "timed out waiting for background seeder; check tornad seed --status"
        );
        sleep(Duration::from_millis(40)).await;
    }
    Ok(())
}

async fn acquire(file: File) -> Result<File> {
    wait_for(|| match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e.into()),
    })
    .await?;
    Ok(file)
}

impl Service {
    pub fn new(paths: &Paths) -> Self {
        Self(paths.data.join("seeder"))
    }

    fn file(&self, name: &str) -> Result<File> {
        Ok(File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.0.join(name))?)
    }

    fn running(&self) -> Result<bool> {
        Ok(self.0.try_exists()? && held(&self.file("worker.lock")?)?)
    }

    fn status(&self) -> Result<Option<Status>> {
        if !self.running()? {
            return Ok(None);
        }
        let status =
            fs::read(self.0.join("status.json")).context("seeder is starting, retry shortly")?;
        Ok(Some(
            serde_json::from_slice(&status)
                .context("could not read seeder status, retry shortly")?,
        ))
    }

    fn save(&self, status: &Status) -> Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(&self.0)?;
        serde_json::to_writer(&mut f, status)?;
        self.commit_status(f)
    }

    fn commit_status(&self, file: tempfile::NamedTempFile) -> Result<()> {
        replace_status(
            file.into_temp_path(),
            &self.0.join("status.json"),
            std::thread::sleep,
        )?;
        Ok(())
    }

    pub fn show(&self, json: bool, verbose: bool) -> Result<()> {
        match self.status()? {
            Some(status) => status.print(json, verbose),
            None => stopped(json, self.paused()?),
        }
    }

    fn paused(&self) -> Result<bool> {
        self.0.join("paused").try_exists().map_err(Into::into)
    }

    pub async fn stop(&self, json: bool) -> Result<()> {
        fs::create_dir_all(&self.0)?;
        let _control = acquire(self.file("control.lock")?).await?;
        let _stop = acquire(self.file("stop.lock")?).await?;
        // Ask the worker to stop even if persisting the preference fails.
        let saved = self.file("paused");
        wait_for(|| Ok(!self.running()?)).await?;
        saved.context("worker stopped but could not save the pause")?;
        stopped(json, true)
    }

    pub async fn foreground(&self, cli: &Cli) -> Result<Option<Access>> {
        let Some(status) = self.status()? else {
            return Ok(None);
        };
        ensure!(
            cli.local_only == status.local_only,
            "use the seeder's network mode or run tornad seed --stop first"
        );
        if matches!(
            cli.command,
            Command::Get {
                discoverable: true,
                ..
            }
        ) {
            status.check(cli.local_only, true)?;
        }
        let request = acquire(self.file("request.lock")?).await?;
        let turn = acquire(self.file("turn.lock")?).await?;
        Ok(Some(Access {
            other_version: status.version.as_deref() != Some(VERSION),
            _request: request,
            _turn: turn,
        }))
    }

    pub async fn start(&self, cli: &Cli, discoverable: bool) -> Result<Status> {
        ensure!(
            !(cli.local_only && discoverable),
            "public listings require public discovery"
        );
        fs::create_dir_all(&self.0)?;
        let _control = acquire(self.file("control.lock")?).await?;
        self.resume(cli, discoverable).await
    }

    async fn resume(&self, cli: &Cli, discoverable: bool) -> Result<Status> {
        let status = self.launch(cli, discoverable).await?;
        if self.paused()? {
            fs::remove_file(self.0.join("paused"))?;
        }
        Ok(status)
    }

    async fn launch(&self, cli: &Cli, discoverable: bool) -> Result<Status> {
        if let Some(status) = self.status()? {
            status.check(cli.local_only, discoverable)?;
            ensure!(
                cli.verbose == 0 || status.webrtc.is_some(),
                "background diagnostics are off; run tornad seed --stop first"
            );
            return Ok(status);
        }
        // Invalidate a prior session before the new worker can take the liveness
        // lock. A reused PID must never acknowledge a stale status after a reboot.
        self.commit_status(tempfile::NamedTempFile::new_in(&self.0)?)?;
        let mut cmd = process::Command::new(std::env::current_exe()?);
        if let Some(home) = &cli.home {
            cmd.arg("--home").arg(home);
        }
        if cli.local_only {
            cmd.arg("--local-only");
        }
        if cli.verbose > 0 && matches!(cli.command, Command::Seed { .. }) {
            cmd.arg("--verbose");
        }
        cmd.arg("seed-worker");
        if discoverable {
            cmd.arg("--discoverable");
        }
        let mut child = Worker::spawn(cmd)?;
        // Acknowledge only after the child owns the home. Verification can take
        // minutes, so the 'sharing' transition is reported separately by --status.
        let started = wait_for(|| {
            if child.exited()? {
                bail!("background seeder exited; run tornad seed in the foreground for details");
            }
            Ok(self
                .status()
                .is_ok_and(|s| s.is_some_and(|s| s.pid == child.pid)))
        })
        .await;
        if let Err(e) = started {
            child.abort();
            return Err(e);
        }
        self.status()?
            .context("background seeder stopped during startup")
    }

    /// Hand the library back before asking a worker to open it. An explicit
    /// stop during a transfer wins over automatic startup.
    pub async fn after_download(
        &self,
        cli: &Cli,
        access: Option<Access>,
        installed: &tornad_client::Installed,
    ) -> Result<()> {
        let existing = access.is_some();
        drop(access);
        if installed.shared != Some(true) {
            if !cli.json {
                eprintln!("Excluded from sharing. Use get --seed to share this model.");
            }
            return Ok(());
        }
        let discoverable = matches!(
            cli.command,
            Command::Get {
                discoverable: true,
                ..
            }
        );
        let explicit = discoverable || matches!(cli.command, Command::Get { seed: true, .. });
        let result = self
            .ensure_sharing(cli, existing, explicit, discoverable)
            .await;
        match result {
            Ok(true) if !cli.json => eprintln!(
                "Sharing in the background. Use tornad seed --stop to pause, or get --no-seed to exclude a model."
            ),
            Ok(false) if !cli.json => {
                eprintln!("Automatic sharing paused. Resume with tornad seed --background.")
            }
            Ok(_) => {}
            Err(e) if explicit => bail!(
                "Downloaded to {} but sharing could not start: {e}",
                installed.path.display()
            ),
            Err(e) => output::Progress::new(cli.json).event(Event::Warning {
                message: format!("Download complete. Could not start background sharing: {e}"),
            }),
        }
        Ok(())
    }

    async fn ensure_sharing(
        &self,
        cli: &Cli,
        existing: bool,
        explicit: bool,
        discoverable: bool,
    ) -> Result<bool> {
        fs::create_dir_all(&self.0)?;
        let _control = acquire(self.file("control.lock")?).await?;
        if self.paused()? && (!explicit || existing) {
            return Ok(false);
        }
        if self.running()? {
            return Ok(true);
        }
        self.resume(cli, discoverable).await?;
        Ok(true)
    }

    pub async fn run(
        &self,
        paths: Paths,
        local_only: bool,
        discoverable: bool,
        verbose: bool,
    ) -> Result<()> {
        #[cfg(unix)]
        rustix::process::setsid()?;
        let _worker = acquire(self.file("worker.lock")?).await?;
        let signals = Signals {
            stop: self.file("stop.lock")?,
            request: self.file("request.lock")?,
        };
        let mut status = Status {
            state: Phase::Starting,
            pid: process::id(),
            version: Some(VERSION.into()),
            webrtc: verbose.then(Vec::new),
            local_only,
            discoverable,
            endpoint: None,
            address: None,
            problems: Vec::new(),
        };
        let shutdown = shutdown_signal();
        tokio::pin!(shutdown);
        loop {
            let turn = self.file("turn.lock")?;
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                ready = signals.take_turn(&turn) => if !ready? { return Ok(()); }
            }
            let mut client = Client::open_as(paths.clone(), local_only, OWNER)?;
            let mut samples = verbose.then(|| client.observe_browser());
            status.state = Phase::Starting;
            self.save(&status)?;
            let mut action = Ok(Action::Stop);
            let error = std::cell::Cell::new(None);
            let current = std::cell::RefCell::new(&mut status);
            let refresh = || {
                let Some(rx) = &mut samples else { return };
                let mut status = current.borrow_mut();
                if let Some(recent) = &mut status.webrtc
                    && collect_samples(recent, rx)
                {
                    // A failed diagnostic write must not interrupt seeding.
                    let _ = self.save(&status);
                }
            };
            let until = async {
                tokio::select! {
                    _ = &mut shutdown => {},
                    next = signals.wait(&error, refresh) => action = next,
                }
            };
            client
                .seed_with_discovery(&[], None, discoverable, until, |event| {
                    let mut status = current.borrow_mut();
                    match event {
                        Event::Serving { id, address } => {
                            status.state = Phase::Sharing;
                            status.endpoint = Some(id);
                            status.address = local_only.then_some(address);
                            error.set(self.save(&status).err());
                        }
                        // Later warnings are about the network, not about a model.
                        Event::Warning { message } if status.state == Phase::Starting => {
                            status.problems.push(message);
                        }
                        _ => {}
                    }
                })
                .await?;
            drop(client);
            if matches!(action?, Action::Stop) {
                return Ok(());
            }
            status.state = Phase::Paused;
            if let Some(recent) = &mut status.webrtc {
                recent.clear();
            }
            status.endpoint = None;
            status.address = None;
            status.problems.clear();
            self.save(&status)?;
            drop(turn);
        }
    }
}

// One latest sample per session, bounded even under rapid reconnects.
fn collect_samples(
    recent: &mut Vec<BrowserStats>,
    rx: &mut tokio::sync::mpsc::Receiver<BrowserStats>,
) -> bool {
    let mut changed = false;
    for _ in 0..rx.max_capacity() {
        let Ok(sample) = rx.try_recv() else { break };
        recent.retain(|s| s.session != sample.session);
        if recent.len() == 8 {
            recent.remove(0);
        }
        recent.push(sample);
        changed = true;
    }
    changed
}

enum Action {
    Stop,
    Pause,
}

struct Signals {
    stop: File,
    request: File,
}

impl Signals {
    // A transfer can hold the turn for hours. Remain responsive to stop while
    // we wait, including when another transfer immediately follows the first.
    async fn take_turn(&self, turn: &File) -> Result<bool> {
        loop {
            if held(&self.stop)? {
                return Ok(false);
            }
            if !held(&self.request)? {
                match turn.try_lock() {
                    Ok(()) => return Ok(true),
                    Err(TryLockError::WouldBlock) => {}
                    Err(TryLockError::Error(e)) => return Err(e.into()),
                }
            }
            sleep(POLL).await;
        }
    }

    async fn wait(
        &self,
        error: &std::cell::Cell<Option<anyhow::Error>>,
        mut refresh: impl FnMut(),
    ) -> Result<Action> {
        loop {
            if let Some(e) = error.take() {
                return Err(e);
            }
            if held(&self.stop)? {
                return Ok(Action::Stop);
            }
            if held(&self.request)? {
                return Ok(Action::Pause);
            }
            refresh();
            sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_retains_only_the_latest_sample_of_eight_recent_sessions() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let mut recent = Vec::new();
        assert!(!collect_samples(&mut recent, &mut rx));
        for session in 1..=9 {
            tx.try_send(BrowserStats {
                session,
                ..Default::default()
            })
            .unwrap();
        }
        tx.try_send(BrowserStats {
            session: 2,
            closed: true,
            ..Default::default()
        })
        .unwrap();
        assert!(collect_samples(&mut recent, &mut rx));
        assert_eq!(
            recent.iter().map(|s| s.session).collect::<Vec<_>>(),
            [3, 4, 5, 6, 7, 8, 9, 2]
        );
        assert!(recent.last().unwrap().closed);
        assert!(!collect_samples(&mut recent, &mut rx));
    }

    #[test]
    fn only_transient_windows_status_conflicts_have_a_bounded_retry() {
        for code in [5, 32, 33] {
            assert_eq!(
                status_retry_delay(true, Some(code), 0),
                Some(Duration::from_millis(5))
            );
            assert_eq!(
                status_retry_delay(true, Some(code), 4),
                Some(Duration::from_millis(80))
            );
            assert_eq!(status_retry_delay(true, Some(code), 5), None);
        }
        assert_eq!(status_retry_delay(false, Some(5), 0), None);
        assert_eq!(status_retry_delay(true, Some(2), 0), None);
        assert_eq!(status_retry_delay(true, None, 0), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_reader_blocking_replacement_sees_the_old_snapshot_until_close() -> std::io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let home = tempfile::tempdir()?;
        let path = home.path().join("status.json");
        fs::write(&path, b"old")?;
        // Simulate a scanner holding a reader without FILE_SHARE_DELETE.
        let mut reader = Some(File::options().read(true).share_mode(1).open(&path)?);
        let pending = tempfile::NamedTempFile::new_in(home.path())?.into_temp_path();
        fs::write(&pending, b"new")?;
        replace_status(pending, &path, |_| {
            assert_eq!(fs::read(&path).ok().as_deref(), Some(b"old".as_slice()));
            drop(reader.take());
        })?;
        assert!(reader.is_none());
        assert_eq!(fs::read(path)?, b"new");
        Ok(())
    }

    #[test]
    fn reusing_a_worker_requires_the_same_network_and_public_listing_choice() {
        let local = Status {
            state: Phase::Sharing,
            pid: 1,
            version: None,
            webrtc: None,
            local_only: true,
            discoverable: false,
            endpoint: None,
            address: None,
            problems: Vec::new(),
        };
        assert!(local.check(true, false).is_ok());
        assert!(local.check(false, false).is_err());
        let public = Status {
            local_only: false,
            ..local
        };
        assert!(public.check(false, false).is_ok());
        assert!(public.check(false, true).is_err());
    }
}
