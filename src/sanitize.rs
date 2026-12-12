//! The terminal guard: shows terminal-active bytes and deceptive Unicode instead of passing them
//! to the terminal, and records what each one would have done.
//!
//! Plain text, accents and emoji pass through untouched, byte for byte. What is neutralised:
//!
//! - escape sequences (CSI, OSC, DCS, APC, PM, SOS and two-byte ESC sequences), parsed with
//!   `vte`, the parser Alacritty uses, and shown as `␛[2K` in a dim style;
//! - C0 controls other than tab, newline and a carriage return before a newline, DEL, and C1
//!   controls, shown as control pictures (`␈`, `␍`) or `<U+009B>`;
//! - the twelve bidi controls (Trojan Source), zero-width characters, the soft hyphen, and
//!   Unicode tag characters, shown as `<RLO>`, `<ZWSP>`, `<SHY>` and `<tags:hidden text>`.
//!
//! Zero-width joiners between two non-ASCII letters or emoji (Persian, Indic scripts, emoji
//! sequences), a byte order mark at the very start, and tag characters that spell a flag after
//! U+1F3F4 (the Scotland and Wales flags) are legitimate and pass through.

use std::fmt::Write as _;

use vte::{Params, Parser, Perform};

/// How much of one escape sequence is shown; the rest is summarised as a byte count.
const MAX_SHOWN: usize = 256;

/// What kind of thing was neutralised. The order is the order of the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Escape,
    Control,
    Bidi,
    ZeroWidth,
    SoftHyphen,
    Tag,
}

impl Group {
    pub(crate) const ALL: [Group; 6] = [
        Group::Escape,
        Group::Control,
        Group::Bidi,
        Group::ZeroWidth,
        Group::SoftHyphen,
        Group::Tag,
    ];

    pub(crate) fn label(self, count: u64) -> &'static str {
        let one = count == 1;
        match self {
            Group::Escape if one => "escape sequence",
            Group::Escape => "escape sequences",
            Group::Control if one => "control character",
            Group::Control => "control characters",
            Group::Bidi if one => "bidi control",
            Group::Bidi => "bidi controls",
            Group::ZeroWidth if one => "zero-width character",
            Group::ZeroWidth => "zero-width characters",
            Group::SoftHyphen if one => "soft hyphen",
            Group::SoftHyphen => "soft hyphens",
            Group::Tag if one => "tag character",
            Group::Tag => "tag characters",
        }
    }
}

/// How much a note matters; the summary shows the heaviest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Weight {
    /// Cursor movement: dropped when the same line did something worse.
    Move,
    Notable,
    Severe,
}

/// What a neutralised item would have done, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Note {
    pub weight: Weight,
    pub text: String,
}

/// One neutralised item (or run of tag characters) and where it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    pub group: Group,
    /// 1-based input line.
    pub line: u64,
    /// How many characters (or sequences) this finding stands for.
    pub count: u64,
    pub notes: Vec<Note>,
}

/// A deceptive character's group and the short name it is shown by.
pub(crate) fn deceptive(c: char) -> Option<(Group, &'static str)> {
    let found = match c {
        '\u{202A}' => (Group::Bidi, "LRE"),
        '\u{202B}' => (Group::Bidi, "RLE"),
        '\u{202C}' => (Group::Bidi, "PDF"),
        '\u{202D}' => (Group::Bidi, "LRO"),
        '\u{202E}' => (Group::Bidi, "RLO"),
        '\u{2066}' => (Group::Bidi, "LRI"),
        '\u{2067}' => (Group::Bidi, "RLI"),
        '\u{2068}' => (Group::Bidi, "FSI"),
        '\u{2069}' => (Group::Bidi, "PDI"),
        '\u{200E}' => (Group::Bidi, "LRM"),
        '\u{200F}' => (Group::Bidi, "RLM"),
        '\u{061C}' => (Group::Bidi, "ALM"),
        '\u{200B}' => (Group::ZeroWidth, "ZWSP"),
        '\u{200C}' => (Group::ZeroWidth, "ZWNJ"),
        '\u{200D}' => (Group::ZeroWidth, "ZWJ"),
        '\u{2060}' => (Group::ZeroWidth, "WJ"),
        '\u{FEFF}' => (Group::ZeroWidth, "BOM"),
        '\u{00AD}' => (Group::SoftHyphen, "SHY"),
        _ => return None,
    };
    Some(found)
}

