//! The dictionary format through its public API: writing, opening, looking up.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vert_core::dict::keys::{FROM_FORM, FROM_WORD, REVERSE, TO_FORM, TO_WORD, key};
use vert_core::dict::{
    DictError, Entry, Example, Form, Index, Meta, Pos, Sense, Translation, write,
};

/// A directory that removes itself when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("vert-dict-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn plain(gloss: &str) -> Sense {
    Sense {
        gloss: gloss.into(),
        tags: Vec::new(),
        translations: Vec::new(),
        example: None,
    }
}

fn translated(gloss: &str, words: &[(&str, Option<char>)]) -> Sense {
    Sense {
        gloss: gloss.into(),
        tags: Vec::new(),
        translations: words
            .iter()
            .map(|(word, gender)| Translation {
                word: (*word).into(),
                gender: *gender,
                tags: Vec::new(),
            })
            .collect(),
        example: None,
    }
}

fn form(text: &str, tags: &[&str]) -> Form {
    Form {
        text: text.into(),
        tags: tags.iter().map(|tag| (*tag).into()).collect(),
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
            forms: vec![form("cats", &["plural"])],
            senses: vec![
                translated(
                    "A small feline.",
                    &[("ко́шка", Some('f')), ("кот", Some('m'))],
                )
                .with_example("The cat sleeps.", Some("Кошка спит.")),
            ],
        },
        Entry {
            word: "deal".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: None,
            gender: None,
            forms: vec![form("deals", &["plural"])],
            senses: vec![
                translated("An agreement.", &[("сде́лка", Some('f'))]),
                translated("A business matter.", &[("де́ло", Some('n'))]),
            ],
        },
        Entry {
            word: "ко́шка".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: Some("ˈkoʂkə".into()),
            gender: Some('f'),
            forms: vec![form("кошки", &["genitive", "singular"])],
            senses: vec![plain("A domestic feline.")],
        },
        Entry {
            word: "дело".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: Some("ˈdʲeɫə".into()),
            gender: Some('n'),
            forms: vec![form("дела", &["genitive", "singular"])],
            senses: vec![plain("affair, matter"), plain("work, business")],
        },
    ]
}

trait WithExample {
    fn with_example(self, text: &str, translation: Option<&str>) -> Self;
}

impl WithExample for Sense {
    fn with_example(mut self, text: &str, translation: Option<&str>) -> Self {
        self.example = Some(Example {
            text: text.into(),
            translation: translation.map(str::to_owned),
        });
        self
    }
}

fn keys() -> BTreeMap<Vec<u8>, Vec<u32>> {
    let mut map: BTreeMap<Vec<u8>, Vec<u32>> = BTreeMap::new();
    let mut add = |namespace: u8, word: &str, id: u32| {
        map.entry(key(namespace, word)).or_default().push(id);
    };
    add(FROM_WORD, "cat", 0);
    add(FROM_WORD, "deal", 1);
    add(FROM_FORM, "cats", 0);
    add(FROM_FORM, "deals", 1);
    add(REVERSE, "ко́шка", 0);
    add(REVERSE, "кот", 0);
    add(REVERSE, "сде́лка", 1);
    add(REVERSE, "де́ло", 1);
    add(TO_WORD, "ко́шка", 2);
    add(TO_WORD, "дело", 3);
    add(TO_FORM, "кошки", 2);
    add(TO_FORM, "дела", 3);
    map
}

fn build(dir: &Path) -> Meta {
    let mut keys = keys();
    // a few more keys so that completion has something to order
    for (index, word) in ["car", "card", "care", "careful"].iter().enumerate() {
        keys.entry(key(FROM_WORD, word))
            .or_default()
            .push(1 - (index % 2) as u32);
    }
    write(
        dir,
        ["en", "ru"],
        &entries(),
        &keys,
        &["test data".into()],
        Some("2026-12-23".into()),
    )
    .unwrap()
}

