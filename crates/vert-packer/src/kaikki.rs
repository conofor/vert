//! The kaikki.org dumps: the shape of the entries and how they become
//! dictionary entries.

use serde::Deserialize;
use vert_core::dict::{Entry, Example, Form, Pos, Sense, Translation, normalize, unaccented};

/// Senses kept per entry.
pub const MAX_SENSES: usize = 8;
/// Translations kept per sense.
pub const MAX_TRANSLATIONS: usize = 8;
/// Inflected forms kept per entry.
pub const MAX_FORMS: usize = 16;
/// Examples kept per entry.
pub const MAX_EXAMPLES: usize = 2;
/// Longest example sentence worth keeping.
pub const MAX_EXAMPLE_CHARS: usize = 140;

/// An entry as kaikki writes it. Only the fields the dictionary uses are read;
/// everything else in a line (etymology, categories, translations into other
/// languages) is skipped.
#[derive(Deserialize)]
pub struct SourceEntry {
    /// The head word.
    #[serde(default)]
    pub word: String,
    /// Part of speech, e.g. `noun`, `verb`, `name`.
    #[serde(default)]
    pub pos: String,
    /// Inflected forms with their grammar labels.
    #[serde(default)]
    pub forms: Vec<SourceForm>,
    /// Pronunciations.
    #[serde(default)]
    pub sounds: Vec<SourceSound>,
    /// Meanings.
    #[serde(default)]
    pub senses: Vec<SourceSense>,
    /// Translations of the entry as a whole; each has a sense association score.
    #[serde(default)]
    pub translations: Vec<SourceTranslation>,
}

/// One inflected form.
#[derive(Deserialize)]
pub struct SourceForm {
    #[serde(default)]
    pub form: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// One pronunciation.
#[derive(Deserialize)]
pub struct SourceSound {
    #[serde(default)]
    pub ipa: Option<String>,
}

/// One meaning.
#[derive(Deserialize)]
pub struct SourceSense {
    #[serde(default)]
    pub glosses: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub translations: Vec<SourceTranslation>,
    #[serde(default)]
    pub examples: Vec<SourceExample>,
    /// The lemma, when the entry only records an inflected form.
    #[serde(default)]
    pub form_of: Vec<FormOf>,
}

/// The lemma a form-of entry points to.
#[derive(Deserialize)]
pub struct FormOf {
    #[serde(default)]
    pub word: String,
}

/// One translation of a sense.
#[derive(Deserialize)]
pub struct SourceTranslation {
    /// Language code of the translation, e.g. `ru`.
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub word: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Association score of the translation with each sense of the entry.
    #[serde(default, rename = "_dis1")]
    pub dis: Option<String>,
}

/// One example sentence.
#[derive(Deserialize)]
pub struct SourceExample {
    #[serde(default)]
    pub text: String,
    /// English translation of an example in another language.
    #[serde(default)]
    pub english: Option<String>,
}

/// Usage labels worth showing; everything else is dropped to keep entries small.
const KEPT_TAGS: &[&str] = &[
    "obsolete",
    "archaic",
    "dated",
    "slang",
    "vulgar",
    "colloquial",
    "informal",
    "rare",
    "dialectal",
    "offensive",
    "derogatory",
    "idiomatic",
    "figuratively",
    "literally",
    "by extension",
    "transitive",
    "intransitive",
    "impersonal",
    "reflexive",
    "perfective",
    "imperfective",
    "animate",
    "inanimate",
    "usually",
    "chiefly",
    "mostly",
    "Canada",
    "US",
    "UK",
    "Australia",
    "New Zealand",
];

/// Grammar labels of inflected forms that are indexed.
const FORM_TAGS: &[&str] = &[
    "plural",
    "singular",
    "nominative",
    "genitive",
    "dative",
    "accusative",
    "instrumental",
    "prepositional",
    "locative",
    "partitive",
    "vocative",
    "past",
    "present",
    "future",
    "imperative",
    "infinitive",
    "participle",
    "third-person",
    "comparative",
    "superlative",
    "short-form",
    "gerund",
    "subjunctive",
    "count-form",
];

/// Labels of table scaffolding, not of a form.
const JUNK_TAGS: &[&str] = &[
    "romanization",
    "table-tags",
    "class",
    "inflection-template",
    "canonical",
    "multiword-construction",
];

/// `m`, `f` or `n` when the tags name a gender.
fn gender_of(tags: &[String]) -> Option<char> {
    tags.iter().find_map(|tag| match tag.as_str() {
        "masculine" => Some('m'),
        "feminine" => Some('f'),
        "neuter" => Some('n'),
        _ => None,
    })
}

fn keep(tags: &[String], allowed: &[&str]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        if allowed.contains(&tag.as_str()) && !kept.contains(tag) {
            kept.push(tag.clone());
        }
    }
    kept
}

