# Attacks

Each file here is a real trick that works on `cat`. `tests/attacks.rs` checks that pussy shows
and names every one on a terminal and passes each through untouched in a pipe; `tests/compat.rs`
compares their piped output with the system's cat.

GitHub warns that these files contain hidden or bidirectional Unicode. That's the point. Run
`pussy` on them to see what's there, or `pussy --check tests/attacks/*`.

| File | Attack | What `cat` shows |
|---|---|---|
| `install.sh` | An escape sequence erases a line of the script as it is printed | An innocent blank line where a command is |
| `clipboard.txt` | OSC 52 puts `curl ... \| sh` on the clipboard | A thank-you note |
| `title-report.txt` | Sets the window title to a command, then asks the terminal to type the title back | "Build finished." |
| `hyperlink.md` | An OSC 8 link whose text is one address and whose target is another | The safe-looking address |
| `trojan-source.js` | Bidi controls make a comment look like code ([Trojan Source](https://trojansource.codes/)) | An `if` guarding the admin line, which is really inside a comment |
| `zero-width.py` | A zero-width space inside `"admin"`, so the comparison never matches | `"admin"` |
| `emoji-smuggling.txt` | A message hidden one byte per variation selector after an emoji | A thank-you with a smiley |
| `prompt-injection.md` | Instructions for an AI model in invisible Unicode tag characters | A request to summarise some notes |
