//! The opened dictionary: memory-mapped files, lookups and suggestions.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use fst::automaton::Str;
use fst::{Automaton, IntoStreamer, Map, Streamer};
use memmap2::Mmap;

use super::format::{Entry, FORMAT, Meta, files, keys, normalize};

/// Something is wrong with the dictionary files or with the files being written.
#[derive(Debug, thiserror::Error)]
pub enum DictError {
    /// A dictionary file could not be read or written.
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The files do not form a readable dictionary.
    #[error("{path} is not a readable dictionary: {message}")]
    Corrupt { path: PathBuf, message: String },
    /// The dictionary was written by a newer format version.
    #[error("unsupported dictionary format {found}; this program reads format {FORMAT}")]
    UnsupportedFormat { found: u32 },
    /// The writer was given data it cannot store.
    #[error("{0}")]
    Invalid(String),
}

impl DictError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }

    fn corrupt(path: &Path, message: impl Into<String>) -> Self {
        Self::Corrupt {
            path: path.to_path_buf(),
            message: message.into(),
        }
    }
}

/// A dictionary component opened from a directory.
///
/// Every file is memory-mapped; opening costs a handful of system calls and the
/// resident memory is only what is actually read.
pub struct Index {
    keys: Map<Mmap>,
    entries: Mmap,
    offsets: Mmap,
    lists: Mmap,
    list_offsets: Mmap,
    meta: Meta,
    dir: PathBuf,
}

/// What a lookup key leads to, as entry numbers.
fn key_ids(index: &Index, key: &[u8]) -> Result<Vec<u32>, DictError> {
    let Some(list) = index.keys.get(key) else {
        return Ok(Vec::new());
    };
    let list = list as usize;
    let corrupt = || DictError::corrupt(&index.dir, "list offset out of range");
    let start = u32_at(&index.list_offsets, list).ok_or_else(corrupt)? as usize;
    let end = u32_at(&index.list_offsets, list + 1).ok_or_else(corrupt)? as usize;
    let bytes = index
        .lists
        .get(start..end)
        .ok_or_else(|| DictError::corrupt(&index.dir, "list out of range"))?;
    let (chunks, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(DictError::corrupt(
            &index.dir,
            "a list has a length that is not a multiple of four",
        ));
    }
    Ok(chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect())
}

fn u32_at(map: &[u8], index: usize) -> Option<u32> {
    let start = index.checked_mul(4)?;
    let bytes: [u8; 4] = map.get(start..start + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn map_file(dir: &Path, name: &str) -> Result<Mmap, DictError> {
    let path = dir.join(name);
    let file = File::open(&path).map_err(|error| DictError::io(&path, error))?;
    let len = file
        .metadata()
        .map_err(|error| DictError::io(&path, error))?
        .len();
    if len == 0 {
        return Err(DictError::corrupt(dir, format!("{name} is empty")));
    }
    // SAFETY: the files of an installed pack are written once and never
    // modified in place; a pack is replaced by renaming a new directory over it.
    unsafe { Mmap::map(&file) }.map_err(|error| DictError::io(&path, error))
}

impl Index {
    /// Opens the dictionary component in `dir`.
    pub fn open(dir: &Path) -> Result<Self, DictError> {
        let meta_path = dir.join(files::META);
        let meta_bytes = fs::read(&meta_path).map_err(|error| DictError::io(&meta_path, error))?;
        let meta: Meta = serde_json::from_slice(&meta_bytes)
            .map_err(|error| DictError::corrupt(dir, format!("{}: {error}", files::META)))?;
        if meta.format != FORMAT {
            return Err(DictError::UnsupportedFormat { found: meta.format });
        }
        if meta.languages.len() != 2 {
            return Err(DictError::corrupt(
                dir,
                format!("{} does not name two languages", files::META),
            ));
        }

        let keys = map_file(dir, files::KEYS)?;
        let keys = fst::raw::Fst::new(keys)
            .map(Map::from)
            .map_err(|error| DictError::corrupt(dir, format!("{}: {error}", files::KEYS)))?;
        let entries = map_file(dir, files::ENTRIES)?;
        let offsets = map_file(dir, files::OFFSETS)?;
        let lists = map_file(dir, files::LISTS)?;
        let list_offsets = map_file(dir, files::LIST_OFFSETS)?;

        if offsets.len() % 4 != 0 || offsets.len() < 8 {
            return Err(DictError::corrupt(
                dir,
                format!("{} has a bad size", files::OFFSETS),
            ));
        }
        let count = (offsets.len() / 4 - 1) as u64;
        if count != meta.entries {
            return Err(DictError::corrupt(
                dir,
                format!(
                    "{} lists {count} entries, the meta says {}",
                    files::OFFSETS,
                    meta.entries
                ),
            ));
        }
        if list_offsets.len() % 4 != 0 || list_offsets.len() < 4 {
            return Err(DictError::corrupt(
                dir,
                format!("{} has a bad size", files::LIST_OFFSETS),
            ));
        }
        if lists.len() % 4 != 0 {
            return Err(DictError::corrupt(
                dir,
                format!("{} has a bad size", files::LISTS),
            ));
        }

        Ok(Self {
            keys,
            entries,
            offsets,
            lists,
            list_offsets,
            meta,
            dir: dir.to_path_buf(),
        })
    }

    /// The `meta.json` of the dictionary.
    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    /// The directory the dictionary was opened from.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.meta.entries as usize
    }

    /// Whether the dictionary has no entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The entry with this number.
    pub fn entry(&self, id: u32) -> Result<Entry, DictError> {
        let start = u32_at(&self.offsets, id as usize)
            .ok_or_else(|| DictError::corrupt(&self.dir, "entry offset out of range"))?
            as usize;
        let end = u32_at(&self.offsets, id as usize + 1)
            .ok_or_else(|| DictError::corrupt(&self.dir, "entry offset out of range"))?
            as usize;
        let bytes = self
            .entries
            .get(start..end)
            .ok_or_else(|| DictError::corrupt(&self.dir, "entry out of range"))?;
        Entry::decode(bytes).map_err(|message| DictError::corrupt(&self.dir, message))
    }

    /// Entry numbers under the key of `word` in `namespace`.
    pub fn ids(&self, namespace: u8, word: &str) -> Result<Vec<u32>, DictError> {
        key_ids(self, &keys::key(namespace, word))
    }

    /// The entries under the key of `word` in `namespace`, in order.
    pub fn lookup(&self, namespace: u8, word: &str) -> Result<Vec<Entry>, DictError> {
        self.ids(namespace, word)?
            .into_iter()
            .map(|id| self.entry(id))
            .collect()
    }

    /// Whether `word` can be found in `namespace` without decoding an entry.
    pub fn contains(&self, namespace: u8, word: &str) -> bool {
        self.keys.contains_key(keys::key(namespace, word))
    }

    /// Words of `namespace` that start with `prefix`, in dictionary order.
    pub fn complete(&self, namespace: u8, prefix: &str, limit: usize) -> Vec<String> {
        // The prefix of a key is ASCII, so it is valid UTF-8 as it stands.
        let mut key = String::with_capacity(1 + prefix.len());
        key.push(char::from(namespace));
        key.push_str(&normalize(prefix));
        let mut stream = self.keys.search(Str::new(&key).starts_with()).into_stream();
        let mut words = Vec::new();
        while let Some((found, _)) = stream.next() {
            if words.len() >= limit {
                break;
            }
            if let Ok(text) = std::str::from_utf8(&found[1..]) {
                words.push(text.to_owned());
            }
        }
        words
    }

    /// Head words and translations one edit away from `word`.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        suggest(self, word)
    }
}