pub(crate) fn is_tag(c: char) -> bool {
    ('\u{E0000}'..='\u{E007F}').contains(&c)
}

/// Streams input through the guard: [`Sanitizer::feed`] each chunk, then
/// [`Sanitizer::finish`]. One sanitizer per file, since line numbers are per file.
pub(crate) struct Sanitizer {
    style: bool,
    line: u64,
    /// Offset of the byte being handled.
    offset: u64,
    findings: Vec<Finding>,
    utf8: Utf8,
    pending_cr: bool,
    seq: Option<Seq>,
    parser: Parser,
    held: Option<Held>,
    /// The previous character shown as text on this line, for the joiner and flag rules.
    prev: Option<char>,
    cursor: Cursor,
}

#[derive(Default)]
struct Utf8 {
    buf: [u8; 4],
    len: usize,
    need: usize,
    start: u64,
}

/// An escape sequence being read.
#[derive(Default)]
struct Seq {
    shown: Vec<u8>,
    len: usize,
    line: u64,
    notes: Vec<Note>,
    /// A dispatch named what it is.
    known: bool,
    /// An OSC or DCS string ended with ESC; a `\` completes the string terminator.
    expect_st: bool,
    dcs: Option<(Vec<u8>, char)>,
    recent: Vec<u8>,
}

impl Seq {
    fn push(&mut self, byte: u8) {
        self.len += 1;
        if self.shown.len() < MAX_SHOWN {
            self.shown.push(byte);
        }
        if self.recent.len() == 4 {
            self.recent.remove(0);
        }
        self.recent.push(byte);
    }

    /// Takes back the last `n` bytes, which turned out to be text after the sequence.
    fn take_back(&mut self, n: usize) -> Vec<u8> {
        let n = n.min(self.recent.len());
        let bytes = self.recent.split_off(self.recent.len() - n);
        if self.shown.len() == self.len {
            self.shown.truncate(self.shown.len() - n);
        }
        self.len -= n;
        bytes
    }

    fn note(&mut self, weight: Weight, text: String) {
        self.notes.push(Note { weight, text });
    }
}

/// Characters held back until the next one shows whether they are legitimate.
enum Held {
    /// ZWJ or ZWNJ: fine between two non-ASCII letters or emoji.
    Joiner { c: char, prev_ok: bool, line: u64 },
    /// A run of tag characters: fine when they spell a flag after U+1F3F4.
    Tags {
        chars: Vec<char>,
        after_flag: bool,
        line: u64,
    },
}

/// Where escape sequences have moved the cursor, relative to the current input line.
#[derive(Default)]
struct Cursor {
    rows: i64,
    absolute: bool,
}

impl Sanitizer {
    /// `style` wraps what is shown in dim or reverse video, for a terminal.
    pub(crate) fn new(style: bool) -> Self {
        Self {
            style,
            line: 1,
            offset: 0,
            findings: Vec::new(),
            utf8: Utf8::default(),
            pending_cr: false,
            seq: None,
            parser: Parser::new(),
            held: None,
            prev: None,
            cursor: Cursor::default(),
        }
    }

    /// Neutralises `input` onto the end of `out`. Bytes that might belong to what comes next
    /// (a split UTF-8 character, an unfinished sequence) are held until then.
    pub(crate) fn feed(&mut self, input: &[u8], out: &mut Vec<u8>) {
        out.reserve(input.len());
        for &byte in input {
            if self.seq.is_some() {
                self.seq_byte(byte, out);
            } else {
                self.ground_byte(byte, out);
            }
            self.offset += 1;
        }
    }

