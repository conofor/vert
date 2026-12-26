//! ALSA, the sound layer of Linux, opened at run time with `dlopen`.
//!
//! Nothing from ALSA is linked into the application: `libasound` is looked up
//! when the first sound is played, and a machine without it simply moves on to
//! the next way (see [`crate::sound`]). The `default` device of a desktop goes
//! through PulseAudio or PipeWire, whichever the desktop runs, so the sound
//! follows the volume and the output the user has chosen.
//!
//! `VERT_AUDIO_DEVICE` names a device to use instead (`hw:0`, `pulse`,
//! `pipewire`…), for a desktop whose `default` is not the one to hear.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;

use libloading::Library;

use super::{Output, Played, Stop};
use crate::tts::Audio;

/// Library file names, most specific first.
const LIBRARY_NAMES: &[&str] = &["libasound.so.2", "libasound.so"];
/// The devices tried, in this order, unless `VERT_AUDIO_DEVICE` names one.
const DEFAULT_DEVICES: &[&CStr] = &[c"default", c"pulse"];

/// `SND_PCM_STREAM_PLAYBACK`.
const STREAM_PLAYBACK: c_int = 0;
/// `SND_PCM_FORMAT_S16_LE`.
const FORMAT_S16_LE: c_int = 2;
/// `SND_PCM_ACCESS_RW_INTERLEAVED`.
const ACCESS_RW_INTERLEAVED: c_int = 3;
/// Length of the buffer of the device in microseconds. A short one starts the
/// voice quickly; a long one protects it from stutter.
const LATENCY_US: c_uint = 100_000;
/// How much is handed to the device at once, in seconds: the longest a stop
/// request may wait, and the pause between two checks of [`Stop`].
const CHUNK_SECONDS: f32 = 0.05;
/// `-EAGAIN`: the device wants the write repeated.
const EAGAIN: c_int = -11;
/// How often an interrupted write is repeated before the sound is given up.
const MAX_RECOVERIES: usize = 8;

type Open = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SetParams =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type Writei = unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long;
type Int = unsafe extern "C" fn(*mut c_void) -> c_int;
type Recover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type Strerror = unsafe extern "C" fn(c_int) -> *const c_char;
/// `snd_local_error_handler_t`: the message of the library, up to `fmt`. The
/// `va_list` of the format's arguments comes last and is simply not read.
type LocalErrorHandler =
    unsafe extern "C" fn(*const c_char, c_int, *const c_char, c_int, *const c_char);
type SetLocalErrorHandler =
    unsafe extern "C" fn(Option<LocalErrorHandler>) -> Option<LocalErrorHandler>;
/// The same since alsa-lib 1.2.15 (`snd_lib_log_handler_t`), with the priority
/// and the part of the library that speaks first.
type LocalLogHandler =
    unsafe extern "C" fn(c_int, c_int, *const c_char, c_int, *const c_char, c_int, *const c_char);
type SetLocalLogHandler = unsafe extern "C" fn(Option<LocalLogHandler>) -> Option<LocalLogHandler>;

struct Alsa {
    _library: Library,
    open: Open,
    set_params: SetParams,
    writei: Writei,
    drain: Int,
    drop: Int,
    close: Int,
    recover: Recover,
    strerror: Strerror,
    set_local_error: Option<SetLocalErrorHandler>,
    set_local_log: Option<SetLocalLogHandler>,
}

impl Alsa {
    fn load() -> Result<Self, String> {
        let mut first_error = None;
        for name in LIBRARY_NAMES {
            // SAFETY: loading a C library is safe as long as its
            // initialisation is; ALSA's does nothing on its own.
            match unsafe { Library::new(name) } {
                Ok(library) => {
                    return Self::symbols(library).map_err(|error| format!("{name}: {error}"));
                }
                Err(error) => {
                    first_error.get_or_insert(format!("{name}: {error}"));
                }
            }
        }
        Err(first_error.unwrap_or_else(|| "libasound was not found".into()))
    }

