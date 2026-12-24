use std::path::PathBuf;
use std::process::ExitCode;

use frameharbor_core::{
    JobId, Result, Store, VerifyEvent, VerifyProgress, VerifyResult, VerifyTarget, human_size,
    verify,
};

use super::cancel_on_signal;
use crate::FAILURE;
use crate::live::{Frame, LiveLine};
use crate::output::{Output, print};
use crate::text::{Colour, Style, duration, files, printable, speed};

pub fn run(output: Output, target: PathBuf) -> Result<ExitCode> {
    let target = parse_target(target);
    let cancel = cancel_on_signal()?;
    let mut live = LiveLine::new(output.style);
    let result = verify(&Store::from_env()?, &target, &cancel, &mut |event| {
        if output.json {
            output.json_line(event);
            return;
        }
        match event {
            VerifyEvent::Started {
                files: count,
                bytes,
                ..
            } => print(&format!(
                "Verifying {}, {}\n",
                files(*count),
                human_size(*bytes)
            )),
            VerifyEvent::Progress(progress) => live.draw(&frame(progress)),
            VerifyEvent::Finished { result } => {
                live.clear();
                print(&result_text(result, output.style));
            }
        }
    });
    live.clear();
    Ok(if result?.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(FAILURE)
    })
}

/// Takes a job id for a job, unless there is a folder with that name.
pub fn parse_target(target: PathBuf) -> VerifyTarget {
    match target.to_str().and_then(|text| text.parse::<JobId>().ok()) {
        Some(id) if !target.exists() => VerifyTarget::Job(id),
        _ => VerifyTarget::Folder(target),
    }
}

fn frame(progress: &VerifyProgress) -> Frame<'_> {
    let mut details = format!(
        "{} of {}",
        human_size(progress.bytes_done),
        human_size(progress.bytes_total)
    );
    if let Some(rate) = progress.bytes_per_sec {
        details.push_str(&format!("  {}", speed(rate)));
    }
    if let Some(eta) = progress.eta_secs {
        details.push_str(&format!("  {} left", duration(eta)));
    }
    Frame {
        label: "Verifying",
        fraction: progress.fraction,
        details,
        current: progress.current.as_deref(),
    }
}

fn result_text(result: &VerifyResult, style: Style) -> String {
    let mut text = String::new();
    for destination in &result.unreachable {
        let mark = style.paint(Colour::Red, "unreachable");
        text.push_str(&format!("{mark}  {}\n", printable(destination)));
    }
    for (label, files) in [
        ("missing", &result.missing),
        ("changed", &result.mismatched),
    ] {
        for file in files {
            let mark = style.paint(Colour::Red, label);
            let path = PathBuf::from(&file.destination).join(&file.path);
            text.push_str(&format!("{mark}  {}\n", printable(&path.to_string_lossy())));
        }
    }
    let (colour, verdict) = if result.is_ok() {
        (Colour::Green, "verified")
    } else {
        (Colour::Red, "problems found")
    };
    text.push_str(&format!(
        "{}  {} of {} match\n",
        style.paint(colour, verdict),
        result.ok,
        files(result.checked)
    ));
    text
}
