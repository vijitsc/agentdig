//! Compressed copies of session files, kept after a tool deletes the originals.
//! Nothing here ever deletes an archived conversation.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};

use crate::util::{data_dir, read_data};

const COMPRESSION_LEVEL: i32 = 9;

/// Where AgentDig keeps its own files.
pub fn home() -> PathBuf {
    data_dir("AGENTDIG_HOME", ".agentdig")
}

pub fn folder() -> PathBuf {
    home().join("archive")
}

/// The archive of one source. Files keep the relative path they had in the
/// tool's own folder, plus `.zst`.
pub struct Archive {
    pub root: PathBuf,
}

impl Archive {
    pub fn new(source: &str) -> Self {
        Self { root: folder().join(source) }
    }

    /// Copies `file` into the archive unless the copy is already up to date.
    pub fn store(&self, file: &Path, relative: &Path) -> io::Result<()> {
        // Taken before reading: if the file grows meanwhile, it is copied again next time.
        let modified = fs::metadata(file)?.modified()?;
        let copy = with_suffix(&self.root.join(relative), ".zst");
        let copied = match fs::metadata(&copy) {
            Ok(meta) => Some(meta.modified()?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if copied == Some(modified) {
            return Ok(());
        }

        let data = fs::read(file)?;
        let temporary = with_suffix(&copy, &format!(".{}.tmp", std::process::id()));
        fs::create_dir_all(copy.parent().unwrap_or(&self.root))?;
        let written = write_verified(&temporary, &data, modified).and_then(|()| {
            // Sessions only grow. If this one shrank, keep the longer copy as well.
            if let Some(copied) = copied
                && read_data(&copy).is_ok_and(|old| old.len() > data.len())
            {
                let age = copied.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
                let kept = with_suffix(&self.root.join(relative), &format!(".{age}.zst"));
                fs::rename(&copy, kept)?;
            }
            fs::rename(&temporary, &copy)
        });
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }
}

fn write_verified(file: &Path, data: &[u8], modified: std::time::SystemTime) -> io::Result<()> {
    let handle = fs::File::create(file)?;
    zstd::stream::copy_encode(data, &handle, COMPRESSION_LEVEL)?;
    handle.set_modified(modified)?;
    handle.sync_all()?;
    drop(handle);
    if zstd::decode_all(fs::File::open(file)?)? != data {
        return Err(io::Error::other("the archived copy did not match the original"));
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// All files below `dir`, without following links.
pub fn files_below(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files.extend(files_below(&entry.path())?);
        } else if kind.is_file() {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// The outcome of the latest update, by the app or the daily task.
#[derive(Clone, Serialize, Deserialize)]
pub struct LastRun {
    /// Unix milliseconds.
    pub time: i64,
    pub problems: Vec<String>,
}

impl LastRun {
    fn file() -> PathBuf {
        folder().join("last-run.json")
    }

    pub fn read() -> Option<Self> {
        serde_json::from_slice(&fs::read(Self::file()).ok()?).ok()
    }

    pub fn save(problems: &[String]) -> io::Result<()> {
        let since_epoch = UNIX_EPOCH.elapsed().unwrap_or_default();
        let run = Self { time: since_epoch.as_millis() as i64, problems: problems.to_vec() };
        fs::create_dir_all(folder())?;
        fs::write(Self::file(), serde_json::to_vec(&run)?)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveStatus {
    pub folder: PathBuf,
    /// Size on disk.
    pub bytes: u64,
    pub last_run: Option<LastRun>,
    /// Whether the daily task is set up.
    pub daily: bool,
    /// Whether the user has said if they want it.
    pub daily_decided: bool,
}

pub fn size() -> u64 {
    let files = files_below(&folder()).unwrap_or_default();
    files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A fresh folder, removed when dropped.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("agentdig-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(file: &Path, text: &str, seconds: u64) {
        fs::write(file, text).unwrap();
        let time = UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn follows_changes_and_keeps_longer_copies() {
        let dir = TempDir::new("store");
        let archive = Archive { root: dir.0.join("archive") };
        let file = dir.0.join("a.jsonl");
        let copy = archive.root.join("p/a.jsonl.zst");
        let store = || archive.store(&file, Path::new("p/a.jsonl")).unwrap();

        write(&file, "one", 1);
        store();
        assert_eq!(read_data(&copy).unwrap(), b"one");
        write(&file, "one two", 2);
        store();
        assert_eq!(read_data(&copy).unwrap(), b"one two");
        assert_eq!(files_below(&archive.root).unwrap().len(), 1);

        write(&file, "x", 3);
        store();
        assert_eq!(read_data(&copy).unwrap(), b"x");
        assert_eq!(read_data(&archive.root.join("p/a.jsonl.2000.zst")).unwrap(), b"one two");
        assert_eq!(files_below(&archive.root).unwrap().len(), 2);
    }
}
