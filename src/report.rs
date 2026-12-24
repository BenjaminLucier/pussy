//! The one-line summary of what was neutralised, e.g.
//! `2 escape sequences (line 3 tried to erase line 2), 1 bidi control (line 14)`.

use crate::sanitize::{Finding, Group, Note, Weight};

/// How many notes each group shows before saying how many more there are.
const MAX_NOTES: usize = 3;
/// How many plain line numbers each group lists.
const MAX_LINES: usize = 3;

/// Adds `more` to `findings`, counting repeats of the same thing on the same line as one finding,
/// so a huge line of them doesn't fill the memory.
pub(crate) fn gather(findings: &mut Vec<Finding>, more: Vec<Finding>) {
    for finding in more {
        match findings.last_mut() {
            Some(last)
                if (last.group, last.line) == (finding.group, finding.line)
                    && last.notes == finding.notes =>
            {
                last.count += finding.count;
            }
            _ => findings.push(finding),
        }
    }
}

/// Describes `findings`, or `None` when there are none.
pub(crate) fn describe(findings: &[Finding]) -> Option<String> {
    let parts: Vec<String> = Group::ALL
        .iter()
        .filter_map(|&group| {
            let found: Vec<&Finding> = findings.iter().filter(|f| f.group == group).collect();
            let count: u64 = found.iter().map(|f| f.count).sum();
            if count == 0 {
                return None;
            }
            let label = group.label(count);
            let details = details(&found);
            Some(if details.is_empty() {
                format!("{count} {label}")
            } else {
                format!("{count} {label} ({details})")
            })
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn details(found: &[&Finding]) -> String {
    let all: Vec<(u64, &Note)> = found
        .iter()
        .flat_map(|f| f.notes.iter().map(move |n| (f.line, n)))
        .collect();
    // A cursor move is only worth saying when its line did nothing worse.
    let mut notes: Vec<&Note> = all
        .iter()
        .filter(|(line, note)| {
            note.weight > Weight::Move
                || !all
                    .iter()
                    .any(|(l, other)| l == line && other.weight > Weight::Move)
        })
        .map(|(_, note)| *note)
        .collect();
    notes.sort_by_key(|note| std::cmp::Reverse(note.weight));
    let mut texts: Vec<&str> = Vec::new();
    for note in notes {
        if !texts.contains(&note.text.as_str()) {
            texts.push(&note.text);
        }
    }

    let mut parts: Vec<String> = texts
        .iter()
        .take(MAX_NOTES)
        .map(|t| (*t).to_owned())
        .collect();
    if texts.len() > MAX_NOTES {
        parts.push(format!("{} more", texts.len() - MAX_NOTES));
    }

    // Plain line numbers, leaving out lines a note already names (an OSC 8 link's closing
    // sequence is on the line that opened it).
    let has_note = |line: u64| found.iter().any(|f| f.line == line && !f.notes.is_empty());
    let mut lines: Vec<u64> = found
        .iter()
        .filter(|f| f.notes.is_empty() && !has_note(f.line))
        .map(|f| f.line)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    if !lines.is_empty() {
        let also = if parts.is_empty() { "" } else { "also " };
        parts.push(format!("{also}{}", lines_phrase(&lines)));
    }
    parts.join(", ")
}

fn lines_phrase(lines: &[u64]) -> String {
    let join = |ls: &[u64]| ls.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
    match lines {
        [one] => format!("line {one}"),
        [init @ .., last] if lines.len() <= MAX_LINES + 1 => {
            format!("lines {} and {last}", join(init))
        }
        _ => {
            let more = lines.len() - MAX_LINES;
            format!("lines {} and {more} more", join(&lines[..MAX_LINES]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(group: Group, line: u64, notes: &[(Weight, &str)]) -> Finding {
        Finding {
            group,
            line,
            count: 1,
            notes: notes
                .iter()
                .map(|&(weight, t)| Note {
                    weight,
                    text: t.to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn nothing_found_is_none() {
        assert_eq!(describe(&[]), None);
    }

    #[test]
    fn erase_beats_the_move_on_its_line() {
        let found = [
            finding(
                Group::Escape,
                3,
                &[(Weight::Move, "line 3 moved the cursor up to line 2")],
            ),
            finding(
                Group::Escape,
                3,
                &[(Weight::Severe, "line 3 tried to erase line 2")],
            ),
            finding(Group::Bidi, 14, &[]),
        ];
        assert_eq!(
            describe(&found).unwrap(),
            "2 escape sequences (line 3 tried to erase line 2), 1 bidi control (line 14)"
        );
    }

    #[test]
    fn plain_lines_are_listed_and_capped() {
        let found: Vec<Finding> = [1, 2, 2, 5, 9, 12]
            .iter()
            .map(|&l| finding(Group::Invisible, l, &[]))
            .collect();
        assert_eq!(
            describe(&found).unwrap(),
            "6 invisible characters (lines 1, 2, 5 and 2 more)"
        );
        let found: Vec<Finding> = [4, 7]
            .iter()
            .map(|&l| finding(Group::Bidi, l, &[]))
            .collect();
        assert_eq!(describe(&found).unwrap(), "2 bidi controls (lines 4 and 7)");
    }

    #[test]
    fn a_line_with_a_note_is_not_listed_again() {
        let found = [
            finding(
                Group::Escape,
                1,
                &[(
                    Weight::Notable,
                    "line 1 has a hidden link to https://evil.example",
                )],
            ),
            finding(Group::Escape, 1, &[]),
        ];
        assert_eq!(
            describe(&found).unwrap(),
            "2 escape sequences (line 1 has a hidden link to https://evil.example)"
        );
    }

    #[test]
    fn notes_come_before_plain_lines() {
        let found = [
            finding(Group::Escape, 1, &[]),
            finding(
                Group::Escape,
                9,
                &[(
                    Weight::Severe,
                    "line 9 tried to write to the clipboard (OSC 52)",
                )],
            ),
        ];
        assert_eq!(
            describe(&found).unwrap(),
            "2 escape sequences (line 9 tried to write to the clipboard (OSC 52), also line 1)"
        );
    }
}
