//! The translation engine: what the CLI and the window talk to.
//!
//! A request picks its route by shape. A word or a short phrase goes to the
//! dictionary, which knows the meanings, the genders and the inflections; a
//! sentence goes to the neural model, which runs on its own thread and is
//! dropped again after an idle timeout. When a provider is configured, it is
//! asked first and the offline engine is the fallback — the text never leaves
//! the machine unless the user asked for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::cloud::CloudProvider;
use crate::detect;
use crate::dict::{Entry, Index, keys};
use crate::lang::Lang;
use crate::packs::InstalledPacks;

/// How a translation was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    /// The word is in the dictionary.
    Dictionary,
    /// The neural model translated it.
    Model,
    /// A cloud provider translated it.
    Cloud,
    /// The text is already in the target language.
    Identical,
}

impl Route {
    /// A short name for people.
    pub fn name(self) -> &'static str {
        match self {
            Route::Dictionary => "dictionary",
            Route::Model => "offline model",
            Route::Cloud => "cloud",
            Route::Identical => "already in that language",
        }
    }
}

/// What the dictionary found for the input.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct DictionaryLookup {
    /// Entries in the language of the input.
    pub entries: Vec<Entry>,
    /// Entries of the other language that translate into the input word.
    pub reverse: Vec<Entry>,
    /// Whether the input was found as an inflected form of these entries.
    pub as_form: bool,
    /// Words one edit away, when nothing was found.
    pub suggestions: Vec<String>,
}

/// One answer of the engine.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Translation {
    /// The text that was given.
    pub input: String,
    /// The translation, or the dictionary's first meaning of a word.
    pub output: String,
    /// Source language.
    pub from: Lang,
    /// Target language.
    pub to: Lang,
    /// How the answer was made.
    pub route: Route,
    /// What the dictionary has to say about the input.
    pub dictionary: DictionaryLookup,
    /// Things worth telling the user, e.g. why the cloud was not used.
    pub notes: Vec<String>,
}

/// How the engine behaves.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Unload a translation model after this long without requests.
    pub model_idle: Duration,
    /// Unload a voice after this long without requests.
    pub voice_idle: Duration,
    /// Ask this cloud provider first (`deepl`, `openai`).
    pub cloud: Option<String>,
    /// Key of the cloud provider; the provider's usual variable is used otherwise.
    pub cloud_key: Option<String>,
    /// The voice pack preferred for a language, as `(language, pack id)`;
    /// a language without an entry speaks with its first voice in id order.
    pub voices: Vec<(String, String)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_idle: Duration::from_secs(45),
            voice_idle: Duration::from_secs(60),
            cloud: None,
            cloud_key: None,
            voices: Vec::new(),
        }
    }
}

