//! `vert-cli` — the command-line interface.
//!
//! The first line of the output is always the translation itself, so the result
//! can be piped; everything else (dictionary entries, timings, warnings) goes to
//! stderr or behind `--verbose`.

mod audio;
mod cli;
mod config;
pub mod console;
mod lang;
mod translate;

use std::ffi::OsString;

use clap::Parser;

pub use cli::{Cli, Command};

/// Opens the desktop application; provided by the binary when it is built with
/// the `gui` feature.
pub type GuiLauncher = fn() -> Result<(), String>;

pub use console::Console;

/// Whether a graphical session seems to be available.
pub fn display_available() -> bool {
    // Windows and macOS always have one; on Linux a session says so.
    cfg!(any(target_os = "windows", target_os = "macos"))
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("DISPLAY").is_some()
}

/// Exit codes used by the `vert` binary.
pub mod exit_code {
    /// Everything succeeded.
    pub const OK: i32 = 0;
    /// Invalid arguments.
    pub const USAGE: i32 = 2;
    /// No installed language pack covers the requested languages.
    pub const NO_PACK: i32 = 3;
    /// A translation engine failed.
    pub const ENGINE: i32 = 4;
}

/// Prints a short hint when the binary is started without arguments and without a
/// display: there is no window to open, so show how to use the command line.
pub fn print_no_display_hint() {
    println!(
        "vert {} — offline translator (CLI + GUI)\n\
         \n\
         Started without arguments, vert opens the desktop app, but no display was found\n\
         (set DISPLAY or WAYLAND_DISPLAY).\n\
         \n\
         Command line usage:\n\
         \n\
         vert \"Привет, мир\" -t en           translate, source language detected\n\
         vert -t ru \"Hello, how are you?\"    translate into Russian\n\
         \n\
         Run `vert --help` for all commands.",
        env!("CARGO_PKG_VERSION")
    );
}

/// Runs the command-line interface and returns the process exit code.
pub fn run(args: Vec<OsString>, gui: Option<GuiLauncher>) -> i32 {
    let cli = match Cli::try_parse_from(std::iter::once(OsString::from("vert")).chain(args)) {
        Ok(cli) => cli,
        Err(err) => {
            use clap::error::ErrorKind;
            // `--help` and `--version` are not errors: print them and exit successfully.
            let code = match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => exit_code::OK,
                _ => exit_code::USAGE,
            };
            let _ = err.print();
            return code;
        }
    };
    cli.run(gui)
}
