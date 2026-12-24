//! pussy: a cat that is exact in a pipe and careful on a terminal.
//!
//! The binary in `main.rs` parses arguments and looks at its environment; everything else is
//! here so it can be tested: [`run`] prints the files, and the modules do the work.

pub mod cli;
mod format;
mod pet;
mod quote;
mod report;
mod sanitize;
mod tui;

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{self, Read, Seek, Write};
use std::path::PathBuf;

pub use cli::Args;
use format::Formatter;
pub use pet::memory_path;
use sanitize::{Finding, Sanitizer};

/// How much is read at a time.
const BUFFER: usize = 128 * 1024;

/// Files larger than this aren't printed to a terminal without `--force`.
pub const HUGE: u64 = 32 * 1024 * 1024;

/// What `run` needs to know about the process it runs in.
#[derive(Debug, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about the process"
)]
pub struct Env {
    /// Standard output is a terminal: neutralise unless `--trust`.
    pub terminal: bool,
    /// Standard error is a terminal: with `terminal`, a message must not join unfinished text.
    pub stderr_terminal: bool,
    /// Style what is neutralised (dim and reverse video); off when `NO_COLOR` is set.
    pub color: bool,
    /// Standard output is this regular file, for the "input file is output file" check.
    pub output: Option<FileId>,
    /// The cat is feeling playful: a summary on a terminal ends with a confession. `main` rolls
    /// for it, about one run in 4096.
    pub mischief: bool,
    /// Where the cat keeps its memory ([`memory_path`]), or `None` for a cat that remembers
    /// nothing. Read and written only by `--tamagotchi` and, once the cat has been adopted
    /// there, at the end of a run on a terminal.
    pub memory: Option<PathBuf>,
}

/// What `pussy --meow` prints.
const MEOW: &str = r" /\_/\
( o.o )  meow
 > ^ <
";

/// A file's identity: its device and inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId {
    dev: u64,
    ino: u64,
}

impl FileId {
    #[cfg(unix)]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "other platforms have no inode to compare"
    )]
    fn of(metadata: &Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt as _;
        Some(Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }

    #[cfg(not(unix))]
    fn of(_metadata: &Metadata) -> Option<Self> {
        None
    }

    /// Standard output's identity, when it is a regular file.
    pub fn of_stdout() -> Option<Self> {
        let file = duplicate(&io::stdout())?;
        let metadata = file.metadata().ok()?;
        if metadata.is_file() {
            Self::of(&metadata)
        } else {
            None
        }
    }
}

/// A [`File`] sharing a standard stream's descriptor, to look at its metadata and position.
#[cfg(unix)]
fn duplicate(stream: &impl std::os::fd::AsFd) -> Option<File> {
    stream.as_fd().try_clone_to_owned().ok().map(File::from)
}

#[cfg(not(unix))]
fn duplicate<T>(_stream: &T) -> Option<File> {
    None
}

/// How the files are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Exactly as cat would.
    Raw,
    /// Neutralised; `terminal` adds the binary and size guards and the styling.
    Safe { terminal: bool },
    /// Analysed only.
    Check,
}

enum Failure {
    Read(io::Error),
    Write(io::Error),
}

enum Outcome {
    Done(Vec<Finding>),
    Refused(String),
}

/// One input file, or standard input.
enum Input {
    Stdin(io::StdinLock<'static>),
    File(File),
}

impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Input::Stdin(s) => s.read(buf),
            Input::File(f) => f.read(buf),
        }
    }
}

impl Input {
    fn open(name: &OsStr) -> io::Result<Self> {
        if name == "-" {
            Ok(Input::Stdin(io::stdin().lock()))
        } else {
            File::open(name).map(Input::File)
        }
    }

    fn metadata(&self) -> Option<Metadata> {
        match self {
            Input::Stdin(_) => duplicate(&io::stdin())?.metadata().ok(),
            Input::File(f) => f.metadata().ok(),
        }
    }

    /// Where reading starts: GNU cat refuses only when there is something left to read.
    fn position(&self) -> u64 {
        match self {
            Input::Stdin(_) => duplicate(&io::stdin())
                .and_then(|mut f| f.stream_position().ok())
                .unwrap_or(0),
            Input::File(_) => 0,
        }
    }
}

