//! Builds a dictionary component from the kaikki dumps of two languages.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Instant;

use vert_core::dict::{keys, normalize, write};

use crate::kaikki::{self, SourceEntry};

/// What to build and where.
pub struct Options {
    /// Directory with `kaikki.org-dictionary-<Language>.jsonl` files.
    pub kaikki: PathBuf,
    /// Language the entries are keyed by.
    pub from: String,
    /// Language of their translations.
    pub to: String,
    /// Directory the component is written to.
    pub out: PathBuf,
    /// Build date recorded in `meta.json`.
    pub date: Option<String>,
}

/// What the build produced.
pub struct Stats {
    pub entries: usize,
    pub first: usize,
    pub second: usize,
    pub keys: usize,
    pub form_of: usize,
    pub resolved: usize,
    pub seconds: f64,
}

/// The English name of a language, as kaikki names its dumps.
pub fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "en" => "English",
        "ru" => "Russian",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "pl" => "Polish",
        "uk" => "Ukrainian",
        "nl" => "Dutch",
        "sv" => "Swedish",
        "cs" => "Czech",
        "tr" => "Turkish",
        "ja" => "Japanese",
        "zh" => "Chinese",
        "ko" => "Korean",
        "ar" => "Arabic",
        "hi" => "Hindi",
        _ => return None,
    })
}

/// Adds `word` to the list under `namespace`.
fn add(keys: &mut BTreeMap<Vec<u8>, Vec<u32>>, namespace: u8, word: &str, entry: u32) {
    let key = keys::key(namespace, word);
    if key.len() == 1 {
        // A word that is nothing but punctuation has nothing to look up.
        return;
    }
    let list = keys.entry(key).or_default();
    if !list.contains(&entry) {
        list.push(entry);
    }
}

/// Reads a dump file line by line, calling `visit` for every line.
///
/// The caller decides what to do with a line before parsing it: most lines of a
/// dump are entries the dictionary has no use for, and parsing a 2 KB JSON line
/// costs far more than looking for a substring in it.
fn scan(
    path: &Path,
    log: &mut dyn FnMut(&str),
    mut visit: impl FnMut(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<usize, Box<dyn std::error::Error>> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut line = String::new();
    let mut lines = 0usize;
    let mut matched = 0usize;
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        lines += 1;
        if lines.is_multiple_of(1_000_000) {
            log(&format!("  {lines} lines, {matched} entries"));
        }
        matched += 1;
        visit(&line)?;
    }
    Ok(matched)
}

/// Builds the dictionary component described by `options`.
pub fn build(
    options: &Options,
    log: &mut dyn FnMut(&str),
) -> Result<Stats, Box<dyn std::error::Error>> {
    let started = Instant::now();
    let from_name = language_name(&options.from)
        .ok_or_else(|| format!("unknown language `{}`", options.from))?;
    let to_name =
        language_name(&options.to).ok_or_else(|| format!("unknown language `{}`", options.to))?;
    if options.from != "en" {
        log(&format!(
            "note: the {} senses are glossed in English, not in {}",
            to_name, from_name
        ));
    }

    let first_path = options
        .kaikki
        .join(format!("kaikki.org-dictionary-{from_name}.jsonl"));
    let second_path = options
        .kaikki
        .join(format!("kaikki.org-dictionary-{to_name}.jsonl"));
    for path in [&first_path, &second_path] {
        if !path.is_file() {
            return Err(format!("no dump at {}", path.display()).into());
        }
    }

    let mut entries: Vec<vert_core::dict::Entry> = Vec::new();
    let mut keys: BTreeMap<Vec<u8>, Vec<u32>> = BTreeMap::new();
    // A form-of entry: (language, the form, the lemma it belongs to).
    let mut form_of: Vec<(u8, String, String)> = Vec::new();
    // Head words already added: (language, normalised word) → entry numbers.
    let mut heads: HashMap<(u8, String), Vec<u32>> = HashMap::new();

    // The dumps hold the entries of one language each; inside them a line is
    // only interesting when it carries a translation into the other language.
    let marker_translation = format!("\"code\": \"{}\"", options.to);
    log(&format!(
        "reading {from_name} entries with {to_name} translations"
    ));
    let translated_count = scan(&first_path, log, |line| {
        if line.contains("\"form_of\"") {
            let source: SourceEntry = serde_json::from_str(line)?;
            if let Some(lemma) = kaikki::form_of_lemma(&source) {
                form_of.push((0, source.word, lemma));
            }
            return Ok(());
        }
        if !line.contains(&marker_translation) {
            return Ok(());
        }
        let source: SourceEntry = serde_json::from_str(line)?;
        if let Some((entry, words)) = kaikki::translated(&source, &options.to) {
            let id = entries.len() as u32;
            add(&mut keys, keys::FROM_WORD, &entry.word, id);
            for form in &entry.forms {
                add(&mut keys, keys::FROM_FORM, &form.text, id);
            }
            for word in &words {
                add(&mut keys, keys::REVERSE, word, id);
            }
            heads
                .entry((0, normalize(&entry.word)))
                .or_default()
                .push(id);
            entries.push(entry);
        }
        Ok(())
    })?;
    let first = entries.len();
    log(&format!(
        "{translated_count} {} entries with translations, {first} kept",
        from_name
    ));

    // The second language: all entries that have glosses.
    log(&format!("reading {to_name} entries"));
    let glossed_count = scan(&second_path, log, |line| {
        if line.contains("\"form_of\"") {
            let source: SourceEntry = serde_json::from_str(line)?;
            if let Some(lemma) = kaikki::form_of_lemma(&source) {
                form_of.push((1, source.word, lemma));
            }
            return Ok(());
        }
        let source: SourceEntry = serde_json::from_str(line)?;
        if let Some(entry) = kaikki::glossed(&source) {
            let id = entries.len() as u32;
            add(&mut keys, keys::TO_WORD, &entry.word, id);
            for form in &entry.forms {
                add(&mut keys, keys::TO_FORM, &form.text, id);
            }
            heads
                .entry((1, normalize(&entry.word)))
                .or_default()
                .push(id);
            entries.push(entry);
        }
        Ok(())
    })?;
    let second = entries.len() - first;
    log(&format!("{glossed_count} {to_name} entries, {second} kept"));

    // An inflected form that has an entry of its own leads to the entry of its
    // lemma, as if the lemma listed it among its forms.
    let mut resolved = 0usize;
    for (lang, form, lemma) in &form_of {
        if let Some(ids) = heads.get(&(*lang, normalize(lemma))) {
            let namespace = if *lang == 0 {
                keys::FROM_FORM
            } else {
                keys::TO_FORM
            };
            for &id in ids {
                add(&mut keys, namespace, form, id);
            }
            resolved += 1;
        }
    }
    log(&format!(
        "{} form-of entries, {resolved} of them resolved to a lemma",
        form_of.len()
    ));

    let sources = vec![
        format!(
            "{from_name} Wiktionary entries from kaikki.org (https://kaikki.org/dictionary/{from_name}/)"
        ),
        format!(
            "{to_name} Wiktionary entries from kaikki.org (https://kaikki.org/dictionary/{to_name}/)"
        ),
    ];
    let meta = write(
        &options.out,
        [&options.from, &options.to],
        &entries,
        &keys,
        &sources,
        options.date.clone(),
    )?;

    Ok(Stats {
        entries: entries.len(),
        first,
        second,
        keys: meta.keys as usize,
        form_of: form_of.len(),
        resolved,
        seconds: started.elapsed().as_secs_f64(),
    })
}
