mod support;

use std::fs::{self, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use frameharbor_core::{
    CopyStatus, Error, IngestEvent, Kind, MANIFEST_FOLDER, Outcome, Phase, Report, Step,
};
use support::{Desk, noon, set_modified, tree, write_at};

const LARGE: usize = 20 << 20;

fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|i| (i / 4096 + i) as u8).collect()
}

/// Reports are compared as JSON because it keeps whole seconds only.
fn json(report: &Report) -> serde_json::Value {
    serde_json::to_value(report).unwrap()
}

/// Statuses of all copies as (path in the destination, status).
fn copies(report: &Report) -> Vec<(&str, CopyStatus)> {
    let copies = report.files.iter().flat_map(|file| &file.copies);
    copies.map(|copy| (copy.to.as_str(), copy.status)).collect()
}

fn failure(report: &Report, path: &str) -> String {
    let file = report.files.iter().find(|file| file.path == path).unwrap();
    assert_eq!(file.copies[0].status, CopyStatus::Failed, "{path}");
    file.copies[0].error.clone().unwrap()
}

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name().unwrap().to_str().unwrap().contains(name)
}

#[test]
fn copies_land_verified_with_their_content_and_time() {
    let video = pattern(LARGE + 12_345);
    let photo = pattern(3 << 20);
    let mut desk = Desk::with(&[
        ("DCIM/100CANON/IMG_0001.JPG", &photo),
        ("DCIM/100CANON/MVI_0002.MP4", &video),
        ("DCIM/100CANON/EMPTY.TXT", b""),
    ])
    .with_backup();
    let report = desk.ingest().unwrap();

    assert_eq!(report.summary.outcome, Outcome::Verified);
    assert_eq!(report.summary.totals.verified, 3);
    for destination in ["a", "b"] {
        let root = desk.path(destination).join("2026-05-10");
        assert_eq!(fs::read(root.join("IMG_0001.JPG")).unwrap(), photo);
        assert_eq!(fs::read(root.join("MVI_0002.MP4")).unwrap(), video);
        assert_eq!(fs::read(root.join("EMPTY.TXT")).unwrap(), b"");
        for name in ["IMG_0001.JPG", "MVI_0002.MP4", "EMPTY.TXT"] {
            let modified = root.join(name).metadata().unwrap().modified().unwrap();
            assert_eq!(modified, noon(), "{name}");
        }
        assert_eq!(tree(&desk.path(destination)).len(), 3);
    }
    let hash = |path: &str| {
        let file = report.files.iter().find(|file| file.path.ends_with(path));
        file.unwrap().hash.clone().unwrap()
    };
    assert_eq!(hash("0001.JPG"), blake3::hash(&photo).to_hex().as_str());
    assert_eq!(hash("0002.MP4"), blake3::hash(&video).to_hex().as_str());
}

#[test]
fn the_report_is_kept_at_home_and_on_every_destination() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]).with_backup();
    let report = desk.ingest().unwrap();
    let id = &report.summary.job_id;
    assert_eq!(json(&desk.store.report(id).unwrap()), json(&report));
    for destination in ["a", "b"] {
        let manifest = desk
            .path(destination)
            .join(MANIFEST_FOLDER)
            .join(format!("{id}.json"));
        let carried: Report = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        assert_eq!(json(&carried), json(&report));
    }
    assert!(desk.store.running_jobs().unwrap().jobs.is_empty());
}

#[test]
fn a_second_destination_costs_no_second_read() {
    let reads = |desk: Desk| {
        let mut desk = desk;
        let count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&count);
        desk.probe(move |step| {
            if let Step::Read { .. } = step {
                counter.fetch_add(1, SeqCst);
            }
        });
        assert_eq!(desk.ingest().unwrap().summary.outcome, Outcome::Verified);
        count.load(SeqCst)
    };
    let video = pattern(LARGE);
    let files: [(&str, &[u8]); 2] = [("A.MP4", &video), ("B.JPG", b"b")];
    assert_eq!(
        reads(Desk::with(&files)),
        reads(Desk::with(&files).with_backup())
    );
}

