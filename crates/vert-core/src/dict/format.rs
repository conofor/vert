//! The on-disk format of a dictionary component (`dict/<a>-<b>/`).
//!
//! * `entries.bin` — the entries one after the other, each encoded with
//!   postcard; `offsets.bin` holds the start of every entry as little-endian
//!   `u32`, plus the end of the last one, so an entry file stays below 4 GiB.
//! * `keys.fst` — a finite-state transducer mapping lookup keys to list numbers.
//! * `lists.bin` — entry numbers per key as little-endian `u32`;
//!   `list-offsets.bin` holds the byte range of every list as little-endian
//!   `u32`. List `i` occupies `list-offsets[i]..list-offsets[i+1]`.
//! * `meta.json` — what the dictionary is: format version, languages, counts.
//!
//! Everything is memory-mapped and only the entries that a lookup found are
//! decoded. A key is a namespace byte followed by the normalised word:
//!
//! | key         | leads to                                                     |
//! |-------------|--------------------------------------------------------------|
//! | `a` + word  | entries of the first language whose head word it is          |
//! | `b` + word  | entries of the first language with this inflected form       |
//! | `r` + word  | entries of the first language that translate into this word  |
//! | `c` + word  | entries of the second language whose head word it is         |
//! | `d` + word  | entries of the second language with this inflected form      |
//!
//! The first language is the one the dictionary is keyed by (`from` of the
//! component); its entries carry translations into the second language.

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Version of the dictionary layout written by [`crate::dict::index::write`].
pub const FORMAT: u32 = 1;

/// Names of the files of a dictionary component.
pub mod files {
    pub const KEYS: &str = "keys.fst";
    pub const ENTRIES: &str = "entries.bin";
    pub const OFFSETS: &str = "offsets.bin";
    pub const LISTS: &str = "lists.bin";
    pub const LIST_OFFSETS: &str = "list-offsets.bin";
    pub const META: &str = "meta.json";
}

/// Key namespaces; the first byte of every key in `keys.fst`.
pub mod keys {
    pub use super::normalize;

    /// Head words of the first language.
    pub const FROM_WORD: u8 = b'a';
    /// Inflected forms of the first language.
    pub const FROM_FORM: u8 = b'b';
    /// Words of the second language as translations of first-language entries.
    pub const REVERSE: u8 = b'r';
    /// Head words of the second language.
    pub const TO_WORD: u8 = b'c';
    /// Inflected forms of the second language.
    pub const TO_FORM: u8 = b'd';

    /// The key under which `word` is found in `namespace`.
    pub fn key(namespace: u8, word: &str) -> Vec<u8> {
        let mut key = Vec::with_capacity(word.len() + 1);
        key.push(namespace);
        key.extend(normalize(word).bytes());
        key
    }
}

/// A part of speech as stored in an entry.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pos {
    Noun,
    Verb,
    Adjective,
    Adverb,
    Pronoun,
    Preposition,
    Conjunction,
    Determiner,
    Numeral,
    Interjection,
    Phrase,
    Particle,
    Other,
    /// A proper noun: a name of a person, a place, a language and so on.
    Name,
}

impl Pos {
    /// Maps a kaikki/Wiktionary part-of-speech name to a [`Pos`].
    pub fn parse(name: &str) -> Self {
        match name {
            "noun" => Pos::Noun,
            "verb" => Pos::Verb,
            "adj" | "adjective" => Pos::Adjective,
            "adv" | "adverb" => Pos::Adverb,
            "pron" | "pronoun" => Pos::Pronoun,
            "prep" | "preposition" | "postp" | "postposition" => Pos::Preposition,
            "conj" | "conjunction" => Pos::Conjunction,
            "det" | "determiner" | "article" => Pos::Determiner,
            "num" | "numeral" => Pos::Numeral,
            "intj" | "interjection" => Pos::Interjection,
            "phrase" | "prep_phrase" | "proverb" => Pos::Phrase,
            "particle" | "contraction" | "suffix" | "prefix" => Pos::Particle,
            "name" | "proper noun" => Pos::Name,
            _ => Pos::Other,
        }
    }

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Pos::Noun => "noun",
            Pos::Verb => "verb",
            Pos::Adjective => "adjective",
            Pos::Adverb => "adverb",
            Pos::Pronoun => "pronoun",
            Pos::Preposition => "preposition",
            Pos::Conjunction => "conjunction",
            Pos::Determiner => "determiner",
            Pos::Numeral => "numeral",
            Pos::Interjection => "interjection",
            Pos::Phrase => "phrase",
            Pos::Particle => "particle",
            Pos::Other => "other",
            Pos::Name => "proper noun",
        }
    }
}

/// One dictionary entry, as stored in `entries.bin`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Head word as written in the dictionary.
    pub word: String,
    /// 0 for the first language of the dictionary, 1 for the second.
    pub lang: u8,
    /// Part of speech.
    pub pos: Pos,
    /// Phonemic transcription without slashes, e.g. `ˈkæt`.
    pub ipa: Option<String>,
    /// `m`, `f` or `n` when the language marks nouns for gender.
    pub gender: Option<char>,
    /// Inflected forms, each with its grammar labels.
    pub forms: Vec<Form>,
    /// Meanings, most relevant first.
    pub senses: Vec<Sense>,
}

