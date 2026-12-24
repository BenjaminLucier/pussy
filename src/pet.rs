//! The cat as a pet: what it remembers, how it feels, and how it reacts to being looked after.
//! [`crate::tui`] draws it.
//!
//! The cat remembers when it was last fed, petted and played with, how many files it has read on
//! a terminal, and when it hissed. It keeps this in a small text file (see [`memory_path`]),
//! which exists only once someone has adopted it by feeding, petting or playing with it: until
//! then it is a stray, and ordinary runs write nothing anywhere. Runs in a pipe never touch the
//! file.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Something done for the cat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Care {
    Feed,
    Pet,
    Play,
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
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the cat remembers. Times are seconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cat {
    pub(crate) adopted: u64,
    pub(crate) fed: u64,
    pub(crate) petted: u64,
    pub(crate) played: u64,
    pub(crate) files: u64,
    pub(crate) hissed: Vec<u64>,
}

impl Cat {
    /// A cat just taken in: its needs half met, so feeding it or playing with it works.
    pub(crate) fn adopt(now: u64) -> Self {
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

    pub(crate) fn hisses_within(&self, window: u64, now: u64) -> usize {
        self.hissed
            .iter()
            .filter(|&&t| now.saturating_sub(t) < window)
            .count()
    }

    /// Hisses it still holds against you.
    pub(crate) fn hisses_this_week(&self, now: u64) -> usize {
        self.hisses_within(GRUDGE, now)
    }

    pub(crate) fn state(&self, now: u64) -> State {
        State {
            hunger: level(now.saturating_sub(self.fed), STARVING_AFTER),
            loneliness: level(now.saturating_sub(self.petted), LONELY_AFTER),
            boredom: level(now.saturating_sub(self.played), BORED_AFTER),
            hisses_hour: self.hisses_within(HOUR, now),
            hisses_day: self.hisses_within(DAY, now),
        }
    }

    pub(crate) fn mood(&self, now: u64) -> Mood {
        Mood::of(self.state(now))
    }
}

/// How far `elapsed` is towards `full`, from 0 to 10.
fn level(elapsed: u64, full: u64) -> u8 {
    u8::try_from((elapsed * 10 / full).min(10)).unwrap_or(10)
}

/// How the cat is, worked out from what it remembers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct State {
    pub(crate) hunger: u8,
    pub(crate) loneliness: u8,
    pub(crate) boredom: u8,
    pub(crate) hisses_hour: usize,
    pub(crate) hisses_day: usize,
}

/// A face and a word for how the cat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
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

    pub(crate) fn face(self) -> &'static str {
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

    pub(crate) fn describe(self, s: State) -> String {
        match self {
            Mood::Starving => "starving".to_owned(),
            Mood::Spooked => "spooked: it hissed at something just now".to_owned(),
            Mood::Hangry => "hangry".to_owned(),
            Mood::Grumpy => format!("grumpy: it hissed at {} files today", s.hisses_day),
            Mood::Lonely => "lonely".to_owned(),
            Mood::Bored => "bored".to_owned(),
            Mood::Content => "content".to_owned(),
            Mood::Fine => "fine".to_owned(),
        }
    }
}

/// What appears next to the cat while it reacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Prop {
    Nothing,
    Hearts,
    Bowl,
    Ball,
}

/// How the cat reacts to being looked after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reaction {
    pub(crate) face: &'static str,
    pub(crate) words: &'static str,
    pub(crate) prop: Prop,
    /// Whether the cat took it: a full cat doesn't eat, so it isn't fed.
    pub(crate) took: bool,
}

const fn react(face: &'static str, words: &'static str, prop: Prop, took: bool) -> Reaction {
    Reaction {
        face,
        words,
        prop,
        took,
    }
}

/// Does `care` to `cat` at `now`. `mischief` is the 1-in-4096 roll: a petted cat bites.
pub(crate) fn tend(care: Care, cat: &mut Cat, now: u64, mischief: bool) -> Reaction {
    let s = cat.state(now);
    match care {
        Care::Feed if s.hunger == 0 => react(
            "o.o",
            "sniffs the bowl and knocks it off the counter",
            Prop::Bowl,
            false,
        ),
        Care::Feed => {
            cat.fed = now;
            react("^.^", "*crunch crunch*", Prop::Bowl, true)
        }
        Care::Pet => {
            cat.petted = now;
            if mischief {
                react(">.<", "bites you", Prop::Nothing, true)
            } else if matches!(Mood::of(s), Mood::Spooked | Mood::Grumpy | Mood::Starving) {
                react("-.-", "tolerates it. barely.", Prop::Nothing, true)
            } else {
                react("^.^", "purrs", Prop::Hearts, true)
            }
        }
        Care::Play if s.hunger >= 7 => react(">.<", "too hungry to play", Prop::Nothing, false),
        Care::Play if s.boredom == 0 => react(
            "-.-",
            "has played enough and naps instead",
            Prop::Nothing,
            false,
        ),
        Care::Play => {
            cat.played = now;
            react("O.O", "chases the ball", Prop::Ball, true)
        }
    }
}