#[test]
fn running_again_copies_nothing() {
    let mut desk = Desk::with(&[("A/IMG_0001.JPG", b"one"), ("B/IMG_0001.JPG", b"two")]);
    desk.ingest().unwrap();
    let inode = |desk: &Desk| {
        let path = desk.path("a/2026-05-10/IMG_0001.JPG");
        path.metadata().unwrap().ino()
    };
    let before = (inode(&desk), tree(&desk.path("a")));

    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Verified);
    assert_eq!(report.summary.totals.existing, 2);
    assert_eq!(report.summary.destinations[0].existing.bytes, 6);
    assert_eq!(report.files[0].hash, None);
    assert_eq!((inode(&desk), tree(&desk.path("a"))), before);
}

#[test]
fn a_different_file_under_the_same_name_is_kept() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"new")]);
    let taken = desk.path("a/2026-05-10/IMG_0001.JPG");
    write_at(&taken, b"old photo", noon());

    let report = desk.ingest().unwrap();
    let expected = [("2026-05-10/IMG_0001-2.JPG", CopyStatus::Verified)];
    assert_eq!(copies(&report), expected);
    assert_eq!(fs::read(&taken).unwrap(), b"old photo");
    assert_eq!(
        fs::read(desk.path("a/2026-05-10/IMG_0001-2.JPG")).unwrap(),
        b"new"
    );

    let again = desk.ingest().unwrap();
    let expected = [("2026-05-10/IMG_0001-2.JPG", CopyStatus::Existing)];
    assert_eq!(copies(&again), expected);
}

#[test]
fn a_name_taken_after_planning_is_not_overwritten() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"new")]);
    let taken = desk.path("a/2026-05-10/IMG_0001.JPG");
    let path = taken.clone();
    desk.probe(move |step| {
        if let Step::Verified { .. } = step {
            fs::write(&path, "someone else's").unwrap();
        }
    });
    let report = desk.ingest().unwrap();
    let expected = [("2026-05-10/IMG_0001-2.JPG", CopyStatus::Verified)];
    assert_eq!(copies(&report), expected);
    assert_eq!(fs::read(&taken).unwrap(), b"someone else's");
    assert_eq!(
        fs::read(desk.path("a/2026-05-10/IMG_0001-2.JPG")).unwrap(),
        b"new"
    );
}

#[test]
fn a_file_has_its_final_name_only_once_it_is_verified() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    desk.probe(move |step| {
        if let Step::Written { partial } | Step::Verified { partial } = step {
            let is_final = partial.with_file_name("IMG_0001.JPG").exists();
            log.lock().unwrap().push((partial.to_owned(), is_final));
        }
    });
    let report = desk.ingest().unwrap();
    let id = &report.summary.job_id;
    let partial = desk
        .path("a/2026-05-10")
        .join(format!(".IMG_0001.JPG.{id}.fhpart"));
    assert_eq!(
        *seen.lock().unwrap(),
        [(partial.clone(), false), (partial, false)]
    );
}