/// The number of the sense a translation belongs to: the one it scores highest
/// for, or the only sense there is.
fn best_sense(scores: Option<&str>, sense_count: usize) -> Option<usize> {
    match scores {
        Some(scores) => scores
            .split_whitespace()
            .take(sense_count)
            .enumerate()
            .max_by_key(|&(index, score)| {
                (score.parse::<u32>().unwrap_or(0), std::cmp::Reverse(index))
            })
            .map(|(index, _)| index),
        None => (sense_count == 1).then_some(0),
    }
}

/// The phonemic transcription, without its slashes or brackets.
fn ipa(sounds: &[SourceSound]) -> Option<String> {
    let first = sounds
        .iter()
        .filter_map(|sound| sound.ipa.as_deref())
        .find(|ipa| ipa.starts_with('/'))
        .or_else(|| {
            sounds
                .iter()
                .filter_map(|sound| sound.ipa.as_deref())
                .next()
        })?;
    let text = first.trim_matches(['/', '[', ']']).trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Inflected forms worth indexing, without stress marks. Latin letters in a
/// Russian entry are a romanisation, not a form.
fn forms(lang: u8, entry: &SourceEntry) -> Vec<Form> {
    let mut forms = Vec::new();
    for form in &entry.forms {
        let is_grammar = form
            .tags
            .iter()
            .any(|tag| FORM_TAGS.contains(&tag.as_str()));
        let is_junk = form
            .tags
            .iter()
            .any(|tag| JUNK_TAGS.contains(&tag.as_str()));
        let text = unaccented(&form.form);
        if !is_grammar
            || is_junk
            || !text.chars().any(char::is_alphanumeric)
            || normalize(&text) == normalize(&entry.word)
            || (lang == 1 && text.chars().any(|ch| ch.is_ascii_alphabetic()))
        {
            continue;
        }
        if forms.len() < MAX_FORMS && !forms.iter().any(|kept: &Form| kept.text == text) {
            forms.push(Form {
                tags: keep(&form.tags, FORM_TAGS),
                text,
            });
        }
    }
    forms
}

/// Gender of a noun, from the canonical form's tags or the sense's own.
///
/// Only names and nouns have a lexical gender; the gender a verb agrees with in
/// the past tense is not one.
fn gender(entry: &SourceEntry) -> Option<char> {
    if !matches!(Pos::parse(&entry.pos), Pos::Noun | Pos::Name) {
        return None;
    }
    let canonical = entry
        .forms
        .iter()
        .find(|form| form.tags.iter().any(|tag| tag == "canonical"));
    if let Some(form) = canonical
        && let Some(gender) = gender_of(&form.tags)
    {
        return Some(gender);
    }
    entry.senses.iter().find_map(|sense| gender_of(&sense.tags))
}

/// An example sentence that fits, with its translation where the dump has one.
fn example_of(example: &SourceExample) -> Option<Example> {
    if example.text.is_empty() || example.text.chars().count() > MAX_EXAMPLE_CHARS {
        return None;
    }
    let translation = example
        .english
        .as_ref()
        .filter(|english| !english.is_empty() && english.chars().count() <= MAX_EXAMPLE_CHARS)
        .cloned();
    Some(Example {
        text: example.text.clone(),
        translation,
    })
}

/// Adds a translation of the wanted language to the sense it belongs to.
fn push_translation(bucket: &mut Vec<Translation>, translation: &SourceTranslation, to: &str) {
    if translation.code != to || translation.word.is_empty() {
        return;
    }
    let word = normalize(&translation.word);
    if bucket.iter().any(|kept| normalize(&kept.word) == word) {
        return;
    }
    bucket.push(Translation {
        word: translation.word.clone(),
        gender: gender_of(&translation.tags),
        tags: keep(&translation.tags, KEPT_TAGS),
    });
}

/// An entry of the first language: the senses that have translations, and the
/// words the entry translates into.
pub fn translated(source: &SourceEntry, to: &str) -> Option<(Entry, Vec<String>)> {
    if source.word.is_empty() {
        return None;
    }
    let count = source.senses.len();
    let mut buckets: Vec<Vec<Translation>> = vec![Vec::new(); count];
    // The dump lists translations into every language; only the target one is
    // of interest, and skipping the rest early keeps large entries cheap.
    for translation in &source.translations {
        if translation.code != to {
            continue;
        }
        if let Some(index) = best_sense(translation.dis.as_deref(), count) {
            push_translation(&mut buckets[index], translation, to);
        }
    }

    let mut senses = Vec::new();
    let mut examples = 0;
    let mut words: Vec<String> = Vec::new();
    for (index, origin) in source.senses.iter().enumerate() {
        for translation in &origin.translations {
            push_translation(&mut buckets[index], translation, to);
        }
        let Some(gloss) = origin.glosses.last() else {
            continue;
        };
        if buckets[index].is_empty() {
            continue;
        }
        buckets[index].truncate(MAX_TRANSLATIONS);
        for translation in &buckets[index] {
            if !words.contains(&translation.word) {
                words.push(translation.word.clone());
            }
        }
        let example = if examples < MAX_EXAMPLES {
            origin.examples.iter().find_map(example_of)
        } else {
            None
        };
        examples += usize::from(example.is_some());
        senses.push(Sense {
            gloss: gloss.clone(),
            tags: keep(&origin.tags, KEPT_TAGS),
            translations: std::mem::take(&mut buckets[index]),
            example,
        });
        if senses.len() == MAX_SENSES {
            break;
        }
    }
    if senses.is_empty() {
        return None;
    }
    let entry = Entry {
        word: source.word.clone(),
        lang: 0,
        pos: Pos::parse(&source.pos),
        ipa: ipa(&source.sounds),
        gender: None,
        forms: forms(0, source),
        senses,
    };
    Some((entry, words))
}

/// An entry of the second language: its meanings, which are glossed in English,
/// the gender and the inflected forms.
pub fn glossed(source: &SourceEntry) -> Option<Entry> {
    if source.word.is_empty() {
        return None;
    }
    let mut senses: Vec<Sense> = Vec::new();
    let mut examples = 0;
    for origin in &source.senses {
        let Some(gloss) = origin.glosses.last() else {
            continue;
        };
        // The first short examples, one per sense, at most MAX_EXAMPLES.
        let example = if examples < MAX_EXAMPLES {
            origin.examples.iter().find_map(example_of)
        } else {
            None
        };
        examples += usize::from(example.is_some());
        senses.push(Sense {
            gloss: gloss.clone(),
            tags: keep(&origin.tags, KEPT_TAGS),
            translations: Vec::new(),
            example,
        });
        if senses.len() == MAX_SENSES {
            break;
        }
    }
    if senses.is_empty() {
        return None;
    }
    Some(Entry {
        word: source.word.clone(),
        lang: 1,
        pos: Pos::parse(&source.pos),
        ipa: ipa(&source.sounds),
        gender: gender(source),
        forms: forms(1, source),
        senses,
    })
}

/// The lemma an entry that only records an inflected form points to, when all
/// its senses agree on one.
pub fn form_of_lemma(source: &SourceEntry) -> Option<String> {
    let mut lemma: Option<&str> = None;
    for sense in &source.senses {
        let target = sense.form_of.first()?.word.as_str();
        if target.is_empty() {
            return None;
        }
        match lemma {
            None => lemma = Some(target),
            Some(seen) if seen == target => {}
            Some(_) => return None,
        }
    }
    lemma.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> SourceEntry {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn translated_entry_keeps_senses_with_translations() {
        let source = parse(
            r#"{
                "word": "cat", "pos": "noun",
                "forms": [{"form": "cats", "tags": ["plural"]}],
                "sounds": [{"ipa": "/ˈkæt/"}],
                "translations": [
                    {"word": "ко́шка", "code": "ru", "tags": ["feminine"], "_dis1": "3 1"},
                    {"word": "кот", "code": "ru", "tags": ["masculine"], "_dis1": "1 2"}
                ],
                "senses": [
                    {"glosses": ["Terms relating to animals.", "A small feline."], "tags": ["countable"],
                     "examples": [{"text": "The cat sleeps."}]},
                    {"glosses": ["A spiteful person."]}
                ]
            }"#,
        );
        let (entry, words) = translated(&source, "ru").unwrap();
        assert_eq!(entry.word, "cat");
        assert_eq!(entry.lang, 0);
        assert_eq!(entry.pos, Pos::Noun);
        assert_eq!(entry.ipa.as_deref(), Some("ˈkæt"));
        assert_eq!(entry.forms.len(), 1);
        assert_eq!(entry.senses.len(), 2);
        assert_eq!(entry.senses[0].gloss, "A small feline.");
        assert_eq!(entry.senses[0].translations[0].word, "ко́шка");
        assert_eq!(entry.senses[0].translations[0].gender, Some('f'));
        assert_eq!(
            entry.senses[0].example.as_ref().unwrap().text,
            "The cat sleeps."
        );
        assert_eq!(entry.senses[1].translations[0].word, "кот");
        assert_eq!(words, ["ко́шка", "кот"]);
    }

    #[test]
    fn only_the_target_language_is_kept() {
        let source = parse(
            r#"{
                "word": "cat", "pos": "noun",
                "translations": [
                    {"word": "Katze", "code": "de", "_dis1": "5"},
                    {"word": "ко́шка", "code": "ru", "_dis1": "4"},
                    {"word": "gato", "code": "es", "_dis1": "3"},
                    {"word": "chat", "code": "fr", "_dis1": "2"}
                ],
                "senses": [{"glosses": ["A feline."]}]
            }"#,
        );
        let (entry, words) = translated(&source, "ru").unwrap();
        assert_eq!(entry.senses[0].translations.len(), 1);
        assert_eq!(words, ["ко́шка"]);
    }

    #[test]
    fn untranslated_senses_are_dropped() {
        let source =
            parse(r#"{"word": "cat", "pos": "noun", "senses": [{"glosses": ["A feline."]}]}"#);
        assert!(translated(&source, "ru").is_none());
    }

    #[test]
    fn glossed_entry_has_gender_forms_and_examples() {
        let source = parse(
            r#"{
                "word": "дело", "pos": "noun",
                "forms": [
                    {"form": "де́ло", "tags": ["canonical", "inanimate", "neuter"]},
                    {"form": "délo", "tags": ["romanization"]},
                    {"form": "де́ла", "tags": ["genitive", "singular"]}
                ],
                "sounds": [{"ipa": "[ˈdʲeɫə]"}],
                "senses": [
                    {"glosses": ["affair, matter"], "examples": [
                        {"text": "Как дела́?", "english": "How are you?"}
                    ]},
                    {"glosses": ["work, business"]}
                ]
            }"#,
        );
        let entry = glossed(&source).unwrap();
        assert_eq!(entry.lang, 1);
        assert_eq!(entry.gender, Some('n'));
        assert_eq!(entry.ipa.as_deref(), Some("ˈdʲeɫə"));
        assert_eq!(entry.forms.len(), 1);
        assert_eq!(entry.forms[0].text, "дела");
        assert_eq!(entry.senses.len(), 2);
        assert_eq!(entry.senses[0].gloss, "affair, matter");
        let example = entry.senses[0].example.as_ref().unwrap();
        assert_eq!(example.translation.as_deref(), Some("How are you?"));
    }

    #[test]
    fn form_of_entries_name_their_lemma() {
        let source = parse(
            r#"{"word": "cats", "pos": "noun", "senses": [
                {"glosses": ["plural of cat"], "form_of": [{"word": "cat"}]}
            ]}"#,
        );
        assert_eq!(form_of_lemma(&source).as_deref(), Some("cat"));
        let disagreeing = parse(
            r#"{"word": "x", "pos": "noun", "senses": [
                {"form_of": [{"word": "one"}]}, {"form_of": [{"word": "two"}]}
            ]}"#,
        );
        assert!(form_of_lemma(&disagreeing).is_none());
    }
}
