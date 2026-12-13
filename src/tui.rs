//! `pussy --tamagotchi`: the cat, full screen, sitting there.
//!
//! It blinks and swishes its tail, and naps when nobody has pressed a key for a while. `p` pets
//! it, `f` feeds it, `b` throws it a ball, and `q`, Esc or Ctrl-C leave. How it feels comes from
//! [`crate::pet`], which also keeps its memory between runs; the screen is reread every couple of
//! seconds, so a file hissed at in another terminal spooks it here.
//!
//! [`frame`] draws a moment as lines of text and is tested without a terminal; [`run`] is the
//! loop around it.

use std::hash::{BuildHasher as _, RandomState};
use std::io::{self, IsTerminal as _, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, queue, style, terminal};

use crate::pet::{self, Care, Cat, Prop, Reaction};
use crate::quote::quote;
use crate::{Env, describe_io};

/// One step of the animation.
const TICK: Duration = Duration::from_millis(120);
/// Ticks without a key before the cat naps: about half a minute.
const NAP_AFTER: u64 = 250;
/// Ticks a reaction stays on screen: about three seconds.
const REACTION: u64 = 25;
/// How often the cat's memory is reread, for what other runs told it.
const RELOAD: Duration = Duration::from_secs(2);
/// A petted cat bites about one time in this many.
const BITE_ODDS: u64 = 64;

/// The width the scene is centred as, so the cat stays put while what it says changes.
const SCENE_WIDTH: usize = 46;

const TAIL: [&str; 4] = ["~", " ~", "  ~", " ~"];
const SNORE: [&str; 3] = ["z", "zZ", "zZz"];
const HEARTS: [&str; 2] = ["♥   ♥", "  ♥   ♥"];
const BALL: [usize; 8] = [1, 3, 5, 7, 9, 7, 5, 3];

/// The cat as far as this run knows it: its memory, reread now and then and written whenever it
/// is looked after, and what went wrong remembering.
pub(crate) struct Keeper<'a> {
    memory: Option<&'a Path>,
    cat: Option<Cat>,
    trouble: Option<String>,
}

impl<'a> Keeper<'a> {
    pub(crate) fn new(memory: Option<&'a Path>, now: u64) -> Self {
        let mut keeper = Self {
            memory,
            cat: None,
            trouble: None,
        };
        keeper.reload(now);
        keeper
    }

    /// Rereads the memory. A cat this run adopted but couldn't save stays as it is.
    pub(crate) fn reload(&mut self, now: u64) {
        let Some(path) = self.memory else {
            self.trouble = Some("there's no home directory to keep them in".to_owned());
            return;
        };
        match pet::recall(path, now) {
            Ok(Some(cat)) => self.cat = Some(cat),
            Ok(None) => {}
            Err(e) => self.trouble = Some(trouble(path, &e)),
        }
    }

    /// Does `care` to the cat, adopting it if it's a stray, and remembers.
    pub(crate) fn care(&mut self, care: Care, now: u64, bite: bool) -> Reaction {
        // Read, change and write in one go, so what other runs added in between isn't lost.
        if let Some(path) = self.memory
            && let Ok(Some(cat)) = pet::recall(path, now)
        {
            self.cat = Some(cat);
        }
        let adopting = self.cat.is_none();
        let mut cat = self.cat.take().unwrap_or_else(|| Cat::adopt(now));
        let reaction = pet::tend(care, &mut cat, now, bite);
        if reaction.took || adopting {
            match self.memory {
                Some(path) => {
                    if let Err(e) = pet::remember(path, &cat) {
                        self.trouble = Some(trouble(path, &e));
                    }
                }
                None => self.trouble = Some("there's no home directory to keep them in".into()),
            }
        }
        self.cat = Some(cat);
        reaction
    }

    pub(crate) fn cat(&self) -> Option<&Cat> {
        self.cat.as_ref()
    }

