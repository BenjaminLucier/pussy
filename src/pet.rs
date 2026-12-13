//! The cat as a pet: `--feed`, `--pet`, `--play` and `--mood`.
//!
//! The cat remembers when it was last fed, petted and played with, how many files it has read on
//! a terminal, and when it hissed. It keeps this in a small text file (see [`memory_path`]),
//! which exists only once someone has adopted it by feeding, petting or playing with it: until
//! then it is a stray, and ordinary runs write nothing anywhere. Runs in a pipe never touch the
//! file.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::quote::quote;
use crate::{describe_io, write_failure};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// How long after a meal the cat is as hungry as it gets.
const STARVING_AFTER: u64 = 12 * HOUR;
/// How long after being petted it is as lonely as it gets.
const LONELY_AFTER: u64 = DAY;
/// How long after playing it is as bored as it gets.
const BORED_AFTER: u64 = 2 * DAY;
/// How long it remembers hissing.
const GRUDGE: u64 = 7 * DAY;
/// How many hisses it remembers at most.
const MAX_HISSES: usize = 100;

/// What was asked of the cat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Care {
    Feed,
    Pet,
    Play,
    Mood,
}

/// Where the cat keeps its memory: `pussy/cat` under `$XDG_STATE_HOME` when that is set,
/// otherwise under `~/Library/Application Support` on macOS, `%LOCALAPPDATA%` on Windows and
/// `~/.local/state` elsewhere. `None` when there is no home to find.
pub fn memory_path() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = var("XDG_STATE_HOME").or_else(|| {
        if cfg!(windows) {
            var("LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|h| h.join("Library/Application Support"))
        } else {
            var("HOME").map(|h| h.join(".local/state"))
        }
    })?;
    Some(base.join("pussy").join("cat"))
}

/// Seconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the cat remembers. Times are seconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cat {
    adopted: u64,
    fed: u64,
    petted: u64,
    played: u64,
    files: u64,
    hissed: Vec<u64>,
}

impl Cat {
    /// A cat just taken in: its needs half met, so feeding it or playing with it works.
    fn adopt(now: u64) -> Self {
        Self {
            adopted: now,
            fed: now.saturating_sub(STARVING_AFTER / 2),
            petted: now.saturating_sub(LONELY_AFTER / 2),
            played: now.saturating_sub(BORED_AFTER / 2),
            files: 0,
            hissed: Vec::new(),
        }
    }

    /// Reads the memory file. Lines it doesn't understand are skipped, so a damaged file gives a
    /// cat that has forgotten some things rather than an error.
    fn parse(text: &str, now: u64) -> Self {
        let mut cat = Self::adopt(now);
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let number = value.trim().parse::<u64>().ok();
            match (key.trim(), number) {
                ("adopted", Some(n)) => cat.adopted = n,
                ("fed", Some(n)) => cat.fed = n,
                ("petted", Some(n)) => cat.petted = n,
                ("played", Some(n)) => cat.played = n,
                ("files", Some(n)) => cat.files = n,
                ("hissed", _) => {
                    cat.hissed = value
                        .split(',')
                        .filter_map(|t| t.trim().parse().ok())
                        .collect();
                }
                _ => {}
            }
        }
        cat.forget(now);
        cat
    }

    fn render(&self) -> String {
        let hissed: Vec<String> = self.hissed.iter().map(u64::to_string).collect();
        format!(
            "# pussy's cat. Delete this file and it goes back to being a stray.\n\
             adopted={}\nfed={}\npetted={}\nplayed={}\nfiles={}\nhissed={}\n",
            self.adopted,
            self.fed,
            self.petted,
            self.played,
            self.files,
            hissed.join(",")
        )
    }

    /// Lets go of old grudges.
    fn forget(&mut self, now: u64) {
        self.hissed.retain(|&t| now.saturating_sub(t) < GRUDGE);
        let extra = self.hissed.len().saturating_sub(MAX_HISSES);
        self.hissed.drain(..extra);
    }

    fn hisses_within(&self, window: u64, now: u64) -> usize {
        self.hissed
            .iter()
            .filter(|&&t| now.saturating_sub(t) < window)
            .count()
    }

    fn state(&self, now: u64) -> State {
        State {
            hunger: level(now.saturating_sub(self.fed), STARVING_AFTER),
            loneliness: level(now.saturating_sub(self.petted), LONELY_AFTER),
            boredom: level(now.saturating_sub(self.played), BORED_AFTER),
            hisses_hour: self.hisses_within(HOUR, now),
            hisses_day: self.hisses_within(DAY, now),
        }
    }
}

