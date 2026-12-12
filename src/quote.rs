//! File names in messages, quoted the way GNU cat quotes them (shell-escape style), so a name
//! made of escape sequences or bidi controls can't act on the terminal through an error message.

use std::ffi::OsStr;
use std::fmt::Write as _;

use crate::sanitize::{deceptive, is_tag};

/// Characters that never need quoting, as in GNU's `shell-escape` style.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || "-_./,+@%:=^~".contains(c)
        || (!c.is_ascii() && !c.is_control() && !c.is_whitespace() && !special(c))
}

/// Characters shown as `$'\NNN'` escapes: controls and deceptive Unicode.
fn special(c: char) -> bool {
    c.is_control() || deceptive(c).is_some() || is_tag(c)
}

/// Quotes `name` for a message, as GNU cat would (and escaping deceptive Unicode, which GNU
/// doesn't).
pub(crate) fn quote(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    if !name.is_empty() && name.chars().all(plain) {
        return name.into_owned();
    }
    if !name.chars().any(special) {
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
            out.push_str("$'");
            out.push_str(escapes);
            out.push('\'');
            escapes.clear();
        }
    };
    for c in name.chars() {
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
            c.encode_utf8(&mut buf)
                .bytes()
                .fold(String::new(), |mut s, b| {
                    let _ = write!(s, "\\{b:03o}");
                    s
                })
        }
    }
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
