//! Compares verified ingests with a plain `cp -R` on the disk that holds the
//! temporary folder:
//!
//! `cargo run --release -p frameharbor-cli --example bench`

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use frameharbor_core::{CancelToken, IngestOptions, JobId, Outcome, PlanOptions, Store, ingest};

const ROUNDS: usize = 3;
const VIDEOS: (usize, usize) = (4, 250_000_000);
const PHOTOS: (usize, usize) = (400, 1_250_000);

type Failure = Box<dyn std::error::Error>;

fn main() -> Result<(), Failure> {
    let desk = tempfile::tempdir()?;
    let card = desk.path().join("CARD");
    let bytes = fill(&card)?;
    println!(
        "{} videos and {} photos, {} MB, median of {ROUNDS} runs\n",
        VIDEOS.0,
        PHOTOS.0,
        bytes / 1_000_000
    );

    // `cp` leaves the source in the page cache, so it has to come last.
    let destinations = ["a", "b"].map(|name| desk.path().join(name));
    let one = &destinations[..1];
    report("ingest, 1 destination", bytes, one, || {
        run_ingest(desk.path(), &card, one)
    })?;
    report("ingest, 2 destinations", bytes, &destinations, || {
        run_ingest(desk.path(), &card, &destinations)
    })?;
    report("cp -R, 1 destination", bytes, one, || run_cp(&card, one))?;
    report("cp -R, 2 destinations", bytes, &destinations, || {
        run_cp(&card, &destinations)
    })
}

/// Makes a card with a few large and many small files.
fn fill(card: &Path) -> Result<u64, Failure> {
    let folder = card.join("DCIM/100BENCH");
    fs::create_dir_all(&folder)?;
    let mut noise = vec![0; VIDEOS.1.max(PHOTOS.1)];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for word in noise.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        word.copy_from_slice(&state.to_le_bytes()[..word.len()]);
    }
    for (prefix, extension, (count, bytes)) in [("MVI", "MP4", VIDEOS), ("IMG", "JPG", PHOTOS)] {
        for number in 0..count {
            let mut file = File::create(folder.join(format!("{prefix}_{number:04}.{extension}")))?;
            rustix::fs::fcntl_nocache(&file, true)?;
            file.write_all(&noise[..bytes])?;
            file.sync_all()?;
        }
    }
    Ok((VIDEOS.0 * VIDEOS.1 + PHOTOS.0 * PHOTOS.1) as u64)
}

fn report(
    label: &str,
    bytes: u64,
    destinations: &[PathBuf],
    mut run: impl FnMut() -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut times = [Duration::ZERO; ROUNDS];
    for time in &mut times {
        let start = Instant::now();
        run()?;
        *time = start.elapsed();
        for destination in destinations {
            fs::remove_dir_all(destination)?;
        }
    }
    times.sort();
    let seconds = times[ROUNDS / 2].as_secs_f64();
    let speed = bytes as f64 / 1e6 / seconds;
    println!("{label:<24}{seconds:>6.2} s{speed:>8.0} MB/s");
    Ok(())
}

fn run_ingest(desk: &Path, card: &Path, destinations: &[PathBuf]) -> Result<(), Failure> {
    let plan = PlanOptions {
        destinations: destinations.to_vec(),
        ..PlanOptions::default()
    };
    let options = IngestOptions {
        job_id: JobId::generate(),
        ..IngestOptions::default()
    };
    let store = Store::at(desk.join("home"));
    let cancel = CancelToken::new();
    let report = ingest(&store, card, &plan, &options, &cancel, &mut |_| {})?;
    assert_eq!(report.summary.outcome, Outcome::Verified);
    Ok(())
}

fn run_cp(card: &Path, destinations: &[PathBuf]) -> Result<(), Failure> {
    for destination in destinations {
        let status = Command::new("/bin/cp")
            .arg("-R")
            .args([card, destination])
            .status()?;
        assert!(status.success());
    }
    Ok(())
}
