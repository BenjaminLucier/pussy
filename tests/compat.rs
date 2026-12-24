//! Piped output is byte for byte what the system's cat writes, over the fixture corpus.
//!
//! The reference is GNU cat when available (`gcat` from Homebrew's coreutils, `gnucat` on
//! Ubuntu 26.04, or `cat`), which covers every flag and multi-file state. Otherwise it is BSD cat
//! (macOS), compared on the flags the two share, one file at a time (BSD numbers each file from 1).

mod common;

use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::process::{Command, Stdio};

use common::{corpus, output, pussy};

#[derive(Debug)]
enum Reference {
    Gnu(OsString),
    Bsd(OsString),
}

fn reference() -> Option<Reference> {
    let is_gnu = |cmd: &str| {
        Command::new(cmd)
            .arg("--version")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("GNU coreutils"))
    };
    // Homebrew calls GNU cat `gcat`; Ubuntu 26.04, whose `cat` is uutils, calls it `gnucat`.
    if let Some(gnu) = ["gcat", "gnucat", "cat"]
        .into_iter()
        .find(|cmd| is_gnu(cmd))
    {
        Some(Reference::Gnu(gnu.into()))
    } else if cfg!(unix) {
        Some(Reference::Bsd("/bin/cat".into()))
    } else {
        None
    }
}

const GNU_FLAGS: &[&[&str]] = &[
    &[],
    &["-n"],
    &["-b"],
    &["-s"],
    &["-E"],
    &["-T"],
    &["-v"],
    &["-A"],
    &["-e"],
    &["-t"],
    &["-u"],
    &["-ns"],
    &["-bE"],
    &["-sT"],
    &["-vET"],
    &["-n", "-b", "-s"],
    &["--number", "--show-ends"],
    &["--show-all", "--squeeze-blank"],
    &["--number-nonblank", "--show-tabs", "--show-nonprinting"],
];

const BSD_FLAGS: &[&[&str]] = &[
    &[],
    &["-n"],
    &["-b"],
    &["-s"],
    &["-v"],
    &["-e"],
    &["-t"],
    &["-u"],
    &["-ns"],
    &["-vt"],
];

fn assert_same(cat: &OsStr, flags: &[&str], files: &[&OsStr]) {
    let args: Vec<&OsStr> = flags
        .iter()
        .map(OsStr::new)
        .chain(files.iter().copied())
        .collect();
    let expected = output(cat, &args);
    let actual = output(pussy(), &args);
    assert!(
        expected.stdout == actual.stdout,
        "stdout differs for {flags:?} {files:?}: cat wrote {} bytes, pussy {}",
        expected.stdout.len(),
        actual.stdout.len(),
    );
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code for {flags:?} {files:?}"
    );
}

#[test]
fn every_file_and_flag_matches_cat() {
    let Some(reference) = reference() else { return };
    let corpus = corpus();
    let (cat, flags) = match &reference {
        Reference::Gnu(cat) => (cat, GNU_FLAGS),
        Reference::Bsd(cat) => (cat, BSD_FLAGS),
    };
    for file in &corpus.files {
        for flags in flags {
            assert_same(cat, flags, &[file.as_os_str()]);
        }
    }
}

#[test]
fn files_run_together_like_gnu_cat() {
    // Line numbers, squeezing and a held CR carry from one file to the next in GNU cat only.
    let Some(Reference::Gnu(cat)) = reference() else {
        return;
    };
    let corpus = corpus();
    let all: Vec<&OsStr> = corpus.files.iter().map(|f| f.as_os_str()).collect();
    for flags in GNU_FLAGS {
        assert_same(&cat, flags, &all);
    }
    let pairs = [
        ("no-trailing-newline", "blank-lines"),
        ("cr-at-end", "crlf"),
        ("cr-at-end", "text"),
    ];
    for (a, b) in pairs {
        let a = corpus.dir.path().join(a);
        let b = corpus.dir.path().join(b);
        for flags in GNU_FLAGS {
            assert_same(&cat, flags, &[a.as_os_str(), b.as_os_str()]);
        }
    }
}

#[test]
fn missing_files_and_directories_match_cat() {
    let Some(Reference::Gnu(cat) | Reference::Bsd(cat)) = reference() else {
        return;
    };
    let corpus = corpus();
    let text = corpus.dir.path().join("text");
    let missing = corpus.dir.path().join("missing");
    let args = [
        missing.as_os_str(),
        text.as_os_str(),
        corpus.dir.path().as_os_str(),
    ];
    let expected = output(&cat, &args);
    let actual = output(pussy(), &args);
    assert_eq!(expected.stdout, actual.stdout);
    assert_eq!(expected.status.code(), actual.status.code());
    let messages = |stderr: &[u8], name: &str| {
        String::from_utf8_lossy(stderr)
            .replace(name, "CAT")
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let cat_name = std::path::Path::new(&cat)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        messages(&expected.stderr, &cat_name),
        messages(&actual.stderr, "pussy")
    );
}

#[test]
fn stdin_and_dash_match_cat() {
    let Some(Reference::Gnu(cat) | Reference::Bsd(cat)) = reference() else {
        return;
    };
    let corpus = corpus();
    let text = corpus.dir.path().join("text");
    let input = std::fs::read(corpus.dir.path().join("crlf")).unwrap();
    let run = |program: &OsStr| {
        let mut child = Command::new(program)
            .args([
                OsStr::new("-n"),
                OsStr::new("-"),
                text.as_os_str(),
                OsStr::new("-"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&input).unwrap();
        child.wait_with_output().unwrap()
    };
    let expected = run(&cat);
    let actual = run(pussy().as_os_str());
    if matches!(reference(), Some(Reference::Gnu(_))) {
        assert_eq!(expected.stdout, actual.stdout);
    }
    assert_eq!(expected.status.code(), actual.status.code());
}

#[test]
#[cfg(target_os = "linux")]
fn linux_compares_with_gnu_cat() {
    // So CI can't quietly fall back to the smaller BSD comparison.
    assert!(
        matches!(reference(), Some(Reference::Gnu(_))),
        "{:?}",
        reference()
    );
}