/// Prints `args.files` to `stdout` as the arguments and `env` say, writes messages to
/// `stderr`, and returns the exit code.
pub fn run(args: &Args, env: &Env, stdout: &mut impl Write, stderr: &mut impl Write) -> u8 {
    if args.meow {
        return match stdout.write_all(MEOW.as_bytes()) {
            Ok(()) => 0,
            Err(e) => write_failure(&e, stderr),
        };
    }
    if args.tamagotchi {
        return tui::run(env, stdout, stderr);
    }
    let mode = if args.check {
        Mode::Check
    } else if args.trust || (!env.terminal && !args.clean) {
        Mode::Raw
    } else {
        Mode::Safe {
            terminal: env.terminal,
        }
    };
    let options = args.format_options();
    let names: Vec<OsString> = if args.files.is_empty() {
        vec![OsString::from("-")]
    } else {
        args.files.clone()
    };
    let mut printer = Printer {
        mode,
        args,
        style: env.color && env.terminal,
        formatter: Formatter::new(options),
        buffer: vec![0; BUFFER],
        sanitized: Vec::new(),
        formatted: Vec::new(),
        one_screen: env.terminal && env.stderr_terminal,
        mid_line: false,
    };

    // On a terminal, errors come from a grumpy cat; anywhere else they read exactly like cat's.
    let grumpy = if env.terminal { "😾 " } else { "" };
    let mut failed = false;
    let mut read: u64 = 0;
    let mut reports = Vec::new();
    for name in &names {
        let shown = quote::quote(name);
        let mut input = match Input::open(name) {
            Ok(input) => input,
            Err(e) => {
                let why = describe_open(name, &e);
                printer.complain(stderr, &format!("{grumpy}{shown}: {why}"));
                failed = true;
                continue;
            }
        };
        let metadata = input.metadata();
        if let (Some(output), Some(m)) = (env.output, &metadata)
            && mode != Mode::Check
            && m.is_file()
            && FileId::of(m) == Some(output)
            && input.position() < m.len()
        {
            printer.complain(
                stderr,
                &format!("{grumpy}{shown}: input file is output file"),
            );
            failed = true;
            continue;
        }
        let size = metadata.filter(Metadata::is_file).map(|m| m.len());
        match printer.print(&mut input, size, &shown, stdout) {
            Ok(Outcome::Done(findings)) => {
                read += 1;
                if !findings.is_empty() {
                    reports.push((shown, findings));
                }
            }
            Ok(Outcome::Refused(why)) => {
                printer.complain(stderr, &format!("{shown}: 😼 {why}"));
            }
            Err(Failure::Read(e)) => {
                printer.complain(stderr, &format!("{grumpy}{shown}: {}", describe_io(&e)));
                failed = true;
            }
            Err(Failure::Write(e)) => return write_failure(&e, stderr),
        }
    }
    let mut rest = Vec::new();
    printer.formatter.finish(&mut rest);
    if let Err(e) = stdout.write_all(&rest).and_then(|()| stdout.flush()) {
        return write_failure(&e, stderr);
    }

    if !args.quiet && !reports.is_empty() {
        printer.end_line(stderr);
        summarise(&reports, names.len() > 1, mode, env, stderr);
    }
    if env.terminal {
        pet::witness(env.memory.as_deref(), read, reports.len());
    }

    match mode {
        Mode::Check if failed => 2,
        Mode::Check if !reports.is_empty() => 1,
        _ => u8::from(failed),
    }
}

/// One line per file on what the cat hissed at (or, under `--check`, coughed up).
fn summarise(
    reports: &[(String, Vec<Finding>)],
    name_files: bool,
    mode: Mode,
    env: &Env,
    stderr: &mut impl Write,
) {
    let verb = if mode == Mode::Check {
        "coughed up"
    } else {
        "hissed at"
    };
    let confession = if env.mischief && env.terminal && mode != Mode::Check {
        ", and knocked something off your desk"
    } else {
        ""
    };
    for (shown, findings) in reports {
        if let Some(summary) = report::describe(findings) {
            let _ = if name_files {
                writeln!(stderr, "pussy: {shown}: 🙀 {verb} {summary}{confession}")
            } else {
                writeln!(stderr, "pussy: 🙀 {verb} {summary}{confession}")
            };
        }
    }
}