/// How far `elapsed` is towards `full`, from 0 to 10.
fn level(elapsed: u64, full: u64) -> u8 {
    u8::try_from((elapsed * 10 / full).min(10)).unwrap_or(10)
}

/// How the cat is, worked out from what it remembers.
#[derive(Debug, Clone, Copy)]
struct State {
    hunger: u8,
    loneliness: u8,
    boredom: u8,
    hisses_hour: usize,
    hisses_day: usize,
}

/// A face and a word for how the cat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    Starving,
    Spooked,
    Hangry,
    Grumpy,
    Lonely,
    Bored,
    Content,
    Fine,
}

impl Mood {
    fn of(s: State) -> Self {
        if s.hunger >= 10 {
            Mood::Starving
        } else if s.hisses_hour > 0 {
            Mood::Spooked
        } else if s.hunger >= 7 {
            Mood::Hangry
        } else if s.hisses_day >= 3 {
            Mood::Grumpy
        } else if s.loneliness >= 7 {
            Mood::Lonely
        } else if s.boredom >= 7 {
            Mood::Bored
        } else if s.hunger <= 3 && s.loneliness <= 3 && s.boredom <= 3 {
            Mood::Content
        } else {
            Mood::Fine
        }
    }

    fn face(self) -> &'static str {
        match self {
            Mood::Starving => ";.;",
            Mood::Spooked => "O.O",
            Mood::Hangry => ">.<",
            Mood::Grumpy => "-.-",
            Mood::Lonely => "._.",
            Mood::Bored => "=.=",
            Mood::Content => "^.^",
            Mood::Fine => "o.o",
        }
    }

    fn describe(self, s: State) -> String {
        match self {
            Mood::Starving => "starving. pussy --feed".to_owned(),
            Mood::Spooked => "spooked: it hissed at something just now".to_owned(),
            Mood::Hangry => "hangry".to_owned(),
            Mood::Grumpy => format!("grumpy: it hissed at {} files today", s.hisses_day),
            Mood::Lonely => "lonely. pussy --pet".to_owned(),
            Mood::Bored => "bored. pussy --play".to_owned(),
            Mood::Content => "content".to_owned(),
            Mood::Fine => "fine".to_owned(),
        }
    }
}

/// The cat with `face`, saying `words`.
fn draw(face: &str, words: &str) -> String {
    format!("  /\\_/\\\n ( {face} )  {words}\n  > ^ <\n")
}

fn bar(level: u8) -> String {
    let full = usize::from(level.min(10));
    format!("{}{}", "█".repeat(full), "░".repeat(10 - full))
}