/// Suggestions offered for a misspelt word.
const MAX_SUGGESTIONS: usize = 8;
const CYRILLIC: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
const LATIN: &str = "abcdefghijklmnopqrstuvwxyz-'";

/// Head words one edit away from `word`: a letter missing, extra, wrong or
/// swapped.
///
/// The Levenshtein automaton of the `fst` crate cannot be used: it finds
/// nothing when the edit touches a non-ASCII letter. Instead every way of
/// editing the word once is tried with exact lookups: a swapped or extra
/// letter gives words to look up directly; for a wrong or missing letter
/// every letter of the alphabet is tried at every position.
fn suggest(index: &Index, word: &str) -> Vec<String> {
    let chars: Vec<char> = normalize(word).chars().collect();
    let text = |chars: &[char]| chars.iter().collect::<String>();
    let alphabet: Vec<char> = if chars.iter().any(|ch| CYRILLIC.contains(*ch)) {
        CYRILLIC.chars().collect()
    } else {
        LATIN.chars().collect()
    };
    let mut found = Vec::new();

    for i in 0..chars.len() {
        // An extra letter: drop it.
        let mut deleted = chars.clone();
        deleted.remove(i);
        push_word(&mut found, exact(index, &text(&deleted)));
        // Two swapped letters.
        if i + 1 < chars.len() {
            let mut swapped = chars.clone();
            swapped.swap(i, i + 1);
            push_word(&mut found, exact(index, &text(&swapped)));
        }
    }
    // A wrong or a missing letter.
    'splits: for i in 0..=chars.len() {
        let prefix = text(&chars[..i]);
        let substitution = text(chars.get(i + 1..).unwrap_or(&[]));
        let insertion = text(&chars[i..]);
        for letter in &alphabet {
            for suffix in [&substitution, &insertion] {
                push_word(
                    &mut found,
                    exact(index, &format!("{prefix}{letter}{suffix}")),
                );
            }
            if found.len() >= MAX_SUGGESTIONS {
                break 'splits;
            }
        }
    }
    found.truncate(MAX_SUGGESTIONS);
    found
}

fn push_word(found: &mut Vec<String>, word: Option<String>) {
    if let Some(word) = word
        && !found.contains(&word)
    {
        found.push(word);
    }
}

