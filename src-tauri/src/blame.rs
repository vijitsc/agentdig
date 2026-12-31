//! Works out which recorded edit each line of a file came from.
//!
//! Starts from the file as it is now and undoes the edits, latest first. The
//! lines an edit added are the ones it takes away again. Changes that weren't
//! recorded, such as those made by hand, only leave gaps this way: an edit that
//! can't be undone exactly still claims the lines that are clearly its own.

use std::collections::HashMap;

use crate::diff::{Action, FileDiff, Hunk};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Origin {
    /// Index of the edit, as given to `undo`.
    pub edit: usize,
    /// The surroundings have changed, or the same lines are also elsewhere.
    pub likely: bool,
}

struct Line {
    /// Without indentation, which edits may have recorded differently.
    text: String,
    /// The line of the current file that this is; `None` if it is gone.
    now: Option<usize>,
}

pub struct Blame {
    /// The file as it was before the edits undone so far.
    lines: Vec<Line>,
    origins: Vec<Option<Origin>>,
    /// Whether the file is known not to have existed before.
    created: bool,
    /// Whether `lines` may have the wrong number of lines by now.
    inexact: bool,
}

impl Blame {
    pub fn new<'a>(lines: impl Iterator<Item = &'a str>) -> Self {
        let lines: Vec<_> = lines
            .enumerate()
            .map(|(i, line)| Line { text: line.trim().into(), now: Some(i) })
            .collect();
        Self { origins: vec![None; lines.len()], lines, created: false, inexact: false }
    }

    /// The edit each line came from, if known.
    pub fn origins(self) -> Vec<Option<Origin>> {
        self.origins
    }

    /// Undoes an edit. Call this for the latest edit first.
    pub fn undo(&mut self, edit: usize, diff: &FileDiff) {
        if self.created {
            return;
        }
        match diff.action {
            Action::Updated => {
                // From the bottom up, so that line numbers stay right.
                for hunk in diff.hunks.iter().rev() {
                    self.undo_hunk(edit, hunk);
                }
            }
            Action::Added | Action::Written => {
                self.claim_file(edit, diff);
                self.created = diff.action == Action::Added;
                self.inexact = true;
            }
            Action::Deleted => self.created = true,
        }
    }

    /// Ends the search: what came before was another file.
    pub fn stop(&mut self) {
        self.created = true;
    }

    /// Gives an edit that wrote the whole file every line that is still there.
    /// Some may have been there before; then an earlier edit claims them.
    fn claim_file(&mut self, edit: usize, diff: &FileDiff) {
        let written: Vec<&str> =
            diff.hunks.iter().flat_map(|h| &h.lines).map(|l| content(l)).collect();
        let current: Vec<&str> = self.lines.iter().map(|l| l.text.as_str()).collect();
        for (_, line) in align(&written, &current, true) {
            if let Some(now) = self.lines[line].now {
                self.origins[now] = Some(Origin { edit, likely: false });
            }
        }
    }

    fn undo_hunk(&mut self, edit: usize, hunk: &Hunk) {
        let after: Vec<(&str, bool)> = hunk
            .lines
            .iter()
            .filter(|l| l.starts_with([' ', '+']))
            .map(|l| (content(l), l.starts_with('+')))
            .collect();
        match self.place(hunk, &after) {
            Some((start, likely)) => {
                let mut old = self.lines.splice(start..start + after.len(), []).collect::<Vec<_>>();
                let mut current = old.drain(..);
                let mut before = Vec::new();
                for line in &hunk.lines {
                    match line.as_bytes().first() {
                        Some(b' ') => before.extend(current.next()),
                        Some(b'-') => before.push(Line { text: content(line).into(), now: None }),
                        Some(b'+') => {
                            if let Some(now) = current.next().and_then(|l| l.now) {
                                self.origins[now] = Some(Origin { edit, likely });
                            }
                        }
                        _ => {}
                    }
                }
                self.lines.splice(start..start, before);
            }
            None => self.claim_lines(edit, &after),
        }
    }

    /// Where a hunk's lines are now, and whether that is a guess.
    fn place(&self, hunk: &Hunk, after: &[(&str, bool)]) -> Option<(usize, bool)> {
        let recorded = hunk.new_start.map(|n| (n as usize).saturating_sub(1));
        if after.is_empty() {
            // Only took lines away, so it claims nothing. Putting them back
            // lets earlier edits be undone.
            let start = if self.inexact { None } else { recorded };
            // `diff` gives the line before when nothing is left.
            return start.map(|s| (s.min(self.lines.len()), false));
        }
        let matches_at = |start: usize| {
            self.lines
                .get(start..start + after.len())
                .is_some_and(|lines| lines.iter().zip(after).all(|(l, (text, _))| l.text == *text))
        };
        let distinctive = after.iter().any(|(text, _)| is_distinctive(text));
        if let Some(start) = recorded
            && (distinctive || !self.inexact)
            && matches_at(start)
        {
            return Some((start, false));
        }
        if !distinctive {
            return None;
        }
        let places: Vec<_> = (0..self.lines.len()).filter(|&start| matches_at(start)).collect();
        let nearest = |to: usize| places.iter().copied().min_by_key(|p| p.abs_diff(to));
        let place = match recorded {
            Some(recorded) => nearest(recorded),
            None => {
                // Codex looks for the heading first.
                let heading = hunk.heading.as_deref().map(str::trim);
                let under = heading.and_then(|h| self.lines.iter().position(|l| l.text == h));
                places.iter().copied().find(|p| Some(*p) > under)
            }
        };
        Some((place?, places.len() > 1))
    }

    /// Claims the lines an edit added wherever they are clearly the same ones.
    fn claim_lines(&mut self, edit: usize, after: &[(&str, bool)]) {
        self.inexact = true;
        let texts: Vec<_> = after.iter().map(|(text, _)| *text).collect();
        let current: Vec<&str> = self.lines.iter().map(|l| l.text.as_str()).collect();
        let mut claimed: Vec<_> = align(&texts, &current, false)
            .into_iter()
            .filter(|(i, _)| after[*i].1)
            .map(|(_, line)| line)
            .collect();
        claimed.sort_unstable();
        for line in claimed.into_iter().rev() {
            if let Some(now) = self.lines.remove(line).now {
                self.origins[now] = Some(Origin { edit, likely: true });
            }
        }
    }
}

