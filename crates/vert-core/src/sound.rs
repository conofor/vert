//! Playing synthesised speech.
//!
//! The application links no audio library. The sound is played inside the
//! process when the desktop offers a way: on Linux through ALSA and, failing
//! that, PulseAudio, both opened with `dlopen` at the first request (see
//! [`alsa`] and [`pulse`]; PipeWire answers to both); on Windows through
//! `winmm` (see [`winmm`]). When that does not work — or on a system that has
//! none of them — the sound is written to a temporary WAV file and handed to
//! the first audio program that is installed.
//!
//! Every way that was tried comes back when nothing worked, so the window can
//! say exactly why the desktop is silent and where the sound was saved instead.

#[cfg(target_os = "linux")]
mod alsa;
#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "windows")]
mod winmm;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::tts::Audio;

/// A counter that makes every temporary file name unique inside the process.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// How much longer than the sound itself an audio program may take to finish.
const PROGRAM_GRACE: Duration = Duration::from_secs(20);

/// How the sound reached the speakers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// ALSA, the sound layer of Linux.
    Alsa,
    /// PulseAudio, or PipeWire in its role.
    Pulse,
    /// The multimedia layer of Windows.
    Winmm,
    /// An installed audio program, by name.
    Program(&'static str),
}

impl Output {
    /// The name the reports use.
    pub fn name(self) -> &'static str {
        match self {
            Output::Alsa => "ALSA",
            Output::Pulse => "PulseAudio",
            Output::Winmm => "Windows audio",
            Output::Program(program) => program,
        }
    }
}

/// What [`play`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Played {
    /// The sound was heard to the end, through this way.
    Heard(Output),
    /// Nothing more will be heard: [`Stop`] was set, or there was no sound.
    Stopped,
}

/// Why the sound could not be played: every way that was tried, in order, and
/// why it did not work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Failure {
    /// The name of each way and the reason it failed.
    pub attempts: Vec<(&'static str, String)>,
}

impl Failure {
    fn push(&mut self, way: &'static str, why: String) {
        self.attempts.push((way, why));
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, (way, why)) in self.attempts.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{way}: {why}")?;
        }
        Ok(())
    }
}

/// A flag that stops the sound being played.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// Stops the sound; the call to [`play`] returns within a fraction of a
    /// second, and whatever was not played yet is dropped.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Plays `audio` and returns when it has been heard, or stopped.
pub fn play(audio: &Audio, stop: &Stop) -> Result<Played, Failure> {
    let mut failure = Failure::default();
    if audio.samples.is_empty() {
        return Ok(Played::Stopped);
    }
    #[cfg(target_os = "linux")]
    {
        match alsa::play(audio, stop) {
            Ok(played) => return Ok(played),
            Err(why) => failure.push("ALSA", why),
        }
        match pulse::play(audio, stop) {
            Ok(played) => return Ok(played),
            Err(why) => failure.push("PulseAudio", why),
        }
    }
    #[cfg(target_os = "windows")]
    match winmm::play(audio, stop) {
        Ok(played) => return Ok(played),
        Err(why) => failure.push("Windows audio", why),
    }
    if program::known() {
        match program::play(audio, stop) {
            Ok(played) => return Ok(played),
            Err(why) => failure.push("audio program", why),
        }
    }
    Err(failure)
}

/// What one way of playing reported when it was looked at; see [`diagnose`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The way.
    pub way: &'static str,
    /// What it said about itself: that it works, or why it does not.
    pub verdict: Result<String, String>,
}

/// Looks at every way of playing without making a sound. This is `vert audio`:
/// the first thing to run when the speakers stay silent.
pub fn diagnose() -> Vec<Check> {
    let mut checks = Vec::new();
    #[cfg(target_os = "linux")]
    {
        checks.push(Check {
            way: "ALSA",
            verdict: alsa::probe(),
        });
        checks.push(Check {
            way: "PulseAudio",
            verdict: pulse::probe(),
        });
    }
    #[cfg(target_os = "windows")]
    checks.push(Check {
        way: "Windows audio",
        verdict: winmm::probe(),
    });
    if program::known() {
        checks.push(Check {
            way: "audio programs",
            verdict: program::probe(),
        });
    }
    checks
}

