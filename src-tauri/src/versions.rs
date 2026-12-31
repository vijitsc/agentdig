//! Earlier versions of a file, from what the sessions recorded.
//!
//! Some are exact: the file was written or saved as a whole. Others are worked
//! out by repeating or undoing edits. Those miss changes that weren't recorded.

use std::path::PathBuf;

use serde::Serialize;

use crate::{
    blame::align,
    diff::{Action, FileDiff, Hunk, Replacement},
    file_story::Edit,
};

/// A copy of a file that a tool kept.
#[derive(Clone, Debug)]
pub struct SavedCopy {
    /// Where the file was.
    pub path: String,
    pub time: i64,
    /// Where the copy is.
    pub file: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Moment {
    BeforeEdit,
    AfterEdit,
    /// When a tool kept a copy.
    Copied,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// Stays the same when more edits are recorded.
    pub id: String,
    pub time: i64,
    pub moment: Moment,
    /// Index of the edit before or after which this was the file.
    pub edit: Option<usize>,
    pub exact: bool,
    pub line_count: usize,
    #[serde(skip)]
    pub text: String,
    /// The copy to take it from, byte for byte.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

/// A saved copy with its contents.
pub struct Copy {
    pub saved: SavedCopy,
    pub text: String,
}

/// The versions that differ from `now`, latest first. `edits` also start with the
/// latest; `copies` are in any order.
pub fn versions(now: Option<&str>, edits: &[&Edit], mut copies: Vec<Copy>) -> Vec<Version> {
    copies.sort_by_key(|c| c.saved.time);
    let mut found = Vec::new();
    let version = |i: usize, moment: Moment, text: &str, exact: bool| {
        let edit = edits[i];
        let name = if moment == Moment::BeforeEdit { "before" } else { "after" };
        Version {
            id: format!("{name}:{}:{}:{}", edit.session, edit.call_id, edit.part),
            time: edit.time,
            moment,
            edit: Some(i),
            exact,
            line_count: text.lines().count(),
            text: text.into(),
            file: None,
        }
    };

    // Forwards, from the oldest edit.
    let mut after: Vec<Option<String>> = vec![None; edits.len()];
    let mut before = after.clone();
    let mut state: Option<String> = None;
    for (i, edit) in edits.iter().enumerate().rev() {
        let since = edits.get(i + 1).map_or(i64::MIN, |e| e.time);
        let copy = copies.iter().rfind(|c| (since..=edit.time).contains(&c.saved.time));
        if let Some(copy) = copy {
            state = Some(copy.text.clone());
        }
        let raw = &edit.diff.raw;
        if let Some(text) = &raw.before {
            found.push(version(i, Moment::BeforeEdit, text, true));
            state = Some(text.clone());
        }
        before[i] = state.clone();
        state = match (edit.diff.action, &raw.after) {
            (Action::Deleted, _) => None,
            (_, Some(text)) => Some(text.clone()),
            _ => state.and_then(|text| apply(&text, &edit.diff)),
        };
        if let Some(text) = &state {
            let exact = raw.after.is_some() || raw.before.is_some();
            found.push(version(i, Moment::AfterEdit, text, exact));
        }
        after[i] = state.clone();
    }

    // Backwards, from the file as it is now, for what is still missing.
    let mut state = now.map(String::from);
    for (i, edit) in edits.iter().enumerate() {
        let until = i.checked_sub(1).map_or(i64::MAX, |later| edits[later].time);
        let copy = copies.iter().find(|c| c.saved.time > edit.time && c.saved.time < until);
        if let Some(copy) = copy {
            state = Some(copy.text.clone());
        }
        let is_known = after[i].is_some();
        let text = after[i].take().or(state.take());
        let undone = match edit.diff.action {
            Action::Updated => text.as_deref().and_then(|text| undo(text, &edit.diff)),
            _ => None,
        };
        if !is_known && undone.is_some() {
            found.extend(text.map(|text| version(i, Moment::AfterEdit, &text, false)));
        }
        state = before[i].take().or(undone);
        // Otherwise it is the version after the edit before.
        if i + 1 == edits.len()
            && edit.diff.raw.before.is_none()
            && let Some(text) = &state
        {
            found.push(version(i, Moment::BeforeEdit, text, false));
        }
    }

    found.extend(copies.into_iter().map(|c| Version {
        id: format!("copy:{}", c.saved.file.file_name().unwrap_or_default().to_string_lossy()),
        time: c.saved.time,
        moment: Moment::Copied,
        edit: None,
        exact: true,
        line_count: c.text.lines().count(),
        text: c.text,
        file: Some(c.saved.file),
    }));
    // Within one edit, and between edits at the same time, the latest edit has
    // the lowest index.
    let rank = |v: &Version| match v.moment {
        Moment::Copied => (usize::MAX, 0),
        Moment::BeforeEdit => (usize::MAX - v.edit.unwrap_or(0), 0),
        Moment::AfterEdit => (usize::MAX - v.edit.unwrap_or(0), 1),
    };
    found.sort_by_key(|v| (v.time, rank(v)));

    let mut versions: Vec<Version> = Vec::new();
    for version in found {
        match versions.last_mut() {
            Some(last) if is_same(&last.text, &version.text) => {
                last.exact |= version.exact;
                last.file = last.file.take().or(version.file);
            }
            _ => versions.push(version),
        }
    }
    versions.retain(|v| !v.text.trim().is_empty() && !now.is_some_and(|n| is_same(n, &v.text)));
    versions.reverse();
    versions
}

fn is_same(a: &str, b: &str) -> bool {
    a.trim_end() == b.trim_end()
}

/// The text after an edit; `None` if the edit doesn't fit it.
fn apply(text: &str, diff: &FileDiff) -> Option<String> {
    if diff.raw.is_patch {
        return apply_patch(text, &diff.hunks);
    }
    let hint = diff.hunks.first().and_then(|h| h.old_start);
    replace_each(text, diff.raw.replacements.iter().cloned(), hint)
}

/// The text before an edit; `None` if that can't be told for sure.
fn undo(text: &str, diff: &FileDiff) -> Option<String> {
    if diff.raw.is_patch {
        return undo_patch(text, &diff.hunks);
    }
    if diff.raw.replacements.iter().any(|r| r.all) {
        // The new text may also have been there before.
        return None;
    }
    let reversed = diff.raw.replacements.iter().rev();
    let hint = diff.hunks.first().and_then(|h| h.new_start);
    let swap = |r: &Replacement| Replacement { old: r.new.clone(), new: r.old.clone(), all: false };
    replace_each(text, reversed.map(swap), hint)
}

/// `hint` is the line where the change starts, or up to a few lines before.
fn replace_each(
    text: &str,
    replacements: impl ExactSizeIterator<Item = Replacement>,
    hint: Option<u64>,
) -> Option<String> {
    /// Lines of context around a recorded change.
    const CONTEXT: usize = 3;
    if replacements.len() == 0 {
        return None;
    }
    let mut text = text.to_string();
    for Replacement { old, new, all } in replacements {
        if old.is_empty() {
            return None;
        }
        let places: Vec<usize> = text.match_indices(&old).map(|(at, _)| at).collect();
        if all && !places.is_empty() {
            text = text.replace(&old, &new);
            continue;
        }
        let at = match (places.as_slice(), hint) {
            ([one], _) => *one,
            ([], _) | (_, None) => return None,
            (several, Some(hint)) => {
                let line = |at: usize| text[..at].matches('\n').count() + 1;
                let near = |at: &&usize| {
                    // The replaced text may itself start with unchanged lines.
                    let (line, end) = (line(**at), line(**at + old.len()));
                    let start = hint as usize;
                    line <= start + CONTEXT && end >= start
                };
                let mut near = several.iter().filter(near);
                let first = *near.next()?;
                if near.next().is_some() {
                    return None;
                }
                first
            }
        };
        text.replace_range(at..at + old.len(), &new);
    }
    Some(text)
}

/// Lines before (`-`) or after (`+`) a change, with unchanged ones.
fn side(hunk: &Hunk, mark: char) -> Vec<&str> {
    hunk.lines.iter().filter(|l| l.starts_with([' ', mark])).map(|l| &l[1..]).collect()
}

fn places<'a>(
    lines: &'a [String],
    wanted: &'a [&str],
    same: impl Fn(&str, &str) -> bool + 'a,
) -> impl Iterator<Item = usize> + 'a {
    let last = (lines.len() + 1).saturating_sub(wanted.len());
    (0..last).filter(move |&at| wanted.iter().zip(&lines[at..]).all(|(a, b)| same(a, b)))
}

