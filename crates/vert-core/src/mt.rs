//! Neural machine translation with the Firefox Translations models.
//!
//! The models are the same ones Firefox ships: small transformer encoders with a
//! lightweight recurrent decoder, stored as int8 weights in Marian's binary
//! format. [`MtEngine`] runs one of them; [`MtModel`] owns an engine on a
//! dedicated thread, loads it on the first request and drops it after an idle
//! timeout, so an idle application holds no model memory at all.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// File names used inside an `mt/<src>-<trg>/` directory of a language pack.
pub mod files {
    /// The int8 model weights.
    pub const MODEL: &str = "model.intgemm.alphas.bin";
    /// The shared SentencePiece vocabulary.
    pub const VOCAB: &str = "vocab.spm";
    /// Prefix of the lexical shortlist, `lex.<first>.<best>.<lang>.s2t.bin`.
    pub const SHORTLIST_PREFIX: &str = "lex.";
    /// Suffix of the lexical shortlist.
    pub const SHORTLIST_SUFFIX: &str = ".s2t.bin";
}

/// Quality tier of a model, as named by the Mozilla model registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// Smallest model; lowest quality.
    Tiny,
    /// The model Firefox ships to memory-constrained devices.
    BaseMemory,
    /// The full-size model.
    Base,
}

impl Tier {
    /// The registry name of the tier.
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Tiny => "tiny",
            Tier::BaseMemory => "base-memory",
            Tier::Base => "base",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Errors of the neural translation engine.
#[derive(Debug, thiserror::Error)]
pub enum MtError {
    /// A model file is missing from the directory.
    #[error("translation model not found: {}", path.display())]
    ModelNotFound {
        /// The missing file.
        path: PathBuf,
    },
    /// A model file exists but could not be loaded.
    #[error("invalid translation model in {}: {message}", path.display())]
    InvalidModel {
        /// The model directory.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
    /// The worker thread that owns the model has exited.
    #[error("the translation engine stopped unexpectedly")]
    WorkerGone,
}

/// A loaded model. It is not `Send`: keep it on the thread that loaded it.
pub struct MtEngine(fxtranslate::engine::Engine);

impl MtEngine {
    /// Memory-maps the model in `dir` and attaches its lexical shortlist.
    pub fn load(dir: &Path) -> Result<Self, MtError> {
        let model = dir.join(files::MODEL);
        let vocab = dir.join(files::VOCAB);
        if !model.is_file() {
            return Err(MtError::ModelNotFound { path: model });
        }
        if !vocab.is_file() {
            return Err(MtError::ModelNotFound { path: vocab });
        }
        let shortlist = find_shortlist(dir);

        let invalid = |message: String| MtError::InvalidModel {
            path: dir.to_path_buf(),
            message,
        };
        let engine =
            fxtranslate::engine::Engine::load_mmapped(&model, &vocab, &vocab).map_err(invalid)?;
        let engine = match shortlist {
            Some(path) => {
                let list = fxtranslate::shortlist::Shortlist::load(&path)
                    .map_err(|error| invalid(error.to_string()))?;
                engine.with_shortlist(list)
            }
            None => engine,
        };
        Ok(Self(engine))
    }

    /// Translates `text`. Short inputs go to the model as a whole; longer ones
    /// are split into sentences first, because the model has a fixed context window.
    pub fn translate(&self, text: &str) -> String {
        const MAX_SOURCE_TOKENS: usize = 120;
        if self.0.src_ids(text).len() <= MAX_SOURCE_TOKENS {
            self.0.translate(text)
        } else {
            self.0.translate_long(text)
        }
    }
}

fn find_shortlist(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut found = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with(files::SHORTLIST_PREFIX) && name.ends_with(files::SHORTLIST_SUFFIX) {
            found = Some(entry.path());
        }
    }
    found
}

struct Job {
    text: String,
    reply: Sender<Result<String, MtError>>,
}

struct Shared {
    dir: PathBuf,
    idle_timeout: Duration,
    /// Sender to the worker thread; `None` while no worker is running.
    jobs: Mutex<Option<Sender<Job>>>,
    /// Set by the worker: true while the model is loaded and resident.
    loaded: Arc<AtomicBool>,
}

/// A translation model that lives on its own thread.
///
/// Clones share one worker. The model is loaded the first time a request is
/// made and dropped again after `idle_timeout` without requests, which returns
/// its memory to the operating system. All methods block only the calling
/// thread; the UI calls them from a background task.
#[derive(Clone)]
pub struct MtModel {
    shared: Arc<Shared>,
}

impl MtModel {
    /// Describes the model stored in `dir`. Nothing is loaded yet.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_idle_timeout(dir, Duration::from_secs(120))
    }