    /// Settles anything still held at the end of the input, and returns what was found.
    pub(crate) fn finish(&mut self, out: &mut Vec<u8>) -> Vec<Finding> {
        if self.seq.is_some() {
            self.end_seq(
                out,
                "leaves an escape sequence open, which would swallow what follows",
            );
        }
        if self.utf8.need > 0 {
            self.invalid_utf8(out);
        }
        self.resolve_held(None, out);
        if self.pending_cr {
            self.pending_cr = false;
            self.control(b'\r', out);
        }
        std::mem::take(&mut self.findings)
    }

    fn ground_byte(&mut self, byte: u8, out: &mut Vec<u8>) {
        if self.utf8.need > 0 {
            if byte & 0xC0 == 0x80 {
                self.utf8.buf[self.utf8.len] = byte;
                self.utf8.len += 1;
                if self.utf8.len == self.utf8.need {
                    self.utf8.need = 0;
                    let bytes = &self.utf8.buf[..self.utf8.len];
                    match std::str::from_utf8(bytes)
                        .ok()
                        .and_then(|s| s.chars().next())
                    {
                        Some(c) => self.char(c, out),
                        None => self.replacement(out),
                    }
                }
                return;
            }
            self.invalid_utf8(out);
        }
        if self.pending_cr {
            self.pending_cr = false;
            if byte == b'\n' {
                out.extend_from_slice(b"\r\n");
                self.newline();
                return;
            }
            self.control(b'\r', out);
        }
        match byte {
            0x1B => {
                self.resolve_held(None, out);
                self.prev = None;
                let mut seq = Seq {
                    line: self.line,
                    ..Seq::default()
                };
                seq.push(byte);
                self.seq = Some(seq);
                self.parser.advance(&mut Collect::default(), &[byte]);
            }
            b'\n' => {
                self.resolve_held(None, out);
                out.push(byte);
                self.newline();
            }
            b'\r' => {
                self.resolve_held(None, out);
                self.pending_cr = true;
            }
            b'\t' => {
                self.resolve_held(None, out);
                self.prev = None;
                out.push(byte);
            }
            0x00..=0x1F | 0x7F => {
                self.resolve_held(None, out);
                self.control(byte, out);
            }
            0x20..=0x7E => {
                self.resolve_held(Some(byte as char), out);
                self.prev = Some(byte as char);
                out.push(byte);
            }
            0xC2..=0xF4 => {
                self.utf8.buf[0] = byte;
                self.utf8.len = 1;
                self.utf8.need = match byte {
                    0xC2..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    _ => 4,
                };
                self.utf8.start = self.offset;
            }
            0x80..=0x9F => {
                // A lone byte in the C1 range: an 8-bit terminal would obey it.
                self.resolve_held(None, out);
                self.prev = None;
                self.marker(&format!("<0x{byte:02X}>"), out);
                self.find(Group::Control, 1, Vec::new());
            }
            _ => {
                self.resolve_held(None, out);
                self.replacement(out);
            }
        }
    }

    fn newline(&mut self) {
        self.line += 1;
        self.cursor = Cursor::default();
        self.prev = None;
    }

    /// A broken UTF-8 sequence: shown as U+FFFD, as a terminal would show it.
    fn invalid_utf8(&mut self, out: &mut Vec<u8>) {
        self.utf8.need = 0;
        self.resolve_held(None, out);
        self.replacement(out);
    }

    fn replacement(&mut self, out: &mut Vec<u8>) {
        self.prev = None;
        out.extend_from_slice("\u{FFFD}".as_bytes());
    }

