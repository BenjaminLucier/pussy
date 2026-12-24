//! What pussy does when standard output is a terminal, through the library's `run` with a
//! pretend terminal, and its own flags (`--trust`, `--clean`, `--check`, `--force`, `--quiet`).

mod common;

use std::cell::RefCell;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Parser as _;
use pussy::{Args, Env};

const TERMINAL: Env = Env {
    terminal: true,
    stderr_terminal: true,
    color: false,
    output: None,
    mischief: false,
    memory: None,
};
const PIPE: Env = Env {
    terminal: false,
    stderr_terminal: false,
    color: false,
    output: None,
    mischief: false,
    memory: None,
};

struct Run {
    code: u8,
    stdout: String,
    stderr: String,
}

fn parse(flags: &[&str], files: &[&Path]) -> Args {
    let command_line = std::iter::once(OsString::from("pussy"))
        .chain(flags.iter().map(OsString::from))
        .chain(files.iter().map(|f| f.as_os_str().to_owned()));
    Args::try_parse_from(command_line).expect("valid arguments")
}

fn run(env: &Env, flags: &[&str], files: &[&Path]) -> Run {
    let args = parse(flags, files);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = pussy::run(&args, env, &mut out, &mut err);
    Run {
        code,
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
    }
}

/// One screen that standard output and standard error both draw on, in the order they write.
struct Screen<'a>(&'a RefCell<Vec<u8>>);

impl Write for Screen<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn screen(flags: &[&str], files: &[&Path]) -> String {
    let drawn = RefCell::new(Vec::new());
    pussy::run(
        &parse(flags, files),
        &TERMINAL,
        &mut Screen(&drawn),
        &mut Screen(&drawn),
    );
    String::from_utf8(drawn.into_inner()).unwrap()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

const TRICKY: &[u8] =
    "echo safe\nrm -rf ~\n\x1b[1A\x1b[2Kls\nlet admin = false; /*\u{202E} } if (admin) */\n"
        .as_bytes();

#[test]
fn terminal_output_is_neutralised_and_explained() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let r = run(&TERMINAL, &[], &[&file]);
    assert_eq!(
        r.stdout,
        "echo safe\nrm -rf ~\n␛[1A␛[2Kls\nlet admin = false; /*<RLO> } if (admin) */\n"
    );
    assert_eq!(
        r.stderr,
        "pussy: 🙀 hissed at 2 escape sequences (line 3 tried to erase line 2), \
         1 bidi control (line 4)\n"
    );
    assert_eq!(r.code, 0);
}

#[test]
fn pipe_output_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let r = run(&PIPE, &[], &[&file]);
    assert_eq!(r.stdout.as_bytes(), TRICKY);
    assert_eq!(r.stderr, "");
}

#[test]
fn trust_is_plain_cat_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let r = run(&TERMINAL, &["--trust"], &[&file]);
    assert_eq!(r.stdout.as_bytes(), TRICKY);
    assert_eq!(r.stderr, "");
}

#[test]
fn clean_neutralises_in_a_pipe_without_styling() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let r = run(&PIPE, &["--clean", "--quiet"], &[&file]);
    assert!(r.stdout.contains("␛[2K") && r.stdout.contains("<RLO>"));
    assert!(!r.stdout.contains('\x1b'));
    assert_eq!(r.stderr, "");
}

#[test]
fn clean_text_is_identical_on_a_terminal() {
    let corpus = common::corpus();
    let file = corpus.dir.path().join("text");
    let utf8 = "café 日本語 🐈 👨‍👩‍👧 می‌خواهم\r\nend";
    let utf8_file = write(corpus.dir.path(), "clean-utf8", utf8.as_bytes());
    let r = run(&TERMINAL, &[], &[&file, &utf8_file]);
    assert_eq!(r.stdout, format!("hello\nworld\n{utf8}"));
    assert_eq!(r.stderr, "");
}

