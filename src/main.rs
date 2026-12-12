//! The `pussy` command: reads its arguments and where its output goes, then runs
//! [`pussy::run`].

use std::io::{self, IsTerminal as _};
use std::process::ExitCode;

use clap::Parser as _;
use pussy::{Args, Env, FileId};

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(e) => {
            let _ = e.print();
            // cat exits 1 on a bad option; --help and --version succeed.
            return ExitCode::from(u8::from(e.use_stderr()));
        }
    };
    let terminal = io::stdout().is_terminal();
    let env = Env {
        terminal,
        color: !args.no_color(),
        output: if terminal { None } else { FileId::of_stdout() },
    };
    ExitCode::from(pussy::run(
        &args,
        &env,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    ))
}