#[test]
fn verification_runs_while_later_files_are_copied() {
    let names: Vec<String> = (0..12).map(|i| format!("IMG_{i:04}.JPG")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    let mut desk = Desk::with(&files);
    let verified = Arc::new((Mutex::new(false), Condvar::new()));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (signal, late) = (Arc::clone(&verified), Arc::clone(&timed_out));
    desk.probe(move |step| match step {
        Step::Verified { .. } => {
            *signal.0.lock().unwrap() = true;
            signal.1.notify_all();
        }
        // The last file is not read until an earlier one is verified.
        Step::Read { source } if is_named(source, "IMG_0011") => {
            let waiting = signal.0.lock().unwrap();
            let limit = Duration::from_secs(20);
            let wait = signal.1.wait_timeout_while(waiting, limit, |done| !*done);
            late.fetch_or(wait.unwrap().1.timed_out(), SeqCst);
        }
        Step::Read { .. } | Step::Written { .. } => {}
    });
    assert_eq!(desk.ingest().unwrap().summary.outcome, Outcome::Verified);
    assert!(!timed_out.load(SeqCst));
}

#[test]
fn only_the_chosen_kinds_are_copied() {
    let mut desk = Desk::with(&[
        ("DCIM/IMG_0001.CR3", b"raw"),
        ("DCIM/IMG_0001.JPG", b"photo"),
        ("DCIM/MVI_0002.MP4", b"video"),
    ]);
    desk.plan.only = Some(vec![Kind::Raw, Kind::Video]);
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.totals.files, 2);
    let expected = ["2026-05-10/IMG_0001.CR3", "2026-05-10/MVI_0002.MP4"];
    assert_eq!(tree(&desk.path("a")), expected);
}

#[test]
fn awkward_names_survive() {
    let long = format!("{}.JPG", "é".repeat(125));
    let names = [
        "Été à Lisbonne 🎞.JPG",
        " leading and trailing .JPG",
        "a:b?*\"<>|\\.JPG",
        "line\nbreak.JPG",
        "-rf.JPG",
        ".hidden.JPG",
        "no extension",
        "dot.",
        long.as_str(),
    ];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, n.as_bytes())).collect();
    let mut desk = Desk::with(&files);
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Verified);
    for name in names {
        let copy = desk.path("a/2026-05-10").join(name);
        assert_eq!(fs::read(copy).unwrap(), name.as_bytes(), "{name}");
    }
}

#[test]
fn a_folder_that_refuses_files_fails_them_and_spares_the_other_destination() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]).with_backup();
    let locked = desk.path("a/2026-05-10");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, Permissions::from_mode(0o555)).unwrap();
    let report = desk.ingest().unwrap();
    fs::set_permissions(&locked, Permissions::from_mode(0o755)).unwrap();

    assert_eq!(report.summary.outcome, Outcome::Incomplete);
    assert_eq!(failure(&report, "IMG_0001.JPG"), "Permission denied.");
    assert_eq!(report.summary.destinations[0].failed.files, 1);
    assert_eq!(report.summary.destinations[1].verified.files, 1);
    assert_eq!(report.summary.totals.failed, 1);
}