#[test]
fn styling_marks_what_was_neutralised() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "f", b"a\x1b[31mb");
    let r = run(
        &Env {
            color: true,
            ..TERMINAL
        },
        &["-q"],
        &[&file],
    );
    assert_eq!(r.stdout, "a\x1b[2m␛[31m\x1b[22mb");
}

#[test]
fn cat_flags_apply_to_the_safe_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "f", b"\x1b[2Ka\tb\n\n\n\nc\n");
    let r = run(&TERMINAL, &["-nsT", "-q"], &[&file]);
    assert_eq!(r.stdout, "     1\t␛[2Ka^Ib\n     2\t\n     3\tc\n");
}

#[test]
fn show_nonprinting_still_explains() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "f", b"\x1b]52;c;eA==\x07\n");
    let r = run(&TERMINAL, &["-v"], &[&file]);
    assert_eq!(r.stdout, "^[]52;c;eA==^G\n");
    assert_eq!(
        r.stderr,
        "pussy: 🙀 hissed at 1 escape sequence (line 1 tried to write to the clipboard (OSC 52))\n"
    );
}

#[test]
fn several_files_name_each_summary() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a b", "x\u{200B}\n".as_bytes());
    let b = write(dir.path(), "plain", b"fine\n");
    let r = run(&TERMINAL, &[], &[&a, &b]);
    let name = a.display().to_string();
    assert_eq!(
        r.stderr,
        format!("pussy: '{name}': 🙀 hissed at 1 invisible character (line 1)\n")
    );
}

const HISS: &str = "pussy: 🙀 hissed at 1";

#[test]
fn the_summary_starts_on_its_own_line() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [(&[&str], &[u8], &str); 7] = [
        (&[], b"\x07end", "␇end\n"),
        (&[], b"\x07end\n", "␇end\n"),
        (&[], b"end\x1b[2K", "end␛[2K\n"),
        (&[], b"end\x1b[2", "end␛[2\n"),
        (&[], b"end\r", "end␍\n"),
        (&["-v"], b"end\r", "end^M\n"),
        (&["-E"], b"\x07end\n", "␇end$\n"),
    ];
    for (flags, bytes, text) in cases {
        let file = write(dir.path(), "f", bytes);
        let drawn = screen(flags, &[&file]);
        assert!(
            drawn.starts_with(&format!("{text}{HISS}")),
            "{flags:?} {bytes:?}: {drawn:?}"
        );
    }
}

#[test]
fn several_summaries_share_one_new_line() {
    let dir = tempfile::tempdir().unwrap();
    let open = write(dir.path(), "open", b"\x07open");
    let closed = write(dir.path(), "closed", b"\x07closed\n");
    let empty = write(dir.path(), "empty", b"");

    let drawn = screen(&[], &[&closed, &open, &empty]);
    let lines: Vec<&str> = drawn.lines().collect();
    assert_eq!(lines[..2], ["␇closed", "␇open"], "{drawn:?}");
    assert_eq!(lines.len(), 4, "{drawn:?}");
    assert!(lines[2..].iter().all(|l| l.starts_with("pussy: ")));

    let drawn = screen(&[], &[&open, &closed]);
    assert!(drawn.starts_with("␇open␇closed\npussy: "), "{drawn:?}");
}

#[test]
fn an_error_message_already_ends_the_line() {
    let dir = tempfile::tempdir().unwrap();
    let open = write(dir.path(), "open", b"\x07open");
    let bin = write(dir.path(), "bin", b"\0");
    let missing = dir.path().join("missing");
    for other in [&missing, &bin] {
        let drawn = screen(&[], &[&open, other]);
        assert!(!drawn.contains("\n\n"), "{drawn:?}");
        assert!(drawn.lines().last().unwrap().contains("🙀 hissed at 1"));
    }
}