    /// A whole, valid character.
    fn char(&mut self, c: char, out: &mut Vec<u8>) {
        if is_tag(c) {
            if let Some(Held::Tags { chars, .. }) = &mut self.held {
                chars.push(c);
            } else {
                self.resolve_held(Some(c), out);
                let after_flag = self.prev == Some('\u{1F3F4}');
                self.held = Some(Held::Tags {
                    chars: vec![c],
                    after_flag,
                    line: self.line,
                });
            }
            return;
        }
        self.resolve_held(Some(c), out);
        if ('\u{80}'..='\u{9F}').contains(&c) {
            self.prev = None;
            self.marker(&format!("<U+{:04X}>", u32::from(c)), out);
            self.find(Group::Control, 1, Vec::new());
            return;
        }
        match deceptive(c) {
            Some(_) if c == '\u{FEFF}' && self.utf8.start == 0 => {
                // A byte order mark at the start of the file is just that.
                push_char(c, out);
            }
            Some(_) if c == '\u{200C}' || c == '\u{200D}' => {
                let prev_ok = self.prev.is_some_and(joinable);
                self.held = Some(Held::Joiner {
                    c,
                    prev_ok,
                    line: self.line,
                });
            }
            Some((group, name)) => {
                self.prev = None;
                self.marker(&format!("<{name}>"), out);
                self.find(group, 1, Vec::new());
            }
            None => {
                self.prev = Some(c);
                push_char(c, out);
            }
        }
    }

    /// Settles a held joiner or tag run now that `next` (`None`: not a character) is known.
    fn resolve_held(&mut self, next: Option<char>, out: &mut Vec<u8>) {
        match self.held.take() {
            None => {}
            Some(Held::Joiner { c, prev_ok, line }) => {
                if prev_ok && next.is_some_and(joinable) {
                    push_char(c, out);
                    self.prev = Some(c);
                } else {
                    let name = if c == '\u{200D}' { "ZWJ" } else { "ZWNJ" };
                    self.prev = None;
                    self.marker(&format!("<{name}>"), out);
                    self.findings.push(Finding {
                        group: Group::ZeroWidth,
                        line,
                        count: 1,
                        notes: Vec::new(),
                    });
                }
            }
            Some(Held::Tags {
                chars,
                after_flag,
                line,
            }) => {
                if after_flag && is_flag_tag_sequence(&chars) {
                    for &c in &chars {
                        push_char(c, out);
                    }
                    self.prev = chars.last().copied();
                    return;
                }
                let text: String = chars
                    .iter()
                    .filter_map(|&c| {
                        let ascii = u32::from(c) - 0xE0000;
                        (0x20..0x7F)
                            .contains(&ascii)
                            .then(|| char::from_u32(ascii))
                            .flatten()
                    })
                    .collect();
                let mut notes = Vec::new();
                if !text.trim().is_empty() {
                    let shown = truncate(&text, 60);
                    notes.push(Note {
                        weight: Weight::Severe,
                        text: format!("line {line} hides the text \"{shown}\""),
                    });
                }
                self.prev = None;
                self.marker(&format!("<tags:{text}>"), out);
                self.findings.push(Finding {
                    group: Group::Tag,
                    line,
                    count: chars.len() as u64,
                    notes,
                });
            }
        }
    }

    /// A C0 control (other than tab and newline) or DEL, in ground state.
    fn control(&mut self, byte: u8, out: &mut Vec<u8>) {
        self.prev = None;
        let mut shown = [0; 4];
        self.marker(control_picture(byte).encode_utf8(&mut shown), out);
        let line = self.line;
        let note = match byte {
            0x08 => Some(format!(
                "line {line} has a backspace, which can overwrite text"
            )),
            b'\r' => Some(format!(
                "line {line} has a carriage return, which can hide the text before it"
            )),
            _ => None,
        };
        let notes = note
            .map(|text| Note {
                weight: Weight::Severe,
                text,
            })
            .into_iter()
            .collect();
        self.find(Group::Control, 1, notes);
    }

    fn find(&mut self, group: Group, count: u64, notes: Vec<Note>) {
        self.findings.push(Finding {
            group,
            line: self.line,
            count,
            notes,
        });
    }

