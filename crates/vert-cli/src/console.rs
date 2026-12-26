//! The terminal a command-line run talks to.
//!
//! The binary is a window program on Windows (`windows_subsystem = "windows"`
//! in the binary), so that starting the desktop application never flashes a
//! console window. A run with arguments therefore has no console of its own:
//! [`prepare`] attaches the one of the program that started it, unless the
//! output already goes to a pipe or a file, and switches its code page to
//! UTF-8 for the time of the run, so that Russian text appears as it is and
//! not as letters of the console's code page. [`Console`] puts the code page
//! back when it is dropped.
//!
//! On every other system both do nothing.

use std::io::{Read, Write};

/// The console as [`prepare`] left it; dropped when the run ends.
#[derive(Debug, Default, Clone)]
pub struct Console {
    /// The code page the console had before, to put back.
    #[cfg(target_os = "windows")]
    saved: Option<u32>,
}

/// Attaches the console of the program that started this one and makes it
/// show UTF-8.
pub fn prepare() -> Console {
    #[cfg(target_os = "windows")]
    {
        windows::prepare()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Console::default()
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(page) = self.saved {
            windows::restore(page);
        }
    }
}

/// The text of standard input. What a console hands over is UTF-8 already;
/// the bytes of a pipe are read as UTF-8 and, when they are not, on Windows
/// in the code page of the console, which is what `cmd` and PowerShell write
/// in.
pub fn read_stdin() -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes)?;
    #[cfg(target_os = "windows")]
    let fallback = Some(windows::text_in_console_code_page as Fallback);
    #[cfg(not(target_os = "windows"))]
    let fallback: Option<Fallback> = None;
    decode(&bytes, fallback)
}

/// How bytes that are no UTF-8 are read instead: the text, or `None` when they
/// are no text that way either.
type Fallback = fn(&[u8]) -> Option<String>;

/// Decodes the bytes of standard input. A byte order mark decides between
/// UTF-16 and UTF-8; bytes that are no UTF-8 go through `fallback` when there
/// is one, and are an error otherwise.
fn decode(bytes: &[u8], fallback: Option<Fallback>) -> std::io::Result<String> {
    // UTF-8 never starts with these two bytes, so the mark is unambiguous.
    let utf16 = match bytes {
        [0xff, 0xfe, rest @ ..] => Some((false, rest)),
        [0xfe, 0xff, rest @ ..] => Some((true, rest)),
        _ => None,
    };
    if let Some((big_endian, rest)) = utf16 {
        let units = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                if big_endian {
                    u16::from_be_bytes(*pair)
                } else {
                    u16::from_le_bytes(*pair)
                }
            })
            .collect::<Vec<_>>();
        return Ok(String::from_utf16_lossy(&units));
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(error) => {
            let Some(fallback) = fallback else {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, error));
            };
            fallback(bytes)
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not text"))?
        }
    };
    Ok(text)
}

/// Says that the application could not start: on the terminal when there is
/// one, otherwise in a message box, as the window program has no terminal.
pub fn report(message: &str) {
    #[cfg(target_os = "windows")]
    if !windows::stdout_is_usable() {
        windows::message_box(message);
        return;
    }
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{message}");
}

#[cfg(target_os = "windows")]
mod windows {
    use std::ffi::{c_int, c_uint, c_void};

    use super::Console;

