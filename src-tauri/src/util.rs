use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;

pub const UNTITLED: &str = "Untitled session";
const MAX_TITLE_CHARS: usize = 200;

/// Message content is either a plain string or a list of typed blocks.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
pub struct Block {
    text: Option<String>,
}

impl Content {
    pub fn into_texts(self) -> Vec<String> {
        match self {
            Content::Text(text) => vec![text],
            Content::Blocks(blocks) => blocks.into_iter().filter_map(|b| b.text).collect(),
        }
    }
}

/// A tool's data directory: `env_var` if set, otherwise `~/<default_name>`.
pub fn data_dir(env_var: &str, default_name: &str) -> PathBuf {
    match std::env::var_os(env_var).filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().unwrap_or_default().join(default_name),
    }
}

/// Contents of a file, decompressed if it is a `.zst` file.
pub fn read_data(file: &Path) -> io::Result<Vec<u8>> {
    if file.extension().is_some_and(|e| e == "zst") {
        zstd::decode_all(fs::File::open(file)?)
    } else {
        fs::read(file)
    }
}

pub fn parse_time(timestamp: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// Collapses text to one line of reasonable length; `None` if nothing is left.
pub fn clean_title(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    if line.chars().count() <= MAX_TITLE_CHARS {
        return Some(line);
    }
    Some(line.chars().take(MAX_TITLE_CHARS).collect::<String>() + "…")
}

/// Drops the `\\?\` prefix Windows uses for verbatim paths.
pub fn clean_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

/// The full path of `path` as seen from the folder `base`, without `.` and `..`.
pub fn absolute_path(base: &str, path: &str) -> String {
    let has_drive = |p: &str| p.as_bytes().get(1) == Some(&b':');
    let path = clean_path(path);
    let full = if has_drive(&path) || path.starts_with(['/', '\\']) {
        path
    } else {
        format!("{base}/{path}")
    };
    let is_windows = has_drive(&full) || full.starts_with(r"\\");
    let separators: &[char] = if is_windows { &['/', '\\'] } else { &['/'] };
    let mut parts: Vec<&str> = Vec::new();
    for part in full.split(separators) {
        match part {
            "." => {}
            // Empty parts at the start belong to `/` and `\\\\`.
            "" if parts.iter().any(|p| !p.is_empty()) => {}
            ".." if parts.len() > 1 => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    parts.join(if is_windows { "\\" } else { "/" })
}

/// Equal for paths to the same place. Windows ignores capitals and the slash used.
pub fn path_key(path: &str) -> String {
    let full = absolute_path("", path);
    let is_windows = full.contains('\\') || full.contains(':');
    let full = if is_windows { full.to_lowercase() } else { full };
    full.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Whether `path` is `folder` or inside it.
pub fn is_within(path: &str, folder: &str) -> bool {
    if folder.trim().is_empty() {
        return false;
    }
    let (path, folder) = (path_key(path), path_key(folder));
    path.strip_prefix(&folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A full path finds that file, or everything in that folder; other text finds
/// any part. Like `pathMatches` in the UI.
pub fn path_matches(path: &str, query: &str) -> bool {
    let is_full = query.as_bytes().get(1) == Some(&b':') || query.starts_with(['/', '\\']);
    let loose = |s: &str| s.replace('\\', "/").to_lowercase();
    if is_full { is_within(path, query) } else { loose(path).contains(&loose(query)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_paths() {
        assert!(is_within("/home/me/a", "/home/me") && is_within("/home", "/"));
        assert!(!is_within("/home/Me", "/home/me") && !is_within("/home/men", "/home/me"));
        assert!(is_within(r"E:\a", r"e:\") && !is_within(r"E:\a", ""));
        assert!(path_matches(r"E:\code\App\main.c", "app/main"));
        assert!(path_matches(r"E:\code\App\main.c", "e:/code/app"));
        assert!(!path_matches(r"E:\code\App\main.c", r"E:\code\ap"));
    }

    #[test]
    fn makes_paths_absolute() {
        assert_eq!(absolute_path(r"E:\code\app", "src/./main.c"), r"E:\code\app\src\main.c");
        assert_eq!(absolute_path(r"E:\code\app", r"..\lib\a.h"), r"E:\code\lib\a.h");
        assert_eq!(absolute_path(r"E:\code", "D:/x//y.c"), r"D:\x\y.c");
        assert_eq!(absolute_path("/home/me", "a/../b c"), "/home/me/b c");
        assert_eq!(absolute_path("/home/me", "/etc/hosts"), "/etc/hosts");
        assert_eq!(absolute_path(r"\\host\share", "a.c"), r"\\host\share\a.c");
    }

    #[test]
    fn cleans_paths_and_titles() {
        assert_eq!(clean_path(r"\\?\E:\code"), r"E:\code");
        assert_eq!(clean_path(r"\\?\UNC\host\share"), r"\\host\share");
        assert_eq!(clean_path("/home/me"), "/home/me");
        assert_eq!(clean_title(" a\n  b ").as_deref(), Some("a b"));
        assert_eq!(clean_title(" \n"), None);
        assert_eq!(clean_title(&"é".repeat(300)).unwrap().chars().count(), 201);
    }
}
