//! The cat as a pet: `--tamagotchi` refuses anything but a terminal, and an adopted cat
//! remembers runs on a terminal (the screen itself is tested in `src/tui.rs`).

mod common;

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use clap::Parser as _;
use pussy::{Args, Env};

struct Run {
    code: u8,
    stdout: String,
    stderr: String,
}

fn run(terminal: bool, memory: &Path, args: &[&OsString]) -> Run {
    let env = Env {
        terminal,
        memory: Some(memory.to_path_buf()),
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

fn tricky(dir: &Path) -> OsString {
    let path = dir.join("tricky");
    std::fs::write(&path, b"ls\x1b[2K\n").unwrap();
    path.into_os_string()
}

/// An adopted cat, as `--tamagotchi` would have saved it.
fn adopt(memory: &Path) {
    std::fs::create_dir_all(memory.parent().unwrap()).unwrap();
    std::fs::write(
        memory,
        "adopted=1\nfed=1\npetted=1\nplayed=1\nfiles=0\nhissed=\n",
    )
    .unwrap();
}

fn remembered(memory: &Path) -> String {
    std::fs::read_to_string(memory).unwrap()
}

#[test]
fn the_cat_only_comes_out_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let r = run(false, &dir.path().join("cat"), &[&"--tamagotchi".into()]);
    assert_eq!(r.code, 1);
    assert_eq!(r.stdout, "");
    assert_eq!(r.stderr, "pussy: 😼 the cat only comes out on a terminal\n");

    let out = Command::new(common::pussy())
        .arg("--tamagotchi")
        .env("XDG_STATE_HOME", dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert!(String::from_utf8_lossy(&out.stderr).contains("only comes out on a terminal"));
    assert!(
        !dir.path().join("pussy").exists(),
        "a refusal adopts nothing"
    );
}

#[test]
fn a_stray_remembers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let memory = dir.path().join("pussy").join("cat");
    let file = tricky(dir.path());
    let r = run(true, &memory, &[&file]);
    assert!(r.stderr.contains("hissed at"), "{}", r.stderr);
    assert!(!memory.exists(), "plain cat users never get a file");
}

#[test]
fn an_adopted_cat_remembers_terminal_runs_and_what_it_hissed_at() {
    let dir = tempfile::tempdir().unwrap();
    let memory = dir.path().join("pussy").join("cat");
    let file = tricky(dir.path());
    let clean = dir.path().join("clean");
    std::fs::write(&clean, b"hello\n").unwrap();
    adopt(&memory);

    let r = run(true, &memory, &[&file, &clean.into_os_string(), &file]);
    assert_eq!(r.code, 0);
    let saved = remembered(&memory);
    assert!(saved.contains("files=3\n"), "{saved}");
    let hisses = saved
        .lines()
        .find_map(|l| l.strip_prefix("hissed="))
        .unwrap();
    assert_eq!(hisses.split(',').count(), 2, "{saved}");
}

#[test]
fn a_pipe_never_touches_the_cats_memory() {
    let dir = tempfile::tempdir().unwrap();
    let memory = dir.path().join("pussy").join("cat");
    let file = tricky(dir.path());
    adopt(&memory);
    let before = remembered(&memory);
    let r = run(false, &memory, &[&file]);
    assert_eq!(r.stdout, "ls\x1b[2K\n");
    let r = run(false, &memory, &[&"--check".into(), &file]);
    assert_eq!(r.code, 1);
    assert_eq!(remembered(&memory), before);
}

#[test]
fn a_cat_that_cant_remember_runs_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let memory = dir.path().join("cat");
    // Its memory is a directory: unreadable as a file, and unwritable.
    std::fs::create_dir(&memory).unwrap();
    let file = tricky(dir.path());
    let r = run(true, &memory, &[&"-q".into(), &file]);
    assert_eq!((r.code, r.stderr.as_str()), (0, ""));
}
