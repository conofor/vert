//! The speech service: the voice of a language, loaded on the first request
//! and dropped after an idle timeout so that an idle application keeps no
//! voice in memory.
//!
//! Which voice is used is decided by the installed packs: the first voice pack
//! of the language, in id order. The native parts — ONNX Runtime and espeak-ng
//! — come from the installed `tts-runtime` pack, never from the system.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::packs::InstalledPacks;
use crate::tts::{Audio, TtsVoice, espeak, onnx};

/// What can go wrong with speech.
#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    /// The pack with the native libraries is not installed.
    #[error("the speech runtime is not installed; run `vert lang add tts-runtime`")]
    NoRuntime,
    /// No voice of the language is installed.
    #[error("no voice for {0} is installed; install one with `vert lang add voice-{0}-…`")]
    NoVoice(String),
    /// The voice failed.
    #[error(transparent)]
    Synthesis(#[from] crate::tts::TtsError),
}

/// Reads text aloud with the installed voices.
pub struct Speech {
    packs: InstalledPacks,
    /// The voice pack preferred for each language, by id.
    voices: Vec<(String, String)>,
    onnxruntime: PathBuf,
    espeak_library: PathBuf,
    espeak_data: PathBuf,
    idle: Duration,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    loaded: Option<Loaded>,
}

struct Loaded {
    language: String,
    voice: TtsVoice,
    used: Instant,
}

impl Speech {
    /// The speech runtime of `packs`; voices are loaded later, per language.
    /// `voices` names the preferred voice pack of a language, as `(language,
    /// pack id)`; a language without an entry gets its first voice in id order.
    pub fn open(
        packs: InstalledPacks,
        idle: Duration,
        voices: Vec<(String, String)>,
    ) -> Result<Self, SpeechError> {
        let paths = packs.tts_paths();
        let (Some(onnxruntime), Some(espeak_library), Some(espeak_data)) =
            (paths.onnxruntime, paths.espeak_library, paths.espeak_data)
        else {
            return Err(SpeechError::NoRuntime);
        };
        Ok(Self {
            packs,
            voices,
            onnxruntime,
            espeak_library,
            espeak_data,
            idle,
            state: Mutex::new(State::default()),
        })
    }

    /// The languages a voice is installed for.
    pub fn languages(&self) -> Vec<String> {
        self.packs.voice_languages()
    }

    /// Whether a voice is resident right now. Never waits for a synthesis in
    /// progress: a busy state counts as loaded, which is what the caller wants
    /// to know anyway.
    pub fn is_loaded(&self) -> bool {
        match self.state.try_lock() {
            Ok(state) => state.loaded.is_some(),
            Err(_) => true,
        }
    }

    /// Reads `text` in `language`.
    pub fn synthesize(&self, language: &str, text: &str) -> Result<Audio, SpeechError> {
        let mut state = self.lock();
        let wrong_voice = state
            .loaded
            .as_ref()
            .is_none_or(|loaded| loaded.language != language);
        if wrong_voice {
            state.loaded = None;
            let voice = self.load_voice(language)?;
            state.loaded = Some(Loaded {
                language: language.to_owned(),
                voice,
                used: Instant::now(),
            });
        }
        let loaded = state.loaded.as_mut().expect("loaded above");
        loaded.used = Instant::now();
        Ok(loaded.voice.synthesize(text)?)
    }

    /// Drops the voice when it has not been used for the idle timeout; returns
    /// whether one was dropped. A synthesis in progress keeps the voice: the
    /// state lock is not waited for.
    pub fn release_if_idle(&self) -> bool {
        let Ok(mut state) = self.state.try_lock() else {
            return false;
        };
        let idle = state
            .loaded
            .as_ref()
            .is_some_and(|loaded| loaded.used.elapsed() >= self.idle);
        if idle {
            state.loaded = None;
            crate::stats::release_free_memory();
        }
        idle
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn load_voice(&self, language: &str) -> Result<TtsVoice, SpeechError> {
        let preferred = self
            .voices
            .iter()
            .find(|(spoken, _)| spoken == language)
            .map(|(_, pack)| pack.as_str());
        let dir = self
            .packs
            .voice(language, preferred)
            .ok_or_else(|| SpeechError::NoVoice(language.to_owned()))?;
        // The native libraries come from the runtime pack, so that a machine
        // with no espeak-ng or ONNX Runtime installed can still speak.
        espeak::global_at(&self.espeak_library, Some(&self.espeak_data))
            .map_err(|error| crate::tts::TtsError::Espeak(error.to_string()))?;
        onnx::runtime_at(&self.onnxruntime).map_err(crate::tts::TtsError::Runtime)?;
        let model = find_model(&dir).ok_or_else(|| SpeechError::NoVoice(language.to_owned()))?;
        Ok(TtsVoice::load(&model)?)
    }
}

/// The ONNX model of a voice directory.
fn find_model(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    entries.flatten().map(|entry| entry.path()).find(|path| {
        path.extension()
            .is_some_and(|extension| extension == "onnx")
            && path.is_file()
    })
}