    fn symbols(library: Library) -> Result<Self, String> {
        // The signatures are those of alsa-lib's `pcm.h` and `error.h`. The two
        // handlers are optional: an old library without them only talks more.
        Ok(Self {
            open: symbol(&library, b"snd_pcm_open\0")?,
            set_params: symbol(&library, b"snd_pcm_set_params\0")?,
            writei: symbol(&library, b"snd_pcm_writei\0")?,
            drain: symbol(&library, b"snd_pcm_drain\0")?,
            drop: symbol(&library, b"snd_pcm_drop\0")?,
            close: symbol(&library, b"snd_pcm_close\0")?,
            recover: symbol(&library, b"snd_pcm_recover\0")?,
            strerror: symbol(&library, b"snd_strerror\0")?,
            set_local_error: symbol(&library, b"snd_lib_error_set_local\0").ok(),
            set_local_log: symbol(&library, b"snd_lib_log_set_local\0").ok(),
            _library: library,
        })
    }

    /// The message of an error code, the way ALSA words it.
    fn describe(&self, code: c_int) -> String {
        // SAFETY: `snd_strerror` returns a static string (or null) and is only read.
        let message = unsafe { (self.strerror)(code) };
        if message.is_null() {
            return format!("error {code}");
        }
        // SAFETY: the string is valid and NUL-terminated.
        let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
        format!("{message} ({code})")
    }

    /// Keeps the library's own reports off the terminal of the calling thread.
    /// They say what the errors returned to us say, in words for its developers,
    /// and a device that is only tried would print a page about itself.
    fn silence(&self) {
        // SAFETY: the signatures are those of alsa-lib's `error.h`; the handlers
        // do nothing, whatever they are handed.
        unsafe {
            if let Some(set) = self.set_local_error {
                set(Some(quiet));
            }
            if let Some(set) = self.set_local_log {
                set(Some(quiet_log));
            }
        }
    }
}

/// Takes the library's reports instead of the terminal.
unsafe extern "C" fn quiet(
    _file: *const c_char,
    _line: c_int,
    _function: *const c_char,
    _error: c_int,
    _format: *const c_char,
) {
}

/// The same since alsa-lib 1.2.15, for every priority of report.
unsafe extern "C" fn quiet_log(
    _priority: c_int,
    _interface: c_int,
    _file: *const c_char,
    _line: c_int,
    _function: *const c_char,
    _error: c_int,
    _format: *const c_char,
) {
}

/// Looks a function up by name; `Err` when the library has no such function.
fn symbol<T: Copy>(library: &Library, name: &[u8]) -> Result<T, String> {
    // SAFETY: the signature of every function looked up here was taken from
    // alsa-lib's headers, and the symbol is only read.
    unsafe { library.get(name) }
        .map(|symbol| *symbol)
        .map_err(|error| error.to_string())
}

static GLOBAL: OnceLock<Result<Alsa, String>> = OnceLock::new();

/// The process-wide ALSA, loaded on first use. A library that could not be
/// loaded is not looked for again.
fn global() -> Result<&'static Alsa, &'static str> {
    GLOBAL
        .get_or_init(Alsa::load)
        .as_ref()
        .map_err(String::as_str)
}

/// An open playback device; closed when dropped.
struct Pcm<'a> {
    alsa: &'a Alsa,
    handle: NonNull<c_void>,
}