#[test]
fn an_error_message_starts_on_its_own_line() {
    let dir = tempfile::tempdir().unwrap();
    let open = write(dir.path(), "open", b"open");
    let closed = write(dir.path(), "closed", b"closed\n");
    let bin = write(dir.path(), "bin", b"\0");
    let missing = dir.path().join("missing");
    for other in [&missing, &bin] {
        let drawn = screen(&[], &[&open, other, other]);
        assert!(drawn.starts_with("open\npussy: "), "{drawn:?}");
        assert_eq!(drawn.lines().count(), 3, "{drawn:?}");
        let drawn = screen(&[], &[&closed, other]);
        assert!(drawn.starts_with("closed\npussy: "), "{drawn:?}");
    }

    let logged = Env {
        stderr_terminal: false,
        ..TERMINAL
    };
    for env in [&logged, &PIPE] {
        let r = run(env, &[], &[&open, &missing]);
        assert_eq!(r.stdout, "open");
        assert!(r.stderr.starts_with("pussy: "), "{:?}", r.stderr);
    }
}

#[test]
fn the_new_line_is_only_for_a_summary_on_the_same_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let tricky = write(dir.path(), "tricky", b"\x07end");
    let plain = write(dir.path(), "plain", b"end");

    let r = run(&TERMINAL, &[], &[&tricky]);
    assert_eq!(r.stdout, "␇end");

    let logged = Env {
        stderr_terminal: false,
        ..TERMINAL
    };
    let r = run(&logged, &[], &[&tricky]);
    assert_eq!(r.stdout, "␇end");
    assert!(r.stderr.starts_with(HISS), "{:?}", r.stderr);

    let piped = Env {
        stderr_terminal: true,
        ..PIPE
    };
    let r = run(&piped, &["--clean"], &[&tricky]);
    assert_eq!(r.stdout, "␇end");
    assert!(r.stderr.starts_with(HISS), "{:?}", r.stderr);
    let r = run(&piped, &[], &[&tricky]);
    assert_eq!((r.stdout.as_str(), r.stderr.as_str()), ("\x07end", ""));

    assert_eq!(screen(&[], &[&plain]), "end");
    assert_eq!(screen(&["--quiet"], &[&tricky]), "␇end");
    assert_eq!(screen(&["--trust"], &[&tricky]), "\x07end");
    assert!(screen(&["--check"], &[&tricky]).starts_with("pussy: 🙀 coughed up"));
}

#[test]
fn quiet_drops_the_summary() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let r = run(&TERMINAL, &["--quiet"], &[&file]);
    assert_eq!(r.stderr, "");
}

#[test]
fn binary_is_refused_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let bin = write(dir.path(), "bin", b"\x7fELF\x00\x01\x1b[2J");
    let text = write(dir.path(), "text", b"after\n");
    let r = run(&TERMINAL, &[], &[&bin, &text]);
    assert_eq!(r.stdout, "after\n");
    assert!(
        r.stderr.contains("😼 not eating that: it's a binary file"),
        "{}",
        r.stderr
    );
    assert!(r.stderr.contains("--force"));
    assert_eq!(r.code, 0);

    let r = run(&TERMINAL, &["-v"], &[&bin]);
    assert_eq!(r.stdout, "^?ELF^@^A^[[2J");

    let r = run(&TERMINAL, &["--force", "-q"], &[&bin]);
    assert_eq!(r.stdout, "␡ELF␀␁␛[2J");

    let r = run(&PIPE, &[], &[&bin]);
    assert_eq!(r.stdout.as_bytes(), b"\x7fELF\x00\x01\x1b[2J");
}

#[test]
fn huge_files_are_refused_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(pussy::HUGE + 1)
        .unwrap();
    let r = run(&TERMINAL, &[], &[&path]);
    assert_eq!(r.stdout, "");
    assert!(
        r.stderr.contains("😼 too big to swallow (32.0 MiB)"),
        "{}",
        r.stderr
    );
    assert!(r.stderr.contains("pussy --clean"));
}

