//! The sound of Windows, through `winmm`, opened at run time.
//!
//! Nothing is linked into the application: `winmm.dll`, which every Windows
//! has, is looked up when the first sound is played (see [`crate::sound`]).
//! It takes 16-bit mono PCM and plays it on the default output device, so the
//! sound follows the volume and the device the user has chosen.
//!
//! `VERT_AUDIO_DEVICE` changes nothing here: Windows has one default device.

use std::ffi::{c_char, c_uint, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use libloading::Library;

use super::{Output, Played, Stop};
use crate::tts::Audio;

/// The multimedia library of Windows.
const LIBRARY_NAME: &str = "winmm.dll";
/// `WAVE_MAPPER`: the default output device.
const WAVE_MAPPER: c_uint = u32::MAX;
/// `WAVE_FORMAT_PCM`: plain samples.
const FORMAT_PCM: u16 = 1;
/// `WAVE_FORMAT_QUERY`: ask whether the format plays, open nothing.
const FORMAT_QUERY: c_uint = 1;
/// `CALLBACK_NULL`: no callbacks.
const CALLBACK_NULL: c_uint = 0;
/// `WHDR_DONE`: the device is finished with the buffer. The device sets it
/// from its own thread.
const WHDR_DONE: u32 = 0x0000_0001;
/// `MMSYSERR_NOERROR`.
const NO_ERROR: c_uint = 0;
/// `WAVERR_BADFORMAT`: no output device plays this format.
const BAD_FORMAT: c_uint = 32;
/// How much is handed to the device at once, in seconds: the longest a stop
/// request may wait, and the pause between two checks of [`Stop`].
const CHUNK_SECONDS: f32 = 0.05;
/// Buffers in flight: while one plays, the next is ready and the third is
/// being refilled.
const BUFFERS: usize = 3;
/// The pause between two checks of the device.
const WAIT: std::time::Duration = std::time::Duration::from_millis(10);

/// `WAVEFORMATEX`, packed the way Windows declares it.
#[repr(C, packed(1))]
struct WaveFormat {
    format_tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    cb_size: u16,
}

impl WaveFormat {
    /// 16-bit mono at `rate` samples a second.
    fn pcm_mono(rate: u32) -> Self {
        Self {
            format_tag: FORMAT_PCM,
            channels: 1,
            samples_per_sec: rate,
            avg_bytes_per_sec: rate * 2,
            block_align: 2,
            bits_per_sample: 16,
            cb_size: 0,
        }
    }
}

/// `WAVEHDR`: one buffer handed to the device.
#[repr(C)]
struct Header {
    data: *mut c_char,
    length: u32,
    recorded: u32,
    user: usize,
    flags: AtomicU32,
    loops: u32,
    next: *mut Header,
    reserved: usize,
}

/// A buffer and the samples in it; it stays where it is while the device
/// plays it.
struct Buffer {
    header: Header,
    samples: Vec<i16>,
    /// Whether the device has been given this buffer and not finished with it.
    in_use: bool,
}

impl Buffer {
    fn new(capacity: usize) -> Self {
        let mut buffer = Self {
            header: Header {
                data: std::ptr::null_mut(),
                length: 0,
                recorded: 0,
                user: 0,
                flags: AtomicU32::new(0),
                loops: 0,
                next: std::ptr::null_mut(),
                reserved: 0,
            },
            samples: vec![0; capacity],
            in_use: false,
        };
        buffer.header.data = buffer.samples.as_mut_ptr().cast();
        buffer
    }

    fn done(&self) -> bool {
        self.header.flags.load(Ordering::Acquire) & WHDR_DONE != 0
    }
}

type Open = unsafe extern "system" fn(
    *mut c_void,
    c_uint,
    *const WaveFormat,
    usize,
    usize,
    c_uint,
) -> c_uint;
type Handle = unsafe extern "system" fn(*mut c_void) -> c_uint;
type BufferFn = unsafe extern "system" fn(*mut c_void, *mut Header, c_uint) -> c_uint;
type ErrorText = unsafe extern "system" fn(c_uint, *mut u16, c_uint) -> c_uint;

/// The loaded library.
struct Winmm {
    _library: Library,
    open: Open,
    prepare: BufferFn,
    unprepare: BufferFn,
    write: BufferFn,
    reset: Handle,
    close: Handle,
    error_text: ErrorText,
}

impl Winmm {
    fn load() -> Result<Self, String> {
        // SAFETY: loading the system's own multimedia library is safe; its
        // initialisation does nothing on its own.
        let library = unsafe { Library::new(LIBRARY_NAME) }
            .map_err(|error| format!("{LIBRARY_NAME}: {error}"))?;
        // SAFETY: every function is looked up by its name in the headers of
        // Windows (`mmsystem.h`) and only used if it was found.
        unsafe {
            Ok(Self {
                open: *library
                    .get(b"waveOutOpen\0")
                    .map_err(|error| format!("waveOutOpen: {error}"))?,
                prepare: *library
                    .get(b"waveOutPrepareHeader\0")
                    .map_err(|error| format!("waveOutPrepareHeader: {error}"))?,
                unprepare: *library
                    .get(b"waveOutUnprepareHeader\0")
                    .map_err(|error| format!("waveOutUnprepareHeader: {error}"))?,
                write: *library
                    .get(b"waveOutWrite\0")
                    .map_err(|error| format!("waveOutWrite: {error}"))?,
                reset: *library
                    .get(b"waveOutReset\0")
                    .map_err(|error| format!("waveOutReset: {error}"))?,
                close: *library
                    .get(b"waveOutClose\0")
                    .map_err(|error| format!("waveOutClose: {error}"))?,
                error_text: *library
                    .get(b"waveOutGetErrorTextW\0")
                    .map_err(|error| format!("waveOutGetErrorTextW: {error}"))?,
                _library: library,
            })
        }
    }

    /// The message of an error code, in the words of Windows.
    fn describe(&self, code: c_uint) -> String {
        if code == BAD_FORMAT {
            return "no output device plays 16-bit mono sound at this rate".into();
        }
        let mut text = [0_u16; 512];
        // SAFETY: the buffer is as long as told; the function only writes to it.
        let found = unsafe { (self.error_text)(code, text.as_mut_ptr(), text.len() as c_uint) };
        if found != NO_ERROR {
            return format!("error {code}");
        }
        let text = String::from_utf16_lossy(&text)
            .trim_end_matches(['\0', '.', '\r', '\n'])
            .to_owned();
        if text.is_empty() {
            return format!("error {code}");
        }
        format!("{text} ({code})")
    }

    /// Opens the default device for `rate`, or says why it cannot.
    fn open(&self, rate: u32) -> Result<Device<'_>, String> {
        let format = WaveFormat::pcm_mono(rate);
        let handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: `handle` and `format` are valid places to write and read;
        // no callback is given, so the two callback arguments mean nothing.
        let code = unsafe { (self.open)(handle, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        if code != NO_ERROR {
            return Err(self.describe(code));
        }
        let handle = NonNull::new(handle).ok_or("the device was opened but not returned")?;
        let capacity = ((rate as f32 * CHUNK_SECONDS) as usize).max(1);
        Ok(Device {
            winmm: self,
            handle,
            buffers: (0..BUFFERS).map(|_| Buffer::new(capacity)).collect(),
        })
    }

    /// Whether an output device plays the format of the voice, and otherwise
    /// why not. Nothing is opened.
    fn supports(&self, rate: u32) -> Result<(), String> {
        let format = WaveFormat::pcm_mono(rate);
        let handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: as in `open`; `WAVE_FORMAT_QUERY` leaves the device closed.
        let code = unsafe { (self.open)(handle, WAVE_MAPPER, &format, 0, 0, FORMAT_QUERY) };
        if code == NO_ERROR {
            Ok(())
        } else {
            Err(self.describe(code))
        }
    }

    /// Gives the device a buffer with `samples`.
    fn submit(
        &self,
        handle: NonNull<c_void>,
        buffer: &mut Buffer,
        samples: &[i16],
    ) -> Result<(), String> {
        buffer.samples[..samples.len()].copy_from_slice(samples);
        buffer.header.length = std::mem::size_of_val(samples) as u32;
        buffer.header.flags.store(0, Ordering::Release);
        let header = std::ptr::from_mut(&mut buffer.header);
        let size = std::mem::size_of::<Header>() as c_uint;
        // SAFETY: the device is open, the header and its buffer belong together
        // and stay where they are until the device is done with them.
        let code = unsafe { (self.prepare)(handle.as_ptr(), header, size) };
        if code != NO_ERROR {
            return Err(self.describe(code));
        }
        buffer.in_use = true;
        // SAFETY: the header was prepared for this device a moment ago.
        let code = unsafe { (self.write)(handle.as_ptr(), header, size) };
        if code != NO_ERROR {
            buffer.in_use = false;
            // SAFETY: the device did not take the buffer, so it is done with it.
            unsafe { (self.unprepare)(handle.as_ptr(), header, size) };
            return Err(self.describe(code));
        }
        Ok(())
    }

    /// Takes a finished buffer back from the device.
    fn release(&self, handle: NonNull<c_void>, buffer: &mut Buffer) -> Result<(), String> {
        let header = std::ptr::from_mut(&mut buffer.header);
        let size = std::mem::size_of::<Header>() as c_uint;
        // SAFETY: the device has flagged the buffer as done; this is the
        // documented moment to take it back.
        let code = unsafe { (self.unprepare)(handle.as_ptr(), header, size) };
        buffer.in_use = false;
        if code != NO_ERROR {
            return Err(self.describe(code));
        }
        Ok(())
    }
}

static GLOBAL: OnceLock<Result<Winmm, String>> = OnceLock::new();

/// The process-wide library, loaded on first use. A library that could not be
/// loaded is not looked for again.
fn global() -> Result<&'static Winmm, &'static str> {
    GLOBAL
        .get_or_init(Winmm::load)
        .as_ref()
        .map_err(String::as_str)
}

/// An open output device; closed when dropped.
struct Device<'a> {
    winmm: &'a Winmm,
    handle: NonNull<c_void>,
    buffers: Vec<Buffer>,
}

impl Device<'_> {
    /// Plays `samples`; returns with [`Played::Stopped`] when `stop` is set,
    /// leaving out what has not been played yet.
    fn play(&mut self, samples: &[i16], stop: &Stop) -> Result<Played, String> {
        let winmm = self.winmm;
        let handle = self.handle;
        let chunks: Vec<&[i16]> = samples.chunks(self.buffers[0].samples.len()).collect();
        let mut next = 0;
        let mut live = 0;
        for buffer in &mut self.buffers {
            if next == chunks.len() {
                break;
            }
            winmm.submit(handle, buffer, chunks[next])?;
            next += 1;
            live += 1;
        }
        let mut stopped = false;
        while live > 0 {
            if !stopped && stop.stopped() {
                // SAFETY: the device is open; this drops what it still holds
                // and marks every buffer as done.
                unsafe { (winmm.reset)(handle.as_ptr()) };
                stopped = true;
            }
            let mut progress = false;
            for buffer in &mut self.buffers {
                if !buffer.in_use || !buffer.done() {
                    continue;
                }
                winmm.release(handle, buffer)?;
                live -= 1;
                progress = true;
                if !stopped && next < chunks.len() {
                    winmm.submit(handle, buffer, chunks[next])?;
                    next += 1;
                    live += 1;
                }
            }
            if live > 0 && !progress {
                std::thread::sleep(WAIT);
            }
        }
        Ok(if stopped {
            Played::Stopped
        } else {
            Played::Heard(Output::Winmm)
        })
    }
}