    /// Why the cat can't remember things, if it can't.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

fn trouble(path: &Path, e: &io::Error) -> String {
    format!("{}: {}", quote(path.as_os_str()), describe_io(e))
}

/// Everything one frame shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment<'a> {
    pub(crate) cat: Option<&'a Cat>,
    /// Seconds since the Unix epoch, for the cat's needs.
    pub(crate) now: u64,
    /// Ticks since the screen opened, for the animation.
    pub(crate) tick: u64,
    /// Ticks since the last key.
    pub(crate) idle: u64,
    /// The latest reaction and the ticks since it.
    pub(crate) reaction: Option<(Reaction, u64)>,
    pub(crate) trouble: Option<&'a str>,
}

/// A blink lasts one tick, at irregular-looking moments.
fn blinking(tick: u64) -> bool {
    tick.is_multiple_of(41) || tick % 67 == 13
}

/// The scene, before centring.
fn scene(m: &Moment<'_>) -> Vec<String> {
    let reacting = m.reaction.filter(|&(_, since)| since < REACTION);
    let asleep = reacting.is_none() && m.idle >= NAP_AFTER;
    let mood = m.cat.map(|c| (c.mood(m.now), c.state(m.now)));
    let index = |n: u64, len: usize| usize::try_from(n).unwrap_or(0) % len;

    let face = match (reacting, mood) {
        (Some((r, _)), _) => r.face,
        _ if asleep || blinking(m.tick) => "-.-",
        (None, Some((mood, _))) => mood.face(),
        (None, None) => "o.o",
    };
    let words = match (reacting, mood) {
        (Some((r, _)), _) => r.words.to_owned(),
        _ if asleep => "asleep".to_owned(),
        (None, Some((mood, state))) => mood.describe(state),
        (None, None) => "a stray. p, f or b adopts it".to_owned(),
    };
    let above = match reacting {
        _ if asleep => SNORE[index(m.tick / 6, SNORE.len())],
        Some((r, since)) if r.prop == Prop::Hearts => HEARTS[index(since / 3, HEARTS.len())],
        _ => "",
    };
    let tail = if asleep {
        "_"
    } else {
        TAIL[index(m.tick / 3, TAIL.len())]
    };
    let prop = match reacting {
        Some((r, _)) if r.prop == Prop::Bowl => "   (___)".to_owned(),
        Some((r, since)) if r.prop == Prop::Ball => {
            format!("{}o", " ".repeat(BALL[index(since / 2, BALL.len())]))
        }
        _ => String::new(),
    };

    let mut lines = vec![
        format!("          {above}"),
        r"   /\_/\".to_owned(),
        format!("  ( {face} )  {words}"),
        format!("   > ^ < {tail}{prop}"),
        String::new(),
    ];
    match m.cat {
        Some(cat) => {
            let s = cat.state(m.now);
            let since = |t: u64| pet::ago(m.now.saturating_sub(t));
            lines.extend([
                format!("hunger     {}  fed {}", pet::bar(s.hunger), since(cat.fed)),
                format!(
                    "loneliness {}  petted {}",
                    pet::bar(s.loneliness),
                    since(cat.petted)
                ),
                format!(
                    "boredom    {}  played {}",
                    pet::bar(s.boredom),
                    since(cat.played)
                ),
                format!(
                    "read {} on a terminal, hissed at {} this week",
                    pet::plural(cat.files, "file"),
                    cat.hisses_this_week(m.now)
                ),
            ]);
        }
        None => lines.extend([
            "no one has looked after it yet".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ]),
    }
    lines.push(String::new());
    lines.push("p pet · f feed · b ball · q quit".to_owned());
    lines.push(
        m.trouble
            .map(|t| format!("it can't remember things: {t}"))
            .unwrap_or_default(),
    );
    lines
}

/// The whole screen at moment `m`: exactly `height` lines, none wider than `width` characters.
pub(crate) fn frame(m: &Moment<'_>, width: u16, height: u16) -> Vec<String> {
    let (width, height) = (usize::from(width), usize::from(height));
    let mut lines = scene(m);
    let mut left = width.saturating_sub(SCENE_WIDTH) / 2;
    if width < 36 || height < lines.len() {
        let message = "too small for a cat";
        left = width.saturating_sub(message.len()) / 2;
        lines = vec![message.to_owned()];
    }
    let top = height.saturating_sub(lines.len()) / 2;
    (0..height)
        .map(|y| {
            let line = y.checked_sub(top).and_then(|i| lines.get(i));
            match line {
                Some(line) if !line.is_empty() => " "
                    .repeat(left)
                    .chars()
                    .chain(line.chars())
                    .take(width)
                    .collect(),
                _ => String::new(),
            }
        })
        .collect()
}