#[test]
fn a_source_file_that_changes_while_it_is_read_fails() {
    let video = pattern(LARGE);
    let photo = pattern(1000);
    let mut desk = Desk::with(&[
        ("GROWS.MP4", &video),
        ("TOUCHED.JPG", &photo),
        ("STABLE.JPG", &photo),
    ]);
    desk.probe(|step| {
        let Step::Read { source } = step else { return };
        if is_named(source, "GROWS") {
            let mut file = OpenOptions::new().append(true).open(source).unwrap();
            file.write_all(b"more").unwrap();
            drop(file);
            set_modified(source, noon());
        } else if is_named(source, "TOUCHED") {
            set_modified(source, noon() + Duration::from_nanos(1000));
        }
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Incomplete);
    let changed = "Source file changed while it was being copied.";
    assert_eq!(failure(&report, "GROWS.MP4"), changed);
    assert_eq!(failure(&report, "TOUCHED.JPG"), changed);
    assert_eq!(tree(&desk.path("a")), ["2026-05-10/STABLE.JPG"]);
}

#[test]
fn a_source_file_that_changes_after_it_was_copied_fails() {
    let mut desk = Desk::with(&[
        ("CHANGED.JPG", b"one"),
        ("GONE.JPG", b"two"),
        ("KEPT.JPG", b"three"),
        ("OLD.JPG", b"four"),
    ]);
    write_at(&desk.path("a/2026-05-10/OLD.JPG"), b"four", noon());
    let card = desk.path("CARD");
    let copied = AtomicUsize::new(0);
    desk.probe(move |step| {
        // All reads are over when the last copy is verified.
        if let Step::Verified { .. } = step
            && copied.fetch_add(1, SeqCst) == 2
        {
            write_at(&card.join("CHANGED.JPG"), b"ONE!", noon());
            write_at(
                &card.join("OLD.JPG"),
                b"FOUR",
                noon() + Duration::from_secs(9),
            );
            fs::remove_file(card.join("GONE.JPG")).unwrap();
        }
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Incomplete);
    assert_eq!(report.summary.totals.failed, 3);
    assert_eq!(report.summary.totals.verified, 1);
    let changed = "Source file changed during the ingest.";
    assert_eq!(failure(&report, "CHANGED.JPG"), changed);
    assert_eq!(failure(&report, "OLD.JPG"), changed);
    assert_eq!(
        failure(&report, "GONE.JPG"),
        "Source file disappeared during the ingest."
    );
    let failed = |event: &&IngestEvent| {
        let failed = CopyStatus::Failed;
        matches!(event, IngestEvent::File { status, .. } if *status == failed)
    };
    assert_eq!(desk.events.iter().filter(failed).count(), 3);
    let manifest = &report.summary.destinations[0].mhl[0];
    let manifest = fs::read_to_string(desk.path("a").join(manifest)).unwrap();
    assert_eq!(manifest.matches("<hash>").count(), 1, "only the good file");
    assert_eq!(tree(&desk.path("a")).len(), 4, "no copy is deleted");
}

#[test]
fn files_added_during_the_copy_are_counted() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let card = desk.path("CARD");
    desk.probe(move |step| {
        if let Step::Verified { .. } = step {
            for name in ["IMG_0002.JPG", "IMG_0003.JPG", "MVI_0004.MP4", ".DS_Store"] {
                write_at(&card.join(name), b"new", noon());
            }
        }
    });
    desk.plan.only = Some(vec![Kind::Photo]);
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Verified);
    assert_eq!(report.summary.added_files, Some(2));

    desk.options.probe = None;
    let again = desk.ingest().unwrap();
    assert_eq!(again.summary.totals.verified, 2);
    assert_eq!(again.summary.added_files, Some(0));
}

#[test]
fn a_card_that_is_pulled_out_too_early_is_not_called_verified() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let (card, gone) = (desk.path("CARD"), desk.path("GONE"));
    desk.probe(move |step| {
        if let Step::Verified { .. } = step {
            fs::rename(&card, &gone).unwrap();
            // What an unmounted volume can leave behind.
            fs::create_dir(&card).unwrap();
        }
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Incomplete);
    assert_eq!(report.summary.totals.verified, 1);
    assert_eq!(report.summary.added_files, None);
    let error = report.summary.error.unwrap();
    let expected = "Could not check the source for changes. No such folder: ";
    assert!(error.starts_with(expected), "{error}");
}

