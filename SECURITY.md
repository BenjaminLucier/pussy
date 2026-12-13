# Security policy

pussy is an unmaintained toy, not a security product. Only the latest release is looked at, if
anything is, and nothing here promises a fix.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub:
[Report a vulnerability](https://github.com/BenjaminLucier/pussy/security/advisories/new).
If you can't use GitHub, email benjaminlucier@gmail.com instead. Please don't open a public
issue or PR for a suspected vulnerability.

Reports are read when there is time, with no promised response or fix. If you hear nothing
within 30 days, feel free to disclose publicly.

## Scope

What would count as a vulnerability, if it is ever fixed:

- **A trick that gets through.** Anything in a file that acts on the terminal, or deceives
  the reader, when pussy prints it to a terminal without `--trust`: an escape sequence,
  control character or default-ignorable character that is obeyed or hidden instead of shown,
  or left out of the summary's count. This is the main thing pussy promises. A trick that is
  shown and counted but not explained is not a vulnerability.
- **Output that differs from cat when piped.** pussy promises to be byte-for-byte cat in a
  pipe; a difference can corrupt data in scripts that rely on that.
- **pussy's own messages.** File names and text quoted on standard error (link targets,
  hidden tag text) must not carry terminal-active bytes either.
- **`--check` saying a file is clean when it isn't.**

Out of scope:

- Vulnerabilities in dependencies that don't affect this code. Report them
  upstream; fixes are picked up through Dependabot.
- Bugs in terminal emulators themselves. pussy aims to keep hostile bytes away from them;
  report the emulator's bug to its maintainers.
- `--trust`, which passes everything through on purpose, as cat does.
- Look-alike letters (homoglyphs) and other visible characters, which pussy doesn't try to
  catch.
- Invisible characters that pass where they do a job: joiners between non-ASCII letters or
  emoji, one variation selector after a visible character, a leading byte order mark, and flag
  tag sequences.

## Safe harbour

Good-faith research that follows this policy and avoids accessing other people's data will not
be pursued by the maintainer.