/// A short two-note chime, to hear whether the speakers work at all.
pub fn chime() -> Audio {
    const RATE: f32 = 22_050.0;
    // Frequency and length in seconds of each note: C5, then G5, a fifth above.
    const NOTES: [(f32, f32); 2] = [(523.25, 0.16), (783.99, 0.40)];
    /// Length of the fade-in and the fade-out of every note.
    const FADE: f32 = 0.03;
    let mut samples = Vec::new();
    for (frequency, length) in NOTES {
        for step in 0..(length * RATE) as usize {
            let time = step as f32 / RATE;
            let rising = (time / FADE).min(1.0);
            let falling = ((length - time) / FADE).min(1.0);
            let wave = (std::f32::consts::TAU * frequency * time).sin();
            samples.push(wave * 0.25 * rising * falling);
        }
    }
    Audio {
        samples,
        sample_rate: RATE as u32,
    }
}

/// Writes `audio` to `path`, creating the parent directory.
pub fn save(path: &Path, audio: &Audio) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return Err(format!("{}: {error}", parent.display()));
    }
    crate::tts::wav::write(path, audio).map_err(|error| format!("{}: {error}", path.display()))
}

/// Whether a program can be used to open a file with the desktop's default
/// application, for the "open" button of the window.
pub fn opener() -> Option<&'static str> {
    if cfg!(target_os = "windows") {
        return Some("Windows Explorer");
    }
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["open"]
    } else if cfg!(target_os = "linux") {
        &["xdg-open"]
    } else {
        &[]
    };
    names.iter().copied().find(|name| on_path(name))
}

/// Opens `path` with the program the desktop uses for such files.
pub fn open_with(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows::open_with(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        open_with_program(path)
    }
}

/// [`open_with`] through a program of `PATH`; the part that every system shares.
#[cfg(not(target_os = "windows"))]
fn open_with_program(path: &Path) -> Result<(), String> {
    let Some(program) = opener() else {
        return Err("this desktop has no way to open a file".into());
    };
    Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("{program}: {error}"))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!("{program} exited with {status}"))
            }
        })
}

mod program {
    //! The last way: an installed audio program playing a WAV file.

    use super::*;

    /// A program and the arguments that go before the file.
    struct Program {
        name: &'static str,
        arguments: &'static [&'static str],
    }

    /// The programs that play a WAV file, in the order they are preferred.
    fn programs() -> &'static [Program] {
        if cfg!(target_os = "linux") {
            &[
                Program {
                    name: "pw-play",
                    arguments: &[],
                },
                Program {
                    name: "pw-cat",
                    arguments: &["--playback"],
                },
                Program {
                    name: "paplay",
                    arguments: &[],
                },
                Program {
                    name: "aplay",
                    arguments: &["-q"],
                },
                Program {
                    name: "ffplay",
                    arguments: &["-nodisp", "-autoexit", "-loglevel", "quiet"],
                },
                Program {
                    name: "mpv",
                    arguments: &["--no-video", "--really-quiet"],
                },
                Program {
                    name: "mplayer",
                    arguments: &["-really-quiet"],
                },
                Program {
                    name: "cvlc",
                    arguments: &["--play-and-exit", "--intf", "dummy"],
                },
                Program {
                    name: "gst-play-1.0",
                    arguments: &["--quiet"],
                },
                Program {
                    name: "play",
                    arguments: &["-q"],
                },
            ]
        } else if cfg!(target_os = "macos") {
            &[Program {
                name: "afplay",
                arguments: &[],
            }]
        } else {
            &[]
        }
    }

    /// Whether this system has audio programs to try at all.
    pub fn known() -> bool {
        !programs().is_empty()
    }

    /// The programs of this desktop that are installed.
    fn installed() -> Vec<&'static Program> {
        programs()
            .iter()
            .filter(|program| on_path(program.name))
            .collect()
    }

    /// The names of all the programs, for a message.
    fn all_names() -> String {
        programs()
            .iter()
            .map(|program| program.name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Plays `audio` with the first installed program that manages to.
    pub fn play(audio: &Audio, stop: &Stop) -> Result<Played, String> {
        let installed = installed();
        if installed.is_empty() {
            return Err(format!("none of {} is installed", all_names()));
        }
        let path = temp_file();
        crate::tts::wav::write(&path, audio)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let mut reasons = Vec::new();
        let played = installed.into_iter().find_map(|program| {
            match run(program, &path, audio.duration(), stop) {
                Ok(played) => Some(played),
                Err(why) => {
                    reasons.push(format!("{}: {why}", program.name));
                    None
                }
            }
        });
        let _ = std::fs::remove_file(&path);
        played.ok_or_else(|| reasons.join("; "))
    }

    /// What is installed, for [`super::diagnose`].
    pub fn probe() -> Result<String, String> {
        let found = installed();
        if found.is_empty() {
            return Err(format!("none of {} is installed", all_names()));
        }
        Ok(found
            .iter()
            .map(|program| program.name)
            .collect::<Vec<_>>()
            .join(", "))
    }

    /// Runs one program on the file and waits for it to finish playing. The
    /// wait ends when the program ends, when `stop` is set, or when the
    /// program has clearly hung.
    fn run(
        program: &Program,
        path: &Path,
        duration: Duration,
        stop: &Stop,
    ) -> Result<Played, String> {
        let limit = duration + PROGRAM_GRACE;
        let started = Instant::now();
        let mut child = Command::new(program.name)
            .args(program.arguments)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("could not start it: {error}"))?;
        // The complaint of the program, if any, read as it comes so that a
        // chatty one never blocks on a full pipe.
        let complaint = child.stderr.take().map(|stderr| {
            std::thread::spawn(move || {
                use std::io::Read;
                let mut kept = Vec::new();
                let mut buffer = [0_u8; 4096];
                let mut stderr = stderr;
                while let Ok(count) = stderr.read(&mut buffer)
                    && count > 0
                    && kept.len() < 300
                {
                    let room = 300 - kept.len();
                    kept.extend_from_slice(&buffer[..count.min(room)]);
                }
                String::from_utf8_lossy(&kept).trim().to_owned()
            })
        });
        let mut outcome = Ok(());
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        outcome = Err(format!("exited with {status}"));
                    }
                    break;
                }
                Ok(None) => {}
                Err(error) => {
                    outcome = Err(format!("could not be waited for: {error}"));
                    break;
                }
            }
            if stop.stopped() {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(Played::Stopped);
            }
            if started.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                outcome = Err(format!("did not finish within {} s", limit.as_secs()));
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        outcome
            .map(|()| Played::Heard(Output::Program(program.name)))
            .map_err(|why| {
                let complaint = complaint
                    .and_then(|thread| thread.join().ok())
                    .filter(|text| !text.is_empty());
                match complaint {
                    Some(text) => format!("{why}: {text}"),
                    None => why,
                }
            })
    }

    fn temp_file() -> PathBuf {
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("vert-speech-{}-{sequence}.wav", std::process::id()))
    }
}