    /// Shows a neutralised character or name, in reverse video on a terminal.
    fn marker(&self, text: &str, out: &mut Vec<u8>) {
        if self.style {
            out.extend_from_slice(b"\x1b[7m");
        }
        out.extend_from_slice(text.as_bytes());
        if self.style {
            out.extend_from_slice(b"\x1b[27m");
        }
    }

    fn seq_byte(&mut self, byte: u8, out: &mut Vec<u8>) {
        if byte == b'\n' {
            // Never let a sequence hide text across lines: end it here and start afresh.
            self.end_seq(out, "has an escape sequence cut off by a newline");
            self.parser = Parser::new();
            self.ground_byte(byte, out);
            return;
        }
        let mut collect = Collect::default();
        self.seq.as_mut().expect("in a sequence").push(byte);
        self.parser.advance(&mut collect, &[byte]);
        for event in collect.events {
            if self.seq.is_none() {
                break;
            }
            match event {
                Event::Print(c) => {
                    // The parser had already gone back to ground: this is text.
                    let seq = self.seq.as_mut().expect("in a sequence");
                    let text = seq.take_back(c.len_utf8());
                    self.end_seq(out, "has an escape sequence the terminal ignores");
                    self.parser = Parser::new();
                    for b in text {
                        self.ground_byte(b, out);
                    }
                    return;
                }
                Event::Execute(0x18 | 0x1A) => {
                    // CAN and SUB cancel a sequence.
                    self.end_seq(out, "has a cancelled escape sequence");
                }
                Event::Execute(_) | Event::Put => {}
                Event::Hook {
                    intermediates,
                    action,
                } => {
                    self.seq.as_mut().expect("in a sequence").dcs = Some((intermediates, action));
                }
                Event::Unhook => {
                    let seq = self.seq.as_mut().expect("in a sequence");
                    classify_dcs(seq);
                    seq.known = true;
                    seq.expect_st = true;
                }
                Event::Osc { params, bell } => {
                    let seq = self.seq.as_mut().expect("in a sequence");
                    classify_osc(seq, &params);
                    seq.known = true;
                    if bell {
                        self.end_seq(out, "");
                    } else {
                        seq.expect_st = true;
                    }
                }
                Event::Esc {
                    intermediates,
                    byte,
                } => {
                    let seq = self.seq.as_mut().expect("in a sequence");
                    if byte == b'\\' && intermediates.is_empty() {
                        if !seq.expect_st {
                            classify_string(seq);
                        }
                    } else {
                        classify_esc(seq, &intermediates, byte, &mut self.cursor);
                    }
                    seq.known = true;
                    self.end_seq(out, "");
                }
                Event::Csi {
                    params,
                    intermediates,
                    action,
                } => {
                    let seq = self.seq.as_mut().expect("in a sequence");
                    classify_csi(seq, &params, &intermediates, action, &mut self.cursor);
                    seq.known = true;
                    self.end_seq(out, "");
                }
            }
        }
    }

    /// Shows the sequence being read and records it. `unknown` describes it if no dispatch
    /// said what it was.
    fn end_seq(&mut self, out: &mut Vec<u8>, unknown: &str) {
        let Some(mut seq) = self.seq.take() else {
            return;
        };
        if seq.len == 0 {
            return;
        }
        if !seq.known && !unknown.is_empty() {
            seq.note(Weight::Notable, format!("line {} {unknown}", seq.line));
        }
        if self.style {
            out.extend_from_slice(b"\x1b[2m");
        }
        for &b in &seq.shown {
            match b {
                0x00..=0x1F | 0x7F => push_char(control_picture(b), out),
                0x20..=0x7E => out.push(b),
                _ => {
                    let mut s = String::new();
                    write!(s, "\\x{b:02X}").expect("writing to a String can't fail");
                    out.extend_from_slice(s.as_bytes());
                }
            }
        }
        if seq.len > seq.shown.len() {
            let more = format!("…(+{} bytes)", seq.len - seq.shown.len());
            out.extend_from_slice(more.as_bytes());
        }
        if self.style {
            out.extend_from_slice(b"\x1b[22m");
        }
        self.findings.push(Finding {
            group: Group::Escape,
            line: seq.line,
            count: 1,
            notes: seq.notes,
        });
    }
}