struct Printer<'a> {
    mode: Mode,
    args: &'a Args,
    style: bool,
    formatter: Formatter,
    buffer: Vec<u8>,
    sanitized: Vec<u8>,
    formatted: Vec<u8>,
    /// Standard output and standard error share a terminal, so a message can land on text.
    one_screen: bool,
    /// The last thing written was text that hasn't ended its line.
    mid_line: bool,
}

impl Printer<'_> {
    fn print(
        &mut self,
        input: &mut Input,
        size: Option<u64>,
        shown: &str,
        out: &mut impl Write,
    ) -> Result<Outcome, Failure> {
        let options = self.args.format_options();
        let guard = matches!(self.mode, Mode::Safe { terminal: true }) && !self.args.force;
        if guard && let Some(size) = size.filter(|&s| s > HUGE) {
            return Ok(Outcome::Refused(format!(
                "too big to swallow ({}); --force shows it anyway, or page it with: \
                 pussy --clean {shown} | less",
                human_size(size)
            )));
        }
        if self.mode == Mode::Raw && options.is_plain() {
            return copy(input, out).map(|()| Outcome::Done(Vec::new()));
        }

        let mut sanitizer = Sanitizer::new(self.style);
        let mut findings = Vec::new();
        let mut first = true;
        loop {
            let n = read(input, &mut self.buffer).map_err(Failure::Read)?;
            if n == 0 {
                break;
            }
            let chunk = &self.buffer[..n];
            if first && chunk.contains(&0) {
                if self.mode == Mode::Check {
                    // Binary files aren't text a terminal would be tricked by.
                    return Ok(Outcome::Done(Vec::new()));
                }
                if guard && !options.show_nonprinting {
                    return Ok(Outcome::Refused(
                        "not eating that: it's a binary file (it has NUL bytes); -v shows it \
                         escaped, --force shows it anyway"
                            .to_owned(),
                    ));
                }
            }
            first = false;
            self.sanitized.clear();
            self.formatted.clear();
            match self.mode {
                Mode::Check => sanitizer.feed(chunk, &mut self.sanitized),
                Mode::Raw => self.formatter.push(chunk, &mut self.formatted),
                Mode::Safe { .. } if options.show_nonprinting => {
                    // -v already shows every control byte as text; the guard only takes notes.
                    sanitizer.feed(chunk, &mut self.sanitized);
                    self.formatter.push(chunk, &mut self.formatted);
                }
                Mode::Safe { .. } => {
                    sanitizer.feed(chunk, &mut self.sanitized);
                    self.formatter.push(&self.sanitized, &mut self.formatted);
                }
            }
            self.write_formatted(out)?;
            report::gather(&mut findings, sanitizer.take_findings());
        }
        self.sanitized.clear();
        self.formatted.clear();
        report::gather(&mut findings, sanitizer.finish(&mut self.sanitized));
        if matches!(self.mode, Mode::Safe { .. }) && !options.show_nonprinting {
            self.formatter.push(&self.sanitized, &mut self.formatted);
            self.write_formatted(out)?;
        }
        Ok(Outcome::Done(if self.mode == Mode::Raw {
            Vec::new()
        } else {
            findings
        }))
    }

    /// Writes and flushes, so output streams as it is read (`tail -f log | pussy`).
    fn write_formatted(&mut self, out: &mut impl Write) -> Result<(), Failure> {
        if let Some(&last) = self.formatted.last() {
            self.mid_line = last != b'\n';
        }
        out.write_all(&self.formatted)
            .and_then(|()| out.flush())
            .map_err(Failure::Write)
    }

    fn complain(&mut self, stderr: &mut impl Write, message: &str) {
        self.end_line(stderr);
        let _ = writeln!(stderr, "pussy: {message}");
    }

    /// Ends the line that text left unfinished, so that a message starts on its own.
    fn end_line(&mut self, stderr: &mut impl Write) {
        if std::mem::take(&mut self.mid_line) && self.one_screen {
            let _ = writeln!(stderr);
        }
    }
}

