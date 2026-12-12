# Security policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub:
[Report a vulnerability](https://github.com/BenjaminLucier/pussy/security/advisories/new).
If you can't use GitHub, email benjaminlucier@gmail.com instead. Please don't open a public
issue or PR for a suspected vulnerability.

You can expect an acknowledgement within 3 working days. Fixes are coordinated
with you, and details are disclosed publicly once a fixed release is available,
or after 90 days at the latest.

## Scope

In scope: the code in this repository, in particular

- **A trick that gets through.** Anything in a file that acts on the terminal, or deceives
  the reader, when pussy prints it to a terminal without `--trust`: an escape sequence,
  control character or invisible character that is obeyed or hidden instead of shown, or a
  summary that misses or misdescribes it. This is the main thing pussy promises.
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

## Safe harbour

Good-faith research that follows this policy, avoids accessing other people's
data, and gives us reasonable time to fix issues will not be pursued by the
maintainers.
