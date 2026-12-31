//! What an edit changed in each file, in a form the UI can show.

use serde::Serialize;
use serde_json::Value;

pub const PATCH_START: &str = "*** Begin Patch";
const PATCH_END: &str = "*** End Patch";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub action: Action,
    pub moved_to: Option<String>,
    pub hunks: Vec<Hunk>,
    #[serde(skip)]
    pub raw: Raw,
}

/// What is needed to repeat or undo an edit. Line breaks are `\n`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    /// The whole file before the edit.
    pub before: Option<String>,
    /// The whole file after the edit.
    pub after: Option<String>,
    /// Made one after another.
    pub replacements: Vec<Replacement>,
    /// Whether the hunks are the edit itself, rather than a description of it.
    pub is_patch: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replacement {
    pub old: String,
    pub new: String,
    /// Everywhere in the file.
    pub all: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Added,
    Updated,
    Deleted,
    /// The whole file was written; what was there before isn't known.
    Written,
}

/// Lines that belong together, each starting with ` `, `+` or `-`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Where to look, such as a function name, when line numbers aren't known.
    pub heading: Option<String>,
    /// Line numbers of the first line; `None` if not recorded.
    pub old_start: Option<u64>,
    pub new_start: Option<u64>,
    pub lines: Vec<String>,
}

impl FileDiff {
    pub fn new(path: &str, action: Action) -> Self {
        Self { path: path.into(), action, moved_to: None, hunks: Vec::new(), raw: Raw::default() }
    }

    /// Keeps `budget` characters and lines, whichever runs out first. Returns
    /// whether something was left out.
    pub fn clip(&mut self, chars: &mut usize, lines: &mut usize) -> bool {
        let mut cut = false;
        for hunk in &mut self.hunks {
            let fits = hunk
                .lines
                .iter()
                .take_while(|line| {
                    let fits = *lines > 0 && line.len() <= *chars;
                    if fits {
                        *lines -= 1;
                        *chars -= line.len();
                    } else {
                        // Later, shorter lines must not slip in after a gap.
                        *lines = 0;
                    }
                    fits
                })
                .count();
            cut |= fits < hunk.lines.len();
            hunk.lines.truncate(fits);
        }
        self.hunks.retain(|h| !h.lines.is_empty());
        cut
    }
}

/// A new file, or the full new contents of one.
pub fn whole_file(text: &str) -> Vec<Hunk> {
    if text.is_empty() {
        return Vec::new();
    }
    let lines = text.lines().map(|l| format!("+{l}")).collect();
    vec![Hunk { new_start: Some(1), lines, ..Hunk::default() }]
}

/// One text replaced by another, at an unknown place in a file.
pub fn replacement(old: &str, new: &str) -> Hunk {
    let old: Vec<_> = old.lines().collect();
    let new: Vec<_> = new.lines().collect();
    let shorter = old.len().min(new.len());
    let before = (0..shorter).take_while(|&i| old[i] == new[i]).count();
    let after = (1..=shorter - before)
        .take_while(|&i| old[old.len() - i] == new[new.len() - i])
        .count();
    let marked = |mark: char, lines: &[&str]| -> Vec<String> {
        lines.iter().map(|l| format!("{mark}{l}")).collect()
    };
    let lines = [
        marked(' ', &old[..before]),
        marked('-', &old[before..old.len() - after]),
        marked('+', &new[before..new.len() - after]),
        marked(' ', &old[old.len() - after..]),
    ];
    Hunk { lines: lines.concat(), ..Hunk::default() }
}

