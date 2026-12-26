//! Command-line grammar.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use super::{exit_code, translate};

/// Translate text, manage language packs and settings.
#[derive(Parser, Debug)]
#[command(
    name = "vert",
    version,
    about = "Offline translator: words, sentences and pronunciation",
    args_conflicts_with_subcommands = true,
    after_help = "Examples:\n  \
        vert \"Привет, мир\" -t en                 translate, source language detected\n  \
        vert -t ru --speak \"Hello, how are you?\"  translate and pronounce\n  \
        vert -t en --json \"дело\"                 dictionary entry as JSON\n  \
        vert lang add en-ru                        install a language pack\n  \
        vert                                       no arguments: open the desktop app"
)]
pub struct Cli {
    /// Text to translate ("-" reads standard input)
    #[arg(value_name = "TEXT")]
    pub text: Option<String>,

    /// Target language, e.g. `en`, `ru`
    #[arg(short, long, value_name = "LANG")]
    pub to: Option<String>,

    /// Source language; detected automatically when omitted
    #[arg(short, long, value_name = "LANG")]
    pub from: Option<String>,

    /// Pronounce the translation
    #[arg(long)]
    pub speak: bool,

    /// Write the pronunciation to a WAV file instead of playing it
    #[arg(long, value_name = "FILE", requires = "speak")]
    pub wav: Option<PathBuf>,

    /// Print the result as JSON
    #[arg(long)]
    pub json: bool,

    /// Show the detected language and dictionary entries
    #[arg(short, long)]
    pub verbose: bool,

    /// Translate with a cloud provider for the best quality (sends the text over the network)
    #[arg(long, value_name = "PROVIDER")]
    pub cloud: Option<String>,

    /// Print timings and memory usage to stderr
    #[arg(long)]
    pub stats: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

impl Cli {
    /// Executes the command and returns the process exit code.
    ///
    /// `gui` opens the desktop app; it is `None` in builds without the `gui`
    /// feature so that the CLI crate itself never depends on the GUI crate.
    pub fn run(self, gui: Option<super::GuiLauncher>) -> i32 {
        let stdout = std::io::stdout();
        let stderr = std::io::stderr();
        let mut out = stdout.lock();
        let mut err = stderr.lock();

        match self.command {
            Some(Command::Gui) => match gui {
                Some(launch) => {
                    if !super::display_available() {
                        eprintln!("vert: no display found (set DISPLAY or WAYLAND_DISPLAY)");
                        return exit_code::USAGE;
                    }
                    match launch() {
                        Ok(()) => exit_code::OK,
                        Err(error) => {
                            eprintln!("vert: {error}");
                            exit_code::ENGINE
                        }
                    }
                }
                None => {
                    eprintln!("vert: this build has no graphical interface");
                    exit_code::USAGE
                }
            },
            Some(Command::Lang { action }) => super::lang::run(action, &mut out, &mut err),
            Some(Command::Config { action }) => super::config::run(action, &mut out, &mut err),
            Some(Command::Audio { test }) => super::audio::run(test, &mut out, &mut err),
            Some(Command::Dict { word }) => translate::run(
                translate::Request::dictionary(word, self.to, self.from, self.json),
                &mut out,
                &mut err,
            ),
            None => {
                let Some(text) = self.text else {
                    eprintln!("vert: nothing to translate; run `vert --help`");
                    return exit_code::USAGE;
                };
                translate::run(
                    translate::Request {
                        text,
                        to: self.to,
                        from: self.from,
                        json: self.json,
                        verbose: self.verbose,
                        stats: self.stats,
                        speak: self.speak,
                        wav: self.wav,
                        cloud: self.cloud,
                        dictionary_only: false,
                    },
                    &mut out,
                    &mut err,
                )
            }
        }
    }
}

/// Subcommands of `vert`.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Open the desktop application
    Gui,
    /// Manage language packs
    Lang {
        #[command(subcommand)]
        action: LangAction,
    },
    /// Show or change settings (`vert config set ui_lang ru`)
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,
    },
    /// Look up a single word in the dictionary (no sentence translation)
    Dict {
        /// Word to look up
        word: String,
    },
    /// Check how sound can be played on this desktop (`--test` plays a chime)
    Audio {
        /// Play a short chime after the checks
        #[arg(long)]
        test: bool,
    },
}

/// `vert config <action>`.
#[derive(Subcommand, Debug)]
pub enum ConfigAction {
    /// Change a setting
    Set {
        /// Setting name, e.g. `ui_lang`, `catalog`, `cloud`, `voice.ru`
        key: String,
        /// New value; an empty value clears the setting
        value: String,
    },
    /// Show one setting
    Get {
        /// Setting name
        key: String,
    },
    /// List all settings
    List,
}

/// `vert lang <action>`.
#[derive(Subcommand, Debug)]
pub enum LangAction {
    /// List available and installed language packs
    List,
    /// Install a language pack from a `.zip` file
    Add {
        /// Path to the pack
        id: String,
    },
    /// Remove an installed pack
    Remove {
        /// Pack id
        id: String,
    },
    /// Show details of an installed pack
    Info {
        /// Pack id
        id: String,
    },
}