fn apply_patch(text: &str, hunks: &[Hunk]) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(Into::into).collect();
    let mut from = 0;
    for hunk in hunks {
        if let Some(heading) = &hunk.heading
            && let Some(at) = lines[from..].iter().position(|l| l.trim() == heading.trim())
        {
            from += at + 1;
        }
        let old = side(hunk, '-');
        let at = if old.is_empty() {
            // Added at the end, before the last line break.
            lines.len() - usize::from(lines.last().is_some_and(String::is_empty))
        } else {
            // As Codex does: exactly, or else without the indentation.
            let exact = places(&lines, &old, |a, b| a.trim_end() == b.trim_end()).find(|p| *p >= from);
            exact.or_else(|| places(&lines, &old, |a, b| a.trim() == b.trim()).find(|p| *p >= from))?
        };
        from = at + replace_lines(&mut lines, at, hunk, '-');
    }
    Some(lines.join("\n"))
}

fn undo_patch(text: &str, hunks: &[Hunk]) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(Into::into).collect();
    if hunks.is_empty() {
        return None;
    }
    for hunk in hunks.iter().rev() {
        let new = side(hunk, '+');
        if new.is_empty() {
            return None;
        }
        let found: Vec<_> =
            places(&lines, &new, |a, b| a.trim_end() == b.trim_end()).take(2).collect();
        let [at] = found[..] else { return None };
        replace_lines(&mut lines, at, hunk, '+');
    }
    Some(lines.join("\n"))
}

