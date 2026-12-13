//! Looking after the cat: `--feed`, `--pet`, `--play` and `--mood`, and what it remembers of
//! runs on a terminal.

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Parser as _;
use pussy::{Args, Env};

struct Run {
    code: u8,
    stdout: String,
    stderr: String,
}

fn run(terminal: bool, memory: Option<&Path>, args: &[&OsString]) -> Run {
    let env = Env {
        terminal,
        memory: memory.map(Path::to_path_buf),
        ..Env::default()
    };
    let command_line = std::iter::once(&OsString::from("pussy"))
        .chain(args.iter().copied())
        .cloned()
        .collect::<Vec<_>>();
    let args = Args::try_parse_from(command_line).expect("valid arguments");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pussy::run(&args, &env, &mut out, &mut err);
    Run {
        code,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
    }
}

fn care(memory: Option<&Path>, flag: &str) -> Run {
    run(true, memory, &[&OsString::from(flag)])
}

fn memory(dir: &Path) -> PathBuf {
    dir.join("state").join("pussy").join("cat")
}

fn tricky(dir: &Path) -> OsString {
    let path = dir.join("tricky");
    std::fs::write(&path, b"ls\x1b[2K\n").unwrap();
    path.into_os_string()
}

#[test]
fn a_stray_is_adopted_by_looking_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let memory = memory(dir.path());

    let r = care(Some(&memory), "--mood");
    assert_eq!(r.code, 0);
    assert!(r.stdout.contains("a stray"), "{}", r.stdout);
    assert!(!memory.exists(), "looking at a stray doesn't adopt it");

    let r = care(Some(&memory), "--feed");
    assert_eq!((r.code, r.stderr.as_str()), (0, ""));
    assert!(
        r.stdout.contains("( ^.^ )  *crunch crunch*"),
        "{}",
        r.stdout
    );
    assert!(memory.exists());

    let r = care(Some(&memory), "--mood");
    assert!(r.stdout.contains("fed just now"), "{}", r.stdout);
    assert!(r.stdout.contains("adopted today"), "{}", r.stdout);

    let r = care(Some(&memory), "--feed");
    assert!(
        r.stdout.contains("knocks it off the counter"),
        "{}",
        r.stdout
    );
    assert!(care(Some(&memory), "--pet").stdout.contains("purrs"));
    assert!(care(Some(&memory), "--play").stdout.contains("red dot"));
}

#[test]
fn an_adopted_cat_remembers_terminal_runs_and_what_it_hissed_at() {
    let dir = tempfile::tempdir().unwrap();
    let memory = memory(dir.path());
    let file = tricky(dir.path());

    // A stray remembers nothing, so plain cat users never get a file.
    run(true, Some(&memory), &[&file]);
    assert!(!memory.exists());

    care(Some(&memory), "--pet");
    let r = run(true, Some(&memory), &[&file, &file]);
    assert!(r.stderr.contains("hissed at"), "{}", r.stderr);
    let r = care(Some(&memory), "--mood");
    assert!(
        r.stdout
            .contains("read 2 files on a terminal, hissed at 2 this week"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("( O.O )  spooked"), "{}", r.stdout);
    assert!(
        care(Some(&memory), "--pet").stdout.contains("barely"),
        "a spooked cat only tolerates petting"
    );
}

#[test]
fn a_pipe_never_touches_the_cats_memory() {
    let dir = tempfile::tempdir().unwrap();
    let memory = memory(dir.path());
    let file = tricky(dir.path());
    care(Some(&memory), "--feed");
    let before = std::fs::read(&memory).unwrap();
    let r = run(false, Some(&memory), &[&file]);
    assert_eq!(r.stdout, "ls\x1b[2K\n");
    let r = run(false, Some(&memory), &[&OsString::from("--check"), &file]);
    assert_eq!(r.code, 1);
    assert_eq!(std::fs::read(&memory).unwrap(), before);
}

#[test]
fn a_cat_that_cant_remember_still_reacts_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    // Its memory would have to go inside a regular file.
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, b"").unwrap();
    let memory = blocked.join("pussy").join("cat");

    let r = care(Some(&memory), "--feed");
    assert_eq!(r.code, 0);
    assert!(r.stdout.contains("crunch"), "{}", r.stdout);
    assert!(
        r.stderr.starts_with("pussy: 😿 it can't remember things: "),
        "{}",
        r.stderr
    );

    let r = care(None, "--play");
    assert_eq!(r.code, 0);
    assert!(r.stdout.contains("red dot"), "{}", r.stdout);
    assert!(r.stderr.contains("no home directory"), "{}", r.stderr);

    // An ordinary run on a terminal stays quiet about it: it was about the files.
    let file = tricky(dir.path());
    let r = run(true, Some(&memory), &[&OsString::from("-q"), &file]);
    assert_eq!((r.code, r.stderr.as_str()), (0, ""));
}

#[test]
fn a_damaged_memory_is_partly_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let memory = dir.path().join("cat");
    std::fs::write(&memory, b"files=3\ngarbage\n\xff\xfe\n").unwrap();
    let r = care(Some(&memory), "--mood");
    // Not valid UTF-8 at all: read as an error, so the cat says it can't remember.
    assert_eq!(r.code, 0);
    assert!(r.stderr.contains("can't remember"), "{}", r.stderr);
    std::fs::write(&memory, b"files=3\ngarbage\nfed=soon\n").unwrap();
    let r = care(Some(&memory), "--mood");
    assert_eq!(r.stderr, "");
    assert!(r.stdout.contains("read 3 files"), "{}", r.stdout);
}

#[test]
fn the_binary_keeps_its_memory_under_xdg_state_home() {
    let dir = tempfile::tempdir().unwrap();
    let pussy = || {
        let mut c = Command::new(common::pussy());
        c.env("XDG_STATE_HOME", dir.path());
        c
    };
    let out = pussy().arg("--feed").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("crunch"));
    assert!(dir.path().join("pussy").join("cat").is_file());

    let out = pussy().args(["--feed", "file"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "the cat isn't fed files");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}