impl Drop for Device<'_> {
    fn drop(&mut self) {
        if self.buffers.iter().any(|buffer| buffer.in_use) {
            // SAFETY: an error ended the playback early; whatever is still
            // queued is dropped so that the buffers can be taken back.
            unsafe { (self.winmm.reset)(self.handle.as_ptr()) };
            for buffer in &mut self.buffers {
                if buffer.in_use {
                    // SAFETY: the buffer was flagged as done by the reset.
                    unsafe {
                        (self.winmm.unprepare)(
                            self.handle.as_ptr(),
                            std::ptr::from_mut(&mut buffer.header),
                            std::mem::size_of::<Header>() as c_uint,
                        )
                    };
                }
            }
        }
        // SAFETY: the device is open and is closed here, once.
        unsafe { (self.winmm.close)(self.handle.as_ptr()) };
    }
}

/// The samples as the 16-bit integers the device takes.
fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

/// Plays `audio` on the default output device.
pub(super) fn play(audio: &Audio, stop: &Stop) -> Result<Played, String> {
    let winmm = global()?;
    let mut device = winmm.open(audio.sample_rate)?;
    device.play(&to_i16(&audio.samples), stop)
}

/// Whether an output device is ready for the voice's format, and otherwise
/// why not.
pub(super) fn probe() -> Result<String, String> {
    let winmm = global().map_err(str::to_owned)?;
    winmm
        .supports(22_050)
        .map(|()| "the default output device plays speech".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_structures_have_the_size_of_the_headers() {
        assert_eq!(std::mem::size_of::<WaveFormat>(), 18);
        // Two pointers and two `DWORD_PTR`s on 64-bit Windows.
        assert_eq!(
            std::mem::size_of::<Header>(),
            4 * std::mem::size_of::<usize>() + 16
        );
    }

    #[test]
    fn the_voice_format_is_what_the_voices_produce() {
        let format = WaveFormat::pcm_mono(22_050);
        // SAFETY: the fields are read through a raw pointer, which is allowed
        // for a packed structure.
        let (tag, channels, rate, align, bits) = unsafe {
            (
                std::ptr::addr_of!(format.format_tag).read(),
                std::ptr::addr_of!(format.channels).read(),
                std::ptr::addr_of!(format.samples_per_sec).read(),
                std::ptr::addr_of!(format.block_align).read(),
                std::ptr::addr_of!(format.bits_per_sample).read(),
            )
        };
        assert_eq!((tag, channels, rate, align, bits), (1, 1, 22_050, 2, 16));
    }

    #[test]
    fn samples_are_converted_within_range() {
        assert_eq!(
            to_i16(&[0.0, 1.0, -1.0, 2.0]),
            &[0, i16::MAX, -i16::MAX, i16::MAX]
        );
    }
}
