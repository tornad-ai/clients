//! Terminal adapter for the shared tornad client library.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
mod args;
mod background;
mod output;
mod render;

use args::{Cli, Command, SourceCommand};
use clap::Parser;
use std::io::{IsTerminal, Write};
use tornad_client::{Client, ContentId, DownloadOptions, Paths, Source};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(log_filter(cli.verbose, seeds(&cli.command)))
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();
    if let Err(e) = run(&cli).await {
        let _ = if cli.json {
            writeln!(
                std::io::stderr(),
                "{}",
                serde_json::json!({"v":1,"error":{"message":e.to_string()}})
            )
        } else {
            writeln!(std::io::stderr(), "Error: {e:#}")
        };
        std::process::exit(1);
    }
}
async fn run(cli: &Cli) -> anyhow::Result<()> {
    let paths = match &cli.home {
        Some(home) => Paths::at(home),
        None => Paths::platform()?,
    };
    if let Command::Source {
        action: SourceCommand::Keygen { out },
    } = &cli.command
    {
        let secret = tornad_client::create_source_key(out)?;
        let key = ContentId::from_bytes(tornad_client::public_key(&secret));
        return output::result(
            &serde_json::json!({ "public_key": key, "key_file": out }),
            &format!(
                "Created {}. Keep it private and back it up offline.\nPublic key: {key}\n",
                out.display()
            ),
            cli.json,
        );
    }
    let service = background::Service::new(&paths);
    let access = match &cli.command {
        Command::SeedWorker { discoverable } => {
            return service
                .run(paths, cli.local_only, *discoverable, cli.verbose > 0)
                .await;
        }
        Command::Seed { status: true, .. } => return service.show(cli.json, cli.verbose > 0),
        Command::Seed { stop: true, .. } => return service.stop(cli.json).await,
        Command::Seed {
            background: true,
            discoverable,
            ..
        } => {
            return service
                .start(cli, *discoverable)
                .await?
                .print(cli.json, cli.verbose > 0);
        }
        Command::UploadLimit { limit: None } => {
            return print_upload_limit(paths.upload_limit()?, false, cli.json);
        }
        Command::List => {
            let entries = paths.installed()?;
            return output::result(&entries, &render::installed(&entries), cli.json);
        }
        Command::Get { .. }
        | Command::Query(_)
        | Command::Info { .. }
        | Command::Search { .. }
        | Command::Sync { .. }
        | Command::Login { .. }
        | Command::Source { .. }
        | Command::Push { .. }
        | Command::Mirror { .. }
        | Command::Remove { .. }
        // A running worker hands over the home, then reads the new limit when it resumes.
        | Command::UploadLimit { .. } => service.foreground(cli).await?,
        _ => None,
    };
    let mut client = Client::open(paths, cli.local_only)?;
    if cli.verbose > 0 && !cli.local_only && seeds(&cli.command) {
        let mut samples = client.observe_browser();
        let json = cli.json;
        tokio::spawn(async move {
            while let Some(sample) = samples.recv().await {
                output::browser(&sample, json);
            }
        });
    }
    let progress = output::Progress::new(cli.json);
    match &cli.command {
        Command::Source { action } => {
            match action {
                SourceCommand::List | SourceCommand::Keygen { .. } => {}
                SourceCommand::Invite { name } => {
                    let i = client.invitation(name)?;
                    return output::result(
                        &i,
                        &format!(
                            "{}\n{}\nVerify this key independently: {}\n",
                            i.preview.as_ref().unwrap_or(&i.url),
                            i.uri,
                            i.key
                        ),
                        cli.json,
                    );
                }
                SourceCommand::Join { link } => {
                    let i = tornad_client::parse_invite(link)?;
                    if !client
                        .sources()
                        .iter()
                        .any(|s| s.name == i.name && s.public_key == i.key && s.enabled)
                    {
                        client.add_source(Source {
                            name: i.name.clone(),
                            public_key: i.key,
                            enabled: true,
                            priority: 100,
                        })?;
                    }
                    client.sync(Some(&i.name),|e|progress.event(e)).await.map_err(|e|anyhow::anyhow!("source saved, sync failed ({e}). Retry with tornad --source {} sync",i.name))?;
                }
                SourceCommand::Submit {
                    name,
                    model,
                    key_file,
                } => {
                    let path = match key_file {
                        Some(path) => path.clone(),
                        None => client.publisher_key(name, false)?,
                    };
                    let release = client.submit_release(name, model, &path).await?;
                    return output::result(
                        &release,
                        &format!(
                            "{}: {}\nKeep a provider online with tornad seed.\n",
                            if release.created {
                                "Submitted for review"
                            } else {
                                "Already submitted"
                            },
                            release.url
                        ),
                        cli.json,
                    );
                }
                SourceCommand::Replicate {
                    models,
                    max_bytes,
                    once,
                } => {
                    if cli.home.is_none() {
                        anyhow::bail!("choose a dedicated --home for this seedbox");
                    }
                    loop {
                        let pass = client.replicate(models, *max_bytes, |e| progress.event(e));
                        let result = tokio::select! { result=pass=>result, ()=shutdown_signal()=>return Ok(()) };
                        if *once {
                            let count = result?;
                            return output::result(
                                &count,
                                &format!("{count} new installations\n"),
                                cli.json,
                            );
                        }
                        result?;
                        let mut quit = false;
                        let wait = async {
                            tokio::select! {()=shutdown_signal()=>quit=true,()=tokio::time::sleep(std::time::Duration::from_secs(900))=>() }
                        };
                        client
                            .seed_with_discovery(&[], None, true, wait, |e| progress.event(e))
                            .await?;
                        if quit {
                            return Ok(());
                        }
                    }
                }
                SourceCommand::Publish {
                    name,
                    key_file,
                    report,
                    directory,
                    license,
                    serve,
                    providers,
                } => {
                    let managed;
                    let key_file = match key_file {
                        Some(path) => path,
                        None => {
                            managed = client.publisher_key(name, true)?;
                            &managed
                        }
                    };
                    let signed = if let Some(dir) = directory {
                        client
                            .publish_directory(name, key_file, dir, license.as_deref(), |e| {
                                progress.event(e)
                            })
                            .await?
                    } else {
                        let secret = tornad_client::read_source_key(key_file)?;
                        let providers = providers.iter().map(|p| p.parse()).collect::<Result<
                            Vec<ContentId>,
                            _,
                        >>(
                        )?;
                        let path = report
                            .as_ref()
                            .ok_or_else(|| anyhow::anyhow!("supply --directory or --report"))?;
                        client
                            .publish_source(name, &secret, path, &providers)
                            .await?
                    };

                    let p = &signed.pointer;
                    let invitation = client.invitation(name)?;
                    let key = invitation.key;
                    let link = invitation.preview.unwrap_or(invitation.url);
                    let action = if *serve {
                        "Sharing until Ctrl-C."
                    } else if report.is_some() {
                        "Keep this home online with tornad seed --report <report>."
                    } else {
                        "Keep this home online with tornad seed."
                    };
                    output::result(
                        p,
                        &format!(
                            "Published {name}: catalog {}, sequence {}\n{action}\n{link}\nBack up the signing key offline.\nShare this command with readers after verifying the public key:\n  tornad source add {name} {key} --sync\n",
                            p.catalog, p.seq
                        ),
                        cli.json,
                    )?;
                    if *serve {
                        client
                            .seed(&[], report.as_deref(), shutdown_signal(), |e| {
                                progress.event(e)
                            })
                            .await?;
                    }
                    return Ok(());
                }
                SourceCommand::Add {
                    name,
                    key,
                    priority,
                    sync,
                } => {
                    let public_key = key.parse()?;
                    if !(*sync
                        && client
                            .sources()
                            .iter()
                            .any(|s| s.name == *name && s.public_key == public_key && s.enabled))
                    {
                        client.add_source(Source {
                            name: name.clone(),
                            public_key,
                            enabled: true,
                            priority: *priority,
                        })?;
                    }
                    if *sync {
                        client.sync(Some(name), |e|progress.event(e)).await.map_err(|e| {
                            anyhow::anyhow!("source saved, sync failed ({e}). Retry with tornad --source {name} sync")
                        })?;
                    }
                }
                SourceCommand::Remove { name } => client.remove_source(name)?,
                SourceCommand::Enable { name } => client.enable_source(name, true)?,
                SourceCommand::Disable { name } => client.enable_source(name, false)?,
                SourceCommand::Priority { name, value } => {
                    client.prioritize_source(name, *value)?
                }
            }
            let sources = client.source_views()?;
            output::result(&sources, &render::sources(&sources), cli.json)?;
        }
        Command::Search { query } | Command::Query(query) => {
            let hits = client.search(&query.join(" "), cli.source.as_deref())?;
            output::result(&hits, &render::search(&hits), cli.json)?;
            if matches!(&cli.command, Command::Query(_))
                && !cli.json
                && !hits.is_empty()
                && std::io::stdin().is_terminal()
                && std::io::stdout().is_terminal()
            {
                eprint!(
                    "Download into tornad's managed model directory — choose 1–{} (Enter cancels): ",
                    hits.len()
                );
                std::io::stderr().flush()?;
                let mut choice = String::new();
                std::io::stdin().read_line(&mut choice)?;
                if choice.trim().is_empty() {
                    return Ok(());
                }
                let selected: usize = choice.trim().parse()?;
                let hit = selected
                    .checked_sub(1)
                    .and_then(|i| hits.get(i))
                    .ok_or_else(|| anyhow::anyhow!("choose a number from the displayed results"))?;
                let installed = client
                    .get_until(
                        &hit.id.share_id(),
                        Some(&hit.source),
                        &[],
                        None,
                        shutdown_signal(),
                        |e| progress.event(e),
                    )
                    .await?;
                drop(client);
                service.after_download(cli, access, &installed).await?;
                output::result(
                    &installed,
                    &format!("{}\n", installed.path.display()),
                    cli.json,
                )?;
            }
        }
        Command::Info { model } => {
            let hit = client.info(model, cli.source.as_deref())?;
            output::result(&hit, &render::info(&hit), cli.json)?;
        }
        Command::Get {
            model,
            include,
            output,
            from,
            no_seed,
            seed,
            discoverable,
        } => {
            // A new installation can resolve a name in one step. Hashes and explicit peers
            // keep their offline behavior and never trigger a source sync.
            if !cli.local_only
                && from.is_empty()
                && matches!(
                    model.parse::<tornad_client::ModelRef>(),
                    Ok(tornad_client::ModelRef::Name(..))
                )
            {
                let views = client.source_views()?;
                let mut active = views
                    .iter()
                    .filter(|s| s.enabled && cli.source.as_ref().is_none_or(|name| name == &s.name))
                    .peekable();
                if active.peek().is_some() && active.all(|s| s.sequence.is_none()) {
                    client
                        .sync(cli.source.as_deref(), |e| progress.event(e))
                        .await?;
                }
            }
            let options = DownloadOptions {
                only: cli.source.as_deref(),
                from,
                output: output.as_deref(),
                files: (!include.is_empty()).then_some(include.as_slice()),
                shared: if *no_seed {
                    Some(false)
                } else if *seed || *discoverable {
                    Some(true)
                } else {
                    None
                },
            };
            let installed = client
                .download(model, options, shutdown_signal(), |e| progress.event(e))
                .await?;
            drop(client);
            if let (Some(files), false) = (render::part(&installed), cli.json) {
                eprintln!(
                    "{files} installed. Use get --include \"*\" for the rest. Catalogs count only complete models as shared."
                );
            }
            // A worker up to 0.3.0 expects every file, and calls this model damaged.
            if installed.files.is_some()
                && installed.shared == Some(true)
                && access.as_ref().is_some_and(|access| access.other_version)
            {
                progress.event(tornad_client::Event::Warning {
                    message: format!(
                        "{OTHER_SEEDER} not share a part of a model. {RESTART_SEEDER}"
                    ),
                });
            }
            service.after_download(cli, access, &installed).await?;
            output::result(
                &installed,
                &format!("{}\n", installed.path.display()),
                cli.json,
            )?;
        }
        Command::Sync { packet, catalog } => {
            if let (Some(packet), Some(catalog)) = (packet, catalog) {
                let source = cli
                    .source
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("offline import requires --source"))?;
                let pointer = client.import_snapshot(
                    source,
                    &std::fs::read(packet)?,
                    &std::fs::read(catalog)?,
                )?;
                output::result(
                    &pointer,
                    &format!("Synced {source} (sequence {})\n", pointer.seq),
                    cli.json,
                )?;
            } else {
                client
                    .sync(cli.source.as_deref(), |e| progress.event(e))
                    .await?;
                output::result(&serde_json::json!({"synced":true}), "", cli.json)?;
            }
        }
        Command::Mirror { directory, report } => {
            let summary = client
                .mirror(directory, report, |e| progress.event(e))
                .await?;
            output::result(
                &summary,
                &format!(
                    "Mirrored {}, skipped {} already in the report, failed {}\n",
                    summary.mirrored, summary.skipped, summary.failed
                ),
                cli.json,
            )?;
        }
        Command::Login { site, name } => {
            let device = name
                .clone()
                .unwrap_or_else(|| format!("tornad on {}", hostname()));
            let json = cli.json;
            let credentials = client
                .login(site, &device, |code| {
                    if json {
                        progress.event(tornad_client::Event::Warning {
                            message: format!(
                                "approve {} at {}",
                                code.user_code, code.verification_uri_complete
                            ),
                        });
                    } else {
                        eprintln!(
                            "Open {} and check the code {}.\nWaiting for approval…",
                            code.verification_uri_complete, code.user_code
                        );
                        open_browser(&code.verification_uri_complete);
                    }
                })
                .await?;
            output::result(
                &serde_json::json!({"site": credentials.site, "namespace": credentials.namespace}),
                &format!(
                    "Signed in to {} as {}.\n",
                    credentials.site, credentials.namespace
                ),
                cli.json,
            )?;
        }
        Command::Push {
            report: Some(report),
            ..
        } => {
            let summary = client.push_report(report, |e| progress.event(e)).await?;
            output::result(
                &summary,
                &format!(
                    "Created {}, unchanged {}, refused {}\n",
                    summary.created, summary.unchanged, summary.failed
                ),
                cli.json,
            )?;
        }
        Command::Push {
            directory,
            name,
            license,
            no_share,
            ..
        } => {
            let directory = directory
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("give a model directory or --report"))?;
            let license = match license {
                Some(license) => Some(license.clone()),
                None if tornad_client::readme_license(directory).is_none()
                    && !cli.json
                    && std::io::stdin().is_terminal() =>
                {
                    eprint!(
                        "License of this model (such as apache-2.0, mit, cc-by-4.0 or other): "
                    );
                    std::io::stderr().flush()?;
                    let mut answer = String::new();
                    std::io::stdin().read_line(&mut answer)?;
                    Some(answer.trim().to_string()).filter(|l| !l.is_empty())
                }
                None => None,
            };
            let share = !*no_share;
            let until = async move {
                if share {
                    shutdown_signal().await;
                }
            };
            let mut model = String::new();
            let pushed = client
                .push(directory, name.as_deref(), license.as_deref(), until, |e| {
                    match &e {
                        tornad_client::Event::Published { id, .. } => model = id.clone(),
                        tornad_client::Event::Serving { id, .. } if !cli.json => {
                            if share {
                                eprintln!(
                                    "Sharing from this computer until Ctrl-C. Others can download it with:\n  tornad get tornad:{model} --from {id}"
                                );
                            }
                            return;
                        }
                        _ => {}
                    }
                    progress.event(e)
                })
                .await?;
            output::result(
                &pushed,
                if share { "Stopped sharing.\n" } else { "" },
                cli.json,
            )?;
        }
        Command::List => unreachable!("read directly from the registry"),
        Command::Remove { model } => {
            let removed = client.remove(model).await?;
            let what = if removed.models.is_empty() {
                "Cleared the stopped download"
            } else {
                "Removed installation"
            };
            output::result(
                &removed,
                &format!(
                    "{what}; {:.1} GB freed. Custom output directories were retained.\n",
                    removed.freed as f64 / 1e9
                ),
                cli.json,
            )?;
        }
        Command::UploadLimit { limit } => {
            let limit = limit.and_then(|limit| limit.0);
            client.set_upload_limit(limit)?;
            let restart = access.as_ref().is_some_and(|access| access.other_version);
            print_upload_limit(limit, restart, cli.json)?;
        }
        Command::SeedWorker { .. } => unreachable!("handled before opening the client"),
        Command::Seed {
            models,
            report,
            discoverable,
            ..
        } => {
            client
                .seed_with_discovery(
                    models,
                    report.as_deref(),
                    *discoverable,
                    shutdown_signal(),
                    |e| progress.event(e),
                )
                .await?;
        }
    }
    Ok(())
}