/// Swaps one side of a hunk, which is at line `at`, for the other. Unchanged
/// lines stay as they are in the file. Returns the number of new lines.
fn replace_lines(lines: &mut Vec<String>, at: usize, hunk: &Hunk, from: char) -> usize {
    let count = side(hunk, from).len();
    let mut current = lines.splice(at..at + count, []).collect::<Vec<_>>().into_iter();
    let mut changed = Vec::new();
    for line in &hunk.lines {
        match line.chars().next() {
            Some(' ') => changed.extend(current.next()),
            Some(mark) if mark == from => drop(current.next()),
            Some('+' | '-') => changed.push(line[1..].into()),
            _ => {}
        }
    }
    let count = changed.len();
    lines.splice(at..at, changed);
    count
}

/// What changed from one text to another.
pub fn compare(path: &str, old: &str, new: &str) -> FileDiff {
    const CONTEXT: usize = 3;
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let mut same = align(&old, &new, true);
    same.sort_unstable();
    same.push((old.len(), new.len()));

    // Every line with its number in both, before splitting into hunks.
    let mut all: Vec<(String, usize, usize)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (next_i, next_j) in same {
        while i < next_i {
            all.push((format!("-{}", old[i]), i, j));
            i += 1;
        }
        while j < next_j {
            all.push((format!("+{}", new[j]), i, j));
            j += 1;
        }
        if i < old.len() && j < new.len() {
            all.push((format!(" {}", old[i]), i, j));
            (i, j) = (i + 1, j + 1);
        }
    }

    let mut diff = FileDiff::new(path, Action::Updated);
    let mut shown_until = 0;
    let changed = all.iter().enumerate().filter(|(_, l)| !l.0.starts_with(' ')).map(|(at, _)| at);
    for at in changed {
        let start = at.saturating_sub(CONTEXT);
        let end = (at + CONTEXT + 1).min(all.len());
        if diff.hunks.is_empty() || start > shown_until {
            diff.hunks.push(Hunk {
                old_start: Some(all[start].1 as u64 + 1),
                new_start: Some(all[start].2 as u64 + 1),
                ..Hunk::default()
            });
            shown_until = start;
        }
        if end > shown_until {
            let lines = all[shown_until..end].iter().map(|l| l.0.clone());
            diff.hunks.last_mut().expect("just added").lines.extend(lines);
            shown_until = end;
        }
    }
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Raw, parse_patch};

    fn edit(time: i64, diff: FileDiff) -> Edit {
        Edit {
            source: "claude",
            session: "s".into(),
            time,
            agents: Vec::new(),
            item: 0,
            call_id: format!("c{time}"),
            part: 0,
            request: None,
            earlier_request: None,
            reason: None,
            diff,
        }
    }

    fn replaced(old: &str, new: &str) -> FileDiff {
        let replacements = vec![Replacement { old: old.into(), new: new.into(), all: false }];
        FileDiff {
            raw: Raw { replacements, ..Raw::default() },
            ..FileDiff::new("f", Action::Updated)
        }
    }

    fn written(action: Action, text: &str) -> FileDiff {
        FileDiff { raw: Raw { after: Some(text.into()), ..Raw::default() }, ..FileDiff::new("f", action) }
    }

    fn patched(hunks: &str) -> FileDiff {
        let patch = format!("*** Begin Patch\n*** Update File: f\n{hunks}\n*** End Patch");
        parse_patch(&patch).remove(0)
    }

    fn copy(time: i64, text: &str) -> Copy {
        let saved = SavedCopy { path: "f".into(), time, file: format!("copy{time}").into() };
        Copy { saved, text: text.into() }
    }

    /// `edits` start with the oldest here, and so does the result.
    fn found(now: Option<&str>, edits: &[Edit], copies: Vec<Copy>) -> Vec<String> {
        let edits: Vec<_> = edits.iter().rev().collect();
        let mut found = versions(now, &edits, copies);
        found.reverse();
        let mark = |v: &Version| match (v.moment, v.exact) {
            (Moment::BeforeEdit, true) => "before",
            (Moment::BeforeEdit, false) => "before~",
            (Moment::AfterEdit, true) => "after",
            (Moment::AfterEdit, false) => "after~",
            (Moment::Copied, _) => "copy",
        };
        found.iter().map(|v| format!("{} {} {}", v.time, mark(v), v.text.replace('\n', "|"))).collect()
    }

    #[test]
    fn repeats_edits_from_a_written_file() {
        let edits = [
            edit(1, written(Action::Added, "one\ntwo\n")),
            edit(2, replaced("two", "2")),
            edit(3, patched("@@\n one\n+and a half")),
        ];
        // Changed by hand since, so it can't be undone from there.
        assert_eq!(
            found(Some("other"), &edits, vec![]),
            ["1 after one|two|", "2 after~ one|2|", "3 after~ one|and a half|2|"]
        );
        // It was deleted.
        assert_eq!(found(None, &edits, vec![]).len(), 3);
    }

    #[test]
    fn undoes_edits_from_the_current_file() {
        let edits = [edit(1, replaced("two", "2")), edit(2, patched("@@\n one\n-x\n+y"))];
        assert_eq!(
            found(Some("one\ny\n2\n"), &edits, vec![]),
            ["1 before~ one|x|two|", "1 after~ one|x|2|"]
        );
    }

    #[test]
    fn prefers_what_was_recorded() {
        let mut known = replaced("two", "2");
        known.raw.before = Some("by hand\ntwo".into());
        let edits = [edit(1, written(Action::Added, "two")), edit(5, known)];
        assert_eq!(
            found(None, &edits, vec![copy(3, "copied"), copy(4, "by hand\ntwo")]),
            ["1 after two", "3 copy copied", "4 copy by hand|two", "5 after by hand|2"]
        );
    }

    #[test]
    fn a_deleted_file_has_no_later_version() {
        let edits = [
            edit(1, written(Action::Added, "a")),
            edit(2, FileDiff::new("f", Action::Deleted)),
            edit(3, replaced("a", "b")),
        ];
        assert_eq!(found(None, &edits, vec![]), ["1 after a"]);
    }

    #[test]
    fn does_not_guess_between_equal_places() {
        assert_eq!(apply("a\nb\na", &replaced("a", "c")), None);
        assert_eq!(undo("x\nx", &patched("@@\n-y\n+x")), None);
        let mut near = replaced("a", "c");
        near.hunks = vec![Hunk { old_start: Some(17), ..Hunk::default() }];
        let text = format!("a\n{}a\n", "-\n".repeat(18));
        assert_eq!(apply(&text, &near), Some(format!("a\n{}c\n", "-\n".repeat(18))));
        // A patch goes to the first place after its heading.
        let patch = patched("@@ fn two\n-a\n+c");
        assert_eq!(apply("fn one\na\nfn two\na", &patch).as_deref(), Some("fn one\na\nfn two\nc"));
    }

    #[test]
    fn keeps_the_files_own_indentation() {
        let patch = patched("@@\n  one\n-  two\n+\ttwo!");
        assert_eq!(apply("\tone\n\ttwo\n", &patch).as_deref(), Some("\tone\n\ttwo!\n"));
    }

    #[test]
    fn compares_texts() {
        let old = (1..=20).map(|i| format!("line {i}")).collect::<Vec<_>>();
        let mut new = old.clone();
        new[1] = "changed".into();
        new.remove(15);
        new.push("end".into());
        let diff = compare("f", &old.join("\n"), &new.join("\n"));
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[0].lines[..3], [" line 1", "-line 2", "+changed"]);
        assert_eq!((diff.hunks[1].old_start, diff.hunks[1].new_start), (Some(13), Some(13)));
        // Undoing the comparison gives the old text back.
        let patch = FileDiff { raw: Raw { is_patch: true, ..Raw::default() }, ..diff };
        assert_eq!(undo(&new.join("\n"), &patch), Some(old.join("\n")));
        assert!(compare("f", "same", "same").hunks.is_empty());
    }
}
