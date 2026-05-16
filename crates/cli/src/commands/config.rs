use std::path::{self, Path};

use frameharbor_core::{Config, Layout, Result, Store};
use serde_json::json;

use super::io_error;
use crate::args::{ConfigCommand, Setting};
use crate::output::Output;
use crate::text::Table;

pub fn run(output: Output, command: ConfigCommand) -> Result<()> {
    let store = Store::from_env()?;
    match command {
        ConfigCommand::Path => {
            let path = store.config_path().display().to_string();
            output.document(&json!({"path": path}), |_| format!("{path}\n"));
            return Ok(());
        }
        ConfigCommand::Show => {}
        ConfigCommand::Set(setting) => {
            let mut config = store.config()?;
            apply(&mut config, setting)?;
            store.save_config(&config)?;
        }
    }
    let config = store.config()?;
    output.document(&config, |_| config_text(&config));
    Ok(())
}

fn apply(config: &mut Config, setting: Setting) -> Result<()> {
    match setting {
        Setting::Destinations { folders } => {
            config.destinations = folders
                .iter()
                .map(|folder| absolute_text(folder))
                .collect::<Result<_>>()?;
        }
        Setting::Layout { layout } => config.layout = Layout::resolve(&layout)?.to_string(),
        Setting::Eject { eject } => config.eject = eject,
        Setting::Mhl { mhl } => config.mhl = mhl,
    }
    Ok(())
}

/// The config outlives the current directory.
fn absolute_text(folder: &Path) -> Result<String> {
    let absolute = path::absolute(folder)
        .map_err(|error| io_error(&format!("Cannot use {}", folder.display()), error))?;
    Ok(absolute.to_string_lossy().into_owned())
}

fn config_text(config: &Config) -> String {
    let mut table = Table::new(&[]);
    let mut destinations = config.destinations.iter();
    let first = destinations.next().map_or("none", String::as_str);
    table.row(["destinations".to_owned(), first.to_owned()]);
    for destination in destinations {
        table.row([String::new(), destination.clone()]);
    }
    table.row(["layout".to_owned(), config.layout.clone()]);
    table.row(["eject".to_owned(), config.eject.to_string()]);
    table.row(["mhl".to_owned(), config.mhl.to_string()]);
    table.render()
}