/// The part of Windows that opens a file the way a double-click does:
/// `ShellExecuteW`, called directly, as starting a helper program would flash
/// a console window (the application has no console of its own).
#[cfg(target_os = "windows")]
mod windows {
    use std::path::Path;

    /// `SW_SHOWNORMAL`.
    const SHOWNORMAL: std::ffi::c_int = 1;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: std::ffi::c_int,
        ) -> isize;
    }

    pub fn open_with(path: &Path) -> Result<(), String> {
        let file: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str())
            .chain(Some(0))
            .collect();
        // SAFETY: the path is a valid NUL-terminated string; a null operation
        // means the default verb ("open"), the other nulls mean defaults.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SHOWNORMAL,
            )
        };
        // The function returns a value above 32 when it worked, else an error code.
        if result > 32 {
            Ok(())
        } else {
            Err(format!(
                "Windows could not open it (ShellExecuteW returned {result})"
            ))
        }
    }
}

/// Whether `program` is found in `PATH`.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|directory| directory.join(program).is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_creates_the_directory_and_a_playable_file() {
        let directory = std::env::temp_dir().join(format!("vert-sound-{}", std::process::id()));
        let path = directory.join("nested").join("speech.wav");
        let audio = Audio {
            samples: vec![0.0; 800],
            sample_rate: 8000,
        };
        save(&path, &audio).unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        assert!(metadata.len() > 44, "a WAV header and samples");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn silence_is_not_played_but_counts_as_done() {
        let audio = Audio {
            samples: Vec::new(),
            sample_rate: 22050,
        };
        assert_eq!(play(&audio, &Stop::default()), Ok(Played::Stopped));
    }

    #[test]
    fn a_set_stop_flag_is_seen() {
        let stop = Stop::default();
        assert!(!stop.stopped());
        stop.stop();
        assert!(stop.stopped());
    }

    #[test]
    fn the_chime_is_short_and_quiet() {
        let chime = chime();
        assert!(chime.duration() < Duration::from_secs(1));
        assert!(chime.peak() <= 0.25);
        assert!(!chime.samples.is_empty());
    }
}