/// An inflected form of an entry.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// The form as written, without stress marks.
    pub text: String,
    /// Grammar labels, e.g. `genitive`, `plural`.
    pub tags: Vec<String>,
}

/// One meaning of an entry.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Sense {
    /// The most specific definition.
    pub gloss: String,
    /// Usage labels, e.g. `colloquial`, `obsolete`.
    pub tags: Vec<String>,
    /// Translations of this meaning (entries of the first language).
    pub translations: Vec<Translation>,
    /// One example sentence, when a short one exists.
    pub example: Option<Example>,
}

/// A translation of a sense.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    /// The translation as written, with stress marks where the dictionary has them.
    pub word: String,
    /// Gender of a noun, e.g. the gender of a Russian translation.
    pub gender: Option<char>,
    /// Usage labels.
    pub tags: Vec<String>,
}

/// An example sentence and its translation.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Example {
    pub text: String,
    pub translation: Option<String>,
}

impl Entry {
    /// The postcard encoding stored in `entries.bin`.
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("an entry is a plain tree of strings and numbers")
    }

    /// Decodes an entry from `entries.bin`.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        postcard::from_bytes(bytes).map_err(|error| error.to_string())
    }
}

/// The normalised spelling that is used as a key: decomposed, without
/// combining marks, lower-case, letters, digits, hyphens and apostrophes only,
/// single spaces between words, `ё` as `е`, curly apostrophes as `'`.
pub fn normalize(word: &str) -> String {
    let mut key = String::with_capacity(word.len());
    let mut space = false;
    for ch in word.nfd() {
        // Stress marks and other combining signs vanish; letters, digits and
        // the separators of multi-word entries stay.
        let ch = if ch == '\u{2019}' { '\'' } else { ch };
        if ch.is_alphanumeric() || ch == '-' || ch == '\'' {
            if space && !key.is_empty() {
                key.push(' ');
            }
            space = false;
            key.extend(ch.to_lowercase());
        } else if ch.is_whitespace() {
            space = true;
        }
    }
    // Both spellings of the same word find the same entry.
    key.replace('ё', "е")
}

/// `word` without stress marks and other combining marks.
pub fn unaccented(word: &str) -> String {
    word.nfd()
        .filter(|ch| !('\u{0300}'..='\u{036F}').contains(ch))
        .collect()
}

/// What `meta.json` of a dictionary component says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// Version of the dictionary layout.
    pub format: u32,
    /// `[from, to]`: the first language is the one the entries are keyed by.
    pub languages: Vec<String>,
    /// Number of entries.
    pub entries: u64,
    /// Number of keys in `keys.fst`.
    pub keys: u64,
    /// When the dictionary was built, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<String>,
    /// Where the data comes from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisation() {
        assert_eq!(normalize("Cat!"), "cat");
        assert_eq!(normalize("ко́шка"), "кошка");
        assert_eq!(normalize("ёлка"), "елка");
        assert_eq!(normalize("well-known"), "well-known");
        assert_eq!(normalize("  don't  "), "don't");
        assert_eq!(normalize("A B"), "a b");
        assert_eq!(normalize("feel  like"), "feel like");
        assert_eq!(normalize("don\u{2019}t"), "don't");
        assert_eq!(unaccented("де́ло"), "дело");
        assert_eq!(unaccented("délo"), "delo");
    }

    #[test]
    fn keys_have_the_namespace_first() {
        let key = keys::key(keys::FROM_WORD, "Ко́шка");
        assert_eq!(key[0], b'a');
        assert_eq!(&key[1..], "кошка".as_bytes());
    }

    #[test]
    fn entries_round_trip() {
        let entry = Entry {
            word: "ко́шка".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: Some("ˈkoʂkə".into()),
            gender: Some('f'),
            forms: vec![Form {
                text: "кошки".into(),
                tags: vec!["genitive".into(), "singular".into()],
            }],
            senses: vec![Sense {
                gloss: "A domestic feline.".into(),
                tags: vec!["colloquial".into()],
                translations: Vec::new(),
                example: Some(Example {
                    text: "У меня есть кошка.".into(),
                    translation: Some("I have a cat.".into()),
                }),
            }],
        };
        let bytes = entry.encode();
        assert_eq!(Entry::decode(&bytes).unwrap(), entry);
        assert!(Entry::decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn parts_of_speech_have_names() {
        assert_eq!(Pos::parse("adj").name(), "adjective");
        assert_eq!(Pos::parse("prep_phrase"), Pos::Phrase);
        assert_eq!(Pos::parse("suffix").name(), "particle");
        assert_eq!(Pos::parse("name").name(), "proper noun");
        assert_eq!(Pos::parse("something-else"), Pos::Other);
    }
}