#[test]
fn a_copy_that_reads_back_differently_fails() {
    let video = pattern(LARGE);
    let mut desk = Desk::with(&[("BAD.MP4", &video), ("GOOD.MP4", &video)]);
    desk.probe(|step| {
        if let Step::Written { partial } = step
            && is_named(partial, "BAD")
        {
            let mut content = fs::read(partial).unwrap();
            content[LARGE / 2] ^= 1;
            fs::write(partial, content).unwrap();
        }
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Incomplete);
    assert_eq!(
        failure(&report, "BAD.MP4"),
        "Copy does not match the source."
    );
    assert_eq!(tree(&desk.path("a")), ["2026-05-10/GOOD.MP4"]);

    desk.options.probe = None;
    let again = desk.ingest().unwrap();
    assert_eq!(again.summary.outcome, Outcome::Verified);
    assert_eq!(again.summary.totals.existing, 1);
}

#[test]
fn a_cancelled_ingest_cleans_up_and_can_be_continued() {
    let video = pattern(LARGE);
    let mut desk =
        Desk::with(&[("1.MP4", &video), ("2.MP4", &video), ("3.MP4", &video)]).with_backup();
    let cancel = desk.cancel.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    desk.probe(move |step| match step {
        Step::Read { source } if is_named(source, "2.MP4") => {
            counter.fetch_add(1, SeqCst);
            cancel.cancel();
        }
        _ => {}
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Cancelled);
    assert_eq!(reads.load(SeqCst), 1, "it stops in the middle of a file");
    assert_eq!(report.files[2].copies, []);
    let saved = desk.store.report(&report.summary.job_id).unwrap();
    assert_eq!(json(&saved), json(&report));
    for destination in ["a", "b"] {
        let left = tree(&desk.path(destination));
        assert!(left.iter().all(|path| !path.contains("fhpart")), "{left:?}");
        assert!(left.len() < 3, "{left:?}");
    }
    assert!(desk.store.running_jobs().unwrap().jobs.is_empty());

    desk.options.probe = None;
    desk.cancel = Default::default();
    let done = report.summary.totals.verified;
    let again = desk.ingest().unwrap();
    assert_eq!(again.summary.outcome, Outcome::Verified);
    assert!(again.summary.totals.existing >= done);
    let expected = ["2026-05-10/1.MP4", "2026-05-10/2.MP4", "2026-05-10/3.MP4"];
    assert_eq!(tree(&desk.path("a")), expected);
    assert_eq!(tree(&desk.path("b")), expected);
}

#[test]
fn losing_the_source_ends_the_job_as_failed() {
    let video = pattern(LARGE);
    let mut desk = Desk::with(&[("1.MP4", &video), ("2.MP4", &video), ("3.MP4", &video)]);
    let (card, gone) = (desk.path("CARD"), desk.path("GONE"));
    desk.probe(move |step| {
        if let Step::Written { .. } = step
            && card.exists()
        {
            fs::rename(&card, &gone).unwrap();
        }
    });
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Failed);
    let error = report.summary.error.as_deref();
    assert_eq!(error, Some("The source is no longer available."));
    assert_eq!(report.files[0].copies[0].status, CopyStatus::Verified);
}

#[test]
fn leftovers_of_crashed_jobs_are_removed_and_nothing_else() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let folder = desk.path("a/2026-05-10");
    let stale = folder.join(".IMG_0001.JPG.20250101-000000-abcd.fhpart");
    let foreign = folder.join("notes.fhpart");
    write_at(&stale, b"half a photo", noon());
    write_at(&foreign, b"mine", noon());
    desk.ingest().unwrap();
    assert!(!stale.exists());
    assert_eq!(tree(&folder), ["IMG_0001.JPG", "notes.fhpart"]);
}

#[test]
fn two_ingests_can_share_a_destination_but_not_a_source() {
    let mut first = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let mut other_card = Desk::with(&[("IMG_0001.JPG", b"two")]);
    other_card.store = first.store.clone();
    other_card.plan = first.plan.clone();
    let mut same_card = Desk::with(&[]);
    same_card.store = first.store.clone();
    let source = first.path("CARD");

    let nested = Mutex::new((other_card, same_card));
    let kept = Arc::new(AtomicBool::new(false));
    let still_there = Arc::clone(&kept);
    first.probe(move |step| {
        let Step::Written { partial } = step else {
            return;
        };
        let (other_card, same_card) = &mut *nested.lock().unwrap();
        let report = other_card.ingest().unwrap();
        assert_eq!(report.summary.outcome, Outcome::Verified);
        still_there.store(partial.exists(), SeqCst);

        let refused = frameharbor_core::ingest(
            &same_card.store,
            &source,
            &same_card.plan,
            &same_card.options,
            &same_card.cancel,
            &mut |_| {},
        );
        assert!(
            matches!(refused, Err(Error::SourceBusy { .. })),
            "{refused:?}"
        );
    });
    let report = first.ingest().unwrap();
    assert!(
        kept.load(SeqCst),
        "a running job's temporary file was removed"
    );
    assert_eq!(report.summary.outcome, Outcome::Verified);
    let folder = first.path("a/2026-05-10");
    assert_eq!(fs::read(folder.join("IMG_0001.JPG")).unwrap(), b"two");
    assert_eq!(fs::read(folder.join("IMG_0001-2.JPG")).unwrap(), b"one");
}

