//! Remembers what was worked out about each session, so only sessions that
//! continued are read again.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use rayon::prelude::*;

use crate::session::Session;

/// By source and session ID, with the session's last activity at the time.
type Entries<T> = HashMap<(&'static str, String), (i64, Arc<T>)>;

pub struct SessionCache<T> {
    entries: Mutex<Entries<T>>,
}

impl<T> Default for SessionCache<T> {
    fn default() -> Self {
        Self { entries: Mutex::default() }
    }
}

impl<T: Default + Send + Sync> SessionCache<T> {
    /// The entry of each session, in the same order. Sessions for which `read`
    /// fails get an empty one, and are tried again next time.
    pub fn update(
        &self,
        sessions: &[Session],
        read: impl Fn(&Session) -> Option<T> + Sync,
    ) -> Vec<Arc<T>> {
        // Held throughout, so requests made during the first read share its result.
        let mut known = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entries: Vec<_> = sessions
            .par_iter()
            .map(|s| match known.get(&(s.source, s.id.clone())) {
                Some((time, entry)) if *time == s.last_activity => Some(entry.clone()),
                _ => read(s).map(Arc::new),
            })
            .collect();
        *known = sessions
            .iter()
            .zip(&entries)
            .filter_map(|(s, entry)| {
                Some(((s.source, s.id.clone()), (s.last_activity, entry.clone()?)))
            })
            .collect();
        entries.into_iter().map(Option::unwrap_or_default).collect()
    }
}
