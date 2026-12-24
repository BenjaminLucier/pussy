//! File names in messages, quoted the way GNU cat quotes them (shell-escape style), so a name
//! made of escape sequences or bidi controls can't act on the terminal through an error message.

use std::ffi::OsStr;
use std::fmt::Write as _;

use crate::sanitize::ignorable;

/// Names that never need quoting, as in GNU's `shell-escape` style.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "{" | "}")
        && !name.starts_with(['~', '#'])
        && name.chars().all(plain_char)
}

fn plain_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || "-_./,+@%~#{}]".contains(c)
        || (!c.is_ascii() && !c.is_control() && !c.is_whitespace() && !special(c))
}

/// Characters shown as `$'\NNN'` escapes: controls and invisible Unicode.
pub(crate) fn special(c: char) -> bool {
    c.is_control() || ignorable(c)
}

/// Quotes `name` for a message, as GNU cat would (and escaping invisible Unicode, which GNU
/// doesn't).
pub(crate) fn quote(name: &OsStr) -> String {
    if let Some(name) = name.to_str()
        && !name.contains(special)
    {
        if plain(name) {
            return name.to_owned();
        }
        if !name.contains('\'') {
            return format!("'{name}'");
        }
        if !name.contains(['"', '$', '`', '\\', '!']) {
            return format!("\"{name}\"");
        }
    }
    // Plain runs in single quotes, a single quote as \', the rest as $'...' escapes.
    let mut out = String::new();
    let mut run = String::new();
    let mut escapes = String::new();
    let flush_run = |out: &mut String, run: &mut String| {
        if !run.is_empty() {
            out.push('\'');
            out.push_str(run);
            out.push('\'');
            run.clear();
        }
    };
    let flush_escapes = |out: &mut String, escapes: &mut String| {
        if !escapes.is_empty() {
            if out.is_empty() {
                out.push_str("''");
            }
            out.push_str("$'");
            out.push_str(escapes);
            out.push('\'');
            escapes.clear();
        }
    };
    for chunk in name.as_encoded_bytes().utf8_chunks() {
        for c in chunk.valid().chars() {
            if special(c) {
                flush_run(&mut out, &mut run);
                escapes.push_str(&escape(c));
            } else if c == '\'' {
                flush_run(&mut out, &mut run);
                flush_escapes(&mut out, &mut escapes);
                out.push_str("\\'");
            } else {
                flush_escapes(&mut out, &mut escapes);
                run.push(c);
            }
        }
        if !chunk.invalid().is_empty() {
            flush_run(&mut out, &mut run);
            escapes.push_str(&octal(chunk.invalid()));
        }
    }
    flush_run(&mut out, &mut run);
    flush_escapes(&mut out, &mut escapes);
    out
}

fn escape(c: char) -> String {
    match c {
        '\x07' => "\\a".to_owned(),
        '\x08' => "\\b".to_owned(),
        '\t' => "\\t".to_owned(),
        '\n' => "\\n".to_owned(),
        '\x0B' => "\\v".to_owned(),
        '\x0C' => "\\f".to_owned(),
        '\r' => "\\r".to_owned(),
        _ => {
            let mut buf = [0; 4];
            octal(c.encode_utf8(&mut buf).as_bytes())
        }
    }
}

fn octal(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "\\{b:03o}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> String {
        quote(OsStr::new(s))
    }

    #[test]
    fn matches_gnu_cat() {
        // Each expected value is what GNU coreutils 9.7 printed for the same name.
        assert_eq!(q("nope"), "nope");
        assert_eq!(q("a b"), "'a b'");
        assert_eq!(q("it's"), "\"it's\"");
        assert_eq!(q("e\x1bx"), "'e'$'\\033''x'");
        assert_eq!(q("\x1bx"), "''$'\\033''x'");
        for name in ["a:b", "a=b", "a^b", "~x", "#x", "{", "}", ""] {
            assert_eq!(q(name), format!("'{name}'"));
        }
        for name in ["x~", "x#", "a{b", "a]", "a@b", "a%b"] {
            assert_eq!(q(name), name);
        }
    }

    #[cfg(unix)]
    #[test]
    fn bytes_that_arent_utf8_are_escaped() {
        use std::os::unix::ffi::OsStrExt as _;
        assert_eq!(quote(OsStr::from_bytes(b"x\xffy")), "'x'$'\\377''y'");
        assert_eq!(quote(OsStr::from_bytes(b"\xe9")), "''$'\\351'");
    }

    #[test]
    fn plain_names_stay_plain() {
        assert_eq!(q("-"), "-");
        assert_eq!(q("src/main.rs"), "src/main.rs");
        assert_eq!(q("café.txt"), "café.txt");
    }

    #[test]
    fn deceptive_unicode_is_escaped() {
        assert_eq!(q("a\u{202E}b"), "'a'$'\\342\\200\\256''b'");
    }

    #[test]
    fn quotes_and_specials_together() {
        assert_eq!(q("it's $x"), "'it'\\''s $x'");
    }
}
