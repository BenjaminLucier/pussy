# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]
## [0.0.4](https://github.com/BenjaminLucier/pussy/compare/v0.0.3...v0.0.4) - 2026-12-24

### Fixed

- Start error messages on their own line ([#20](https://github.com/BenjaminLucier/pussy/pull/20))

## [0.0.3](https://github.com/BenjaminLucier/pussy/compare/v0.0.2...v0.0.3) - 2026-12-24

### Fixed

- Sum up a file full of escape sequences without hanging ([#8](https://github.com/BenjaminLucier/pussy/pull/8))
- Keep a huge line of tricks from filling the memory ([#9](https://github.com/BenjaminLucier/pussy/pull/9))
- Don't take 256-colour grey for hidden text ([#10](https://github.com/BenjaminLucier/pussy/pull/10))
- Say "above the file" instead of "line 0" for a reverse index ([#11](https://github.com/BenjaminLucier/pussy/pull/11))
- Show a hostile file name used as an option instead of obeying it ([#12](https://github.com/BenjaminLucier/pussy/pull/12))
- Let a cat with a damaged memory keep what it still knows ([#13](https://github.com/BenjaminLucier/pussy/pull/13))
- Quote file names in messages the way GNU cat does ([#14](https://github.com/BenjaminLucier/pussy/pull/14))
- Start the summary on its own line ([#18](https://github.com/BenjaminLucier/pussy/pull/18))

### Documentation

- Match the README to the release and to what the binary prints ([#15](https://github.com/BenjaminLucier/pussy/pull/15))
- Drop a stale doc line and wrap a comment ([#16](https://github.com/BenjaminLucier/pussy/pull/16))
- List Homebrew and cargo-binstall in the README ([#19](https://github.com/BenjaminLucier/pussy/pull/19))

## [0.0.2](https://github.com/BenjaminLucier/pussy/compare/v0.0.1...v0.0.2) - 2026-12-13

### Added

- Look after an animated cat with --tamagotchi ([#4](https://github.com/BenjaminLucier/pussy/pull/4))


## [0.0.1] - 2026-12-13

### Added

- A cat that is byte-for-byte GNU cat in a pipe, with every GNU flag.
- On a terminal, every escape sequence, control character and default-ignorable Unicode
  character is shown instead of passed through, with a summary of what the cat hissed at.
- `--trust`, `--clean`, `--check`, `--force`, `--quiet` and `--no-color`.