/// Everything that can go wrong for a request.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The data directory holds no packs.
    #[error("no language pack is installed; run `vert lang add en-ru`")]
    NoPacks,
    /// Nothing installed covers the pair.
    #[error("no pack covers {from} → {to}")]
    NoPair { from: String, to: String },
    /// The text could not be attributed to a language.
    #[error("the language of the text is unclear; name it with `-f`")]
    Undetectable,
    /// There is nothing to translate.
    #[error("nothing to translate")]
    Empty,
    /// The dictionary files are broken.
    #[error("{0}")]
    Dictionary(#[from] crate::dict::DictError),
    /// The neural model failed.
    #[error("{0}")]
    Model(String),
    /// The packs could not be read.
    #[error("{0}")]
    Packs(#[from] vert_pack::PackError),
    /// This build has no neural model.
    #[error("this build has no neural translation")]
    NoModel,
}

impl EngineError {
    /// The exit code `vert` uses for this error.
    pub fn exit_code(&self) -> i32 {
        match self {
            EngineError::NoPacks | EngineError::NoPair { .. } => 3,
            _ => 4,
        }
    }
}

/// The engine: installed packs, open dictionaries, model threads, the voice.
pub struct Engine {
    packs: InstalledPacks,
    settings: Settings,
    dictionaries: Mutex<HashMap<PathBuf, Arc<Index>>>,
    #[cfg(feature = "mt")]
    models: Mutex<HashMap<(String, String), crate::mt::MtModel>>,
    #[cfg(feature = "tts")]
    voice: Mutex<Option<Arc<crate::speech::Speech>>>,
    cloud: Option<Box<dyn CloudProvider>>,
}

impl Engine {
    /// The engine over the installed packs of the user's data directory.
    pub fn new() -> Result<Self, EngineError> {
        Ok(Self::with_packs(
            InstalledPacks::open()?,
            Settings::default(),
        ))
    }

    /// The engine over the given packs.
    pub fn with_packs(packs: InstalledPacks, settings: Settings) -> Self {
        let cloud = match &settings.cloud {
            Some(name) => crate::cloud::provider(name, settings.cloud_key.as_deref()),
            None => None,
        };
        Self {
            packs,
            settings,
            dictionaries: Mutex::new(HashMap::new()),
            #[cfg(feature = "mt")]
            models: Mutex::new(HashMap::new()),
            #[cfg(feature = "tts")]
            voice: Mutex::new(None),
            cloud,
        }
    }

    /// The packs the engine works with.
    pub fn packs(&self) -> &InstalledPacks {
        &self.packs
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Every language the installed packs cover.
    pub fn languages(&self) -> Vec<String> {
        self.packs.languages()
    }

    /// The language of `text`, chosen among the installed ones; `None` when
    /// the text has no letters or the candidates cannot be told apart.
    pub fn detect_language(&self, text: &str) -> Option<Lang> {
        let languages = self.languages();
        let candidates: Vec<&str> = languages.iter().map(String::as_str).collect();
        detect::detect(text, &candidates).map(Lang::new)
    }

    /// The other way round for text that is already in `to`: when exactly one
    /// other language is installed, that one; otherwise `None`. Used while the
    /// source language is left to detection, so that text pasted in the target
    /// language is translated rather than handed back unchanged.
    pub fn turn_round(&self, text: &str, to: &Lang) -> Option<Lang> {
        if self.detect_language(text)? != *to {
            return None;
        }
        let mut others: Vec<String> = self
            .languages()
            .into_iter()
            .filter(|language| language.as_str() != to.code())
            .collect();
        if others.len() != 1 {
            return None;
        }
        Some(Lang::new(others.swap_remove(0)))
    }

    /// Every language an installed voice speaks.
    pub fn voice_languages(&self) -> Vec<String> {
        self.packs.voice_languages()
    }

    /// The installed voices that speak `language`, as `(pack id, name)`.
    pub fn voices(&self, language: &str) -> Vec<(String, String)> {
        self.packs
            .voices(language)
            .into_iter()
            .map(|(id, _)| (id.clone(), voice_name(&id)))
            .collect()
    }

    /// Translates `text` into `to`. Without `from`, the language is detected.
    pub fn translate(
        &self,
        text: &str,
        from: Option<&Lang>,
        to: &Lang,
    ) -> Result<Translation, EngineError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EngineError::Empty);
        }
        let from = match from {
            Some(language) => language.clone(),
            None => {
                let languages = self.packs.languages();
                if languages.is_empty() {
                    return Err(EngineError::NoPacks);
                }
                let candidates: Vec<&str> = languages.iter().map(String::as_str).collect();
                let detected =
                    detect::detect(text, &candidates).ok_or(EngineError::Undetectable)?;
                Lang::new(detected)
            }
        };
        let mut notes = Vec::new();
        if *to == from {
            return Ok(Translation {
                input: text.to_owned(),
                output: text.to_owned(),
                from,
                to: to.clone(),
                route: Route::Identical,
                dictionary: DictionaryLookup::default(),
                notes,
            });
        }

        // A word or a short phrase: the dictionary has the better answer, and
        // its entries are worth showing even when it does not.
        let lookup = if text.split_whitespace().count() <= 3 {
            self.lookup(text, &from, to)?
        } else {
            DictionaryLookup::default()
        };
        if !lookup.entries.is_empty() || !lookup.reverse.is_empty() {
            let output = first_meaning(&lookup, text);
            return Ok(Translation {
                input: text.to_owned(),
                output,
                from,
                to: to.clone(),
                route: Route::Dictionary,
                dictionary: lookup,
                notes,
            });
        }
        // A misspelt word: the correction is the better answer, and a neural
        // model would translate the typo instead of correcting it.
        if self.cloud.is_none()
            && let Some(suggestion) = lookup.suggestions.first()
        {
            let suggestion = suggestion.clone();
            notes.push(format!(
                "`{text}` is not in the dictionary; did you mean `{suggestion}`?"
            ));
            return Ok(Translation {
                input: text.to_owned(),
                output: suggestion,
                from,
                to: to.clone(),
                route: Route::Dictionary,
                dictionary: lookup,
                notes,
            });
        }

        // The cloud, when asked for; any failure keeps the answer offline.
        if let Some(cloud) = &self.cloud {
            match cloud.translate(text, from.code(), to.code()) {
                Ok(output) => {
                    return Ok(Translation {
                        input: text.to_owned(),
                        output,
                        from,
                        to: to.clone(),
                        route: Route::Cloud,
                        dictionary: lookup,
                        notes,
                    });
                }
                Err(error) => notes.push(format!(
                    "the cloud provider {} failed ({error}); translated offline",
                    cloud.name()
                )),
            }
        }

        let output = self.translate_model(text, &from, to)?;
        Ok(Translation {
            input: text.to_owned(),
            output,
            from,
            to: to.clone(),
            route: Route::Model,
            dictionary: lookup,
            notes,
        })
    }

    /// Looks `word` up in the dictionary alone.
    pub fn lookup(
        &self,
        word: &str,
        from: &Lang,
        to: &Lang,
    ) -> Result<DictionaryLookup, EngineError> {
        let Some(dir) = self.packs.dictionary(from.code(), to.code()) else {
            return Ok(DictionaryLookup::default());
        };
        let index = self.open_dictionary(&dir)?;
        let languages = &index.meta().languages;
        let first = languages
            .first()
            .is_some_and(|language| language == from.code());
        let (word_namespace, form_namespace) = if first {
            (keys::FROM_WORD, keys::FROM_FORM)
        } else {
            (keys::TO_WORD, keys::TO_FORM)
        };
        let mut entries = index.lookup(word_namespace, word)?;
        let mut as_form = false;
        if entries.is_empty() {
            entries = index.lookup(form_namespace, word)?;
            as_form = !entries.is_empty();
        }
        let reverse = if first {
            Vec::new()
        } else {
            index.lookup(keys::REVERSE, word)?
        };
        let suggestions = if entries.is_empty() && reverse.is_empty() {
            index.suggest(word)
        } else {
            Vec::new()
        };
        Ok(DictionaryLookup {
            entries,
            reverse,
            as_form,
            suggestions,
        })
    }

    /// The dictionary at `dir`, opened once and kept memory-mapped.
    fn open_dictionary(&self, dir: &Path) -> Result<Arc<Index>, EngineError> {
        let mut dictionaries = self
            .dictionaries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(index) = dictionaries.get(dir) {
            return Ok(Arc::clone(index));
        }
        let index = Arc::new(Index::open(dir)?);
        dictionaries.insert(dir.to_path_buf(), Arc::clone(&index));
        Ok(index)
    }

    /// Translates with the neural model of the direction.
    fn translate_model(&self, text: &str, from: &Lang, to: &Lang) -> Result<String, EngineError> {
        #[cfg(not(feature = "mt"))]
        {
            let _ = (text, from, to);
            Err(EngineError::NoModel)
        }
        #[cfg(feature = "mt")]
        {
            let dir = self
                .packs
                .translation(from.code(), to.code())
                .ok_or_else(|| EngineError::NoPair {
                    from: from.to_string(),
                    to: to.to_string(),
                })?;
            let model = {
                let mut models = self
                    .models
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                models
                    .entry((from.code().to_owned(), to.code().to_owned()))
                    .or_insert_with(|| {
                        crate::mt::MtModel::with_idle_timeout(dir, self.settings.model_idle)
                    })
                    .clone()
            };
            let output = model
                .translate(text)
                .map_err(|error| EngineError::Model(error.to_string()))?;
            Ok(post_edit(&output, text))
        }
    }

    /// Whether a model for its direction is loaded right now.
    pub fn model_loaded(&self, from: &Lang, to: &Lang) -> bool {
        #[cfg(feature = "mt")]
        {
            let models = self
                .models
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            models
                .get(&(from.code().to_owned(), to.code().to_owned()))
                .is_some_and(|model| model.is_loaded())
        }
        #[cfg(not(feature = "mt"))]
        {
            let _ = (from, to);
            false
        }
    }

    /// Starts loading the model of a direction in the background.
    pub fn warm_up_model(&self, from: &Lang, to: &Lang) {
        #[cfg(feature = "mt")]
        if let Some(dir) = self.packs.translation(from.code(), to.code()) {
            let mut models = self
                .models
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let model = models
                .entry((from.code().to_owned(), to.code().to_owned()))
                .or_insert_with(|| {
                    crate::mt::MtModel::with_idle_timeout(dir, self.settings.model_idle)
                });
            let _ = model.warm_up();
        }
        #[cfg(not(feature = "mt"))]
        {
            let _ = (from, to);
        }
    }

    /// Reads `text` in `language` aloud.
    #[cfg(feature = "tts")]
    pub fn speak(
        &self,
        language: &str,
        text: &str,
    ) -> Result<crate::tts::Audio, crate::speech::SpeechError> {
        // The guard is held only to find or create the speech service. Loading
        // a voice and synthesising take seconds, and `Speech` serialises that
        // work on its own state lock, so holding this mutex across the call
        // would freeze every thread that asks whether a voice is resident.
        let speech = {
            let mut voice = self
                .voice
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if voice.is_none() {
                *voice = Some(Arc::new(crate::speech::Speech::open(
                    self.packs.clone(),
                    self.settings.voice_idle,
                    self.settings.voices.clone(),
                )?));
            }
            Arc::clone(voice.as_ref().expect("just created"))
        };
        speech.synthesize(language, text)
    }

    /// Whether a voice is resident right now.
    #[cfg(feature = "tts")]
    pub fn voice_loaded(&self) -> bool {
        self.voice
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|speech| speech.is_loaded())
    }

    /// Unloads a voice and a model that have been idle, so that an idle
    /// application holds no large memory.
    pub fn release_idle(&self) {
        #[cfg(feature = "tts")]
        {
            let mut voice = self
                .voice
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(speech) = voice.as_ref()
                && speech.release_if_idle()
            {
                *voice = None;
            }
        }
    }
}