const OTHER_SEEDER: &str = "The background seeder comes from another version and may";
const RESTART_SEEDER: &str = "Run tornad seed --stop, then tornad seed --background.";
fn print_upload_limit(
    limit: Option<std::num::NonZeroU64>,
    restart: bool,
    json: bool,
) -> anyhow::Result<()> {
    let mut text = match limit {
        Some(limit) => format!(
            "Sharing uploads at most {} MB/s, for all peers together.\n",
            limit.get() as f64 / 1e6
        ),
        None => "Sharing has no upload limit.\n".into(),
    };
    let mut result = serde_json::json!({ "upload_limit": limit });
    if restart {
        text.push_str(&format!("{OTHER_SEEDER} ignore this. {RESTART_SEEDER}\n"));
        result["restart_needed"] = true.into();
    }
    output::result(&result, &text, json)
}

/// This computer's name for the device list on the site; generic when unknown.
fn hostname() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "this computer".into())
}
/// Best effort: the code and URL are printed either way.
fn open_browser(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
fn seeds(command: &Command) -> bool {
    matches!(
        command,
        Command::Seed { .. }
            | Command::SeedWorker { .. }
            | Command::Source {
                action: SourceCommand::Publish { serve: true, .. }
                    | SourceCommand::Replicate { once: false, .. }
            }
    )
}

fn log_filter(verbosity: u8, seeding: bool) -> &'static str {
    match verbosity {
        1 if !seeding => "info",
        0 | 1 => {
            "error,tornad=warn,tornad_client=warn,tornad_core=warn,tornad_catalog=warn,tornad_net=warn"
        }
        _ => "debug",
    }
}
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod logging_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    #[derive(Clone)]
    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn browser_stats_do_not_enable_third_party_logs() {
        for (verbosity, seeding, expected) in [
            (0, false, false),
            (1, false, true),
            (1, true, false),
            (2, true, true),
        ] {
            let output = Capture(Arc::default());
            let writer = output.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_env_filter(log_filter(verbosity, seeding))
                .with_ansi(false)
                .without_time()
                .with_writer(move || writer.clone())
                .finish();
            tracing::subscriber::with_default(subscriber, || {
                tracing::warn!(target:"n0_dns_resolver", "third-party-warning");
                tracing::error!(target:"n0_dns_resolver", "third-party-error");
                tracing::warn!(target:"tornad_client", "client-warning");
            });
            let bytes = output.0.lock().unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert_eq!(text.contains("third-party-warning"), expected);
            assert!(text.contains("third-party-error"));
            assert!(text.contains("client-warning"));
        }
    }
}