/// Characters a ZWJ or ZWNJ may sit between: non-ASCII letters, marks and emoji.
fn joinable(c: char) -> bool {
    !c.is_ascii() && !c.is_whitespace() && !c.is_control() && deceptive(c).is_none() && !is_tag(c)
}

/// The tag characters after U+1F3F4 in a subdivision flag such as Scotland's: two to six lower
/// case letters or digits, then CANCEL TAG.
fn is_flag_tag_sequence(chars: &[char]) -> bool {
    let Some((&last, spec)) = chars.split_last() else {
        return false;
    };
    last == '\u{E007F}'
        && (2..=6).contains(&spec.len())
        && spec.iter().all(|&c| {
            ('\u{E0030}'..='\u{E0039}').contains(&c) || ('\u{E0061}'..='\u{E007A}').contains(&c)
        })
}

fn control_picture(byte: u8) -> char {
    match byte {
        0x7F => '\u{2421}',
        0x00..=0x1F => char::from_u32(0x2400 + u32::from(byte)).expect("U+2400..U+241F"),
        _ => '\u{FFFD}',
    }
}

fn push_char(c: char, out: &mut Vec<u8>) {
    let mut buf = [0; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max).collect();
    short.push('…');
    short
}

/// Bytes from a sequence made safe to quote in a message: printable ASCII only.
fn printable(bytes: &[u8], max: usize) -> String {
    let text: String = bytes
        .iter()
        .map(|&b| {
            if (0x20..0x7F).contains(&b) {
                b as char
            } else {
                '?'
            }
        })
        .collect();
    truncate(&text, max)
}

fn param(params: &[u16], i: usize, default: u16) -> u16 {
    match params.get(i) {
        Some(&0) | None => default,
        Some(&v) => v,
    }
}