/// The name a voice pack is shown under: its id without the `voice-` prefix
/// and the language, e.g. `denis` for `voice-ru-denis`.
fn voice_name(id: &str) -> String {
    let name = id.strip_prefix("voice-").unwrap_or(id);
    match name.split_once('-') {
        Some((language, rest)) if !rest.is_empty() && language.len() <= 3 => rest.to_owned(),
        _ => name.to_owned(),
    }
}

/// The first line of an answer for a word: the first sense of the first
/// entry, and, when the entry of a word of the second language says nothing
/// that translates it, the first-language word that translates to it.
fn first_meaning(lookup: &DictionaryLookup, word: &str) -> String {
    if let Some(entry) = lookup.entries.first()
        && let Some(sense) = entry.senses.first()
    {
        if entry.lang == 0 {
            let translations = sense
                .translations
                .iter()
                .map(|translation| translation.word.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if !translations.is_empty() {
                return translations;
            }
        } else {
            // The gloss of such an entry is its translation into the first
            // language, as "night, nighttime"; what stands in brackets explains
            // rather than translates, and is left out.
            let gloss = sense.gloss.split(" (").next().unwrap_or("").trim();
            if !gloss.is_empty() {
                return gloss.to_owned();
            }
        }
        if !sense.gloss.is_empty() {
            return sense.gloss.clone();
        }
        if entry.lang == 0 {
            return entry.word.clone();
        }
    }
    // A word of the second language that has no entry of its own, or none
    // that says what it is: of the first-language words that translate to it,
    // the first of which it is itself the first translation, as "pen" is of
    // "ручка", before "arm", which translates "рука" first.
    let plain = crate::dict::unaccented(word).to_lowercase();
    let leads = |entry: &Entry| {
        entry
            .senses
            .first()
            .and_then(|sense| sense.translations.first())
            .is_some_and(|first| crate::dict::unaccented(&first.word).to_lowercase() == plain)
    };
    lookup
        .reverse
        .iter()
        .find(|entry| leads(entry))
        .or(lookup.reverse.first())
        // With nothing to translate it, the word itself.
        .or(lookup.entries.first())
        .map(|entry| entry.word.clone())
        .unwrap_or_default()
}

/// The model likes to begin an answer with the dash of a dialogue line even
/// when the source has none; the dash is only kept when the source has one.
#[cfg(feature = "mt")]
fn post_edit(output: &str, input: &str) -> String {
    let mut text = output.trim();
    let input_has_dash = input.trim_start().starts_with(['-', '—', '–']);
    if !input_has_dash {
        loop {
            let rest = ["- ", "— ", "– "]
                .iter()
                .find_map(|prefix| text.strip_prefix(prefix));
            match rest {
                Some(rest) => text = rest.trim_start(),
                None => break,
            }
        }
    }
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "mt")]
    fn dialogue_dash_is_dropped_only_when_the_source_has_none() {
        assert_eq!(post_edit("- Здравствуйте!", "Hello!"), "Здравствуйте!");
        assert_eq!(post_edit("— Привет", "Hello"), "Привет");
        assert_eq!(post_edit("- - Привет", "Hello"), "Привет");
        assert_eq!(post_edit("- Привет", "- Hello"), "- Привет");
        assert_eq!(post_edit("Привет", "Hello"), "Привет");
    }

    #[test]
    fn first_meaning_of_a_translation() {
        use crate::dict::{Pos, Sense, Translation as DictTranslation};
        let entry = Entry {
            word: "cat".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: None,
            gender: None,
            forms: Vec::new(),
            senses: vec![Sense {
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
            }],
        };
        let lookup = DictionaryLookup {
            entries: vec![entry],
            ..Default::default()
        };
        assert_eq!(first_meaning(&lookup, ""), "ко́шка, кот");

        let russian = Entry {
            word: "ко́шка".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: None,
            gender: Some('f'),
            forms: Vec::new(),
            senses: vec![Sense {
                gloss: "cat".into(),
                tags: Vec::new(),
                translations: Vec::new(),
                example: None,
            }],
        };
        let lookup = DictionaryLookup {
            entries: vec![russian],
            ..Default::default()
        };
        assert_eq!(first_meaning(&lookup, ""), "cat");

        let cat = Entry {
            word: "cat".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: None,
            gender: None,
            forms: Vec::new(),
            senses: Vec::new(),
        };
        let lookup = DictionaryLookup {
            entries: vec![lookup.entries[0].clone()],
            reverse: vec![cat],
            ..Default::default()
        };
        assert_eq!(first_meaning(&lookup, ""), "cat");
    }

    #[test]
    fn the_entry_of_a_word_wins_over_the_words_that_translate_to_it() {
        use crate::dict::{Pos, Sense};
        // "собака" is dog; that the at sign is nicknamed after it in Russian
        // must not make "at sign" the answer.
        let entry = Entry {
            word: "собака".into(),
            lang: 1,
            pos: Pos::Noun,
            ipa: None,
            gender: Some('f'),
            forms: Vec::new(),
            senses: vec![Sense {
                gloss: "dog".into(),
                tags: Vec::new(),
                translations: Vec::new(),
                example: None,
            }],
        };
        let at_sign = Entry {
            word: "at sign".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: None,
            gender: None,
            forms: Vec::new(),
            senses: Vec::new(),
        };
        let lookup = DictionaryLookup {
            entries: vec![entry],
            reverse: vec![at_sign.clone()],
            ..Default::default()
        };
        assert_eq!(first_meaning(&lookup, ""), "dog");

        // What explains in brackets is left out of the answer.
        let lookup = DictionaryLookup {
            entries: vec![Entry {
                senses: vec![Sense {
                    gloss: "night, nighttime (the time after sundown)".into(),
                    ..crate::dict::Sense {
                        gloss: String::new(),
                        tags: Vec::new(),
                        translations: Vec::new(),
                        example: None,
                    }
                }],
                ..lookup.entries[0].clone()
            }],
            ..lookup
        };
        assert_eq!(first_meaning(&lookup, ""), "night, nighttime");

        // An entry that says nothing gives way to the words that translate to
        // it: to the one of which it is the first translation, not the first
        // in line. "Ручка" is the first translation of "pen" and only a
        // diminutive among those of "arm".
        let arm = Entry {
            word: "arm".into(),
            lang: 0,
            pos: Pos::Noun,
            ipa: None,
            gender: None,
            forms: Vec::new(),
            senses: vec![Sense {
                gloss: "The upper limb.".into(),
                tags: Vec::new(),
                translations: vec![crate::dict::Translation {
                    word: "рука́".into(),
                    gender: Some('f'),
                    tags: Vec::new(),
                }],
                example: None,
            }],
        };
        let pen = Entry {
            word: "pen".into(),
            senses: vec![Sense {
                translations: vec![crate::dict::Translation {
                    word: "ру́чка".into(),
                    gender: Some('f'),
                    tags: Vec::new(),
                }],
                ..arm.senses[0].clone()
            }],
            ..arm.clone()
        };
        let lookup = DictionaryLookup {
            entries: vec![Entry {
                senses: Vec::new(),
                ..lookup.entries[0].clone()
            }],
            reverse: vec![arm.clone(), pen.clone()],
            ..Default::default()
        };
        assert_eq!(first_meaning(&lookup, "ручка"), "pen");
        let lookup = DictionaryLookup {
            reverse: vec![arm.clone()],
            ..lookup
        };
        assert_eq!(first_meaning(&lookup, "ручка"), "arm");
        // With nothing at all, the word itself.
        let lookup = DictionaryLookup {
            reverse: Vec::new(),
            ..lookup
        };
        assert_eq!(first_meaning(&lookup, ""), "собака");
    }
}
