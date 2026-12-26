//! `vert audio`: what this desktop offers for playing sound.
//!
//! The first thing to run when the speakers stay silent. It looks at every way
//! the application can play sound without making any, and with `--test` it
//! plays a short chime and says through which way it was heard.

use std::io::Write;

use super::exit_code;

/// Width of the column of the ways, for the alignment of the report.
const COLUMN: usize = 15;

/// Runs `vert audio` and returns the exit code.
pub fn run(test: bool, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let checks = vert_core::sound::diagnose();
    let mut usable = false;
    writeln!(out, "audio output").ok();
    for check in &checks {
        match &check.verdict {
            Ok(verdict) => {
                usable = true;
                writeln!(out, "  {:<COLUMN$}{}", check.way, verdict).ok();
            }
            Err(why) => {
                let mut lines = why.lines();
                writeln!(
                    out,
                    "  {:<COLUMN$}{}",
                    check.way,
                    lines.next().unwrap_or_default()
                )
                .ok();
                for line in lines {
                    writeln!(out, "  {:<COLUMN$}{}", "", line).ok();
                }
            }
        }
    }
    if !test {
        return if usable {
            exit_code::OK
        } else {
            exit_code::ENGINE
        };
    }
    writeln!(out, "playing a chime…").ok();
    let _ = out.flush();
    let stop = vert_core::sound::Stop::default();
    match vert_core::sound::play(&vert_core::sound::chime(), &stop) {
        Ok(vert_core::sound::Played::Heard(output)) => {
            writeln!(out, "heard through {}", output.name()).ok();
            exit_code::OK
        }
        Ok(vert_core::sound::Played::Stopped) => {
            writeln!(out, "stopped before anything was heard").ok();
            exit_code::OK
        }
        Err(failure) => {
            for (way, why) in &failure.attempts {
                writeln!(err, "vert: {way}: {why}").ok();
            }
            exit_code::ENGINE
        }
    }
}
