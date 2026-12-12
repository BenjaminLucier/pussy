//! cat's formatting options (-b -E -n -s -T -v), byte for byte as GNU cat applies them.
//!
//! The state carries across files, as in GNU cat: line numbers continue, a file that doesn't end
//! in a newline runs into the next one, and a carriage return held for `-E` at the end of one
//! file is settled by the first byte of the next.

/// Which of cat's formatting options are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "one bool per cat option")]
pub struct Options {
    pub number: bool,
    pub number_nonblank: bool,
    pub squeeze_blank: bool,
    pub show_ends: bool,
    pub show_tabs: bool,
    pub show_nonprinting: bool,
}

impl Options {
    /// No option changes a byte, so the input can be copied as is.
    pub fn is_plain(self) -> bool {
        self == Self::default()
    }
}

/// Applies [`Options`] to a stream of bytes, one chunk at a time.
#[derive(Debug)]
pub(crate) struct Formatter {
    options: Options,
    /// GNU cat's `newlines`: -1 inside a line, otherwise how many newlines in a row were read
    /// (at most 2). It starts at 0, as if the input began just after a newline.
    newlines: i8,
    line: u64,
    /// A carriage return that `-E` shows as `^M` if a newline comes next.
    pending_cr: bool,
}

impl Formatter {
    pub(crate) fn new(options: Options) -> Self {
        Self {
            options,
            newlines: 0,
            line: 0,
            pending_cr: false,
        }
    }

    /// Formats `input` onto the end of `out`.
    pub(crate) fn push(&mut self, input: &[u8], out: &mut Vec<u8>) {
        let o = self.options;
        out.reserve(input.len());
        for &byte in input {
            if self.pending_cr {
                self.pending_cr = false;
                if byte == b'\n' {
                    out.extend_from_slice(b"^M");
                } else {
                    out.push(b'\r');
                }
            }
            if byte == b'\n' {
                self.newlines += 1;
                if self.newlines > 0 {
                    if self.newlines >= 2 {
                        self.newlines = 2;
                        if o.squeeze_blank {
                            continue;
                        }
                    }
                    if o.number && !o.number_nonblank {
                        self.write_number(out);
                    }
                }
                if o.show_ends {
                    out.push(b'$');
                }
                out.push(b'\n');
                continue;
            }
            if self.newlines >= 0 && o.number {
                self.write_number(out);
            }
            self.newlines = -1;
            if o.show_nonprinting {
                push_nonprinting(byte, o.show_tabs, out);
            } else if byte == b'\t' && o.show_tabs {
                out.extend_from_slice(b"^I");
            } else if byte == b'\r' && o.show_ends {
                self.pending_cr = true;
            } else {
                out.push(byte);
            }
        }
    }

    /// Writes what is still held back once all input has been read.
    pub(crate) fn finish(&mut self, out: &mut Vec<u8>) {
        if self.pending_cr {
            self.pending_cr = false;
            out.push(b'\r');
        }
    }

    fn write_number(&mut self, out: &mut Vec<u8>) {
        use std::io::Write as _;
        self.line += 1;
        write!(out, "{:>6}\t", self.line).expect("writing to a Vec can't fail");
    }
}

/// `-v`: `^X` for control bytes, `^?` for DEL, `M-` for bytes with the high bit set.
fn push_nonprinting(byte: u8, show_tabs: bool, out: &mut Vec<u8>) {
    match byte {
        b'\t' if !show_tabs => out.push(b'\t'),
        0..=31 => out.extend_from_slice(&[b'^', byte + 64]),
        32..=126 => out.push(byte),
        127 => out.extend_from_slice(b"^?"),
        128..=159 => out.extend_from_slice(&[b'M', b'-', b'^', byte - 128 + 64]),
        160..=254 => out.extend_from_slice(&[b'M', b'-', byte - 128]),
        255 => out.extend_from_slice(b"M-^?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(options: Options, files: &[&[u8]]) -> Vec<u8> {
        let mut f = Formatter::new(options);
        let mut out = Vec::new();
        for file in files {
            // Byte by byte, so state across chunk boundaries is exercised too.
            for b in file.chunks(1) {
                f.push(b, &mut out);
            }
        }
        f.finish(&mut out);
        out
    }

    const N: Options = Options {
        number: true,
        number_nonblank: false,
        squeeze_blank: false,
        show_ends: false,
        show_tabs: false,
        show_nonprinting: false,
    };

    #[test]
    fn numbering_continues_across_files_like_gnu() {
        // Checked against GNU coreutils 9.7: `cat -n x blanks`.
        let out = run(N, &[b"x", b"\n\n\ny\n"]);
        assert_eq!(out, b"     1\tx\n     2\t\n     3\t\n     4\ty\n");
    }

    #[test]
    fn squeeze_carries_across_files() {
        let o = Options {
            squeeze_blank: true,
            ..Options::default()
        };
        assert_eq!(run(o, &[b"\n\n\ny\n", b"\n\n\ny\n"]), b"\ny\n\ny\n");
    }

    #[test]
    fn show_ends_marks_crlf_even_across_files() {
        let o = Options {
            show_ends: true,
            ..Options::default()
        };
        assert_eq!(run(o, &[b"a\r", b"\nb\n"]), b"a^M$\nb$\n");
        assert_eq!(run(o, &[b"a\r", b"x"]), b"a\rx");
        assert_eq!(run(o, &[b"a\r"]), b"a\r");
    }

    #[test]
    fn nonprinting_notation() {
        let o = Options {
            show_nonprinting: true,
            ..Options::default()
        };
        assert_eq!(
            run(o, &[b"\x00\x1b\t\x7f\x80\x9f\xa0\xe9\xff\n"]),
            b"^@^[\t^?M-^@M-^_M- M-iM-^?\n"
        );
    }

    #[test]
    fn number_nonblank_skips_empty_lines() {
        let o = Options {
            number: true,
            number_nonblank: true,
            ..Options::default()
        };
        assert_eq!(run(o, &[b"a\n\nb\n"]), b"     1\ta\n\n     2\tb\n");
    }
}