fn classify_csi(
    seq: &mut Seq,
    params: &[u16],
    intermediates: &[u8],
    action: char,
    cursor: &mut Cursor,
) {
    let line = seq.line;
    let private = !intermediates.is_empty();
    let n = i64::from(param(params, 0, 1));
    let target = |cursor: &Cursor| i64::try_from(line).unwrap_or(i64::MAX) + cursor.rows;
    match action {
        'A' | 'F' if !private => {
            cursor.rows -= n;
            let t = target(cursor);
            let text = if t >= 1 {
                format!("line {line} moved the cursor up to line {t}")
            } else {
                format!("line {line} moved the cursor above the file")
            };
            seq.note(Weight::Move, text);
        }
        'B' | 'E' | 'e' if !private => cursor.rows += n,
        'H' | 'f' | 'd' if !private => {
            cursor.absolute = true;
            let row = param(params, 0, 1);
            seq.note(
                Weight::Move,
                format!("line {line} moved the cursor to screen row {row}"),
            );
        }
        'K' | 'J' if !private => classify_erase(seq, param(params, 0, 0), action, cursor),
        'M' if !private => seq.note(Weight::Severe, format!("line {line} tried to delete lines")),
        'P' | 'X' if !private => {
            seq.note(
                Weight::Severe,
                format!("line {line} tried to erase characters"),
            );
        }
        'S' | 'T' if !private => {
            seq.note(Weight::Notable, format!("line {line} scrolled the screen"));
        }
        'm' if !private && params.contains(&8) => {
            seq.note(
                Weight::Severe,
                format!("line {line} hid text with the conceal attribute"),
            );
        }
        'n' | 'c' | 'x' => seq.note(Weight::Severe, reply_note(line)),
        't' if !private => {
            if (11..=21).contains(&param(params, 0, 0)) {
                seq.note(Weight::Severe, reply_note(line));
            } else {
                seq.note(
                    Weight::Notable,
                    format!("line {line} sent a window command (CSI t)"),
                );
            }
        }
        'h' | 'l' if intermediates == b"?" => {
            for &p in params {
                match (p, action) {
                    (47 | 1047 | 1049, 'h') => seq.note(
                        Weight::Notable,
                        format!("line {line} switched to the alternate screen"),
                    ),
                    (25, 'l') => {
                        seq.note(Weight::Notable, format!("line {line} hid the cursor"));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Erasing in the line (`K`) or the display (`J`), worded by where the cursor was moved.
fn classify_erase(seq: &mut Seq, mode: u16, action: char, cursor: &Cursor) {
    let line = seq.line;
    let target = i64::try_from(line).unwrap_or(i64::MAX) + cursor.rows;
    let text = match (action, mode) {
        ('J', 2 | 3) => format!("line {line} tried to clear the screen"),
        ('J', 1) => format!("line {line} tried to erase the screen above it"),
        _ if cursor.absolute => format!("line {line} tried to erase part of the screen"),
        _ if cursor.rows < 0 && target < 1 => {
            format!("line {line} tried to erase output above the file")
        }
        ('J', _) if cursor.rows < 0 => {
            format!("line {line} tried to erase from line {target} down")
        }
        (_, _) if cursor.rows < 0 => format!("line {line} tried to erase line {target}"),
        ('K', 1 | 2) => format!("line {line} erased its own text"),
        _ => return,
    };
    seq.note(Weight::Severe, text);
}

fn reply_note(line: u64) -> String {
    format!("line {line} asked the terminal for a reply, which would arrive as typed input")
}

fn classify_esc(seq: &mut Seq, intermediates: &[u8], byte: u8, cursor: &mut Cursor) {
    let line = seq.line;
    match (intermediates, byte) {
        (b"", b'c') => seq.note(
            Weight::Notable,
            format!("line {line} tried to reset the terminal"),
        ),
        (b"", b'M') => {
            cursor.rows -= 1;
            let t = i64::try_from(line).unwrap_or(i64::MAX) + cursor.rows;
            seq.note(
                Weight::Move,
                format!("line {line} moved the cursor up to line {t}"),
            );
        }
        (b"", b'Z') => seq.note(Weight::Severe, reply_note(line)),
        (b"(" | b")" | b"*" | b"+" | b"-" | b"." | b"/", b) if b != b'B' => {
            seq.note(
                Weight::Notable,
                format!("line {line} switched the character set"),
            );
        }
        (b"#", b'8') => {
            seq.note(
                Weight::Notable,
                format!("line {line} filled the screen with the letter E"),
            );
        }
        _ => {}
    }
}

fn classify_osc(seq: &mut Seq, params: &[Vec<u8>]) {
    let line = seq.line;
    let get = |i: usize| params.get(i).map_or(&b""[..], Vec::as_slice);
    let first = get(0);
    let number: Option<u32> = std::str::from_utf8(first).ok().and_then(|s| s.parse().ok());
    let asks = params.iter().skip(1).any(|p| p == b"?");
    match number {
        Some(0..=2) => seq.note(
            Weight::Notable,
            format!("line {line} tried to set the window title"),
        ),
        Some(52) if get(2) == b"?" => seq.note(
            Weight::Severe,
            format!("line {line} tried to read the clipboard (OSC 52)"),
        ),
        Some(52) => {
            seq.note(
                Weight::Severe,
                format!("line {line} tried to write to the clipboard (OSC 52)"),
            );
        }
        Some(8) => {
            let uri = params.get(2..).unwrap_or_default().join(&b';');
            if !uri.is_empty() {
                let shown = printable(&uri, 60);
                seq.note(
                    Weight::Notable,
                    format!("line {line} has a hidden link to {shown}"),
                );
            }
        }
        Some(4 | 5 | 10..=19 | 104 | 105 | 110..=119) => {
            if asks {
                seq.note(Weight::Severe, reply_note(line));
            } else {
                seq.note(
                    Weight::Notable,
                    format!("line {line} tried to change the terminal's colours"),
                );
            }
        }
        Some(1337) => seq.note(
            Weight::Notable,
            format!("line {line} sent an iTerm2 command (OSC 1337)"),
        ),
        Some(9 | 99 | 777) => {
            seq.note(
                Weight::Notable,
                format!("line {line} tried to post a desktop notification"),
            );
        }
        Some(50) => seq.note(
            Weight::Notable,
            format!("line {line} tried to change the font"),
        ),
        Some(n) if ![7, 133, 633, 3008].contains(&n) => {
            seq.note(Weight::Notable, format!("line {line} sent OSC {n}"));
        }
        // Shell integration (the working directory, prompt marks) and malformed numbers.
        _ => {}
    }
}

fn classify_dcs(seq: &mut Seq) {
    let line = seq.line;
    let (intermediates, action) = seq.dcs.clone().unwrap_or_default();
    if seq.shown.starts_with(b"\x1bPtmux;") {
        seq.note(
            Weight::Severe,
            format!("line {line} tried to pass a sequence through tmux to the outer terminal"),
        );
    } else if action == 'q' && (intermediates == b"$" || intermediates == b"+") {
        seq.note(Weight::Severe, reply_note(line));
    } else if action == 'q' && intermediates.is_empty() {
        seq.note(Weight::Notable, format!("line {line} drew a sixel image"));
    } else {
        seq.note(
            Weight::Notable,
            format!("line {line} sent a device control string (DCS)"),
        );
    }
}

/// `ESC \` ending an APC, PM or SOS string, which the parser passes over silently.
fn classify_string(seq: &mut Seq) {
    let line = seq.line;
    match seq.shown.get(1) {
        Some(b'_') => seq.note(
            Weight::Notable,
            format!(
                "line {line} sent an application command (APC), such as a kitty graphics image"
            ),
        ),
        Some(b'^' | b'X') => {
            seq.note(
                Weight::Notable,
                format!("line {line} sent a hidden string (PM or SOS)"),
            );
        }
        _ => {}
    }
}

/// What `vte` reported while reading one byte.
enum Event {
    Print(char),
    Execute(u8),
    Put,
    Hook {
        intermediates: Vec<u8>,
        action: char,
    },
    Unhook,
    Osc {
        params: Vec<Vec<u8>>,
        bell: bool,
    },
    Esc {
        intermediates: Vec<u8>,
        byte: u8,
    },
    Csi {
        params: Vec<u16>,
        intermediates: Vec<u8>,
        action: char,
    },
}

#[derive(Default)]
struct Collect {
    events: Vec<Event>,
}

fn first_params(params: &Params) -> Vec<u16> {
    params
        .iter()
        .map(|p| p.first().copied().unwrap_or(0))
        .collect()
}

impl Perform for Collect {
    fn print(&mut self, c: char) {
        self.events.push(Event::Print(c));
    }

    fn execute(&mut self, byte: u8) {
        self.events.push(Event::Execute(byte));
    }

    fn hook(&mut self, _params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        self.events.push(Event::Hook {
            intermediates: intermediates.to_vec(),
            action,
        });
    }

    fn put(&mut self, _byte: u8) {
        self.events.push(Event::Put);
    }

    fn unhook(&mut self) {
        self.events.push(Event::Unhook);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let params = params.iter().map(|p| p.to_vec()).collect();
        self.events.push(Event::Osc {
            params,
            bell: bell_terminated,
        });
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        self.events.push(Event::Csi {
            params: first_params(params),
            intermediates: intermediates.to_vec(),
            action,
        });
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        self.events.push(Event::Esc {
            intermediates: intermediates.to_vec(),
            byte,
        });
    }
}

#[cfg(test)]
mod tests;