    /// Like [`MtModel::new`], with a custom idle timeout after which the model
    /// is unloaded.
    pub fn with_idle_timeout(dir: impl Into<PathBuf>, idle_timeout: Duration) -> Self {
        Self {
            shared: Arc::new(Shared {
                dir: dir.into(),
                idle_timeout,
                jobs: Mutex::new(None),
                loaded: Arc::new(AtomicBool::new(false)),
            }),
        }
    }

    /// The directory holding the model files.
    pub fn dir(&self) -> &Path {
        &self.shared.dir
    }

    /// Whether the model is loaded and resident in memory.
    pub fn is_loaded(&self) -> bool {
        self.shared.loaded.load(Ordering::Acquire)
    }

    /// Starts loading the model in the background so that the first translation
    /// does not wait for it.
    pub fn warm_up(&self) -> Result<(), MtError> {
        self.ensure_worker()
    }

    /// Translates `text`, loading the model first if necessary.
    pub fn translate(&self, text: &str) -> Result<String, MtError> {
        self.ensure_worker()?;
        let (reply, done) = mpsc::channel();
        self.send(Job {
            text: text.to_string(),
            reply,
        })?;
        done.recv().map_err(|_| MtError::WorkerGone)?
    }

    fn ensure_worker(&self) -> Result<(), MtError> {
        let mut jobs = self.lock_jobs();
        if jobs.is_none() {
            let (tx, rx) = mpsc::channel::<Job>();
            let dir = self.shared.dir.clone();
            let idle_timeout = self.shared.idle_timeout;
            let loaded = Arc::clone(&self.shared.loaded);
            thread::Builder::new()
                .name("vert-mt".into())
                .spawn(move || worker(dir, rx, idle_timeout, &loaded))
                .map_err(|_| MtError::WorkerGone)?;
            *jobs = Some(tx);
        }
        Ok(())
    }

    fn send(&self, job: Job) -> Result<(), MtError> {
        self.lock_jobs()
            .as_ref()
            .ok_or(MtError::WorkerGone)?
            .send(job)
            .map_err(|_| MtError::WorkerGone)
    }

    fn lock_jobs(&self) -> std::sync::MutexGuard<'_, Option<Sender<Job>>> {
        // A panic in another thread must not make the model unusable.
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl fmt::Debug for MtModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MtModel")
            .field("dir", &self.shared.dir)
            .field("loaded", &self.is_loaded())
            .finish()
    }
}

/// Loads the model on the first job, answers jobs, and frees the model after
/// the idle timeout. The loop returns to a plain blocking `recv` while the model
/// is unloaded, so an idle worker costs no wake-ups at all.
fn worker(dir: PathBuf, jobs: mpsc::Receiver<Job>, idle_timeout: Duration, loaded: &AtomicBool) {
    let mut engine: Option<MtEngine> = None;
    loop {
        match jobs.recv_timeout(idle_timeout) {
            Ok(job) => run_job(&mut engine, &dir, job, loaded),
            Err(RecvTimeoutError::Timeout) => {
                engine = None; // give the memory back
                crate::stats::release_free_memory();
                loaded.store(false, Ordering::Release);
                match jobs.recv() {
                    Ok(job) => run_job(&mut engine, &dir, job, loaded),
                    Err(_) => break,
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    loaded.store(false, Ordering::Release);
}

fn run_job(engine: &mut Option<MtEngine>, dir: &Path, job: Job, loaded: &AtomicBool) {
    if engine.is_none() {
        *engine = match MtEngine::load(dir) {
            Ok(loaded_engine) => {
                loaded.store(true, Ordering::Release);
                Some(loaded_engine)
            }
            Err(error) => {
                let _ = job.reply.send(Err(error));
                return;
            }
        };
    }
    let _ = job.reply.send(Ok(engine
        .as_ref()
        .expect("engine was just loaded")
        .translate(&job.text)));
}