fn plural(n: u64, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// "just now", "5 minutes ago", "2 days ago".
fn ago(seconds: u64) -> String {
    match seconds {
        s if s < MINUTE => "just now".to_owned(),
        s if s < HOUR => format!("{} ago", plural(s / MINUTE, "minute")),
        s if s < DAY => format!("{} ago", plural(s / HOUR, "hour")),
        s => format!("{} ago", plural(s / DAY, "day")),
    }
}

/// What `--mood` prints.
fn mood_report(cat: &Cat, now: u64) -> String {
    let s = cat.state(now);
    let mood = Mood::of(s);
    let since = |t: u64| ago(now.saturating_sub(t));
    let week = cat.hisses_within(GRUDGE, now) as u64;
    let age = now.saturating_sub(cat.adopted) / DAY;
    format!(
        "{}  hunger     {}  fed {}\n  loneliness {}  petted {}\n  boredom    {}  played {}\n  \
         read {} on a terminal, hissed at {} this week\n  adopted {}\n",
        draw(mood.face(), &mood.describe(s)),
        bar(s.hunger),
        since(cat.fed),
        bar(s.loneliness),
        since(cat.petted),
        bar(s.boredom),
        since(cat.played),
        plural(cat.files, "file"),
        week,
        if age == 0 {
            "today".to_owned()
        } else {
            format!("{} ago", plural(age, "day"))
        },
    )
}

/// What doing `care` to `cat` looks like, and whether the cat changed.
fn tend(care: Care, cat: &mut Cat, now: u64, mischief: bool) -> (String, bool) {
    let s = cat.state(now);
    let mood = Mood::of(s);
    match care {
        Care::Feed if s.hunger == 0 => (
            draw("o.o", "sniffs the bowl and knocks it off the counter"),
            false,
        ),
        Care::Feed => {
            cat.fed = now;
            (draw("^.^", "*crunch crunch*"), true)
        }
        Care::Pet => {
            cat.petted = now;
            let reaction = if mischief {
                draw(">.<", "bites you")
            } else if matches!(mood, Mood::Spooked | Mood::Grumpy | Mood::Starving) {
                draw("-.-", "tolerates it. barely.")
            } else {
                draw("^.^", "purrs")
            };
            (reaction, true)
        }
        Care::Play if s.hunger >= 7 => (draw(">.<", "too hungry to play"), false),
        Care::Play if s.boredom == 0 => (draw("-.-", "has played enough and naps instead"), false),
        Care::Play => {
            cat.played = now;
            (draw("O.O", "chases the red dot"), true)
        }
        Care::Mood => (mood_report(cat, now), false),
    }
}

/// Reads the memory file: `Ok(None)` when the cat is still a stray.
fn recall(path: &Path, now: u64) -> io::Result<Option<Cat>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(Cat::parse(&text, now))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes the memory file whole, through a temporary file, so a reader never sees half of it.
fn remember(path: &Path, cat: &Cat) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temporary = OsString::from(path.as_os_str());
    temporary.push(format!(".{}", std::process::id()));
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, cat.render())
        .and_then(|()| std::fs::rename(&temporary, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
}

/// Does `care` to the cat at `memory`, prints how it reacts to `stdout`, and returns the exit
/// code. When its memory can't be read or written the cat still reacts, and `stderr` says it
/// can't remember things.
pub(crate) fn care(
    care: Care,
    memory: Option<&Path>,
    mischief: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> u8 {
    let now = now();
    let stray = || draw("o.o", "a stray. pussy --feed, --pet or --play adopts it");
    let shown = match memory.map(|path| (path, recall(path, now))) {
        Some((_, Ok(None))) if care == Care::Mood => stray(),
        Some((path, Ok(found))) => {
            let adopting = found.is_none();
            let mut cat = found.unwrap_or_else(|| Cat::adopt(now));
            let (shown, changed) = tend(care, &mut cat, now, mischief);
            if (changed || adopting)
                && let Err(e) = remember(path, &cat)
            {
                forgetful(
                    &format!("{}: {}", quote(path.as_os_str()), describe_io(&e)),
                    stderr,
                );
            }
            shown
        }
        Some((path, Err(e))) => {
            forgetful(
                &format!("{}: {}", quote(path.as_os_str()), describe_io(&e)),
                stderr,
            );
            if care == Care::Mood {
                stray()
            } else {
                tend(care, &mut Cat::adopt(now), now, mischief).0
            }
        }
        None => {
            forgetful("there's no home directory to keep them in", stderr);
            if care == Care::Mood {
                stray()
            } else {
                tend(care, &mut Cat::adopt(now), now, mischief).0
            }
        }
    };
    match stdout
        .write_all(shown.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => 0,
        Err(e) => write_failure(&e, stderr),
    }
}

fn forgetful(why: &str, stderr: &mut impl Write) {
    let _ = writeln!(stderr, "pussy: 😿 it can't remember things: {why}");
}

/// After a run on a terminal: the cat read `files` files and hissed at `hissed` of them. Only
/// an adopted cat remembers, and if it can't, nobody is told: the run was about the files.
pub(crate) fn witness(memory: Option<&Path>, files: u64, hissed: usize) {
    let Some(path) = memory else { return };
    let now = now();
    let Ok(Some(mut cat)) = recall(path, now) else {
        return;
    };
    cat.files = cat.files.saturating_add(files);
    cat.hissed.extend(std::iter::repeat_n(now, hissed));
    cat.forget(now);
    let _ = remember(path, &cat);
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000;

    /// A cat that has just had everything it needs.
    fn cat() -> Cat {
        Cat {
            adopted: T,
            fed: T,
            petted: T,
            played: T,
            files: 0,
            hissed: Vec::new(),
        }
    }

    #[test]
    fn memory_round_trips() {
        let mut c = cat();
        c.files = 42;
        c.hissed = vec![T - 10, T - 5];
        assert_eq!(Cat::parse(&c.render(), T), c);
    }

    #[test]
    fn damaged_memory_is_partly_forgotten_not_an_error() {
        let c = Cat::parse("fed=nonsense\nfiles=7\n\x1b[2J\nhissed=1,x,\n", T);
        assert_eq!(c.files, 7);
        assert_eq!(c.fed, Cat::adopt(T).fed);
        assert!(c.hissed.is_empty(), "a hiss from 1970 is long forgotten");
    }

    #[test]
    fn grudges_fade_and_are_capped() {
        let mut c = cat();
        c.hissed = vec![T - GRUDGE - 1, T - 1];
        c.forget(T);
        assert_eq!(c.hissed, [T - 1]);
        c.hissed = vec![T; 500];
        c.forget(T);
        assert_eq!(c.hissed.len(), MAX_HISSES);
    }

    #[test]
    fn needs_grow_with_time() {
        let c = cat();
        assert_eq!(c.state(T).hunger, 0);
        assert_eq!(c.state(T + 6 * HOUR).hunger, 5);
        assert_eq!(c.state(T + 30 * DAY).hunger, 10);
        assert_eq!(c.state(T + 12 * HOUR).loneliness, 5);
        assert_eq!(c.state(T + DAY).boredom, 5);
        // A clock that went backwards doesn't underflow.
        assert_eq!(c.state(T - HOUR).hunger, 0);
    }

    #[test]
    fn moods_follow_needs_and_hisses() {
        let mood = |c: &Cat, now| Mood::of(c.state(now));
        let mut c = cat();
        assert_eq!(mood(&c, T), Mood::Content);
        assert_eq!(mood(&c, T + 5 * HOUR), Mood::Fine);
        assert_eq!(mood(&c, T + 9 * HOUR), Mood::Hangry);
        assert_eq!(mood(&c, T + 12 * HOUR), Mood::Starving);
        c.hissed = vec![T];
        assert_eq!(mood(&c, T + MINUTE), Mood::Spooked);
        c.hissed = vec![T, T, T];
        assert_eq!(mood(&c, T + 2 * HOUR), Mood::Grumpy);
        let mut c = cat();
        c.fed = T + 20 * HOUR;
        assert_eq!(mood(&c, T + 20 * HOUR), Mood::Lonely);
        c.petted = T + 40 * HOUR;
        c.fed = T + 40 * HOUR;
        assert_eq!(mood(&c, T + 40 * HOUR), Mood::Bored);
    }

    #[test]
    fn a_full_cat_wont_eat_and_a_hungry_one_wont_play() {
        let mut c = cat();
        let (shown, changed) = tend(Care::Feed, &mut c, T, false);
        assert!(!changed && shown.contains("knocks it off"), "{shown}");
        let (shown, changed) = tend(Care::Play, &mut c, T + 10 * HOUR, false);
        assert!(!changed && shown.contains("too hungry"), "{shown}");
        let (shown, changed) = tend(Care::Feed, &mut c, T + 10 * HOUR, false);
        assert!(changed && shown.contains("crunch"), "{shown}");
        assert_eq!(c.fed, T + 10 * HOUR);
        let (shown, changed) = tend(Care::Play, &mut c, T + 10 * HOUR, false);
        assert!(changed && shown.contains("red dot"), "{shown}");
    }

    #[test]
    fn petting_a_spooked_cat_is_tolerated_and_sometimes_bitten() {
        let mut c = cat();
        let (shown, _) = tend(Care::Pet, &mut c, T, false);
        assert!(shown.contains("purrs"));
        c.hissed = vec![T];
        let (shown, _) = tend(Care::Pet, &mut c, T, false);
        assert!(shown.contains("barely"), "{shown}");
        let (shown, _) = tend(Care::Pet, &mut c, T, true);
        assert!(shown.contains("bites"), "{shown}");
    }

    #[test]
    fn mood_report_reads_naturally() {
        let mut c = cat();
        c.files = 1;
        c.hissed = vec![T];
        c.fed = T - 9 * HOUR;
        let report = mood_report(&c, T + 2 * HOUR);
        assert!(report.contains("( >.< )  hangry"), "{report}");
        assert!(report.contains("fed 11 hours ago"), "{report}");
        assert!(report.contains("petted 2 hours ago"), "{report}");
        assert!(report.contains("read 1 file on a terminal, hissed at 1 this week"));
        assert!(report.contains("adopted today"), "{report}");
    }

    #[test]
    fn a_new_cat_will_eat_and_play() {
        let mut c = Cat::adopt(T);
        assert_eq!(Mood::of(c.state(T)), Mood::Fine);
        assert!(tend(Care::Feed, &mut c, T, false).1);
        assert!(tend(Care::Play, &mut c, T, false).1);
    }

    #[test]
    fn time_is_said_in_words() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(MINUTE), "1 minute ago");
        assert_eq!(ago(3 * HOUR), "3 hours ago");
        assert_eq!(ago(2 * DAY + HOUR), "2 days ago");
    }
}
