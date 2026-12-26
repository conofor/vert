//! espeak-ng, opened at run time with `dlopen`.
//!
//! espeak-ng keeps process-global state, so there is one [`Espeak`] per process
//! behind [`global`], and every sequence of calls must hold the mutex returned
//! by [`Espeak::lock`]. Nothing from espeak-ng is linked into the application:
//! the library is looked up when the first text is phonemised.

use std::borrow::Cow;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use libloading::Library;

/// Library file names to try, most specific first.
const LIBRARY_NAMES: &[&str] = if cfg!(target_os = "macos") {
    &["libespeak-ng.dylib"]
} else if cfg!(target_os = "windows") {
    &["espeak-ng.dll"]
} else {
    &["libespeak-ng.so.1", "libespeak-ng.so"]
};

/// Libraries that espeak-ng depends on. They are opened by absolute path before
/// espeak-ng itself, so that all of them can live outside the loader's search
/// path (as they do in a language pack).
const DEPENDENCIES: &[&str] = if cfg!(target_os = "linux") {
    &["libpcaudio.so.0", "libsonic.so.0"]
} else {
    &[]
};

/// `espeak_AUDIO_OUTPUT_SYNCHRONOUS`: return phonemes, play nothing.
const AUDIO_OUTPUT_SYNCHRONOUS: std::ffi::c_int = 2;
/// `espeakCHARS_AUTO`: UTF-8 text.
const CHARS_AUTO: std::ffi::c_int = 0;
/// `espeakPHONEMES_IPA`: report phonemes as IPA characters.
const PHONEMES_IPA: std::ffi::c_int = 0x02;

/// Something went wrong in espeak-ng.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct EspeakError(String);

type Initialize = unsafe extern "C" fn(
    std::ffi::c_int,
    std::ffi::c_int,
    *const std::ffi::c_char,
    std::ffi::c_int,
) -> std::ffi::c_int;
type SetVoiceByName = unsafe extern "C" fn(*const std::ffi::c_char) -> std::ffi::c_int;
type TextToPhonemes = unsafe extern "C" fn(
    *mut *const std::ffi::c_void,
    std::ffi::c_int,
    std::ffi::c_int,
) -> *const std::ffi::c_char;

struct Api {
    set_voice_by_name: SetVoiceByName,
    text_to_phonemes: TextToPhonemes,
}

/// The loaded espeak-ng library.
pub struct Espeak {
    api: Api,
    _library: Library,
    _dependencies: Vec<Library>,
}

/// One clause (text up to a punctuation mark) as phonemes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clause {
    /// IPA phonemes of the clause.
    pub phonemes: String,
    /// Punctuation that ends the clause: `.`, `!` and `?` end a sentence, a
    /// comma is a short pause inside one, `'\0'` means there is none.
    pub punctuation: char,
}

impl Clause {
    /// Whether this clause ends a sentence.
    pub fn end_of_sentence(&self) -> bool {
        matches!(self.punctuation, '.' | '!' | '?' | '…')
    }

    /// The punctuation as it is put into the phoneme stream as a pause marker;
    /// empty when the clause ends without punctuation.
    pub fn terminator_punctuation(&self) -> &'static str {
        match self.punctuation {
            '.' => ".",
            '!' => "!",
            '?' => "?",
            ',' => ",",
            ':' => ":",
            ';' => ";",
            '…' => "…",
            _ => "",
        }
    }
}

/// Splits `text` into sentences, keeping the punctuation that ends each one.
///
/// The clause terminator of espeak-ng's own API is a Debian patch, not part of
/// upstream espeak-ng, so the sentence boundaries are found here: the clauses
/// inside a sentence become short pauses, the end of a sentence a full stop.
fn split_sentences(text: &str) -> Vec<(&str, Option<char>)> {
    let mut sentences = Vec::new();
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        if matches!(ch, '.' | '!' | '?' | '…') {
            let end = index + ch.len_utf8();
            let sentence = text[start..end].trim();
            if !sentence.is_empty() {
                sentences.push((sentence, Some(ch)));
            }
            start = end;
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        sentences.push((tail, None));
    }
    sentences
}

/// A place where espeak-ng may be installed.
struct Location {
    /// The library; a bare file name means "let the system loader find it".
    library: PathBuf,
    /// The data directory (`espeak-ng-data`); `None` lets espeak-ng use its default.
    data_dir: Option<PathBuf>,
}

