//! PulseAudio through its simple interface, opened at run time with `dlopen`.
//!
//! This is the second way of playing inside the process (after ALSA, see
//! [`super::alsa`]): it talks to the sound server directly and so serves a
//! desktop whose ALSA has no route to it. PipeWire answers to the same
//! protocol. The server is given the whole sound at once, which is why a stop
//! here ends the sound at once rather than at the next pause.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::Duration;

use libloading::Library;

use super::{Output, Played, Stop};
use crate::tts::Audio;

/// Library file names, most specific first.
const LIBRARY_NAMES: &[&str] = &["libpulse-simple.so.0", "libpulse-simple.so"];
/// `PA_STREAM_PLAYBACK`.
const PLAYBACK: c_int = 1;
/// `PA_SAMPLE_S16LE`.
const S16LE: c_int = 3;
/// How long the server may take to accept a stream.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const c_void,
    *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Drain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);
type Strerror = unsafe extern "C" fn(c_int) -> *const c_char;

/// `pa_sample_spec`: the format, the rate and the number of channels.
#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: c_uint,
    channels: u8,
}

struct Pulse {
    _library: Library,
    new: New,
    write: Write,
    drain: Drain,
    free: Free,
    strerror: Strerror,
}

impl Pulse {
    fn load() -> Result<Self, String> {
        let mut first_error = None;
        for name in LIBRARY_NAMES {
            // SAFETY: loading a C library is safe as long as its
            // initialisation is; PulseAudio's does nothing on its own.
            match unsafe { Library::new(name) } {
                Ok(library) => {
                    return Self::symbols(library).map_err(|error| format!("{name}: {error}"));
                }
                Err(error) => {
                    first_error.get_or_insert(format!("{name}: {error}"));
                }
            }
        }
        Err(first_error.unwrap_or_else(|| "libpulse-simple was not found".into()))
    }

    fn symbols(library: Library) -> Result<Self, String> {
        // The signatures are those of PulseAudio's `simple.h` and `error.h`.
        Ok(Self {
            new: symbol(&library, b"pa_simple_new\0")?,
            write: symbol(&library, b"pa_simple_write\0")?,
            drain: symbol(&library, b"pa_simple_drain\0")?,
            free: symbol(&library, b"pa_simple_free\0")?,
            strerror: symbol(&library, b"pa_strerror\0")?,
            _library: library,
        })
    }

    /// The message of an error code, the way PulseAudio words it.
    fn describe(&self, code: c_int) -> String {
        // SAFETY: `pa_strerror` returns a static string and is only read.
        let message = unsafe { (self.strerror)(code) };
        if message.is_null() {
            return format!("error {code}");
        }
        // SAFETY: the string is valid and NUL-terminated.
        let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
        format!("{message} ({code})")
    }

    /// Opens a stream to the server of the desktop, without naming a device,
    /// so the sound goes where the user has pointed the output.
    fn open(&self, rate: u32) -> Result<Stream<'_>, String> {
        let spec = SampleSpec {
            format: S16LE,
            rate,
            channels: 1,
        };
        let mut error: c_int = 0;
        // SAFETY: every pointer is valid or null; the names are read only; the
        // sample specification is filled in above; the error code is written
        // to `error` before a null is returned.
        let handle = unsafe {
            (self.new)(
                std::ptr::null(),
                c"Vert".as_ptr(),
                PLAYBACK,
                std::ptr::null(),
                c"Speech".as_ptr(),
                &spec,
                std::ptr::null(),
                std::ptr::null(),
                &mut error,
            )
        };
        match NonNull::new(handle) {
            Some(handle) => Ok(Stream {
                pulse: self,
                handle,
            }),
            None => Err(self.describe(error)),
        }
    }

    /// Opens a stream as [`open`] does, on a helper thread: a server that
    /// neither accepts nor refuses costs a few seconds of waiting, not the
    /// rest of the run.
    fn connect(pulse: &'static Pulse, rate: u32) -> Result<Stream<'static>, String> {
        let (done, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("vert-sound-connect".into())
            .spawn(move || {
                let _ = done.send(pulse.open(rate));
            })
            .map_err(|error| error.to_string())?;
        result
            .recv_timeout(CONNECT_TIMEOUT)
            .map_err(|_| "the sound server did not answer in time".to_owned())?
    }
}

/// Looks a function up by name; `Err` when the library has no such function.
fn symbol<T: Copy>(library: &Library, name: &[u8]) -> Result<T, String> {
    // SAFETY: the signature of every function looked up here was taken from
    // PulseAudio's headers, and the symbol is only read.
    unsafe { library.get(name) }
        .map(|symbol| *symbol)
        .map_err(|error| error.to_string())
}

static GLOBAL: OnceLock<Result<Pulse, String>> = OnceLock::new();

/// The process-wide PulseAudio, loaded on first use. A library that could not
/// be loaded is not looked for again.
fn global() -> Result<&'static Pulse, &'static str> {
    GLOBAL
        .get_or_init(Pulse::load)
        .as_ref()
        .map_err(String::as_str)
}

/// An open playback stream; closed when dropped, which also ends the sound.
struct Stream<'a> {
    pulse: &'a Pulse,
    handle: NonNull<c_void>,
}

// SAFETY: a stream is used from one thread at a time. It is opened on a helper
// thread and handed over, before any call is made on it.
unsafe impl Send for Stream<'_> {}

impl Stream<'_> {
    /// Gives the server the samples, waiting until it has taken them all.
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let mut error: c_int = 0;
        // SAFETY: the stream is valid; the buffer is valid for `bytes.len()`
        // bytes for the duration of the call, which does not return before the
        // server has taken everything.
        let failed = unsafe {
            (self.pulse.write)(
                self.handle.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len(),
                &mut error,
            )
        } < 0;
        if failed {
            return Err(self.pulse.describe(error));
        }
        Ok(())
    }

    /// Waits until the server has played everything it was given.
    fn drain(&self) -> Result<(), String> {
        let mut error: c_int = 0;
        // SAFETY: the stream is valid; the error code is written before a
        // failure is returned.
        let failed = unsafe { (self.pulse.drain)(self.handle.as_ptr(), &mut error) } < 0;
        if failed {
            return Err(self.pulse.describe(error));
        }
        Ok(())
    }
}

impl Drop for Stream<'_> {
    fn drop(&mut self) {
        // SAFETY: the stream is valid and is freed here, once.
        unsafe { (self.pulse.free)(self.handle.as_ptr()) };
    }
}

/// Plays `audio` through the sound server of the desktop.
pub(super) fn play(audio: &Audio, stop: &Stop) -> Result<Played, String> {
    let pulse = global()?;
    let stream = Pulse::connect(pulse, audio.sample_rate)?;
    if stop.stopped() {
        return Ok(Played::Stopped); // dropped here: the server forgets the stream
    }
    let samples: Vec<i16> = audio
        .samples
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect();
    // SAFETY: reading the representation of a slice of plain numbers as bytes.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            samples.as_ptr().cast(),
            std::mem::size_of_val(samples.as_slice()),
        )
    };
    stream.write(bytes)?;
    if stop.stopped() {
        return Ok(Played::Stopped);
    }
    stream.drain()?;
    Ok(Played::Heard(Output::Pulse))
}

/// Whether the sound server accepts a stream, and otherwise why not.
pub(super) fn probe() -> Result<String, String> {
    let pulse = global().map_err(str::to_owned)?;
    // Dropped at once: the stream is only opened to see whether it can be.
    Pulse::connect(pulse, 22_050)?;
    Ok("the sound server accepts a stream".into())
}
