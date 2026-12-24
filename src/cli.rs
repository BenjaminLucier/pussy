//! Command-line arguments: GNU cat's flags plus pussy's own.

use std::ffi::{OsStr, OsString};

use clap::error::{ContextKind, ContextValue};
use clap::{ArgAction, Parser};

use crate::format::Options;
use crate::quote::{quote, special};

/// What `--version` prints after the name (`-V` prints the bare version).
const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    r"
  /\_/\
 ( o.o )  a cat that looks before it leaps
  > ^ <"
);

/// Concatenate files to standard output, exactly like cat when piped, and safely on a terminal.
///
/// When standard output is a pipe or a file, the output is byte for byte what cat would write.
/// When it is a terminal, escape sequences, control characters and invisible Unicode are shown
/// instead of obeyed, and a one-line summary on standard error says what the cat hissed at.
#[derive(Debug, Parser)]
#[command(
    name = "pussy",
    version,
    long_version = LONG_VERSION,
    about,
    args_override_self = true
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate cat option, as cat itself has them"
)]
pub struct Args {
    /// Files to print; with none, or when FILE is -, read standard input.
    #[arg(value_name = "FILE")]
    pub files: Vec<OsString>,

    /// Equivalent to -vET.
    #[arg(short = 'A', long)]
    pub show_all: bool,

    /// Number nonempty output lines, overrides -n.
    #[arg(short = 'b', long)]
    pub number_nonblank: bool,

    /// Equivalent to -vE.
    #[arg(short = 'e')]
    pub e: bool,

    /// Display $ at end of each line.
    #[arg(short = 'E', long)]
    pub show_ends: bool,

    /// Number all output lines.
    #[arg(short = 'n', long)]
    pub number: bool,

    /// Suppress repeated empty output lines.
    #[arg(short = 's', long)]
    pub squeeze_blank: bool,

    /// Equivalent to -vT.
    #[arg(short = 't')]
    pub t: bool,

    /// Display TAB characters as ^I.
    #[arg(short = 'T', long)]
    pub show_tabs: bool,

    /// (ignored)
    #[arg(short = 'u', action = ArgAction::SetTrue)]
    pub unbuffered: bool,

    /// Use ^ and M- notation, except for LFD and TAB.
    #[arg(short = 'v', long)]
    pub show_nonprinting: bool,

    /// Behave exactly like cat, even on a terminal: nothing is neutralised.
    #[arg(long, conflicts_with_all = ["clean", "check"])]
    pub trust: bool,

    /// Neutralise even when piped: write the safe rendering wherever stdout goes.
    #[arg(long, conflicts_with = "check")]
    pub clean: bool,

    /// Print nothing to stdout; report tricks on stderr, exit 1 if any were found, 2 on errors.
    #[arg(long)]
    pub check: bool,

    /// Show binary and very large files on a terminal anyway (still neutralised).
    #[arg(long)]
    pub force: bool,

    /// Don't print the summary of what was neutralised or found.
    #[arg(short = 'q', long)]
    pub quiet: bool,

    /// Show what was neutralised without dim or reverse video (also when NO_COLOR is set).
    #[expect(
        clippy::doc_markdown,
        reason = "clap prints this as is, so no backticks"
    )]
    #[arg(long, env = "NO_COLOR", value_name = "ANY", num_args = 0..=1,
        require_equals = true, default_missing_value = "1")]
    pub no_color: Option<OsString>,

    /// Meow.
    #[arg(long, hide = true)]
    pub meow: bool,

    /// Open a full-screen cat to look after.
    #[arg(long, hide = true, conflicts_with = "files")]
    pub tamagotchi: bool,
}

impl Args {
    /// Whether `--no-color` was given or `NO_COLOR` is set to something non-empty.
    pub fn no_color(&self) -> bool {
        self.no_color.as_ref().is_some_and(|v| !v.is_empty())
    }