#[test]
fn rehashing_looks_at_content_instead_of_size_and_time() {
    let mut desk = Desk::with(&[("SAME.JPG", b"same"), ("ALTERED.JPG", b"card")]);
    let folder = desk.path("a/2026-05-10");
    write_at(
        &folder.join("SAME.JPG"),
        b"same",
        noon() + Duration::from_secs(60),
    );
    write_at(&folder.join("ALTERED.JPG"), b"disk", noon());

    let plan = |desk: &Desk| {
        let plan = frameharbor_core::plan(&desk.path("CARD"), &desk.plan, &desk.cancel).unwrap();
        let copies = plan.files.into_iter().map(|file| file.copies[0].clone());
        copies
            .map(|copy| (copy.to, copy.existing))
            .collect::<Vec<_>>()
    };
    let expect = |a: &str, b: &str, existing: [bool; 2]| {
        [(a, existing[0]), (b, existing[1])].map(|(to, e)| (format!("2026-05-10/{to}"), e))
    };
    assert_eq!(
        plan(&desk),
        expect("ALTERED.JPG", "SAME-2.JPG", [true, false])
    );
    desk.plan.rehash_existing = true;
    assert_eq!(
        plan(&desk),
        expect("ALTERED-2.JPG", "SAME.JPG", [false, true])
    );

    let report = desk.ingest().unwrap();
    assert!(report.files.iter().all(|file| file.hash.is_some()));
    assert_eq!(fs::read(folder.join("ALTERED.JPG")).unwrap(), b"disk");
}

#[test]
fn events_tell_a_consistent_story() {
    let video = pattern(LARGE);
    let mut desk = Desk::with(&[("1.MP4", &video), ("2.JPG", b"two"), ("3.JPG", b"three")]);
    desk.ingest().unwrap();
    desk.add("4.MP4", &video);
    let report = desk.ingest().unwrap();

    assert!(matches!(
        desk.events.first(),
        Some(IngestEvent::Started { files: 4, .. })
    ));
    let [
        ..,
        IngestEvent::Progress(last),
        IngestEvent::Finished { report: finished },
    ] = &desk.events[..]
    else {
        panic!("{:?}", desk.events.last());
    };
    assert_eq!(**finished, report.summary);
    assert_eq!((last.phase, last.fraction), (Phase::Finishing, 1.0));
    assert_eq!((last.bytes_copied, last.files_done), (last.bytes_total, 4));
    assert_eq!(last.bytes_verified, last.bytes_total);

    let settled = |event: &&IngestEvent| matches!(event, IngestEvent::File { .. });
    assert_eq!(desk.events.iter().filter(settled).count(), 4);
    let fractions: Vec<f64> = desk
        .events
        .iter()
        .filter_map(|event| match event {
            IngestEvent::Progress(progress) => Some(progress.fraction),
            _ => None,
        })
        .collect();
    assert!(fractions.is_sorted(), "{fractions:?}");
    let allowed = (report.summary.duration_secs * 10.0) as usize + 3;
    assert!(fractions.len() <= allowed, "{} events", fractions.len());
}

#[test]
fn an_ingest_with_problems_writes_nothing() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    let read_only = desk.path("locked");
    fs::create_dir(&read_only).unwrap();
    fs::set_permissions(&read_only, Permissions::from_mode(0o555)).unwrap();
    desk.plan.destinations.push(read_only);
    let error = desk.ingest().unwrap_err();
    assert!(matches!(&error, Error::NotReady(problems) if problems.len() == 1));
    assert_eq!(error.to_string(), "locked is not writable.");
    assert!(!desk.path("a").exists());
    assert!(desk.events.is_empty());
    assert!(desk.store.running_jobs().unwrap().jobs.is_empty());
}
