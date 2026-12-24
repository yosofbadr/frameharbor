use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use frameharbor_core::{JobId, Kind, Layout};
use serde::Deserialize;

/// Copy camera cards to one or more drives and verify every file.
#[derive(Debug, Parser)]
#[command(name = "frameharbor", version, arg_required_else_help = true)]
pub struct Cli {
    /// Print JSON instead of text
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List mounted cards and drives
    Sources,
    /// Show what is on a card
    Scan {
        /// Card or folder to scan
        source: PathBuf,
        /// List every file
        #[arg(long)]
        files: bool,
    },
    /// Show where an ingest would put each file, without copying
    Plan {
        /// Card or folder to copy from
        source: PathBuf,
        #[command(flatten)]
        plan: PlanArgs,
        /// List every file with its destination
        #[arg(long)]
        files: bool,
    },
    /// Copy a card and verify every file
    ///
    /// Files are hashed with BLAKE3 while they are read, then read back from
    /// each destination and compared. Existing files are never replaced. Run
    /// the same ingest again to continue one that was interrupted.
    ///
    /// Each destination also gets an ASC MHL manifest with xxh64 hashes, in a
    /// folder called `ascmhl`, for other tools to check the copies with.
    Ingest(IngestArgs),
    /// Show running ingests
    Status,
    /// Stop a running ingest
    Cancel {
        /// Job id, as shown by `status`
        job: String,
    },
    /// List past ingests, newest first
    History {
        /// Show at most this many
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Show the report of a past ingest
    Show {
        /// Job id, as shown by `history`
        job: String,
    },
    /// Read copied files again and compare them with their report
    Verify {
        /// Job id, or a destination folder to check all of its reports
        #[arg(value_name = "JOB_OR_FOLDER")]
        target: PathBuf,
    },
    /// Show or change defaults
    #[command(subcommand)]
    Config(ConfigCommand),
    /// List layout presets and template tokens
    Layouts {
        /// Check a template and show an example instead
        #[arg(long, value_name = "TEMPLATE")]
        check: Option<String>,
    },
    /// Serve AI agents over the Model Context Protocol
    ///
    /// For an MCP client to start, not a person: it reads JSON-RPC messages
    /// from standard input and answers on standard output.
    Mcp,
    /// Show the version of this program and of its JSON output
    Version,
}

/// The MCP tools that plan and ingest take the same arguments, as JSON.
#[derive(Debug, Default, Args, Deserialize)]
#[serde(default)]
pub struct PlanArgs {
    /// Destination folder; repeat to copy to several [default: from config]
    #[arg(long = "to", value_name = "FOLDER")]
    pub destinations: Vec<PathBuf>,

    /// Layout preset or template, such as `{year}/{date}` [default: from config]
    #[arg(long, value_name = "LAYOUT")]
    pub layout: Option<String>,

    /// Shoot name, for `{name}` in the layout
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub name: Option<String>,

    /// Camera name to use instead of the detected one
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub camera: Option<String>,

    /// Kinds to copy, comma-separated: raw, photo, video, audio, sidecar, other
    #[arg(long, value_name = "KINDS", value_delimiter = ',')]
    pub only: Option<Vec<Kind>>,

    /// Compare existing files by content instead of size and time
    #[arg(long)]
    pub rehash_existing: bool,
}

#[derive(Debug, Args, Deserialize)]
pub struct IngestArgs {
    /// Card or folder to copy from
    pub source: PathBuf,

    #[command(flatten)]
    #[serde(flatten)]
    pub plan: PlanArgs,

    /// Eject the card if every file verifies [default: from config]
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true"
    )]
    pub eject: Option<bool>,

    /// Do not write ASC MHL manifests to the destinations
    #[arg(long)]
    #[serde(default)]
    pub no_mhl: bool,

    /// Post a notification when the ingest ends
    #[arg(long)]
    #[serde(default)]
    pub notify: bool,

    /// Run in the background and print the job id
    #[arg(long)]
    #[serde(skip)]
    pub detach: bool,

    /// Set by `--detach` for the process it starts
    #[arg(long, hide = true, conflicts_with = "detach")]
    #[serde(skip)]
    pub job_id: Option<JobId>,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Show all settings
    Show,
    /// Change a setting
    #[command(subcommand)]
    Set(Setting),
    /// Show where the config file is
    Path,
}

#[derive(Debug, Subcommand)]
pub enum Setting {
    /// Folders to copy to when `--to` is not given; none clears them
    Destinations {
        #[arg(value_name = "FOLDER")]
        folders: Vec<PathBuf>,
    },
    /// Layout to use when `--layout` is not given
    Layout {
        /// Preset or template, such as `{year}/{date}`
        layout: String,
    },
    /// Whether to eject a card once all of its files are verified
    Eject {
        #[arg(value_name = "BOOL", action = clap::ArgAction::Set)]
        eject: bool,
    },
    /// Whether to write ASC MHL manifests to the destinations
    Mhl {
        #[arg(value_name = "BOOL", action = clap::ArgAction::Set)]
        mhl: bool,
    },
}

impl PlanArgs {
    /// Fills in what was not given from the config.
    pub fn resolve(
        self,
        config: &frameharbor_core::Config,
    ) -> frameharbor_core::Result<frameharbor_core::PlanOptions> {
        let destinations = if self.destinations.is_empty() {
            config.destinations.iter().map(PathBuf::from).collect()
        } else {
            self.destinations
        };
        Ok(frameharbor_core::PlanOptions {
            destinations,
            layout: Layout::resolve(self.layout.as_deref().unwrap_or(&config.layout))?,
            name: self.name,
            camera: self.camera,
            only: self.only,
            rehash_existing: self.rehash_existing,
        })
    }
}