#[test]
fn check_exits_1_when_anything_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let bad = write(dir.path(), "bad", TRICKY);
    let good = write(dir.path(), "good", "café 🐈\n".as_bytes());
    let bin = write(dir.path(), "bin", b"\x00\x1b[2J");

    let r = run(&PIPE, &["--check"], &[&good, &bin]);
    assert_eq!((r.code, r.stdout.as_str(), r.stderr.as_str()), (0, "", ""));

    let r = run(&PIPE, &["--check"], &[&good, &bad]);
    assert_eq!(r.code, 1);
    assert_eq!(r.stdout, "");
    // Windows paths have backslashes, so the name is quoted there; only its end is certain.
    assert!(
        r.stderr.starts_with("pussy: ")
            && r.stderr.contains("bad: 🙀 coughed up 2 escape sequences")
            || r.stderr.contains("bad': 🙀 coughed up 2 escape sequences"),
        "{}",
        r.stderr
    );

    let r = run(&TERMINAL, &["--check", "--quiet"], &[&bad]);
    assert_eq!((r.code, r.stdout.as_str(), r.stderr.as_str()), (1, "", ""));

    let missing = dir.path().join("missing");
    let r = run(&PIPE, &["--check"], &[&bad, &missing]);
    assert_eq!(r.code, 2);
}

// The check compares device and inode numbers, which only Unix has; elsewhere `pussy f >> f`
// would append to its own input for ever.
#[cfg(unix)]
#[test]
fn input_file_is_output_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "f", b"data\n");
    let out = std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .unwrap();
    let result = Command::new(common::pussy())
        .arg(&file)
        .stdout(out)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.ends_with(": input file is output file\n"),
        "{stderr}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"data\n");
}

#[test]
fn bad_option_exits_1_like_cat() {
    let result = Command::new(common::pussy()).arg("-z").output().unwrap();
    assert_eq!(result.status.code(), Some(1));
    let result = Command::new(common::pussy())
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0));
}

#[test]
fn error_messages_quote_hostile_names() {
    let dir = tempfile::tempdir().unwrap();
    let name = dir.path().join("x\x1b]0;pwned\x07");
    let r = run(&TERMINAL, &[], &[&name]);
    assert!(!r.stderr.contains('\x1b'), "{:?}", r.stderr);
    assert!(r.stderr.contains("$'\\033'"), "{:?}", r.stderr);
    assert_eq!(r.code, 1);
}

#[test]
fn errors_are_grumpy_on_a_terminal_and_plain_in_a_pipe() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let name = missing.display().to_string();
    let r = run(&TERMINAL, &[], &[&missing]);
    assert!(r.stderr.starts_with("pussy: 😾 "), "{}", r.stderr);
    assert!(
        r.stderr.ends_with(": No such file or directory\n"),
        "{}",
        r.stderr
    );
    let r = run(&PIPE, &[], &[&missing]);
    assert!(!r.stderr.contains('😾'), "{}", r.stderr);
    assert!(r.stderr.contains(&name) || cfg!(windows), "{}", r.stderr);
    assert_eq!(r.code, 1);
}

#[test]
fn a_mischievous_cat_confesses_only_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "tricky", TRICKY);
    let playful = Env {
        mischief: true,
        ..TERMINAL
    };
    let r = run(&playful, &[], &[&file]);
    assert!(
        r.stderr
            .ends_with(", and knocked something off your desk\n"),
        "{}",
        r.stderr
    );
    let r = run(
        &Env {
            mischief: true,
            ..PIPE
        },
        &["--check"],
        &[&file],
    );
    assert!(!r.stderr.contains("desk"), "{}", r.stderr);
}

#[test]
fn meow() {
    let r = run(&PIPE, &["--meow"], &[]);
    assert!(r.stdout.contains("meow"), "{}", r.stdout);
    assert_eq!((r.code, r.stderr.as_str()), (0, ""));
}
