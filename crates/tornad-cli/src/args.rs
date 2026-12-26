use clap::{Parser, Subcommand};
use std::{num::NonZeroU64, path::PathBuf};

#[derive(Parser)]
#[command(
    name = "tornad",
    version,
    about = "Find, download and share AI models over iroh"
)]
pub(crate) struct Cli {
    #[arg(
        long,
        global = true,
        help = "Emit versioned JSON results and progress events"
    )]
    pub json: bool,
    #[arg(
        long,
        global = true,
        env = "TORNAD_HOME",
        help = "Use an isolated configuration and data directory"
    )]
    pub home: Option<PathBuf>,
    #[arg(long, global = true, help = "Restrict resolution to this source")]
    pub source: Option<String>,
    #[arg(
        long,
        global = true,
        help = "Disable public endpoint discovery and relays (direct addresses only)"
    )]
    pub local_only: bool,
    /// Show browser upload statistics. Use -vv for full dependency logs.
    #[arg(short='v', long, action=clap::ArgAction::Count, global=true)]
    pub verbose: u8,
    #[command(subcommand)]
    pub command: Command,
}
#[derive(Subcommand)]
pub(crate) enum Command {
    /// Search local catalogs; run sync first to refresh them.
    Search {
        #[arg(required=true, num_args=1..)]
        query: Vec<String>,
    },
    /// Show a model manifest and its source and providers.
    Info { model: String },
    /// Download, verify and share a model in the background. Retry to resume.
    Get {
        model: String,
        /// Get only the files that match, such as "*Q4*". Repeat it for more. Files that are
        /// already installed stay. "*" gets the rest of a model.
        #[arg(long, value_name = "PATTERN")]
        include: Vec<String>,
        /// Keep this content ID out of the shared set, including on future downloads.
        #[arg(long, conflicts_with_all = ["seed", "discoverable"])]
        no_seed: bool,
        /// Resume background sharing and re-enable a previously excluded model.
        #[arg(long)]
        seed: bool,
        /// Let supported catalogs list this endpoint publicly while sharing.
        #[arg(long, conflicts_with = "local_only")]
        discoverable: bool,
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
        #[arg(
            long,
            help = "Provider endpoint id or JSON address; repeat for fallback"
        )]
        from: Vec<String>,
    },
    /// Refresh signed catalogs, or import an offline signed packet and snapshot.
    Sync {
        #[arg(long, requires = "catalog")]
        packet: Option<PathBuf>,
        #[arg(long, requires = "packet")]
        catalog: Option<PathBuf>,
    },
    /// Manage trusted catalog publishers.
    Source {
        #[command(subcommand)]
        action: SourceCommand,
    },
    #[command(hide = true)]
    SeedWorker {
        #[arg(long)]
        discoverable: bool,
    },
    /// Share eligible models until Ctrl-C or manage this home's background seeder.
    Seed {
        #[arg(conflicts_with = "control")]
        models: Vec<String>,
        /// Resume automatic sharing in this home. Stop with seed --stop.
        #[arg(long, group = "control")]
        background: bool,
        /// Check the background seeder without interrupting it.
        #[arg(long, group = "control", conflicts_with = "discoverable")]
        status: bool,
        /// Stop the worker and keep automatic seeding paused until resumed.
        #[arg(long, group = "control", conflicts_with = "discoverable")]
        stop: bool,
        /// Let catalog indexers list this endpoint ID publicly for the models reported.
        #[arg(long)]
        discoverable: bool,
        #[arg(
            long,
            conflicts_with = "control",
            help = "Also share the models of a tornad mirror report"
        )]
        report: Option<PathBuf>,
    },
    /// Show or set how much sharing may upload, for all peers together.
    UploadLimit {
        /// Megabytes per second, such as 2.5, or off. Omit it to show the current limit.
        #[arg(value_parser = upload_limit)]
        limit: Option<UploadLimit>,
    },
    /// List completed local installations.
    List,
    /// Mirror Hugging Face snapshots (`<author>/<repo>`) into the store and a JSONL report.
    /// Files are hard-linked, so --home must be on the same volume. Reruns resume.
    Mirror {
        directory: PathBuf,
        #[arg(long, help = "JSONL report to append to")]
        report: PathBuf,
    },
    /// Sign in from the browser so push can publish under your namespace.
    Login {
        #[arg(
            long,
            default_value = "https://beta.tornad.ai",
            help = "Site to publish to"
        )]
        site: String,
        #[arg(
            long,
            help = "Device name shown on the site [default: tornad on <hostname>]"
        )]
        name: Option<String>,
    },
    /// Publish a model directory and keep sharing it until Ctrl-C, or publish a mirror report.
    Push {
        #[arg(required_unless_present = "report")]
        directory: Option<PathBuf>,
        #[arg(
            long,
            help = "namespace/model [default: <your namespace>/<directory name>]"
        )]
        name: Option<String>,
        #[arg(
            long,
            help = "License id, such as apache-2.0 or other, when the README has none"
        )]
        license: Option<String>,
        #[arg(long, help = "Publish now and stop, without sharing")]
        no_share: bool,
        #[arg(
            long,
            conflicts_with_all = ["directory", "name", "license"],
            help = "Publish every entry of a tornad mirror report (admin)"
        )]
        report: Option<PathBuf>,
    },
    /// Remove a model and its cached files; folders chosen with -o and files of other models stay.
    Remove { model: String },
    #[command(external_subcommand)]
    Query(Vec<String>),
}
/// Bytes per second, or None to lift the limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UploadLimit(pub Option<NonZeroU64>);