impl<'a> Pcm<'a> {
    /// Opens `device` for 16-bit mono sound at `rate` samples a second.
    fn open(alsa: &'a Alsa, device: &CStr, rate: u32) -> Result<Self, String> {
        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: `handle` is a valid place for the handle ALSA stores; `device`
        // is a valid string that is only read; blocking mode (`0`) is wanted.
        let code = unsafe { (alsa.open)(&mut handle, device.as_ptr(), STREAM_PLAYBACK, 0) };
        if code < 0 {
            return Err(alsa.describe(code));
        }
        let Some(handle) = NonNull::new(handle) else {
            return Err("ALSA opened the device but returned no handle".into());
        };
        let pcm = Self { alsa, handle };
        // SAFETY: the handle is valid until `close` in `drop`; the device is
        // asked for interleaved signed 16-bit mono with resampling allowed.
        let code = unsafe {
            (alsa.set_params)(
                pcm.handle.as_ptr(),
                FORMAT_S16_LE,
                ACCESS_RW_INTERLEAVED,
                1,
                rate,
                1,
                LATENCY_US,
            )
        };
        if code < 0 {
            return Err(alsa.describe(code));
        }
        Ok(pcm)
    }

    /// Drops whatever the device still holds: the stop of a sound in progress.
    fn flush(&self) {
        // SAFETY: the handle is valid while `self` lives.
        unsafe { (self.alsa.drop)(self.handle.as_ptr()) };
    }

    /// Plays `samples`; returns with [`Played::Stopped`] when `stop` is set,
    /// leaving out what has not been played yet.
    fn play(&self, samples: &[i16], rate: u32, stop: &Stop) -> Result<Played, String> {
        let alsa = self.alsa;
        let chunk = ((rate as f32 * CHUNK_SECONDS) as usize).max(1);
        let mut remaining = samples;
        let mut recoveries = 0;
        while !remaining.is_empty() {
            if stop.stopped() {
                self.flush();
                return Ok(Played::Stopped);
            }
            let count = remaining.len().min(chunk);
            // SAFETY: the handle is valid and open; the buffer holds `count`
            // 16-bit samples, the format the device was configured for.
            let written = unsafe {
                (alsa.writei)(
                    self.handle.as_ptr(),
                    remaining.as_ptr().cast(),
                    count as c_ulong,
                )
            };
            if written >= 0 {
                // Never past what was asked for, whatever the device counted.
                let written = (written as usize).min(count);
                remaining = &remaining[written..];
                continue;
            }
            let code = written as c_int;
            if code == EAGAIN {
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            }
            recoveries += 1;
            if recoveries > MAX_RECOVERIES {
                return Err(alsa.describe(code));
            }
            // SAFETY: the handle is valid; `code` is the error the write returned.
            if unsafe { (alsa.recover)(self.handle.as_ptr(), code, 1) } < 0 {
                return Err(alsa.describe(code));
            }
        }
        if stop.stopped() {
            self.flush();
            return Ok(Played::Stopped);
        }
        // SAFETY: the handle is valid; `drain` waits until the device is silent.
        let code = unsafe { (alsa.drain)(self.handle.as_ptr()) };
        if code < 0 {
            return Err(alsa.describe(code));
        }
        Ok(Played::Heard(Output::Alsa))
    }
}

impl Drop for Pcm<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and is closed here, once.
        unsafe { (self.alsa.close)(self.handle.as_ptr()) };
    }
}

/// The devices to try: the one named by `VERT_AUDIO_DEVICE`, else the defaults.
fn devices() -> Result<Vec<CString>, String> {
    let Some(name) = std::env::var("VERT_AUDIO_DEVICE")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
    else {
        return Ok(DEFAULT_DEVICES
            .iter()
            .copied()
            .map(CStr::to_owned)
            .collect());
    };
    let device = CString::new(name)
        .map_err(|_| "VERT_AUDIO_DEVICE is not a valid device name".to_owned())?;
    Ok(vec![device])
}

/// Plays `audio` through the first device that opens.
pub(super) fn play(audio: &Audio, stop: &Stop) -> Result<Played, String> {
    let alsa = global()?;
    play_on(alsa, audio, stop, &devices()?)
}

