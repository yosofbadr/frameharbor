pub mod browse;
pub mod config;
mod detach;
pub mod ingest;
pub mod jobs;
pub mod layouts;
mod notify;
pub mod plan;
pub mod reports;
pub mod verify;

use std::io;

use frameharbor_core::{CancelToken, Error, Result};
use serde_json::json;
use signal_hook::consts::{SIGINT, SIGTERM};

use crate::output::Output;

/// Raised with every incompatible change to the JSON output.
const CONTRACT: u32 = 1;

pub fn version(output: Output) {
    let version = env!("CARGO_PKG_VERSION");
    output.document(&json!({"version": version, "contract": CONTRACT}), |_| {
        format!("frameharbor {version} (contract {CONTRACT})\n")
    });
}

/// A token that Ctrl-C, `frameharbor cancel` and `kill` set.
fn cancel_on_signal() -> Result<CancelToken> {
    let cancel = CancelToken::new();
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, cancel.flag())
            .map_err(|error| io_error("Cannot listen for signals", error))?;
    }
    Ok(cancel)
}

fn io_error(action: &str, source: io::Error) -> Error {
    Error::Io {
        action: action.to_owned(),
        source,
    }
}