fn upload_limit(text: &str) -> Result<UploadLimit, &'static str> {
    if text == "off" {
        return Ok(UploadLimit(None));
    }
    // Refuse it here: a running worker has already paused when the client checks it again.
    text.parse::<f64>()
        .ok()
        .filter(|megabytes| megabytes.is_finite())
        .and_then(|megabytes| NonZeroU64::new((megabytes * 1e6).round() as u64))
        .filter(|limit| limit.get() >= tornad_client::MIN_UPLOAD_LIMIT)
        .map(|limit| UploadLimit(Some(limit)))
        .ok_or("expected megabytes per second, such as 2.5 and at least 0.1, or off")
}

#[derive(Subcommand)]
pub(crate) enum SourceCommand {
    /// Print the HTTPS and native links for an existing source.
    Invite {
        name: String,
    },
    /// Trust a verified invitation and sync only that source.
    Join {
        link: String,
    },
    /// Submit an existing model to the connected site for review.
    Submit {
        name: String,
        model: String,
        #[arg(long, env = "TORNAD_SOURCE_KEY_FILE")]
        key_file: Option<PathBuf>,
    },
    /// Follow selected models from the official source in a dedicated seedbox home.
    Replicate {
        #[arg(required = true)]
        models: Vec<String>,
        /// Total logical size limit across installed versions, in bytes.
        #[arg(long)]
        max_bytes: u64,
        /// Run one sync and download pass without starting the seeder.
        #[arg(long)]
        once: bool,
    },
    List,
    /// Create a source signing key (mode 0600) and print its public key.
    Keygen {
        #[arg(
            long,
            help = "Key file to create; an existing file is never overwritten"
        )]
        out: PathBuf,
    },
    /// Sign a team directory or mirror report, and announce the catalog on the DHT.
    Publish {
        /// Local alias for the source, added to this home if needed.
        name: String,
        #[arg(
            long,
            env = "TORNAD_SOURCE_KEY_FILE",
            help = "Signing key (default: managed per source in this home)",
            required_unless_present = "directory"
        )]
        key_file: Option<PathBuf>,
        #[arg(
            long,
            required_unless_present = "directory",
            conflicts_with = "directory",
            help = "tornad mirror report listing the models"
        )]
        report: Option<PathBuf>,
        /// A folder containing one directory per model. The alias becomes the namespace.
        #[arg(long, conflicts_with = "providers")]
        directory: Option<PathBuf>,
        /// Default license for models whose README does not declare one.
        #[arg(long, requires = "directory")]
        license: Option<String>,
        /// Stay online and serve eligible models until Ctrl-C.
        #[arg(long)]
        serve: bool,
        #[arg(
            long = "provider",
            help = "Endpoint id serving the catalog, repeatable [default: this node]"
        )]
        providers: Vec<String>,
    },
    Add {
        name: String,
        key: String,
        /// Fetch and verify this source immediately.
        #[arg(long)]
        sync: bool,
        #[arg(long, default_value_t = 100)]
        priority: u32,
    },
    Remove {
        name: String,
    },
    Enable {
        name: String,
    },
    Disable {
        name: String,
    },
    Priority {
        name: String,
        value: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_limits_are_megabytes_per_second_or_off() {
        for (text, expected) in [
            ("2.5", Some(2_500_000)),
            ("0.1", Some(100_000)),
            ("40", Some(40_000_000)),
            ("off", None),
        ] {
            assert_eq!(
                upload_limit(text),
                Ok(UploadLimit(expected.and_then(NonZeroU64::new)))
            );
        }
        for bad in ["", "0", "0.05", "-1", "inf", "nan", "2.5MB", "none"] {
            assert!(upload_limit(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn login_defaults_to_the_beta_catalog_and_accepts_independent_sites() {
        for (args, expected) in [
            (vec!["tornad", "login"], "https://beta.tornad.ai"),
            (
                vec!["tornad", "login", "--site", "https://catalog.example"],
                "https://catalog.example",
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, Command::Login { site, .. } if site == expected));
        }
        assert!(Cli::try_parse_from(["tornad", "login", "--site"]).is_err());
    }
}
