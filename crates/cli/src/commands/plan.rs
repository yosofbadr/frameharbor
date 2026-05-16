use std::path::Path;

use frameharbor_core::{
    CancelToken, PlanSummary, Problem, Result, Store, human_size, plan as make_plan,
};

use super::browse::source_title;
use crate::args::PlanArgs;
use crate::output::Output;
use crate::text::{Colour, Style, Table, files, printable, tally};

pub fn run(output: Output, source: &Path, args: PlanArgs, with_files: bool) -> Result<()> {
    let options = args.resolve(&Store::from_env()?.config()?)?;
    let plan = make_plan(source, &options, &CancelToken::new())?;
    let summary = plan.summary(with_files);
    output.document(&summary, |style| plan_text(&summary, style));
    Ok(())
}

fn plan_text(plan: &PlanSummary, style: Style) -> String {
    let mut text = format!(
        "{}\n{}, {}, layout {}\n",
        source_title(&plan.source, style),
        files(plan.files),
        human_size(plan.bytes),
        plan.layout
    );
    if !plan.folders.is_empty() {
        let mut folders = Table::indented(&[1, 2]);
        for folder in &plan.folders {
            let path = if folder.path.is_empty() {
                "."
            } else {
                &folder.path
            };
            folders.row([
                printable(path),
                files(folder.tally.files),
                human_size(folder.tally.bytes),
            ]);
        }
        text.push_str(&format!("\n{}", folders.render()));
    }
    if let Some(entries) = &plan.entries {
        let mut table = Table::indented(&[2]);
        for entry in entries {
            table.row([
                printable(&entry.path),
                printable(&entry.to),
                human_size(entry.bytes),
            ]);
        }
        text.push_str(&format!("\n{}", table.render()));
    }
    for destination in &plan.destinations {
        text.push_str(&format!("\nto {}\n", printable(&destination.path)));
        text.push_str(&format!("  {} to copy\n", tally(destination.copy)));
        if destination.existing.files > 0 {
            text.push_str(&format!(
                "  {} already there\n",
                tally(destination.existing)
            ));
        }
        if let Some(free) = destination.free_bytes {
            text.push_str(&format!("  {} free\n", human_size(free)));
        }
    }
    text.push('\n');
    if plan.ready {
        text.push_str(&style.paint(Colour::Green, "Ready to ingest."));
        text.push('\n');
    }
    for Problem { message, .. } in &plan.problems {
        let mark = style.paint(Colour::Red, "problem:");
        text.push_str(&format!("{mark} {}\n", printable(message)));
    }
    text
}