/// Hunks as Claude Code records them after an edit.
pub fn recorded_hunks(patch: &Value) -> Option<Vec<Hunk>> {
    let hunk = |h: &Value| Hunk {
        heading: None,
        old_start: h["oldStart"].as_u64(),
        new_start: h["newStart"].as_u64(),
        lines: h["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l.as_str().map(Into::into))
            .collect(),
    };
    Some(patch.as_array()?.iter().map(hunk).collect())
}

/// The patches in a command, script or plain text, in Codex's format.
pub fn patches_in(text: &str) -> Vec<String> {
    let mut patches = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(PATCH_START).map(|i| from + i) {
        // A script holds the patch in a string literal.
        let literal = start.checked_sub(1).and_then(|quote| text.get(quote..)).and_then(|rest| {
            serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok()
        });
        let end = text[start..].find(PATCH_END).map_or(text.len(), |i| start + i);
        patches.push(literal.unwrap_or_else(|| text[start..end].into()));
        from = end.max(start + PATCH_START.len());
    }
    patches
}

/// Reads a patch in Codex's format, with paths as written there.
pub fn parse_patch(patch: &str) -> Vec<FileDiff> {
    const FILES: [(&str, Action); 3] = [
        ("*** Add File: ", Action::Added),
        ("*** Update File: ", Action::Updated),
        ("*** Delete File: ", Action::Deleted),
    ];
    let mut files: Vec<FileDiff> = Vec::new();
    for line in patch.lines().take_while(|l| l.trim_end() != PATCH_END) {
        let header =
            FILES.iter().find_map(|(prefix, action)| Some((line.strip_prefix(prefix)?, *action)));
        if let Some((path, action)) = header {
            files.push(FileDiff::new(path.trim(), action));
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if let Some(path) = line.strip_prefix("*** Move to: ") {
            file.moved_to = Some(path.trim().into());
        } else if let Some(heading) = line.strip_prefix("@@") {
            let heading = heading.trim();
            let heading = (!heading.is_empty()).then(|| heading.into());
            file.hunks.push(Hunk { heading, ..Hunk::default() });
        } else if !line.starts_with("*** ") {
            if file.hunks.is_empty() {
                let new_start = (file.action == Action::Added).then_some(1);
                file.hunks.push(Hunk { new_start, ..Hunk::default() });
            }
            // An empty unchanged line may have lost its space.
            let line = if line.is_empty() { " " } else { line };
            file.hunks.last_mut().expect("just added").lines.push(line.into());
        }
    }
    for file in &mut files {
        file.raw.is_patch = file.action == Action::Updated;
        if file.action == Action::Added {
            let lines = file.hunks.iter().flat_map(|h| &h.lines).filter_map(|l| l.strip_prefix('+'));
            file.raw.after = Some(lines.map(|l| format!("{l}\n")).collect());
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_patches() {
        let patch = "*** Begin Patch\n*** Add File: a.c\n+*** Add File: no\n+\n\
            *** Update File: b.c\n*** Move to: c.c\n@@ fn main\n one\n-two\n+2\n\n@@\n+end\n\
            *** End of File\n*** Delete File: d.c\n*** End Patch\nignored";
        let files = parse_patch(patch);
        let summary: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.action)).collect();
        assert_eq!(
            summary,
            [("a.c", Action::Added), ("b.c", Action::Updated), ("d.c", Action::Deleted)]
        );
        assert_eq!(files[0].hunks[0].new_start, Some(1));
        assert_eq!(files[0].hunks[0].lines, ["+*** Add File: no", "+"]);
        assert_eq!(files[1].moved_to.as_deref(), Some("c.c"));
        assert_eq!(files[1].hunks[0].heading.as_deref(), Some("fn main"));
        assert_eq!(files[1].hunks[0].lines, [" one", "-two", "+2", " "]);
        assert_eq!(files[1].hunks[1].lines, ["+end"]);
    }

    #[test]
    fn finds_every_patch_in_a_script() {
        let patch = |file: &str| format!("{PATCH_START}\n*** Delete File: {file}\n{PATCH_END}\n");
        let script = format!("a({});\nb(`{}`);", Value::from(patch("a \"b\"")), patch("c"));
        let paths: Vec<_> =
            patches_in(&script).iter().flat_map(|p| parse_patch(p)).map(|f| f.path).collect();
        assert_eq!(paths, ["a \"b\"", "c"]);
        assert!(patches_in("no patch").is_empty());
    }

    #[test]
    fn shows_only_what_a_replacement_changed() {
        assert_eq!(replacement("a\nb\nc", "a\nx\ny\nc").lines, [" a", "-b", "+x", "+y", " c"]);
        assert_eq!(replacement("a", "a\na").lines, [" a", "+a"]);
        assert_eq!(replacement("", "new").lines, ["+new"]);
        assert_eq!(replacement("same", "same").lines, [" same"]);
    }

    #[test]
    fn clips_long_diffs() {
        let mut diff = FileDiff::new("a", Action::Added);
        diff.hunks = [whole_file("1\n2\n3"), whole_file("4")].concat_hunks();
        let (mut chars, mut lines) = (100, 2);
        assert!(diff.clip(&mut chars, &mut lines));
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.hunks[0].lines, ["+1", "+2"]);
        let mut short = FileDiff::new("a", Action::Added);
        short.hunks = whole_file("1");
        assert!(!short.clip(&mut 100, &mut 100));
    }

    trait Concat {
        fn concat_hunks(self) -> Vec<Hunk>;
    }

    impl<const N: usize> Concat for [Vec<Hunk>; N] {
        fn concat_hunks(self) -> Vec<Hunk> {
            self.into_iter().flatten().collect()
        }
    }
}