/// The no-option path: `io::copy` uses `copy_file_range`, `splice` or `sendfile` on Linux.
fn copy(input: &mut Input, out: &mut impl Write) -> Result<(), Failure> {
    let copied = match input {
        Input::Stdin(s) => io::copy(s, out),
        Input::File(f) => io::copy(f, out),
    };
    copied.map(drop).map_err(|e| {
        if is_write_error(&e) {
            Failure::Write(e)
        } else {
            Failure::Read(e)
        }
    })?;
    out.flush().map_err(Failure::Write)
}

/// `io::copy` doesn't say which side failed; these errors can only come from writing.
fn is_write_error(e: &io::Error) -> bool {
    use io::ErrorKind as K;
    matches!(
        e.kind(),
        K::BrokenPipe | K::WriteZero | K::StorageFull | K::QuotaExceeded | K::FileTooLarge
    )
}

fn read(input: &mut Input, buffer: &mut [u8]) -> io::Result<usize> {
    loop {
        match input.read(buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

/// A closed pipe ends quietly, as cat ends when SIGPIPE kills it (status 141 in the shell).
fn write_failure(e: &io::Error, stderr: &mut impl Write) -> u8 {
    if e.kind() == io::ErrorKind::BrokenPipe {
        return if cfg!(unix) { 141 } else { 1 };
    }
    let _ = writeln!(stderr, "pussy: write error: {}", describe_io(e));
    1
}

/// Like [`describe_io`], but says "Is a directory" for a directory on Windows too, where opening
/// one fails with "Access is denied".
fn describe_open(name: &OsStr, e: &io::Error) -> String {
    if e.kind() == io::ErrorKind::PermissionDenied && std::path::Path::new(name).is_dir() {
        "Is a directory".to_owned()
    } else {
        describe_io(e)
    }
}

/// An I/O error as cat words it: GNU's text for the common kinds, so messages read the same on
/// every platform, and otherwise the system's text without Rust's " (os error N)".
fn describe_io(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => return "No such file or directory".to_owned(),
        io::ErrorKind::PermissionDenied => return "Permission denied".to_owned(),
        io::ErrorKind::IsADirectory => return "Is a directory".to_owned(),
        _ => {}
    }
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(i) if text.ends_with(')') => text[..i].to_owned(),
        _ => text,
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    #[expect(
        clippy::cast_precision_loss,
        reason = "a size rounded to one decimal place"
    )]
    let mut value = bytes as f64;
    let mut unit = "bytes";
    for u in UNITS {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = u;
    }
    format!("{value:.1} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_errors_lose_the_os_error_suffix() {
        let e = io::Error::from_raw_os_error(2);
        assert!(!describe_io(&e).contains("os error"), "{}", describe_io(&e));
    }

    #[test]
    fn common_errors_read_like_gnu_on_every_platform() {
        let kinds = [
            (io::ErrorKind::NotFound, "No such file or directory"),
            (io::ErrorKind::PermissionDenied, "Permission denied"),
            (io::ErrorKind::IsADirectory, "Is a directory"),
        ];
        for (kind, text) in kinds {
            assert_eq!(describe_io(&io::Error::from(kind)), text);
        }
        let dir = std::env::temp_dir();
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(describe_open(dir.as_os_str(), &denied), "Is a directory");
    }

    #[test]
    fn a_line_of_backspaces_is_one_finding() {
        const COUNT: usize = 3 * BUFFER + 1;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backspaces");
        std::fs::write(&path, vec![0x08; COUNT]).unwrap();
        let args = <Args as clap::Parser>::parse_from(["pussy", "--clean"]);
        let mut printer = Printer {
            mode: Mode::Safe { terminal: false },
            args: &args,
            style: false,
            formatter: Formatter::new(args.format_options()),
            buffer: vec![0; BUFFER],
            sanitized: Vec::new(),
            formatted: Vec::new(),
            one_screen: false,
            mid_line: false,
        };
        let mut input = Input::open(path.as_os_str()).unwrap();
        let Ok(Outcome::Done(found)) = printer.print(&mut input, None, "x", &mut io::sink()) else {
            panic!("not printed");
        };
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].count, COUNT as u64);
    }

    #[test]
    fn sizes_are_human() {
        assert_eq!(human_size(40 * 1024 * 1024), "40.0 MiB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024 / 2), "1.5 GiB");
    }
}