    /// The cat formatting options these flags select.
    pub fn format_options(&self) -> Options {
        let number_nonblank = self.number_nonblank;
        Options {
            number: self.number || number_nonblank,
            number_nonblank,
            squeeze_blank: self.squeeze_blank,
            show_ends: self.show_ends || self.show_all || self.e,
            show_tabs: self.show_tabs || self.show_all || self.t,
            show_nonprinting: self.show_nonprinting || self.show_all || self.e || self.t,
        }
    }
}

/// Quotes the arguments `error` repeats when they hold anything a terminal would act on, as file
/// names are: `pussy *` hands over whatever the files are called.
pub fn calm(mut error: clap::Error) -> clap::Error {
    let hostile: Vec<(ContextKind, ContextValue)> = error
        .context()
        .filter_map(|(kind, value)| {
            let quoted = match value {
                ContextValue::String(s) if s.contains(special) => {
                    ContextValue::String(quote(OsStr::new(s)))
                }
                _ => return None,
            };
            Some((kind, quoted))
        })
        .collect();
    if hostile.is_empty() {
        return error;
    }
    for (kind, value) in hostile {
        error.insert(kind, value);
    }
    // The tip repeats the argument inside text clap has already styled.
    error.remove(ContextKind::Suggested);
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        Args::try_parse_from(std::iter::once("pussy").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn combined_short_flags_expand_like_cat() {
        let o = parse(&["-A"]).format_options();
        assert!(o.show_nonprinting && o.show_ends && o.show_tabs);
        let o = parse(&["-e"]).format_options();
        assert!(o.show_nonprinting && o.show_ends && !o.show_tabs);
        let o = parse(&["-t"]).format_options();
        assert!(o.show_nonprinting && o.show_tabs && !o.show_ends);
        let o = parse(&["-vET"]).format_options();
        assert!(o.show_nonprinting && o.show_ends && o.show_tabs);
    }

    #[test]
    fn number_nonblank_overrides_number() {
        let o = parse(&["-n", "-b"]).format_options();
        assert!(o.number && o.number_nonblank);
    }

    #[test]
    fn repeated_flags_and_dash_are_accepted() {
        let a = parse(&["-n", "-n", "-", "file", "-"]);
        assert!(a.number);
        assert_eq!(a.files, ["-", "file", "-"]);
    }

    #[test]
    fn no_color_flag() {
        assert!(parse(&["--no-color", "file"]).no_color());
        assert_eq!(parse(&["--no-color", "file"]).files, ["file"]);
    }

    #[test]
    fn a_hostile_argument_is_shown_not_obeyed() {
        for hostile in [
            "--\x1b]0;pwned\x07",
            "--\u{202E}gpj",
            "--check=\x1b[2J",
            "--no-color\r",
        ] {
            let e = Args::try_parse_from(["pussy", hostile]).unwrap_err();
            let shown = calm(e).render().ansi().to_string();
            assert!(shown.contains("$'\\"), "{shown:?}");
            assert!(
                !shown.contains(['\r', '\x07', '\u{202E}'])
                    && !shown.contains("\x1b]")
                    && !shown.contains("\x1b[2J"),
                "{shown:?}"
            );
        }
        let e = Args::try_parse_from(["pussy", "-z"]).unwrap_err();
        let before = e.render().to_string();
        assert_eq!(calm(e).render().to_string(), before);
    }

    #[test]
    fn trust_and_clean_conflict() {
        assert!(Args::try_parse_from(["pussy", "--trust", "--clean"]).is_err());
        assert!(Args::try_parse_from(["pussy", "--check", "--clean"]).is_err());
    }

    #[test]
    fn the_tamagotchi_is_not_fed_files() {
        assert!(parse(&["--tamagotchi"]).tamagotchi);
        assert!(Args::try_parse_from(["pussy", "--tamagotchi", "file"]).is_err());
    }

    #[test]
    fn looking_after_the_cat_is_not_in_the_help() {
        use clap::CommandFactory as _;
        let help = Args::command().render_long_help().to_string();
        for flag in ["--meow", "--tamagotchi"] {
            assert!(!help.contains(flag), "{flag} in {help}");
        }
    }
}
