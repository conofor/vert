//! The engine over a fabricated data directory: routing, dictionary answers,
//! suggestions and the model that is not installed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vert_core::dict::keys::{FROM_FORM, FROM_WORD, REVERSE, TO_FORM, TO_WORD, key};
use vert_core::dict::{Entry, Form, Pos, Sense, Translation as DictTranslation, write};
use vert_core::engine::{Engine, EngineError, Route, Settings};
use vert_core::lang::Lang;
use vert_core::packs::InstalledPacks;
use vert_pack::InstalledPack;
use vert_pack::manifest::{Component, Manifest, PackInfo, PackKind};

/// A directory that removes itself when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("vert-engine-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn translated() -> Sense {
    Sense {
        gloss: "A feline.".into(),
        tags: Vec::new(),
        translations: vec![
            DictTranslation {
                word: "ко́шка".into(),
                gender: Some('f'),
                tags: Vec::new(),
            },
            DictTranslation {
                word: "кот".into(),
                gender: Some('m'),
                tags: Vec::new(),
            },
        ],
        example: None,
    }
}

fn entries() -> Vec<Entry> {
    vec![
        Entry {
            word: "cat".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: Some("ˈkæt".into()),
            gender: None,
            forms: vec![Form {
                text: "cats".into(),
                tags: vec!["plural".into()],
            }],
            senses: vec![translated()],
        },
        Entry {
            word: "ко́шка".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: None,
            gender: Some('f'),
            forms: vec![Form {
                text: "кошки".into(),
                tags: vec!["genitive".into()],
            }],
            senses: vec![Sense {
                gloss: "cat".into(),
                tags: Vec::new(),
                translations: Vec::new(),
                example: None,
            }],
        },
    ]
}

fn keys() -> BTreeMap<Vec<u8>, Vec<u32>> {
    let mut map: BTreeMap<Vec<u8>, Vec<u32>> = BTreeMap::new();
    for (namespace, word, id) in [
        (FROM_WORD, "cat", 0),
        (FROM_FORM, "cats", 0),
        (TO_WORD, "ко́шка", 1),
        (TO_FORM, "кошки", 1),
        (REVERSE, "ко́шка", 0),
        (REVERSE, "кот", 0),
    ] {
        map.entry(key(namespace, word)).or_default().push(id);
    }
    map
}

/// A pack directory with one dictionary component.
fn pack(root: &Path) -> InstalledPack {
    let dir = root.join("packs/en-ru/1.0.0");
    write(
        &dir.join("dict/en-ru"),
        ["en", "ru"],
        &entries(),
        &keys(),
        &["test".into()],
        None,
    )
    .unwrap();
    let manifest = Manifest {
        format: 1,
        info: PackInfo {
            id: "en-ru".into(),
            version: "1.0.0".into(),
            kind: PackKind::Languages,
            languages: vec!["en".into(), "ru".into()],
            description: None,
            sources: Vec::new(),
            components: vec![Component::Dictionary {
                from: "en".into(),
                to: "ru".into(),
                dir: "dict/en-ru".into(),
            }],
            requires: Vec::new(),
        },
        files: Vec::new(),
    };
    InstalledPack { manifest, dir }
}

fn engine(root: &Path) -> Engine {
    Engine::with_packs(InstalledPacks::new(vec![pack(root)]), Settings::default())
}

fn en() -> Lang {
    Lang::new("en")
}

fn ru() -> Lang {
    Lang::new("ru")
}

#[test]
fn a_word_is_answered_by_the_dictionary() {
    let dir = TempDir::new("word");
    let engine = engine(&dir.0);
    let answer = engine.translate("cat", None, &ru()).unwrap();
    assert_eq!(answer.route, Route::Dictionary);
    assert_eq!(answer.from, en());
    assert_eq!(answer.to, ru());
    assert_eq!(answer.output, "ко́шка, кот");
    assert_eq!(answer.dictionary.entries[0].word, "cat");
    assert!(!answer.dictionary.as_form);
    assert!(answer.dictionary.suggestions.is_empty());
}

#[test]
fn a_word_of_the_second_language_leads_back() {
    let dir = TempDir::new("reverse");
    let engine = engine(&dir.0);
    let answer = engine.translate("кошка", None, &en()).unwrap();
    assert_eq!(answer.route, Route::Dictionary);
    assert_eq!(answer.from, ru());
    assert_eq!(answer.output, "cat");
    assert_eq!(answer.dictionary.entries[0].word, "ко́шка");
    assert_eq!(answer.dictionary.reverse[0].word, "cat");
}

#[test]
fn an_inflected_form_finds_its_lemma() {
    let dir = TempDir::new("form");
    let engine = engine(&dir.0);
    let answer = engine.translate("cats", None, &ru()).unwrap();
    assert_eq!(answer.route, Route::Dictionary);
    assert!(answer.dictionary.as_form);
    assert_eq!(answer.dictionary.entries[0].word, "cat");
    assert_eq!(answer.output, "ко́шка, кот");
}

#[test]
fn a_misspelt_word_gets_a_correction() {
    let dir = TempDir::new("typo");
    let engine = engine(&dir.0);
    let answer = engine.translate("cta", Some(&en()), &ru()).unwrap();
    assert_eq!(answer.route, Route::Dictionary);
    assert_eq!(answer.output, "cat");
    assert_eq!(answer.dictionary.suggestions, ["cat"]);
    assert!(
        answer.notes[0].contains("did you mean"),
        "{:?}",
        answer.notes
    );
}

#[test]
fn a_sentence_without_a_model_says_what_is_missing() {
    let dir = TempDir::new("sentence");
    let engine = engine(&dir.0);
    let error = engine
        .translate("The cat sleeps on the windowsill.", Some(&en()), &ru())
        .unwrap_err();
    assert!(matches!(error, EngineError::NoPair { .. }), "{error}");
    assert_eq!(error.exit_code(), 3);
}

#[test]
fn other_refusals() {
    let dir = TempDir::new("refusals");
    let engine = engine(&dir.0);
    assert_eq!(
        engine
            .translate("   ", None, &ru())
            .unwrap_err()
            .to_string(),
        "nothing to translate"
    );
    assert!(matches!(
        engine.translate("123 456", None, &ru()),
        Err(EngineError::Undetectable)
    ));
    let same = engine.translate("Привет", None, &ru()).unwrap();
    assert_eq!(same.route, Route::Identical);
    assert_eq!(same.output, "Привет");
}

#[test]
fn text_in_the_target_language_turns_the_direction() {
    let dir = TempDir::new("turn");
    let engine = engine(&dir.0);
    // Russian words with Russian as the target are meant for English.
    assert_eq!(engine.turn_round("кошка", &ru()), Some(en()));
    // Words that are not in the target language keep the direction asked for.
    assert_eq!(engine.turn_round("cat", &ru()), None);
    assert_eq!(engine.turn_round("кошка", &en()), None);
    // Text without letters cannot be told.
    assert_eq!(engine.turn_round("123", &ru()), None);
}

#[test]
fn the_engine_can_be_shared_between_threads() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Engine>();
}