/// Candidate installations, most specific first.
fn locations() -> Vec<Location> {
    let mut out: Vec<Location> = Vec::new();
    let env_path = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let names = |dir: Option<&Path>| -> Vec<PathBuf> {
        LIBRARY_NAMES
            .iter()
            .map(|name| dir.map_or_else(|| PathBuf::from(name), |dir| dir.join(name)))
            .collect()
    };

    // Explicit settings win.
    if let Some(library) = env_path("VERT_ESPEAK_LIB") {
        let data_dir = env_path("VERT_ESPEAK_DATA")
            .or_else(|| library.parent().map(|dir| dir.join("espeak-ng-data")))
            .filter(|dir| dir.is_dir());
        out.push(Location { library, data_dir });
    }
    if let Some(data_dir) = env_path("VERT_ESPEAK_DATA").filter(|dir| dir.is_dir()) {
        out.extend(
            names(data_dir.parent())
                .into_iter()
                .map(|library| Location {
                    library,
                    data_dir: Some(data_dir.clone()),
                }),
        );
    }
    // The shared component that the application installs together with voices.
    if let Some(shared) = env_path("VERT_DATA_DIR").map(|dir| dir.join("packs").join("shared")) {
        let data_dir = shared.join("espeak-ng-data");
        if data_dir.is_dir() {
            out.extend(
                names(Some(&shared.join("espeak-ng")))
                    .into_iter()
                    .map(|library| Location {
                        library,
                        data_dir: Some(data_dir.clone()),
                    }),
            );
        }
    }
    // espeak-ng's own convention: the variable holds the directory that contains `espeak-ng-data`.
    if let Some(root) = env_path("ESPEAK_DATA_PATH") {
        for data_dir in [root.clone(), root.join("espeak-ng-data")] {
            if data_dir.join("phondata").is_file() {
                out.extend(
                    names(data_dir.parent())
                        .into_iter()
                        .map(|library| Location {
                            library,
                            data_dir: Some(data_dir.clone()),
                        }),
                );
            }
        }
    }
    // The development sysroot inside the project.
    if let Some(root) = env_path("VERT_ROOT") {
        let lib_dir = root
            .join(".sysroot")
            .join("usr")
            .join("lib")
            .join("x86_64-linux-gnu");
        let data_dir = lib_dir.join("espeak-ng-data");
        if data_dir.is_dir() {
            out.extend(names(Some(&lib_dir)).into_iter().map(|library| Location {
                library,
                data_dir: Some(data_dir.clone()),
            }));
        }
    }
    // System packages.
    let system_dirs = [
        PathBuf::from("/usr/lib/x86_64-linux-gnu"),
        PathBuf::from("/usr/lib/aarch64-linux-gnu"),
        PathBuf::from("/usr/lib"),
        PathBuf::from("/usr/local/lib"),
        PathBuf::from("/usr/libexec"),
    ];
    for dir in system_dirs {
        let data_dir = dir.join("espeak-ng-data");
        if data_dir.join("phondata").is_file() {
            out.extend(names(Some(&dir)).into_iter().map(|library| Location {
                library,
                data_dir: Some(data_dir.clone()),
            }));
        }
    }
    // Last resort: whatever the system loader and espeak-ng's default give us.
    out.extend(names(None).into_iter().map(|library| Location {
        library,
        data_dir: None,
    }));
    out
}

impl Espeak {
    /// Opens the library and initialises espeak-ng with the data directory.
    pub fn load(library: &Path, data_dir: Option<&Path>) -> Result<Self, EspeakError> {
        let open = |path: &Path| {
            unsafe { Library::new(path) }
                .map_err(|error| EspeakError(format!("{}: {error}", path.display())))
        };

        let mut dependencies = Vec::new();
        for name in DEPENDENCIES {
            let path = library.with_file_name(name);
            if path.is_file() {
                dependencies.push(open(&path)?);
            }
        }
        let library_file = open(library)?;

        // SAFETY: the symbols are looked up by name and only called if they were found.
        unsafe {
            let initialize = *library_file
                .get::<Initialize>(b"espeak_Initialize\0")
                .map_err(|error| EspeakError(format!("espeak_Initialize: {error}")))?;
            let set_voice_by_name = *library_file
                .get::<SetVoiceByName>(b"espeak_SetVoiceByName\0")
                .map_err(|error| EspeakError(format!("espeak_SetVoiceByName: {error}")))?;
            let text_to_phonemes = *library_file
                .get::<TextToPhonemes>(b"espeak_TextToPhonemes\0")
                .map_err(|error| EspeakError(format!("espeak_TextToPhonemes: {error}")))?;

            let data_dir = match data_dir {
                Some(dir) => Some(
                    CString::new(dir.to_string_lossy().as_bytes())
                        .map_err(|_| EspeakError("the data directory path is not valid".into()))?,
                ),
                None => None,
            };
            // SAFETY: plain C call with a valid or null path; returns the sample rate or -1.
            let sample_rate = initialize(
                AUDIO_OUTPUT_SYNCHRONOUS,
                0,
                data_dir
                    .as_ref()
                    .map_or(std::ptr::null(), |dir| dir.as_ptr()),
                0,
            );
            if sample_rate < 0 {
                let shown_dir = data_dir
                    .as_ref()
                    .map_or_else(|| Cow::Borrowed("<default>"), |dir| dir.to_string_lossy());
                return Err(EspeakError(format!(
                    "espeak_Initialize failed (data directory: {shown_dir})"
                )));
            }

            Ok(Self {
                api: Api {
                    set_voice_by_name,
                    text_to_phonemes,
                },
                _library: library_file,
                _dependencies: dependencies,
            })
        }
    }

