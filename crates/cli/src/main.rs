#![forbid(unsafe_code)]

mod args;
mod commands;
mod live;
mod mcp;
mod output;
mod text;

use std::process::ExitCode;

use clap::Parser;
use frameharbor_core::Error;

use args::{Cli, Command};
use output::Output;

const FAILURE: u8 = 1;
const USAGE: u8 = 2;
const CANCELLED: u8 = 130;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let output = Output::new(cli.json);
    match run(cli.command, output) {
        Ok(code) => code,
        Err(error) => {
            output.error(&error);
            ExitCode::from(match error {
                Error::InvalidLayout(_) => USAGE,
                Error::Cancelled => CANCELLED,
                _ => FAILURE,
            })
        }
    }
}

fn run(command: Command, output: Output) -> frameharbor_core::Result<ExitCode> {
    match command {
        Command::Sources => commands::browse::sources(output)?,
        Command::Scan { source, files } => commands::browse::scan(output, &source, files)?,
        Command::Plan {
            source,
            plan,
            files,
        } => commands::plan::run(output, &source, plan, files)?,
        Command::Ingest(args) => return commands::ingest::run(output, args),
        Command::Status => commands::jobs::status(output)?,
        Command::Cancel { job } => commands::jobs::cancel(output, &job)?,
        Command::History { limit } => commands::reports::history(output, limit)?,
        Command::Show { job } => commands::reports::show(output, &job)?,
        Command::Verify { target } => return commands::verify::run(output, target),
        Command::Config(command) => commands::config::run(output, command)?,
        Command::Layouts { check } => commands::layouts::run(output, check.as_deref()),
        Command::Mcp => mcp::serve(),
        Command::Version => commands::version(output),
    }
    Ok(ExitCode::SUCCESS)
}
