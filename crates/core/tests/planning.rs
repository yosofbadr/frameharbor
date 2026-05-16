mod support;

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

use frameharbor_core::{CancelToken, Plan, ProblemCode, plan, scan};
use support::Desk;

fn make(desk: &Desk) -> Plan {
    plan(&desk.path("CARD"), &desk.plan, &desk.cancel).unwrap()
}

fn targets(plan: &Plan) -> Vec<&str> {
    plan.files.iter().map(|f| f.copies[0].to.as_str()).collect()
}

fn problems(desk: &Desk) -> Vec<ProblemCode> {
    make(desk).problems.iter().map(|p| p.code).collect()
}

#[test]
fn files_that_share_a_target_are_numbered_in_path_order() {
    let desk = Desk::with(&[
        ("DCIM/101CANON/IMG_0001.JPG", b"second"),
        ("DCIM/100CANON/IMG_0001.JPG", b"first"),
        ("DCIM/102CANON/img_0001.jpg", b"differs only in case"),
        ("DCIM/102CANON/IMG_0001-2.JPG", b"already has the suffix"),
    ]);
    let plan = make(&desk);
    let sources: Vec<&str> = plan.files.iter().map(|f| f.file.path.as_str()).collect();
    let expected = [
        ("DCIM/100CANON/IMG_0001.JPG", "2026-05-10/IMG_0001.JPG"),
        ("DCIM/101CANON/IMG_0001.JPG", "2026-05-10/IMG_0001-2.JPG"),
        (
            "DCIM/102CANON/IMG_0001-2.JPG",
            "2026-05-10/IMG_0001-2-2.JPG",
        ),
        ("DCIM/102CANON/img_0001.jpg", "2026-05-10/img_0001-3.jpg"),
    ];
    assert_eq!(sources, expected.map(|pair| pair.0));
    assert_eq!(targets(&plan), expected.map(|pair| pair.1));
    assert_eq!(targets(&make(&desk)), expected.map(|pair| pair.1));
}

#[test]
fn sidecars_go_where_their_parent_goes() {
    let desk = Desk::with(&[("DCIM/IMG_0001.CR3", b"raw")]).layout("{date}/{kind}");
    let late = support::noon() + std::time::Duration::from_secs(3 * 86_400);
    support::write_at(&desk.source("DCIM/IMG_0001.XMP"), b"edit", late);
    support::write_at(&desk.source("DCIM/LONE.XMP"), b"edit", late);
    let expected = [
        "2026-05-10/Photos/IMG_0001.CR3",
        "2026-05-10/Photos/IMG_0001.XMP",
        "2026-05-13/Other/LONE.XMP",
    ];
    assert_eq!(targets(&make(&desk)), expected);
}

#[test]
fn junk_is_ignored_and_special_files_are_listed() {
    let desk = Desk::with(&[
        ("DCIM/IMG_0001.JPG", b"photo"),
        ("DCIM/._IMG_0001.JPG", b"junk"),
        (".DS_Store", b"junk"),
        (".Trashes/501/IMG_0009.JPG", b"junk"),
        (".frameharbor/report.json", b"junk"),
        (".IMG_1.JPG.20250101-000000-abcd.fhpart", b"junk"),
        ("NOTES.BIN", b"unknown but the user's"),
    ]);
    symlink("/etc/hosts", desk.source("link")).unwrap();
    symlink("..", desk.source("loop")).unwrap();
    let _socket = UnixListener::bind(desk.source("socket")).unwrap();

    let summary = scan(&desk.path("CARD"), &CancelToken::new())
        .unwrap()
        .summary(true);
    let paths: Vec<String> = summary
        .entries
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(paths, ["DCIM/IMG_0001.JPG", "NOTES.BIN"]);
    assert_eq!(summary.ignored, 5);
    let skipped: Vec<(&str, &str)> = summary
        .skipped
        .iter()
        .map(|entry| (entry.path.as_str(), entry.reason.as_str()))
        .collect();
    let expected = [
        ("link", "symlink"),
        ("loop", "symlink"),
        ("socket", "socket"),
    ];
    assert_eq!(skipped, expected);
}

#[test]
fn a_missing_destination_is_fine_if_its_parent_exists() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    assert!(!desk.path("a").exists());
    assert_eq!(problems(&desk), []);
    for missing in [desk.path("x/y"), PathBuf::from("/Volumes/FH_NOT_MOUNTED")] {
        desk.plan.destinations = vec![missing];
        assert_eq!(problems(&desk), [ProblemCode::DestinationMissing]);
    }
}

#[test]
fn source_and_destination_must_not_contain_each_other() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    for inside in ["CARD", "CARD/backup"] {
        desk.plan.destinations = vec![desk.path(inside)];
        assert_eq!(problems(&desk), [ProblemCode::DestinationInsideSource]);
    }
    desk.plan.destinations = vec![desk.path("")];
    assert_eq!(problems(&desk), [ProblemCode::SourceInsideDestination]);
}

#[test]
fn the_same_destination_twice_is_a_problem_under_any_spelling() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    for exists in [false, true] {
        if exists {
            fs::create_dir(desk.path("a")).unwrap();
        }
        desk.plan.destinations = vec![desk.path("a"), desk.path("A")];
        assert_eq!(
            problems(&desk),
            [ProblemCode::DuplicateDestination],
            "{exists}"
        );
    }
}

#[test]
fn nothing_to_copy_or_nowhere_to_copy_it_are_problems() {
    let mut desk = Desk::with(&[]);
    assert_eq!(problems(&desk), [ProblemCode::SourceEmpty]);
    desk.add("IMG_0001.JPG", b"one");
    desk.plan.destinations.clear();
    assert_eq!(problems(&desk), [ProblemCode::NoDestination]);
    assert_eq!(targets(&make(&desk)), ["2026-05-10/IMG_0001.JPG"]);
}