pub(crate) fn bar(level: u8) -> String {
    let full = usize::from(level.min(10));
    format!("{}{}", "█".repeat(full), "░".repeat(10 - full))
}

pub(crate) fn plural(n: u64, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// "just now", "5 minutes ago", "2 days ago".
pub(crate) fn ago(seconds: u64) -> String {
    match seconds {
        s if s < MINUTE => "just now".to_owned(),
        s if s < HOUR => format!("{} ago", plural(s / MINUTE, "minute")),
        s if s < DAY => format!("{} ago", plural(s / HOUR, "hour")),
        s => format!("{} ago", plural(s / DAY, "day")),
    }
}

/// Reads the memory file: `Ok(None)` when the cat is still a stray.
pub(crate) fn recall(path: &Path, now: u64) -> io::Result<Option<Cat>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(Cat::parse(&String::from_utf8_lossy(&bytes), now))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes the memory file whole, through a temporary file, so a reader never sees half of it.
pub(crate) fn remember(path: &Path, cat: &Cat) -> io::Result<()> {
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
    fn memory_that_isnt_utf8_is_partly_forgotten_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cat");
        std::fs::write(&path, b"fed=\xff\xfe\nfiles=212\n").unwrap();
        let c = recall(&path, T).unwrap().unwrap();
        assert_eq!(c.files, 212);
        assert_eq!(c.fed, Cat::adopt(T).fed);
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
        let mut c = cat();
        assert_eq!(c.mood(T), Mood::Content);
        assert_eq!(c.mood(T + 5 * HOUR), Mood::Fine);
        assert_eq!(c.mood(T + 9 * HOUR), Mood::Hangry);
        assert_eq!(c.mood(T + 12 * HOUR), Mood::Starving);
        c.hissed = vec![T];
        assert_eq!(c.mood(T + MINUTE), Mood::Spooked);
        c.hissed = vec![T, T, T];
        assert_eq!(c.mood(T + 2 * HOUR), Mood::Grumpy);
        let mut c = cat();
        c.fed = T + 20 * HOUR;
        assert_eq!(c.mood(T + 20 * HOUR), Mood::Lonely);
        c.petted = T + 40 * HOUR;
        c.fed = T + 40 * HOUR;
        assert_eq!(c.mood(T + 40 * HOUR), Mood::Bored);
    }

    #[test]
    fn a_full_cat_wont_eat_and_a_hungry_one_wont_play() {
        let mut c = cat();
        let r = tend(Care::Feed, &mut c, T, false);
        assert!(!r.took && r.words.contains("knocks it off"), "{r:?}");
        let r = tend(Care::Play, &mut c, T + 10 * HOUR, false);
        assert!(!r.took && r.words.contains("too hungry"), "{r:?}");
        let r = tend(Care::Feed, &mut c, T + 10 * HOUR, false);
        assert!(r.took && r.prop == Prop::Bowl, "{r:?}");
        assert_eq!(c.fed, T + 10 * HOUR);
        let r = tend(Care::Play, &mut c, T + 10 * HOUR, false);
        assert!(r.took && r.prop == Prop::Ball, "{r:?}");
    }

    #[test]
    fn petting_a_spooked_cat_is_tolerated_and_sometimes_bitten() {
        let mut c = cat();
        assert_eq!(tend(Care::Pet, &mut c, T, false).words, "purrs");
        c.hissed = vec![T];
        assert!(tend(Care::Pet, &mut c, T, false).words.contains("barely"));
        assert_eq!(tend(Care::Pet, &mut c, T, true).words, "bites you");
    }

    #[test]
    fn a_new_cat_will_eat_and_play() {
        let mut c = Cat::adopt(T);
        assert_eq!(c.mood(T), Mood::Fine);
        assert!(tend(Care::Feed, &mut c, T, false).took);
        assert!(tend(Care::Play, &mut c, T, false).took);
    }

    #[test]
    fn time_is_said_in_words() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(MINUTE), "1 minute ago");
        assert_eq!(ago(3 * HOUR), "3 hours ago");
        assert_eq!(ago(2 * DAY + HOUR), "2 days ago");
    }
}
