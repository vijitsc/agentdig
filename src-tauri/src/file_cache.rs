use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use rayon::prelude::*;

#[derive(Clone, PartialEq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}

/// Remembers what was parsed from each file, so a refresh only re-reads
/// files that changed.
pub struct FileCache<T> {
    entries: Mutex<HashMap<PathBuf, (Stamp, T)>>,
}

impl<T> Default for FileCache<T> {
    fn default() -> Self {
        Self { entries: Mutex::default() }
    }
}

impl<T: Clone + Send> FileCache<T> {
    /// Parses `files` in parallel. Unreadable files are reported in `warnings`.
    pub fn load(
        &self,
        files: Vec<PathBuf>,
        warnings: &mut Vec<String>,
        parse: impl Fn(&Path) -> io::Result<T> + Sync,
    ) -> Vec<T> {
        let results: Vec<_> = files
            .into_par_iter()
            .map(|file| {
                let result = self.load_one(&file, &parse);
                (file, result)
            })
            .collect();

        let mut fresh = HashMap::new();
        let mut values = Vec::new();
        for (file, result) in results {
            match result {
                Ok((stamp, value)) => {
                    values.push(value.clone());
                    fresh.insert(file, (stamp, value));
                }
                // Deleted between listing and reading.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => warnings.push(format!("Could not read {}: {e}", file.display())),
            }
        }
        *self.entries.lock().unwrap() = fresh;
        values
    }

    fn load_one(
        &self,
        file: &Path,
        parse: impl Fn(&Path) -> io::Result<T>,
    ) -> io::Result<(Stamp, T)> {
        let meta = fs::metadata(file)?;
        let stamp = Stamp { modified: meta.modified()?, len: meta.len() };
        if let Some((cached, value)) = self.entries.lock().unwrap().get(file)
            && *cached == stamp
        {
            return Ok((stamp, value.clone()));
        }
        Ok((stamp, parse(file)?))
    }
}