    /// `ATTACH_PARENT_PROCESS`.
    const ATTACH_PARENT_PROCESS: usize = usize::MAX - 1;
    /// UTF-8.
    const UTF8: c_uint = 65001;
    /// `CP_OEMCP`: the code page of the console.
    const OEM: c_uint = 1;
    /// `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE`.
    const OUTPUT: c_uint = -11isize as c_uint;
    const ERROR: c_uint = -12isize as c_uint;
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: *mut c_void = -1isize as *mut c_void;
    /// `FILE_TYPE_UNKNOWN`: the handle is not good for anything.
    const UNKNOWN: c_uint = 0;
    /// `MB_OK | MB_ICONERROR`.
    const MESSAGE_BOX: c_uint = 0x0000_0010;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: usize) -> i32;
        fn GetStdHandle(which: c_uint) -> *mut c_void;
        fn GetFileType(handle: *mut c_void) -> c_uint;
        fn GetConsoleOutputCP() -> c_uint;
        fn SetConsoleOutputCP(page: c_uint) -> i32;
        fn MultiByteToWideChar(
            page: c_uint,
            flags: c_uint,
            bytes: *const u8,
            length: c_int,
            wide: *mut u16,
            count: c_int,
        ) -> c_int;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut c_void,
            text: *const u16,
            caption: *const u16,
            kind: c_uint,
        ) -> i32;
    }

    /// Whether a standard handle goes somewhere that can be written to.
    fn usable(which: c_uint) -> bool {
        // SAFETY: a query of a handle of this process.
        unsafe {
            let handle = GetStdHandle(which);
            !handle.is_null() && handle != INVALID && GetFileType(handle) != UNKNOWN
        }
    }

    pub fn stdout_is_usable() -> bool {
        usable(OUTPUT)
    }

    pub fn prepare() -> Console {
        if usable(OUTPUT) && usable(ERROR) {
            // A pipe or a file: nothing to attach, and the handles stay as they are.
            return Console { saved: None };
        }
        // SAFETY: attaching to the console of the program that started this
        // one; failing is normal for a run started from the desktop.
        if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
            return Console { saved: None };
        }
        // SAFETY: the code page of the console this process is attached to now.
        unsafe {
            let saved = GetConsoleOutputCP();
            if saved != UTF8 && SetConsoleOutputCP(UTF8) != 0 {
                Console { saved: Some(saved) }
            } else {
                Console { saved: None }
            }
        }
    }

    pub fn restore(page: u32) {
        // SAFETY: the page is the one the console had.
        unsafe {
            SetConsoleOutputCP(page);
        }
    }

    /// The bytes as text in the code page of the console; `None` when they
    /// are no text in it either.
    pub fn text_in_console_code_page(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() {
            return Some(String::new());
        }
        // SAFETY: the bytes are valid for as long as told. The first call asks
        // for the length of the text, the second fills a buffer of that length.
        unsafe {
            let length = MultiByteToWideChar(
                OEM,
                0,
                bytes.as_ptr(),
                bytes.len() as c_int,
                std::ptr::null_mut(),
                0,
            );
            if length <= 0 {
                return None;
            }
            let mut wide = vec![0_u16; length as usize];
            let written = MultiByteToWideChar(
                OEM,
                0,
                bytes.as_ptr(),
                bytes.len() as c_int,
                wide.as_mut_ptr(),
                length,
            );
            (written == length).then(|| String::from_utf16_lossy(&wide))
        }
    }

    /// A message box that waits to be closed.
    pub fn message_box(text: &str) {
        let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let text = wide(text);
        let caption = wide("Vert");
        // SAFETY: both strings are valid and ended; no window owns the box.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MESSAGE_BOX,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_is_taken_as_it_is() {
        assert_eq!(decode("кот".as_bytes(), None).unwrap(), "кот");
        assert_eq!(decode(b"", None).unwrap(), "");
    }

    #[test]
    fn a_byte_order_mark_tells_the_encoding_and_stays_out_of_the_text() {
        assert_eq!(decode(b"\xef\xbb\xbfcat", None).unwrap(), "cat");
        assert_eq!(decode(b"\xff\xfec\x00a\x00t\x00", None).unwrap(), "cat");
        assert_eq!(decode(b"\xfe\xff\x00c\x00a\x00t", None).unwrap(), "cat");
    }

    #[test]
    fn bytes_that_are_no_text_go_through_the_fallback() {
        let bytes = [0xf0, 0x28, 0x8c, 0x28];
        let decoded = decode(&bytes, Some(|_| Some("в консоли".to_owned()))).unwrap();
        assert_eq!(decoded, "в консоли");
        assert_eq!(
            decode(&bytes, Some(|_| None)).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(
            decode(&bytes, None).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_console_that_was_left_alone_stays_alone() {
        let console = Console::default();
        drop(console);
    }
}
