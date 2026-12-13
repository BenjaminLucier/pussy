# Contributing

Thanks for looking! pussy is a fun project that isn't actively maintained, so issues and pull
requests may sit unanswered for a long time, or for good. Forking is the surest way to get a
change in. If you do send one, the notes below say how the project is built and checked.

## Before you start

- **Bugs and small fixes:** a PR is welcome, ideally with a failing test.
- **Features and larger changes:** please open an issue first so we can agree
  on the approach before you spend time on it.
- Keep PRs small and focused, and justify every new dependency.
- By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

## Building

pussy builds with stable Rust and supports Rust 1.88 and later (`rust-version` in
`Cargo.toml`). [just](https://just.systems) runs the checks, and the tests use
[cargo-nextest](https://nexte.st):

```sh
cargo build
cargo run -- README.md           # on a terminal: checked, with a summary
cargo run -- README.md | cat     # in a pipe: exactly what cat writes
just check                       # everything CI checks
```

The byte-for-byte tests compare pussy with the system's cat over a fixture corpus
(`tests/common/mod.rs`) and the attacks in `tests/attacks`. With GNU cat (`gcat` from Homebrew's
`coreutils`, `gnucat` on Ubuntu 26.04, or `cat` on other Linux) they cover every flag and several
files at once; with BSD cat, only the flags it shares.
`just test-gnu` runs them in a Linux container against GNU cat.

What gets shown is decided by two rules in `src/sanitize.rs` (bytes the terminal acts on, and
Unicode's default-ignorable characters), not by a list of tricks, so a new trick is usually
caught already. Explanations in the summary are kept to a few well-known tricks on purpose;
add one only for something that hides text or acts on your behalf, with a test in
`src/sanitize/tests.rs` that shows the input, what is shown instead, and the wording. Plain text, accents and
emoji must keep passing through untouched (`clean_text_passes_untouched`).

## Checks

CI runs the following, and all must pass:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo nextest run --workspace --all-features --locked --lib --bins --no-tests=pass
cargo test --doc --workspace --all-features --locked
cargo nextest run --workspace --all-features --locked --test '*' --no-tests=pass
cargo +1.88 check --locked
cargo deny --locked check bans licenses sources
cargo deny check advisories
zizmor .github/workflows
```

`just check` runs them all.

## Commit messages and PR titles

Commits follow [Conventional Commits](https://www.conventionalcommits.org/),
since the changelog is generated from them: `feat:` for new behaviour, `fix:`
for bugs, and `docs`, `refactor`, `test`, `perf`, `ci` or `chore` for the
rest. Mark breaking changes with `!`, as in `feat!: ...`.

PRs are squash-merged, so the **PR title** becomes the commit message, and CI
checks that it is a Conventional Commit.

## Releasing

Versions follow [Semantic Versioning](https://semver.org), and releases are automated with
[release-plz](https://release-plz.dev) from the commit messages on `main`.

1. Each push to `main` that includes a `feat`, `fix` or `perf` commit opens or updates a
   release PR. It bumps `version` in `Cargo.toml` and `Cargo.lock` and adds the new
   `CHANGELOG.md` section.
2. Merge the release PR.

The [release workflow](.github/workflows/release.yml) takes it from there. It publishes the
crate to crates.io, tags the commit (`vX.Y.Z`) and creates a draft GitHub Release, builds the
binaries into it, publishes the release, updates the
[Homebrew tap](https://github.com/BenjaminLucier/homebrew-tap), and installs the result through
Homebrew to check it. A pre-release version skips Homebrew. The very first version (0.0.1) was
published by hand, since crates.io trusted publishing can only be set up for a crate that
exists.

## Who decides

This project is maintained by one person, who reviews every change and makes
the final call on direction. That's a matter of scale, not a closed door: if
you contribute regularly and want a bigger role, such as reviewing, owning a
part of the code or helping steer it, say so in an issue. This section will
change as the project gains maintainers.

## License

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this project by you shall be licensed under the
project's license (`MIT OR Apache-2.0`), as defined in the Apache-2.0
license, without any additional terms or conditions.
There is no CLA and no sign-off requirement.