    /// The mutex that must be held around every call.
    pub fn lock(&self) -> MutexGuard<'static, ()> {
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Selects the voice used for the following calls, e.g. `ru` or `en-us`.
    pub fn set_voice(&self, voice: &str) -> Result<(), EspeakError> {
        let name = CString::new(voice)
            .map_err(|_| EspeakError("the voice name contains a NUL byte".into()))?;
        // SAFETY: plain C call with a valid NUL-terminated string; returns 0 on success.
        if unsafe { (self.api.set_voice_by_name)(name.as_ptr()) } != 0 {
            return Err(EspeakError(format!("unknown espeak-ng voice `{voice}`")));
        }
        Ok(())
    }

    /// Splits `text` into clauses and converts each to IPA phonemes.
    ///
    /// espeak-ng returns the phonemes of one clause per call; the punctuation
    /// that ends each clause is added as a pause marker, as the voices expect
    /// to find it in the phoneme stream.
    pub fn clauses(&self, text: &str) -> Result<Vec<Clause>, EspeakError> {
        let mut clauses = Vec::new();
        for (sentence, terminator) in split_sentences(text) {
            // espeak-ng advances a cursor through the text, so it needs its own copy.
            let mut buffer: Vec<u8> = sentence.bytes().filter(|byte| *byte != 0).collect();
            if buffer.is_empty() {
                continue;
            }
            buffer.push(0);
            let mut cursor: *const std::ffi::c_void = buffer.as_ptr().cast();
            let mut phonemes: Vec<String> = Vec::new();
            while !cursor.is_null() {
                // SAFETY: `cursor` points into `buffer` or is null (which ends the
                // loop). The returned pointer is espeak-ng's own NUL-terminated
                // buffer, valid until the next call; it is copied immediately.
                let found =
                    unsafe { (self.api.text_to_phonemes)(&mut cursor, CHARS_AUTO, PHONEMES_IPA) };
                if found.is_null() {
                    break;
                }
                phonemes.push(
                    unsafe { CStr::from_ptr(found) }
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            let last = phonemes.len().saturating_sub(1);
            for (index, phonemes) in phonemes.into_iter().enumerate() {
                // A clause inside a sentence ends with a short pause; the last
                // one carries the punctuation of the sentence.
                let punctuation = if index == last {
                    terminator.unwrap_or('\0')
                } else {
                    ','
                };
                clauses.push(Clause {
                    phonemes,
                    punctuation,
                });
            }
        }
        Ok(clauses)
    }
}

static GLOBAL: OnceLock<Result<Espeak, String>> = OnceLock::new();

/// Like [`global`], but with the library and data directory of an installed
/// runtime pack. The first call decides for the process; later calls return
/// whatever was loaded then.
pub fn global_at(library: &Path, data: Option<&Path>) -> Result<&'static Espeak, EspeakError> {
    let current = || {
        GLOBAL
            .get()
            .expect("set just above")
            .as_ref()
            .map_err(|message| EspeakError(message.clone()))
    };
    if GLOBAL.get().is_none() {
        let _ = GLOBAL.set(Espeak::load(library, data).map_err(|error| error.to_string()));
    }
    current()
}
static LOCK: Mutex<()> = Mutex::new(());

/// The process-wide espeak-ng, loaded on first use.
pub fn global() -> Result<&'static Espeak, EspeakError> {
    GLOBAL
        .get_or_init(|| {
            let mut first_error = None;
            for location in locations() {
                let is_bare_name = location.library.parent().is_none_or(Path::is_empty);
                if !is_bare_name && !location.library.is_file() {
                    continue;
                }
                match Espeak::load(&location.library, location.data_dir.as_deref()) {
                    Ok(espeak) => return Ok(espeak),
                    Err(error) => first_error.get_or_insert(error),
                };
            }
            Err(first_error
                .unwrap_or_else(|| EspeakError("espeak-ng was not found".into()))
                .to_string())
        })
        .as_ref()
        .map_err(|message| EspeakError(message.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_marks_pauses_and_sentence_ends() {
        let clause = |punctuation| Clause {
            phonemes: String::new(),
            punctuation,
        };
        assert_eq!(clause('.').terminator_punctuation(), ".");
        assert!(clause('.').end_of_sentence());
        assert_eq!(clause(',').terminator_punctuation(), ",");
        assert!(!clause(',').end_of_sentence());
        assert_eq!(clause('?').terminator_punctuation(), "?");
        assert_eq!(clause('!').terminator_punctuation(), "!");
        assert!(clause('…').end_of_sentence());
        assert_eq!(clause(':').terminator_punctuation(), ":");
        assert!(!clause(':').end_of_sentence());
        assert_eq!(clause('\0').terminator_punctuation(), "");
    }

    #[test]
    fn sentences_keep_their_punctuation() {
        assert_eq!(
            split_sentences("Hello, world. How are you? Fine!"),
            [
                ("Hello, world.", Some('.')),
                ("How are you?", Some('?')),
                ("Fine!", Some('!')),
            ]
        );
        assert_eq!(
            split_sentences("No punctuation"),
            [("No punctuation", None)]
        );
        assert_eq!(split_sentences("  "), []);
        assert_eq!(
            split_sentences("Раз, два. Три…"),
            [("Раз, два.", Some('.')), ("Три…", Some('…'))]
        );
    }
}
