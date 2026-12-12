#![allow(dead_code, reason = "each test binary uses some of these")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The fixture corpus: the awkward inputs a cat has to get right, written into a temporary
/// directory. Several are larger than pussy's 128 KiB read buffer, so state that carries across
/// reads (a CR before LF, a line that spans chunks) is exercised.
pub(crate) struct Corpus {
    pub dir: tempfile::TempDir,
    pub files: Vec<PathBuf>,
}

pub(crate) fn corpus() -> Corpus {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut files = Vec::new();
    let mut add = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("writing a fixture");
        files.push(path);
    };

    add("empty", b"");
    add("text", b"hello\nworld\n");
    add("no-trailing-newline", b"first line\nno trailing newline");
    add("crlf", b"a\r\nb\r\n\r\nc\r\n");
    add("blank-lines", b"\n\n\na\n\n\n\nb\n\n");
    add("tabs", b"\ta\tb\t\n\t\n");
    add("cr-at-end", b"a\r");
    add("lone-cr", b"progress 10%\rprogress 100%\n");
    // Not "nul": that is a device name on Windows.
    add("nul-byte", b"a\0b\n");
    add(
        "escapes",
        b"\x1b[31mred\x1b[0m\n\x1b]0;title\x07\n\x1b[1A\x1b[2K\n",
    );
    add(
        "utf8",
        "café naïve Ελληνικά 日本語 العربية\n🐈 👍🏽 👨‍👩‍👧 🏴󠁧󠁢󠁳󠁣󠁴󠁿\n\u{202E}bidi\u{200B}\n".as_bytes(),
    );
    add(
        "all-bytes",
        &(0..=255u8).cycle().take(4096).collect::<Vec<_>>(),
    );
    add("binary", &pseudo_random(300_000));

    let mut long = Vec::new();
    for i in 0..3 {
        long.extend(std::iter::repeat_n(b'x', 200_000 + i));
        long.extend_from_slice(b"\t\x01\xff\n");
    }
    add("long-lines", &long);

    let mut many = Vec::new();
    for i in 0..40_000 {
        many.extend_from_slice(format!("line {i}\n").as_bytes());
        if i % 7 == 0 {
            many.extend_from_slice(b"\n\n\n");
        }
    }
    add("many-lines", &many);

    // A CR right at the end of the first 128 KiB read, with its LF at the start of the next.
    let mut boundary = vec![b'y'; 128 * 1024 - 1];
    boundary.extend_from_slice(b"\r\nafter\r\n");
    add("crlf-across-reads", &boundary);

    // The attacks in tests/attacks: in a pipe, pussy must pass them on exactly as cat does.
    for (name, bytes) in attacks() {
        add(&format!("attack-{name}"), &bytes);
    }

    Corpus { dir, files }
}

/// The files in `tests/attacks`, by name, sorted.
pub(crate) fn attacks() -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/attacks");
    let mut found: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .expect("tests/attacks")
        .map(|entry| {
            let path = entry.expect("a directory entry").path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).expect("reading an attack"))
        })
        .filter(|(name, _)| name != "README.md")
        .collect();
    found.sort();
    found
}

/// Deterministic noise with every byte value, NULs included.
fn pseudo_random(len: usize) -> Vec<u8> {
    let mut state: u32 = 0x2545_F491;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

/// Runs `program args...` with stdout piped (so pussy is in its exact-cat mode).
pub(crate) fn output(program: impl AsRef<std::ffi::OsStr>, args: &[&std::ffi::OsStr]) -> Output {
    Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .expect("running a command")
}

pub(crate) fn pussy() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_pussy"))
}