/// A diff line without its mark and indentation.
fn content(line: &str) -> &str {
    line.get(1..).unwrap_or_default().trim()
}

/// Whether the text is unlikely to be in a file by coincidence, unlike `}`.
fn is_distinctive(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 6
}

/// Pairs of equal lines, in order. Starts from lines that are unique in both and
/// grows from there. `whole` means that both are complete files, so their starts
/// and ends belong together too.
pub fn align(a: &[&str], b: &[&str], whole: bool) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    // Ranges still to compare. A loop, as files can be long.
    let mut open = vec![((0, a.len()), (0, b.len()), whole)];
    while let Some(((mut a0, mut a1), (mut b0, mut b1), bounded)) = open.pop() {
        if bounded {
            while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
                pairs.push((a0, b0));
                (a0, b0) = (a0 + 1, b0 + 1);
            }
            while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
                (a1, b1) = (a1 - 1, b1 - 1);
                pairs.push((a1, b1));
            }
        }
        let anchors = longest_ordered(unique_pairs(&a[a0..a1], &b[b0..b1], bounded));
        let anchors: Vec<_> = anchors.into_iter().map(|(i, j)| (a0 + i, b0 + j)).collect();
        let (Some(&first), Some(&last)) = (anchors.first(), anchors.last()) else { continue };
        pairs.extend(&anchors);
        for pair in anchors.windows(2) {
            open.push(((pair[0].0 + 1, pair[1].0), (pair[0].1 + 1, pair[1].1), true));
        }
        if bounded {
            open.push(((a0, first.0), (b0, first.1), true));
            open.push(((last.0 + 1, a1), (last.1 + 1, b1), true));
        } else {
            // Beyond the outer ones, only what directly continues them counts.
            let before = (1..=first.0.min(first.1)).map(|n| (first.0 - n, first.1 - n));
            pairs.extend(before.take_while(|(i, j)| a[*i] == b[*j]));
            let after = (1..(a1 - last.0).min(b1 - last.1)).map(|n| (last.0 + n, last.1 + n));
            pairs.extend(after.take_while(|(i, j)| a[*i] == b[*j]));
        }
    }
    pairs
}

/// Lines that occur once in each, by their place in `a`.
fn unique_pairs(a: &[&str], b: &[&str], any: bool) -> Vec<(usize, usize)> {
    let places = |lines: &[&str]| {
        let mut places = HashMap::new();
        for (i, line) in lines.iter().enumerate() {
            places.entry(line.to_string()).and_modify(|p| *p = None).or_insert(Some(i));
        }
        places
    };
    let in_b = places(b);
    let mut pairs: Vec<_> = places(a)
        .into_iter()
        .filter(|(line, _)| if any { !line.is_empty() } else { is_distinctive(line) })
        .filter_map(|(line, i)| Some((i?, (*in_b.get(&line)?)?)))
        .collect();
    pairs.sort_unstable();
    pairs
}

