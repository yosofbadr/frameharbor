mod support;

use std::fs;

use frameharbor_core::{
    Error, FileRef, Result, VerifyEvent, VerifyResult, VerifyTarget, verify as run_verify,
};
use support::{Desk, noon, write_at};

fn verify(desk: &Desk, target: VerifyTarget) -> Result<VerifyResult> {
    let mut events = Vec::new();
    let result = run_verify(&desk.store, &target, &desk.cancel, &mut |event| {
        events.push(event.clone());
    });
    if let Ok(result) = &result {
        assert!(matches!(events[0], VerifyEvent::Started { files, .. } if files == result.checked));
        let [
            ..,
            VerifyEvent::Progress(progress),
            VerifyEvent::Finished { .. },
        ] = &events[..]
        else {
            panic!("{events:?}");
        };
        assert_eq!(progress.fraction, 1.0);
        assert_eq!(progress.bytes_done, progress.bytes_total);
    }
    result
}

fn found(desk: &Desk, destination: &str, path: &str) -> FileRef {
    FileRef {
        destination: desk.path(destination).to_str().unwrap().to_owned(),
        path: path.to_owned(),
    }
}

#[test]
fn missing_and_modified_files_are_found() {
    let mut desk =
        Desk::with(&[("1.JPG", b"one"), ("2.JPG", b"two"), ("3.JPG", b"three")]).with_backup();
    let id = desk.ingest().unwrap().summary.job_id;
    let target = VerifyTarget::Job(id);
    let clean = verify(&desk, target.clone()).unwrap();
    assert!(clean.is_ok());
    assert_eq!((clean.checked, clean.ok), (6, 6));

    fs::remove_file(desk.path("a/2026-05-10/1.JPG")).unwrap();
    // Same size and time: only the content gives it away.
    write_at(&desk.path("b/2026-05-10/2.JPG"), b"TWO", noon());
    let result = verify(&desk, target).unwrap();
    assert!(!result.is_ok());
    assert_eq!((result.checked, result.ok), (6, 4));
    assert_eq!(result.missing, [found(&desk, "a", "2026-05-10/1.JPG")]);
    assert_eq!(result.mismatched, [found(&desk, "b", "2026-05-10/2.JPG")]);
}

#[test]
fn a_folder_is_checked_against_all_of_its_reports_once_per_file() {
    let mut desk = Desk::with(&[("1.JPG", b"one")]);
    desk.ingest().unwrap();
    desk.add("2.JPG", b"two");
    desk.ingest().unwrap();
    let result = verify(&desk, VerifyTarget::Folder(desk.path("a"))).unwrap();
    assert_eq!((result.job_ids.len(), result.checked, result.ok), (2, 2, 2));

    // The second report lists it without a hash, the first one with.
    write_at(&desk.path("a/2026-05-10/1.JPG"), b"ONE", noon());
    let result = verify(&desk, VerifyTarget::Folder(desk.path("a"))).unwrap();
    assert_eq!(result.mismatched, [found(&desk, "a", "2026-05-10/1.JPG")]);
}

#[test]
fn a_drive_can_be_checked_under_a_new_name_without_the_data_folder() {
    let mut desk = Desk::with(&[("1.JPG", b"one")]).with_backup();
    desk.ingest().unwrap();
    fs::rename(desk.path("b"), desk.path("moved")).unwrap();
    fs::remove_dir_all(desk.store.root()).unwrap();
    let result = verify(&desk, VerifyTarget::Folder(desk.path("moved"))).unwrap();
    assert!(result.is_ok());
    assert_eq!(result.checked, 1);
}

#[test]
fn an_absent_destination_is_unreachable_not_missing_files() {
    let mut desk = Desk::with(&[("1.JPG", b"one")]).with_backup();
    let id = desk.ingest().unwrap().summary.job_id;
    fs::remove_dir_all(desk.path("a")).unwrap();
    let result = verify(&desk, VerifyTarget::Job(id)).unwrap();
    assert!(!result.is_ok());
    assert_eq!(result.unreachable, [desk.path("a").to_str().unwrap()]);
    assert_eq!((result.checked, result.ok), (1, 1));
}

#[test]
fn existing_files_without_a_hash_are_checked_by_size() {
    let mut desk = Desk::with(&[("1.JPG", b"one"), ("2.JPG", b"two")]);
    write_at(&desk.path("a/2026-05-10/1.JPG"), b"one", noon());
    write_at(&desk.path("a/2026-05-10/2.JPG"), b"two", noon());
    let id = desk.ingest().unwrap().summary.job_id;
    fs::write(desk.path("a/2026-05-10/2.JPG"), "longer").unwrap();
    let result = verify(&desk, VerifyTarget::Job(id)).unwrap();
    assert_eq!(result.mismatched, [found(&desk, "a", "2026-05-10/2.JPG")]);
    assert_eq!(result.ok, 1);
}

#[test]
fn a_folder_without_reports_and_a_cancelled_run_are_errors() {
    let mut desk = Desk::with(&[("1.JPG", b"one")]);
    let folder = VerifyTarget::Folder(desk.path("CARD"));
    assert!(matches!(
        verify(&desk, folder),
        Err(Error::ReportNotFound(_))
    ));
    let id = desk.ingest().unwrap().summary.job_id;
    desk.cancel.cancel();
    let cancelled = verify(&desk, VerifyTarget::Job(id));
    assert!(matches!(cancelled, Err(Error::Cancelled)));
}