/// Restores the terminal however the screen is left: returning, an error, or a panic.
struct Screen;

impl Screen {
    fn open(out: &mut impl Write) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Screen;
        execute!(
            out,
            terminal::EnterAlternateScreen,
            cursor::Hide,
            terminal::Clear(terminal::ClearType::All)
        )?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

fn restore() {
    let _ = execute!(io::stdout(), cursor::Show, terminal::LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

fn draw(out: &mut impl Write, lines: &[String]) -> io::Result<()> {
    for (y, line) in (0..).zip(lines) {
        queue!(
            out,
            cursor::MoveTo(0, y),
            style::Print(line),
            terminal::Clear(terminal::ClearType::UntilNewLine)
        )?;
    }
    out.flush()
}

fn ticks(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis() / TICK.as_millis()).unwrap_or(u64::MAX)
}

/// The screen's loop, until a key to leave.
fn sit(env: &Env, out: &mut impl Write) -> io::Result<Option<String>> {
    let mut keeper = Keeper::new(env.memory.as_deref(), pet::now());
    let _screen = Screen::open(out)?;
    // The panic message would go to the alternate screen and vanish: restore the terminal first.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        report(info);
    }));

    let opened = Instant::now();
    let mut key = opened;
    let mut reloaded = opened;
    let mut reaction: Option<(Reaction, Instant)> = None;
    let mut size = terminal::size()?;
    let mut shown = Vec::new();
    loop {
        if reloaded.elapsed() >= RELOAD {
            keeper.reload(pet::now());
            reloaded = Instant::now();
        }
        let moment = Moment {
            cat: keeper.cat(),
            now: pet::now(),
            tick: ticks(opened),
            idle: ticks(key),
            reaction: reaction.map(|(r, at)| (r, ticks(at))),
            trouble: keeper.trouble(),
        };
        let lines = frame(&moment, size.0, size.1);
        if lines != shown {
            draw(out, &lines)?;
            shown = lines;
        }

        if !event::poll(TICK)? {
            continue;
        }
        match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                key = Instant::now();
                let care = match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break,
                    KeyCode::Char('p') => Care::Pet,
                    KeyCode::Char('f') => Care::Feed,
                    KeyCode::Char('b') => Care::Play,
                    _ => continue,
                };
                let bite = RandomState::new().hash_one(()).is_multiple_of(BITE_ODDS);
                reaction = Some((keeper.care(care, pet::now(), bite), Instant::now()));
            }
            Event::Resize(width, height) => {
                size = (width, height);
                shown.clear();
                execute!(out, terminal::Clear(terminal::ClearType::All))?;
            }
            _ => {}
        }
    }
    Ok(keeper.trouble().map(str::to_owned))
}