#[test]
fn write_open_lookup() {
    let dir = TempDir::new("lookup");
    let meta = build(&dir.0);
    assert_eq!(meta.entries, 4);
    assert_eq!(meta.keys, 16);
    assert_eq!(meta.languages, ["en", "ru"]);
    assert_eq!(meta.format, 1);

    let index = Index::open(&dir.0).unwrap();
    assert_eq!(index.len(), 4);
    assert_eq!(index.meta(), &meta);
    assert!(!index.is_empty());

    // Head word of the first language; spelling does not matter.
    let cat = index.lookup(FROM_WORD, "Cat!").unwrap();
    assert_eq!(cat.len(), 1);
    assert_eq!(cat[0].word, "cat");
    assert_eq!(cat[0].ipa.as_deref(), Some("ˈkæt"));
    assert_eq!(cat[0].senses[0].translations[0].word, "ко́шка");
    assert_eq!(cat[0].senses[0].translations[0].gender, Some('f'));
    assert_eq!(
        cat[0].senses[0]
            .example
            .as_ref()
            .unwrap()
            .translation
            .as_deref(),
        Some("Кошка спит.")
    );

    // Inflected form of the first language.
    let cats = index.lookup(FROM_FORM, "cats").unwrap();
    assert_eq!(cats.len(), 1);
    assert_eq!(cats[0].word, "cat");
    assert_eq!(cats[0].forms, [form("cats", &["plural"])]);

    // Head word of the second language, typed without stress marks.
    let koshka = index.lookup(TO_WORD, "кошка").unwrap();
    assert_eq!(koshka.len(), 1);
    assert_eq!(koshka[0].word, "ко́шка");
    assert_eq!(koshka[0].lang, 1);
    assert_eq!(koshka[0].gender, Some('f'));
    assert_eq!(koshka[0].senses[0].gloss, "A domestic feline.");

    // An inflected form of the second language.
    let dela = index.lookup(TO_FORM, "дела").unwrap();
    assert_eq!(dela.len(), 1);
    assert_eq!(dela[0].word, "дело");

    // A translation leads back to the entry it translates.
    let deal = index.lookup(REVERSE, "дело").unwrap();
    assert_eq!(deal.len(), 1);
    assert_eq!(deal[0].word, "deal");
    assert_eq!(deal[0].senses[1].translations[0].word, "де́ло");

    // Missing words are simply absent.
    assert!(index.lookup(FROM_WORD, "dog").unwrap().is_empty());
    assert!(index.ids(TO_WORD, "dog").unwrap().is_empty());
    assert!(!index.contains(FROM_WORD, "dog"));
    assert!(index.contains(FROM_WORD, "CAT"));
    assert!(index.entry(4).is_err());
}

#[test]
fn suggestions_and_completion() {
    let dir = TempDir::new("suggest");
    build(&dir.0);
    let index = Index::open(&dir.0).unwrap();

    // Swapped, extra, missing and wrong letters.
    assert_eq!(index.suggest("cta"), ["cat"]);
    assert_eq!(index.suggest("caat"), ["cat"]);
    assert!(index.suggest("ca").contains(&"cat".to_owned()));
    assert!(index.suggest("cet").contains(&"cat".to_owned()));
    // A Russian typo finds the head word with its spelling.
    assert_eq!(index.suggest("кошк"), ["ко́шка"]);
    assert!(index.suggest("деело").contains(&"дело".to_owned()));
    // A typo of a form suggests the lemma.
    assert_eq!(index.suggest("ctas"), ["cat"]);
    // Nothing close: nothing suggested.
    assert!(index.suggest("zzzzzz").is_empty());

    assert_eq!(
        index.complete(FROM_WORD, "ca", 10),
        ["car", "card", "care", "careful", "cat"]
    );
    assert_eq!(index.complete(FROM_WORD, "ca", 2), ["car", "card"]);
    assert_eq!(index.complete(TO_WORD, "де", 10), ["дело"]);
    assert!(index.complete(FROM_WORD, "xyz", 10).is_empty());
}

#[test]
fn damaged_files_are_reported() {
    let dir = TempDir::new("damaged");
    build(&dir.0);
    let copy = dir.0.join("copy");
    let copy_all = |name: &str| {
        let _ = fs::remove_dir_all(&copy);
        fs::create_dir_all(&copy).unwrap();
        for entry in fs::read_dir(&dir.0).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), copy.join(entry.file_name())).unwrap();
            }
        }
        name.to_owned()
    };

    // Truncated offsets.
    let name = copy_all("offsets.bin");
    let mut offsets = fs::read(copy.join(&name)).unwrap();
    offsets.truncate(offsets.len() - 3);
    fs::write(copy.join(&name), offsets).unwrap();
    assert!(matches!(Index::open(&copy), Err(DictError::Corrupt { .. })));

    // Garbage where the keys should be.
    let name = copy_all("keys.fst");
    fs::write(copy.join(&name), b"this is not a finite-state transducer").unwrap();
    assert!(matches!(Index::open(&copy), Err(DictError::Corrupt { .. })));

    // A format from the future.
    let name = copy_all("meta.json");
    let meta = fs::read_to_string(copy.join(&name)).unwrap();
    fs::write(
        copy.join(&name),
        meta.replace("\"format\": 1", "\"format\": 2"),
    )
    .unwrap();
    assert!(matches!(
        Index::open(&copy),
        Err(DictError::UnsupportedFormat { found: 2 })
    ));

    // A list that points past the end of the lists file is found on lookup.
    let name = copy_all("lists.bin");
    fs::write(copy.join(&name), [0u8; 4]).unwrap();
    let index = Index::open(&copy).unwrap();
    assert!(index.lookup(FROM_WORD, "deal").is_err());
}

#[test]
fn writer_refuses_keys_without_entries() {
    let dir = TempDir::new("invalid");
    let mut keys = keys();
    keys.entry(key(FROM_WORD, "ghost")).or_default().push(99);
    let error = write(&dir.0, ["en", "ru"], &entries(), &keys, &[], None).unwrap_err();
    assert!(matches!(error, DictError::Invalid(_)), "{error}");
    let expected = std::path::Path::new("ghost");
    assert!(!expected.exists() && !dir.0.join("meta.json").exists());
}
