//! `vert` — a single binary that is a command-line tool when given arguments and
//! a desktop application when started without any.
//!
//! With arguments nothing graphical is ever initialised, so a command-line
//! translation pays only for what it uses.

// A window program on Windows: the desktop application then starts without a
// console window. A run with arguments attaches the console it was started
// from (see `vert_cli::console`).
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();

    // The terminal a command-line run talks to; put back before leaving.
    let console = if args.is_empty() {
        vert_cli::Console::default()
    } else {
        vert_cli::console::prepare()
    };

    let gui: Option<vert_cli::GuiLauncher> = {
        #[cfg(feature = "gui")]
        {
            Some(|| vert_gui::run().map_err(|error| error.to_string()))
        }
        #[cfg(not(feature = "gui"))]
        None
    };

    let code = match gui {
        Some(launch) if args.is_empty() && vert_cli::display_available() => match launch() {
            Ok(()) => vert_cli::exit_code::OK,
            Err(error) => {
                vert_cli::console::report(&format!("vert: {error}"));
                vert_cli::exit_code::ENGINE
            }
        },
        _ if args.is_empty() => {
            vert_cli::print_no_display_hint();
            vert_cli::exit_code::USAGE
        }
        _ => vert_cli::run(args, gui),
    };

    drop(console);
    std::process::exit(code);
}
