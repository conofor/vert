//! The last translations, remembered in `history.jsonl` in the data directory.

use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// How many entries are kept.
const MAX_ENTRIES: usize = 100;

/// One translation that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// When it was made, `YYYY-MM-DD HH:MM`.
    pub time: String,
    pub from: String,
    pub to: String,
    pub input: String,
    pub output: String,
}

/// The history, newest first.
pub struct History {
    entries: Vec<Entry>,
    path: Option<PathBuf>,
}

impl History {
    /// Reads the history of the user's data directory.
    pub fn load() -> Self {
        let path = vert_core::packs::InstalledPacks::data_dir().join("history.jsonl");
        let mut entries = Vec::new();
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines() {
                if let Ok(entry) = serde_json::from_str::<Entry>(line) {
                    entries.push(entry);
                }
            }
        }
        entries.reverse();
        entries.truncate(MAX_ENTRIES);
        Self {
            entries,
            path: Some(path),
        }
    }

    /// A history that is not stored, for tests.
    pub fn memory() -> Self {
        Self {
            entries: Vec::new(),
            path: None,
        }
    }

    /// The entries, newest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds a translation and writes it out.
    pub fn push(&mut self, entry: Entry) {
        if self
            .entries
            .first()
            .is_some_and(|last| last.input == entry.input && last.to == entry.to)
        {
            return;
        }
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_ENTRIES);
        self.save();
    }

    /// Removes every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let Ok(mut file) = std::fs::File::create(path) else {
            return;
        };
        for entry in self.entries.iter().rev() {
            if let Ok(line) = serde_json::to_string(entry) {
                let _ = writeln!(file, "{line}");
            }
        }
    }
}

/// The current time as `YYYY-MM-DD HH:MM`.
pub fn now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let minutes = (seconds / 60) % (24 * 60);
    let date = vert_core::dict::today().unwrap_or_else(|| "?".into());
    format!("{date} {:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_entry_comes_first_and_repeats_are_dropped() {
        let mut history = History::memory();
        let entry = |input: &str| Entry {
            time: "2026-12-23 12:00".into(),
            from: "en".into(),
            to: "ru".into(),
            input: input.into(),
            output: "перевод".into(),
        };
        history.push(entry("cat"));
        history.push(entry("dog"));
        history.push(entry("dog"));
        assert_eq!(history.entries().len(), 2);
        assert_eq!(history.entries()[0].input, "dog");
        assert_eq!(history.entries()[1].input, "cat");
        history.clear();
        assert!(history.entries().is_empty());
    }

    #[test]
    fn the_time_is_a_date_and_a_clock() {
        let time = now();
        assert_eq!(time.len(), 16, "{time}");
        assert_eq!(time.as_bytes()[10], b' ');
    }
}