/// Like [`play`], with the library and the devices given.
fn play_on(alsa: &Alsa, audio: &Audio, stop: &Stop, devices: &[CString]) -> Result<Played, String> {
    alsa.silence();
    let samples = to_i16(&audio.samples);
    let mut reasons = Vec::new();
    for device in devices {
        let pcm = match Pcm::open(alsa, device, audio.sample_rate) {
            Ok(pcm) => pcm,
            Err(why) => {
                reasons.push(format!("device `{}`: {why}", device.to_string_lossy()));
                continue;
            }
        };
        return pcm.play(&samples, audio.sample_rate, stop);
    }
    Err(reasons.join("; "))
}

/// Whether a device opens for the voice's format, and otherwise why not.
pub(super) fn probe() -> Result<String, String> {
    let alsa = global().map_err(str::to_owned)?;
    alsa.silence();
    let devices = devices()?;
    let mut reasons = Vec::new();
    for device in &devices {
        match Pcm::open(alsa, device, 22_050) {
            Ok(_) => return Ok(format!("device `{}` is ready", device.to_string_lossy())),
            Err(why) => reasons.push(format!("device `{}`: {why}", device.to_string_lossy())),
        }
    }
    Err(reasons.join("; "))
}

/// The samples as the 16-bit integers the device takes.
fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone that lasts a moment.
    fn tone(seconds: f32) -> Audio {
        let rate = 22_050;
        let count = (rate as f32 * seconds) as usize;
        let samples = (0..count)
            .map(|index| (index as f32 / 8.0).sin() * 0.1)
            .collect();
        Audio {
            samples,
            sample_rate: rate,
        }
    }

    #[test]
    fn the_null_device_plays_the_whole_sound_and_can_be_stopped() {
        let Ok(alsa) = global() else {
            return; // no ALSA on this machine: the other ways are used
        };
        let audio = tone(0.5);
        let heard = play_on(alsa, &audio, &Stop::default(), &[c"null".to_owned()]).unwrap();
        assert_eq!(heard, Played::Heard(Output::Alsa));

        let stop = Stop::default();
        stop.stop();
        let heard = play_on(alsa, &audio, &stop, &[c"null".to_owned()]).unwrap();
        assert_eq!(heard, Played::Stopped);
    }

    #[test]
    fn a_missing_device_is_reported_quietly() {
        let Ok(alsa) = global() else {
            return;
        };
        let muted = Muted::new();
        let result = play_on(
            alsa,
            &tone(0.01),
            &Stop::default(),
            &[c"no-such-device".to_owned()],
        );
        // The library writes without buffering, so its words are already there.
        let said = std::fs::read_to_string(muted_path()).unwrap_or_default();
        drop(muted);
        let error = result.unwrap_err();
        assert!(error.contains("no-such-device"), "{error}");
        assert!(
            said.trim().is_empty(),
            "the library wrote to the terminal: {said}"
        );
    }

    unsafe extern "C" {
        fn dup(fd: c_int) -> c_int;
        fn dup2(from: c_int, to: c_int) -> c_int;
        fn close(fd: c_int) -> c_int;
    }

    /// The file the terminal's error output is led to.
    fn muted_path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("vert-alsa-{}.txt", std::process::id()))
    }

    /// Leads the error output of the process into a file while it lives.
    struct Muted {
        saved: c_int,
    }

    impl Muted {
        fn new() -> Self {
            let file = std::fs::File::create(muted_path()).unwrap();
            // SAFETY: the descriptors are this process's own: the file just
            // created and the error output, which is put back in `drop`.
            let saved = unsafe { dup(2) };
            assert!(saved >= 0, "the error output could not be put aside");
            unsafe { dup2(std::os::fd::AsRawFd::as_raw_fd(&file), 2) };
            Self { saved }
        }
    }

    impl Drop for Muted {
        fn drop(&mut self) {
            // SAFETY: the descriptor saved in `new` is the error output.
            unsafe {
                dup2(self.saved, 2);
                close(self.saved);
            }
            std::fs::remove_file(muted_path()).ok();
        }
    }
}