/// The word behind an exact key, in the namespaces that fit its script.
fn exact(index: &Index, rest: &str) -> Option<String> {
    let namespaces: &[u8] = if rest.chars().any(|ch| CYRILLIC.contains(ch)) {
        &[keys::TO_WORD, keys::TO_FORM, keys::REVERSE]
    } else {
        &[keys::FROM_WORD, keys::FROM_FORM]
    };
    namespaces
        .iter()
        .find_map(|&namespace| display(index, namespace, rest))
}

/// How a found word is shown: as the head word of its first entry, or, for a
/// translation that has no entry of its own, as the plain word.
fn display(index: &Index, namespace: u8, rest: &str) -> Option<String> {
    let key = keys::key(namespace, rest);
    let ids = key_ids(index, &key).ok()?;
    let first = *ids.first()?;
    Some(match namespace {
        keys::REVERSE => rest.to_string(),
        _ => index.entry(first).ok()?.word,
    })
}

/// Writes the files of a dictionary component into `dir`, creating it if needed.
///
/// `languages` is `[from, to]`: entries with `lang == 0` belong to `from`,
/// entries with `lang == 1` to `to`. `keys` maps lookup keys (see
/// [`crate::dict::keys`]) to entry numbers. `built` is the build date.
pub fn write(
    dir: &Path,
    languages: [&str; 2],
    entries: &[Entry],
    keys_map: &BTreeMap<Vec<u8>, Vec<u32>>,
    sources: &[String],
    built: Option<String>,
) -> Result<Meta, DictError> {
    fs::create_dir_all(dir).map_err(|error| DictError::io(dir, error))?;
    for (key, ids) in keys_map {
        if let Some(&id) = ids.iter().find(|&&id| id as usize >= entries.len()) {
            return Err(DictError::Invalid(format!(
                "key {} points at entry {id}, but there are {} entries",
                String::from_utf8_lossy(key),
                entries.len()
            )));
        }
    }

    // entries.bin and offsets.bin
    let path = dir.join(files::ENTRIES);
    let mut blob =
        BufWriter::new(File::create(&path).map_err(|error| DictError::io(&path, error))?);
    let mut offsets = Vec::with_capacity(entries.len() + 1);
    let mut position = 0u32;
    offsets.push(position);
    for entry in entries {
        let bytes = entry.encode();
        blob.write_all(&bytes)
            .map_err(|error| DictError::io(&path, error))?;
        position = position
            .checked_add(u32::try_from(bytes.len()).map_err(|_| {
                DictError::Invalid(format!("`{}` would exceed 4 GiB", files::ENTRIES))
            })?)
            .ok_or_else(|| {
                DictError::Invalid(format!("`{}` would exceed 4 GiB", files::ENTRIES))
            })?;
        offsets.push(position);
    }
    blob.flush().map_err(|error| DictError::io(&path, error))?;
    drop(blob);
    write_u32s(&dir.join(files::OFFSETS), &offsets)?;

    // keys.fst, lists.bin and list-offsets.bin
    let path = dir.join(files::KEYS);
    let file = File::create(&path).map_err(|error| DictError::io(&path, error))?;
    let mut builder = fst::MapBuilder::new(BufWriter::new(file))
        .map_err(|error| DictError::Invalid(error.to_string()))?;
    let path = dir.join(files::LISTS);
    let mut lists =
        BufWriter::new(File::create(&path).map_err(|error| DictError::io(&path, error))?);
    let mut list_offsets = Vec::with_capacity(keys_map.len() + 1);
    let mut position = 0u32;
    list_offsets.push(position);
    for (number, (key, ids)) in keys_map.iter().enumerate() {
        builder.insert(key, number as u64).map_err(|error| {
            DictError::Invalid(format!("key {}: {error}", String::from_utf8_lossy(key)))
        })?;
        for &id in ids {
            lists
                .write_all(&id.to_le_bytes())
                .map_err(|error| DictError::io(&path, error))?;
            position = position.checked_add(4).ok_or_else(|| {
                DictError::Invalid(format!("`{}` would exceed 4 GiB", files::LISTS))
            })?;
        }
        list_offsets.push(position);
    }
    builder
        .finish()
        .map_err(|error| DictError::Invalid(error.to_string()))?;
    lists.flush().map_err(|error| DictError::io(&path, error))?;
    drop(lists);
    write_u32s(&dir.join(files::LIST_OFFSETS), &list_offsets)?;

    let meta = Meta {
        format: FORMAT,
        languages: vec![languages[0].to_owned(), languages[1].to_owned()],
        entries: entries.len() as u64,
        keys: keys_map.len() as u64,
        built,
        sources: sources.to_vec(),
    };
    let mut json =
        serde_json::to_vec_pretty(&meta).map_err(|error| DictError::Invalid(error.to_string()))?;
    json.push(b'\n');
    let path = dir.join(files::META);
    fs::write(&path, json).map_err(|error| DictError::io(&path, error))?;
    Ok(meta)
}

fn write_u32s(path: &Path, values: &[u32]) -> Result<(), DictError> {
    let mut file = BufWriter::new(File::create(path).map_err(|error| DictError::io(path, error))?);
    for value in values {
        file.write_all(&value.to_le_bytes())
            .map_err(|error| DictError::io(path, error))?;
    }
    file.flush().map_err(|error| DictError::io(path, error))
}
