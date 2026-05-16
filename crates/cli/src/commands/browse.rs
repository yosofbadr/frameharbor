use std::path::Path;

use frameharbor_core::{
    CancelToken, Result, ScanSummary, Source, SourceList, Store, human_size, list_sources,
    scan as walk,
};

use super::reports::minutes;
use crate::output::Output;
use crate::text::{Colour, Style, Table, files, printable};

pub fn sources(output: Output) -> Result<()> {
    let list = list_sources(&Store::from_env()?)?;
    output.document(&list, |style| source_table(&list, style));
    Ok(())
}

pub fn scan(output: Output, source: &Path, with_files: bool) -> Result<()> {
    let summary = walk(source, &CancelToken::new())?.summary(with_files);
    output.document(&summary, |style| scan_text(&summary, style));
    Ok(())
}

/// `EOS_DIGITAL (Canon EOS R5)`
pub fn source_title(source: &Source, style: Style) -> String {
    let name = style.paint(Colour::Bold, &printable(&source.name));
    match &source.camera {
        Some(camera) => format!("{name} ({})", printable(camera)),
        None => name,
    }
}

fn source_table(list: &SourceList, style: Style) -> String {
    if list.sources.is_empty() {
        return "No cards or drives are mounted.\n".to_owned();
    }
    let size = |bytes: Option<u64>| bytes.map_or_else(|| "-".to_owned(), human_size);
    let mut table = Table::new(&[3, 4]);
    table.header(
        style,
        [
            "NAME",
            "TYPE",
            "CAMERA",
            "SIZE",
            "FREE",
            "LAST INGEST",
            "PATH",
        ],
    );
    for entry in &list.sources {
        let source = &entry.source;
        let last = entry.last_ingest.as_ref();
        table.row([
            printable(&source.name),
            if source.is_card { "card" } else { "drive" }.to_owned(),
            source.camera.clone().unwrap_or_else(|| "-".to_owned()),
            size(source.total_bytes),
            size(source.free_bytes),
            last.map_or_else(|| "-".to_owned(), |last| minutes(&last.finished_at)),
            printable(&source.path),
        ]);
    }
    table.render()
}

fn scan_text(summary: &ScanSummary, style: Style) -> String {
    let mut text = source_title(&summary.source, style);
    text.push_str(&format!(
        "\n{}, {}",
        files(summary.files),
        human_size(summary.bytes)
    ));
    if let [first, .., last] = &summary.days[..] {
        text.push_str(&format!(", captured {} to {}", first.date, last.date));
    } else if let [day] = &summary.days[..] {
        text.push_str(&format!(", captured {}", day.date));
    }
    text.push('\n');

    if !summary.kinds.is_empty() {
        let mut kinds = Table::indented(&[1, 2]);
        for kind in &summary.kinds {
            let extensions: Vec<&str> = kind.extensions.iter().map(String::as_str).collect();
            kinds.row([
                kind.kind.to_string(),
                files(kind.tally.files),
                human_size(kind.tally.bytes),
                style.paint(Colour::Dim, &printable(&extensions.join(" "))),
            ]);
        }
        text.push_str(&format!("\n{}", kinds.render()));
    }
    if summary.days.len() > 1 {
        let mut days = Table::indented(&[1, 2]);
        for day in &summary.days {
            days.row([
                day.date.clone(),
                files(day.tally.files),
                human_size(day.tally.bytes),
            ]);
        }
        text.push_str(&format!("\n{}", days.render()));
    }
    if let Some(entries) = &summary.entries {
        let mut table = Table::indented(&[1]);
        for entry in entries {
            table.row([
                printable(&entry.path),
                human_size(entry.bytes),
                entry.captured.date(),
            ]);
        }
        text.push_str(&format!("\n{}", table.render()));
    }
    if !summary.skipped.is_empty() {
        let mut skipped = Table::indented(&[]);
        for entry in &summary.skipped {
            skipped.row([printable(&entry.path), entry.reason.clone()]);
        }
        text.push_str(&format!(
            "\n{}\n{}",
            style.paint(Colour::Yellow, "Cannot be copied:"),
            skipped.render()
        ));
    }
    text
}
