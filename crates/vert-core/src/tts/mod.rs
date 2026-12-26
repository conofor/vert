//! Speech synthesis with Piper voices.
//!
//! A voice is a VITS model in ONNX format plus a JSON config (`voice.onnx` and
//! `voice.onnx.json`). Text is turned into phonemes by espeak-ng, phonemes into
//! ids with the voice's map, and the ids into waveforms by the model running in
//! ONNX Runtime.
//!
//! Both native parts are loaded on demand and nothing is linked into the
//! application: espeak-ng is opened with `dlopen` (see [`espeak`]) and ONNX
//! Runtime likewise (see [`onnx`]). A process that never synthesises speech
//! never touches either.

pub mod espeak;
pub mod onnx;
pub mod wav;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

/// Suffix that turns a voice model path into its config path.
pub const CONFIG_SUFFIX: &str = ".json";
/// Silence inserted between sentences, in seconds.
const SENTENCE_SILENCE: f32 = 0.2;

/// Errors of the speech synthesiser.
#[derive(Debug, thiserror::Error)]
pub enum TtsError {
    /// The voice model or its config file does not exist.
    #[error("voice not found: {}", path.display())]
    VoiceNotFound {
        /// The missing file.
        path: PathBuf,
    },
    /// The voice config is malformed.
    #[error("invalid voice config in {}: {message}", path.display())]
    InvalidConfig {
        /// The config file.
        path: PathBuf,
        /// What is wrong with it.
        message: String,
    },
    /// ONNX Runtime could not open the voice model.
    #[error("invalid voice model {}: {message}", path.display())]
    InvalidModel {
        /// The model file.
        path: PathBuf,
        /// What ONNX Runtime reported.
        message: String,
    },
    /// espeak-ng could not be found, loaded or initialised.
    #[error("espeak-ng is unavailable: {0}")]
    Espeak(String),
    /// ONNX Runtime could not be loaded.
    #[error("ONNX Runtime is unavailable: {0}")]
    Runtime(String),
    /// The model rejected the input or produced something unexpected.
    #[error("speech synthesis failed: {0}")]
    Synthesis(String),
}

/// Synthesised speech: mono, 32-bit float samples nominally in the range -1..1.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    /// Samples.
    pub samples: Vec<f32>,
    /// Samples per second.
    pub sample_rate: u32,
}

impl Audio {
    /// Duration of the audio.
    pub fn duration(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(
            self.samples.len() as f64 / f64::from(self.sample_rate.max(1)),
        )
    }

    /// Peak absolute sample value; 0.0 for silence.
    pub fn peak(&self) -> f32 {
        self.samples
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    }

    /// Appends `seconds` of silence.
    pub fn push_silence(&mut self, seconds: f32) {
        let count = (seconds * self.sample_rate as f32).round() as usize;
        self.samples.extend(std::iter::repeat_n(0.0, count));
    }
}