/// Opens the cat's screen if standard input and output are a terminal, and returns the exit
/// code. What went wrong remembering is said on `stderr` once the screen is gone.
pub(crate) fn run(env: &Env, stdout: &mut impl Write, stderr: &mut impl Write) -> u8 {
    if !env.terminal || !io::stdin().is_terminal() {
        let _ = writeln!(stderr, "pussy: 😼 the cat only comes out on a terminal");
        return 1;
    }
    match sit(env, stdout) {
        Ok(trouble) => {
            if let Some(trouble) = trouble {
                let _ = writeln!(stderr, "pussy: 😿 it can't remember things: {trouble}");
            }
            0
        }
        Err(e) => {
            let _ = writeln!(stderr, "pussy: 😾 {}", describe_io(&e));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000;

    fn moment(cat: Option<&Cat>) -> Moment<'_> {
        Moment {
            cat,
            now: T,
            tick: 1,
            idle: 0,
            reaction: None,
            trouble: None,
        }
    }

    fn text(m: &Moment<'_>) -> String {
        frame(m, 80, 24).join("\n")
    }

    #[test]
    fn frames_fill_the_screen_and_never_overflow_it() {
        let cat = Cat::adopt(T);
        for (width, height) in [(80, 24), (36, 15), (200, 60), (20, 5), (0, 0), (1, 1)] {
            for m in [moment(None), moment(Some(&cat))] {
                let lines = frame(&m, width, height);
                assert_eq!(lines.len(), usize::from(height));
                for line in &lines {
                    assert!(line.chars().count() <= usize::from(width), "{line:?}");
                }
            }
        }
        assert!(
            frame(&moment(None), 20, 5)
                .join("")
                .contains("too small for a cat")
        );
    }

    #[test]
    fn a_stray_says_how_to_adopt_it() {
        let shown = text(&moment(None));
        assert!(
            shown.contains("( o.o )  a stray. p, f or b adopts it"),
            "{shown}"
        );
        assert!(shown.contains("p pet · f feed · b ball · q quit"));
    }

    #[test]
    fn an_adopted_cat_shows_its_mood_and_needs() {
        let cat = Cat::adopt(T);
        let shown = text(&moment(Some(&cat)));
        assert!(shown.contains("( o.o )  fine"), "{shown}");
        assert!(
            shown.contains("hunger     █████░░░░░  fed 6 hours ago"),
            "{shown}"
        );
        assert!(shown.contains("read 0 files on a terminal, hissed at 0 this week"));
    }

    #[test]
    fn it_blinks_swishes_and_naps_when_ignored() {
        let cat = Cat::adopt(T);
        let at = |tick, idle| {
            text(&Moment {
                tick,
                idle,
                ..moment(Some(&cat))
            })
        };
        assert!(at(41, 0).contains("( -.- )  fine"), "blinks");
        assert_ne!(at(1, 0), at(4, 0), "the tail moves");
        let asleep = at(1, NAP_AFTER);
        assert!(asleep.contains("( -.- )  asleep"), "{asleep}");
        assert!(asleep.contains('z'), "{asleep}");
    }

    #[test]
    fn reactions_show_then_fade() {
        let mut cat = Cat::adopt(T);
        let fed = pet::tend(Care::Feed, &mut cat, T, false);
        let after = |since| {
            text(&Moment {
                reaction: Some((fed, since)),
                idle: NAP_AFTER,
                ..moment(Some(&cat))
            })
        };
        let shown = after(0);
        assert!(shown.contains("( ^.^ )  *crunch crunch*"), "{shown}");
        assert!(shown.contains("(___)"), "{shown}");
        assert!(after(REACTION).contains("asleep"));
    }

    #[test]
    fn trouble_remembering_is_shown() {
        let shown = text(&Moment {
            trouble: Some("there's no home directory to keep them in"),
            ..moment(None)
        });
        assert!(shown.contains("it can't remember things: there's no home"));
    }

    #[test]
    fn the_keeper_adopts_on_first_care_and_keeps_what_others_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pussy").join("cat");
        let mut keeper = Keeper::new(Some(&path), T);
        assert!(keeper.cat().is_none() && keeper.trouble().is_none());
        assert!(!path.exists(), "looking at a stray doesn't adopt it");

        let r = keeper.care(Care::Feed, T, false);
        assert!(r.took);
        assert_eq!(pet::recall(&path, T).unwrap().unwrap().fed, T);

        // Another run hisses in the meantime: petting keeps that.
        let mut other = pet::recall(&path, T).unwrap().unwrap();
        other.hissed.push(T);
        pet::remember(&path, &other).unwrap();
        keeper.care(Care::Pet, T + 1, false);
        let saved = pet::recall(&path, T + 1).unwrap().unwrap();
        assert_eq!((saved.petted, saved.hissed.len()), (T + 1, 1));
    }

    #[test]
    fn a_keeper_that_cant_write_still_keeps_the_cat_for_now() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("file");
        std::fs::write(&blocked, b"").unwrap();
        let path = blocked.join("pussy").join("cat");
        let mut keeper = Keeper::new(Some(&path), T);
        keeper.care(Care::Feed, T, false);
        assert!(keeper.trouble().is_some());
        keeper.reload(T);
        assert_eq!(
            keeper.cat().map(|c| c.fed),
            Some(T),
            "not forgotten mid-visit"
        );

        let mut homeless = Keeper::new(None, T);
        assert!(homeless.trouble().unwrap().contains("no home"));
        assert!(homeless.care(Care::Play, T, false).took);
    }
}