/// The most pairs whose second numbers also increase.
fn longest_ordered(pairs: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    // For each length, the last pair of the sequence that ends lowest.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous = vec![None; pairs.len()];
    for (i, pair) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&e| pairs[e].1 < pair.1);
        previous[i] = length.checked_sub(1).map(|l| ends[l]);
        ends.truncate(ends.len().max(length + 1));
        if length == ends.len() { ends.push(i) } else { ends[length] = i }
    }
    let mut next = ends.last().copied();
    let mut longest = Vec::new();
    while let Some(i) = next {
        longest.push(pairs[i]);
        next = previous[i];
    }
    longest.reverse();
    longest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{replacement, whole_file};

    fn updated(hunks: Vec<Hunk>) -> FileDiff {
        FileDiff { hunks, ..FileDiff::new("f", Action::Updated) }
    }

    fn at(start: u64, lines: &[&str]) -> Hunk {
        let lines = lines.iter().map(|l| l.to_string()).collect();
        Hunk { new_start: Some(start), lines, ..Hunk::default() }
    }

    fn file(action: Action, text: &str) -> FileDiff {
        FileDiff { hunks: whole_file(text), ..FileDiff::new("f", action) }
    }

    /// Edits are numbered from the oldest. `?` marks a guess, `.` an unknown line.
    fn blame(now: &str, edits: &[FileDiff]) -> String {
        let mut blame = Blame::new(now.lines());
        for (i, edit) in edits.iter().enumerate().rev() {
            blame.undo(i, edit);
        }
        let mark = |o: Option<Origin>| match o {
            Some(o) => format!("{}{}", o.edit, if o.likely { "?" } else { "" }),
            None => ".".into(),
        };
        blame.origins().into_iter().map(mark).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn follows_lines_through_later_edits() {
        let edits = [
            file(Action::Added, "fn one\n}\nfn two\n}"),
            updated(vec![at(2, &[" fn one", "+  body of one", " }"])]),
            // Shifts everything, and changes what the edit before added.
            updated(vec![
                at(1, &["+// a comment", " fn one"]),
                at(3, &["-  body of one", "+  better body", " }"]),
            ]),
        ];
        assert_eq!(blame("// a comment\nfn one\n  better body\n}\nfn two\n}", &edits), "2 0 2 0 0 0");
    }

    #[test]
    fn leaves_other_changes_unknown() {
        let edits = [updated(vec![at(1, &["+let total = 1;", "+let average = 2;", "+}"])])];
        // Changed by hand in between.
        assert_eq!(
            blame("by hand\nlet total = 1;\nalso by hand\nlet average = 2;\n}\n}", &edits),
            ". 0? . 0? 0? ."
        );
        // Moved as a whole.
        assert_eq!(blame("by hand\nlet total = 1;\nlet average = 2;\n}", &edits), ". 0 0 0");
        // Nothing but a bracket is no evidence.
        assert_eq!(blame("a\n}", &[updated(vec![replacement("", "}")])]), ". .");
    }

    #[test]
    fn a_rewrite_keeps_what_was_there_before() {
        let edits = [
            updated(vec![replacement("nothing", "let first = 1;")]),
            file(Action::Written, "let first = 1;\nlet second = 2;"),
        ];
        assert_eq!(blame("let first = 1;\nlet second = 2;", &edits), "0 1");
    }

    #[test]
    fn a_new_file_ends_the_search() {
        let edits = [
            updated(vec![replacement("nothing", "let first = 1;")]),
            FileDiff::new("f", Action::Deleted),
            file(Action::Added, "let first = 1;"),
        ];
        assert_eq!(blame("let first = 1;", &edits), "2");
        assert_eq!(blame("let first = 1;", &edits[..2]), ".");
    }

    #[test]
    fn repeated_lines_are_a_guess_without_line_numbers() {
        let hunk = || replacement("x", "call_again();");
        let now = "call_again();\nfn second() {\ncall_again();";
        assert_eq!(blame(now, &[updated(vec![hunk()])]), "0? . .");
        let headed = Hunk { heading: Some("fn second() {".into()), ..hunk() };
        assert_eq!(blame(now, &[updated(vec![headed])]), ". . 0?");
    }

    #[test]
    fn undoing_a_removal_restores_the_lines() {
        let edits = [
            updated(vec![at(1, &["+let kept = 1;", "+let dropped = 2;", "+let last = 3;"])]),
            updated(vec![Hunk { new_start: Some(2), ..at(2, &["-let dropped = 2;"]) }]),
        ];
        assert_eq!(blame("let kept = 1;\nlet last = 3;", &edits), "0 0");
    }

    #[test]
    fn aligns_long_files() {
        let old: Vec<String> = (0..3000).map(|i| format!("line {i}")).collect();
        let new: Vec<_> = old.iter().filter(|l| !l.ends_with('7')).map(String::as_str).collect();
        let old: Vec<_> = old.iter().map(String::as_str).collect();
        let pairs = align(&old, &new, true);
        assert_eq!(pairs.len(), new.len());
        assert!(pairs.iter().all(|(i, j)| old[*i] == new[*j]));
    }
}