/// The parts of the voice config that are needed at run time.
#[derive(Debug, Clone, Deserialize)]
struct VoiceConfig {
    audio: AudioSection,
    #[serde(default)]
    espeak: EspeakSection,
    #[serde(default)]
    inference: Inference,
    phoneme_id_map: HashMap<String, Vec<i64>>,
    /// Character replacements applied to the raw phonemes, e.g. `ç` → `s`.
    #[serde(default)]
    phoneme_map: HashMap<String, String>,
    /// Vowel sequences that the voice was trained to treat as one phoneme.
    #[serde(default)]
    vowel_clusters: Vec<Vec<String>>,
    #[serde(default)]
    default_speaker_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct AudioSection {
    sample_rate: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct EspeakSection {
    #[serde(default)]
    voice: String,
}

/// Inference scales; the defaults are Piper's.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
struct Inference {
    noise_scale: f32,
    length_scale: f32,
    noise_w: f32,
}

impl Default for Inference {
    fn default() -> Self {
        Self {
            noise_scale: 0.667,
            length_scale: 1.0,
            noise_w: 0.8,
        }
    }
}

/// A loaded voice. It can be shared between threads: ONNX Runtime sessions are
/// thread-safe, and callers queue synthesis jobs anyway, one utterance at a time.
pub struct TtsVoice {
    session: onnx::Session,
    config: VoiceConfig,
    name: String,
    has_speaker_input: bool,
    /// Number of ids that are always present: the start marker, its pad and the end marker.
    marker_count: usize,
}

impl TtsVoice {
    /// Opens the voice model at `model` (`…/voice.onnx`), reading its config
    /// from the same path with [`CONFIG_SUFFIX`] appended.
    pub fn load(model: &Path) -> Result<Self, TtsError> {
        let mut config_path = model.to_path_buf();
        let extension = model
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_string();
        config_path.set_extension(format!("{extension}{CONFIG_SUFFIX}"));
        let config_text = std::fs::read(&config_path).map_err(|_| TtsError::VoiceNotFound {
            path: config_path.clone(),
        })?;
        let config: VoiceConfig =
            serde_json::from_slice(&config_text).map_err(|error| TtsError::InvalidConfig {
                path: config_path.clone(),
                message: error.to_string(),
            })?;
        for symbol in ["^", "$", "_"] {
            if !config.phoneme_id_map.contains_key(symbol) {
                return Err(TtsError::InvalidConfig {
                    path: config_path,
                    message: format!("the phoneme id map has no entry for `{symbol}`"),
                });
            }
        }
        if !model.is_file() {
            return Err(TtsError::VoiceNotFound {
                path: model.to_path_buf(),
            });
        }

        let session = open_session(model)?;
        let has_speaker_input = session.input_names().iter().any(|name| name == "sid");
        let name = model
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("voice")
            .to_string();
        let marker_count = config.phoneme_id_map["^"].len()
            + config.phoneme_id_map["_"].len()
            + config.phoneme_id_map["$"].len();
        Ok(Self {
            session,
            config,
            name,
            has_speaker_input,
            marker_count,
        })
    }

    /// The voice name, i.e. the file stem of the model.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The espeak-ng voice used for phonemisation, e.g. `ru`.
    pub fn language(&self) -> &str {
        &self.config.espeak.voice
    }

    /// Sample rate of the audio the model produces.
    pub fn sample_rate(&self) -> u32 {
        self.config.audio.sample_rate
    }

    /// Turns `text` into speech.
    pub fn synthesize(&self, text: &str) -> Result<Audio, TtsError> {
        let mut audio = Audio {
            samples: Vec::new(),
            sample_rate: self.sample_rate(),
        };
        let text = text.trim();
        if text.is_empty() {
            return Ok(audio);
        }
        let sentences = self.phonemes(text)?;
        for (index, phonemes) in sentences.iter().enumerate() {
            let ids = self.phoneme_ids(phonemes);
            if ids.len() <= self.marker_count {
                continue; // start and end markers only: nothing to say
            }
            if index > 0 {
                audio.push_silence(SENTENCE_SILENCE);
            }
            audio.samples.extend(run_model(
                &self.session,
                &self.config,
                self.has_speaker_input,
                &ids,
            )?);
        }
        Ok(audio)
    }

    /// Splits `text` into sentences of phonemes, the way Piper does. Each
    /// sentence is a sequence of phonemes; punctuation marks are pauses.
    pub fn phonemes(&self, text: &str) -> Result<Vec<Vec<String>>, TtsError> {
        let espeak = espeak::global().map_err(|error| TtsError::Espeak(error.to_string()))?;
        let _guard = espeak.lock();
        espeak
            .set_voice(&self.config.espeak.voice)
            .map_err(|error| TtsError::Espeak(error.to_string()))?;

        let mut sentences = Vec::new();
        let mut current: Vec<String> = Vec::new();
        for clause in espeak
            .clauses(text)
            .map_err(|error| TtsError::Espeak(error.to_string()))?
        {
            let mut phonemes = String::new();
            let mut chars = clause.phonemes.chars().peekable();
            while let Some(ch) = chars.next() {
                // Language switch flags surround foreign words, e.g. "(en)".
                if ch == '(' {
                    for rest in chars.by_ref() {
                        if rest == ')' {
                            break;
                        }
                    }
                    continue;
                }
                phonemes.push(ch);
            }
            // The punctuation stands in for the clause terminator as a pause marker.
            phonemes.push_str(clause.terminator_punctuation());
            if !clause.end_of_sentence() {
                phonemes.push(' ');
            }
            // Decompose accents into separate phonemes, then apply the voice's map.
            current.extend(phonemes.nfd().map(|ch| self.map_phoneme(ch)));
            if clause.end_of_sentence() {
                merge_vowel_clusters(&mut current, &self.config.vowel_clusters);
                sentences.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            merge_vowel_clusters(&mut current, &self.config.vowel_clusters);
            sentences.push(current);
        }
        Ok(sentences)
    }

    fn map_phoneme(&self, ch: char) -> String {
        let key = ch.to_string();
        self.config.phoneme_map.get(&key).cloned().unwrap_or(key)
    }

    /// Maps phonemes to model input ids: start marker, then every phoneme
    /// followed by a pad symbol, then the end marker.
    fn phoneme_ids(&self, phonemes: &[String]) -> Vec<i64> {
        let map = &self.config.phoneme_id_map;
        let pad = &map["_"];
        let mut ids = Vec::with_capacity(phonemes.len() * 2 + 4);
        ids.extend_from_slice(&map["^"]);
        ids.extend_from_slice(pad);
        for phoneme in phonemes {
            if let Some(phoneme_ids) = map.get(phoneme) {
                ids.extend_from_slice(phoneme_ids);
                ids.extend_from_slice(pad);
            }
        }
        ids.extend_from_slice(&map["$"]);
        ids
    }
}

/// Merges adjacent vowels that form a known cluster into one phoneme, taking
/// the longest match at every position.
fn merge_vowel_clusters(phonemes: &mut Vec<String>, clusters: &[Vec<String>]) {
    let Some(max_len) = clusters.iter().map(Vec::len).max() else {
        return;
    };
    let clusters: HashSet<String> = clusters.iter().map(|cluster| cluster.concat()).collect();
    let mut merged = Vec::with_capacity(phonemes.len());
    let mut i = 0;
    while i < phonemes.len() {
        let mut matched = 0;
        for n in (2..=max_len.min(phonemes.len() - i)).rev() {
            if clusters.contains(&phonemes[i..i + n].concat()) {
                matched = n;
                break;
            }
        }
        if matched == 0 {
            merged.push(phonemes[i].clone());
            i += 1;
        } else {
            merged.push(phonemes[i..i + matched].concat());
            i += matched;
        }
    }
    *phonemes = merged;
}

/// Runs the model on phoneme ids and returns the waveform: the elements of the
/// model's only output, whose last dimension holds the samples.
fn run_model(
    session: &onnx::Session,
    config: &VoiceConfig,
    has_speaker_input: bool,
    ids: &[i64],
) -> Result<Vec<f32>, TtsError> {
    let length = [ids.len() as i64];
    let scales = [
        config.inference.noise_scale,
        config.inference.length_scale,
        config.inference.noise_w,
    ];
    let speaker = [config.default_speaker_id.unwrap_or(0)];
    let mut inputs = vec![
        (
            "input",
            onnx::Tensor::Int64 {
                shape: vec![1, length[0]],
                data: ids,
            },
        ),
        (
            "input_lengths",
            onnx::Tensor::Int64 {
                shape: vec![1],
                data: &length,
            },
        ),
        (
            "scales",
            onnx::Tensor::Float {
                shape: vec![3],
                data: &scales,
            },
        ),
    ];
    if has_speaker_input {
        inputs.push((
            "sid",
            onnx::Tensor::Int64 {
                shape: vec![1],
                data: &speaker,
            },
        ));
    }
    session.run(&inputs).map_err(TtsError::Synthesis)
}

/// Opens the voice model in ONNX Runtime.
///
/// The session is tuned for interactive use with one short utterance at a time
/// (measured on a 60 MB voice with `tools/ort_diag.py`):
///
/// * memory patterns and memory reuse are off: computing them takes ONNX
///   Runtime many seconds on this kind of model, and they only pay off for
///   repeated runs of identically shaped inputs;
/// * graph optimisation is off: it saves less inference time than it costs at
///   load time;
/// * thread spinning is off: the workers sleep instead of burning CPU between
///   runs;
/// * two worker threads: nearly the CPU cost of a single thread at about 60 %
///   of its latency.
///
/// `VERT_TTS_DEBUG` prints the timings; `VERT_ORT_THREADS` overrides the
/// thread count for measurements.
fn open_session(model: &Path) -> Result<onnx::Session, TtsError> {
    let started = std::time::Instant::now();
    let runtime = onnx::runtime().map_err(TtsError::Runtime)?;
    let runtime_ms = started.elapsed().as_secs_f64() * 1000.0;
    let cpu_before = crate::stats::cpu_time();
    let threads = std::env::var("VERT_ORT_THREADS")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(2);
    let session = runtime
        .open_session(model, &onnx::SessionSettings { threads })
        .map_err(|message| TtsError::InvalidModel {
            path: model.to_path_buf(),
            message,
        })?;
    if std::env::var_os("VERT_TTS_DEBUG").is_some() {
        let session_ms = started.elapsed().as_secs_f64() * 1000.0 - runtime_ms;
        let cpu_ms = crate::stats::cpu_time()
            .zip(cpu_before)
            .map_or(0.0, |(after, before)| {
                (after - before).as_secs_f64() * 1000.0
            });
        eprintln!(
            "tts debug: ONNX Runtime {}, runtime load {runtime_ms:.0} ms, session {session_ms:.0} ms wall, {cpu_ms:.0} ms cpu, memory reuse {:?}",
            runtime.version(),
            onnx::memory_reuse_patch(),
        );
    }
    Ok(session)
}
