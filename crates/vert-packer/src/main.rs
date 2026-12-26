//! `vert-packer` — builds language packs from the sources in `.downloads/`.
//!
//! ```text
//! vert-packer pair                         en-ru: dictionary and translation models
//! vert-packer voice ru_RU-denis-medium     a voice pack
//! vert-packer runtime [--platform P]       the speech runtime for a platform
//! vert-packer catalog                      index.json for everything in dist/
//! vert-packer dict                         the dictionary alone, for debugging
//! ```

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use vert_packer::{BuildResult, catalog, dictionary, pair, runtime, voice};

#[derive(Parser, Debug)]
#[command(
    name = "vert-packer",
    version,
    about = "Builds Vert language packs from the sources in .downloads/"
)]
struct Cli {
    /// Where the downloaded sources live (default: `$VERT_ROOT/.downloads` or `.downloads`)
    #[arg(long, global = true, value_name = "DIR")]
    downloads: Option<PathBuf>,
    /// Where the packs are written
    #[arg(long, global = true, value_name = "DIR", default_value = "dist")]
    out: PathBuf,
    /// Build date recorded in the packs, `YYYY-MM-DD` (default: today)
    #[arg(long, global = true, value_name = "DATE")]
    date: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Build the dictionary component of a language pair from the kaikki dumps
    Dict {
        /// Language the entries are keyed by
        #[arg(long, default_value = "en")]
        from: String,
        /// Language of the translations
        #[arg(long, default_value = "ru")]
        to: String,
        /// Directory for the component (default: `<out>/dict/<from>-<to>`)
        #[arg(long, value_name = "DIR")]
        output: Option<PathBuf>,
    },
    /// Build a language-pair pack: dictionary and translation models
    Pair {
        /// First language of the pair
        #[arg(long, default_value = "en")]
        from: String,
        /// Second language of the pair
        #[arg(long, default_value = "ru")]
        to: String,
        /// Model size class from the Mozilla registry
        #[arg(long, default_value = "base-memory")]
        tier: String,
        /// Version of the pack
        #[arg(long, default_value = "1.0.0")]
        version: String,
        /// Reuse a dictionary component instead of building one
        #[arg(long, value_name = "DIR")]
        dict: Option<PathBuf>,
    },
    /// Build a voice pack from a downloaded Piper voice
    Voice {
        /// Voice directory name, e.g. `ru_RU-denis-medium`
        voice: String,
        /// Version of the pack
        #[arg(long, default_value = "1.0.0")]
        version: String,
    },
    /// Build the speech runtime pack: ONNX Runtime, espeak-ng and its data
    Runtime {
        /// Platform the libraries are for: linux-x86_64 or windows-x86_64
        #[arg(long, default_value = "linux-x86_64")]
        platform: String,
        /// Version of the pack
        #[arg(long, default_value = "1.0.0")]
        version: String,
        /// The ONNX Runtime library (default: $VERT_ORT_LIB, else the project's)
        #[arg(long, value_name = "FILE")]
        onnxruntime: Option<PathBuf>,
        /// The espeak-ng library (default: $VERT_ESPEAK_LIB, else the project's)
        #[arg(long, value_name = "FILE")]
        espeak_lib: Option<PathBuf>,
        /// The espeak-ng-data directory (default: $VERT_ESPEAK_DATA, else the project's)
        #[arg(long, value_name = "DIR")]
        espeak_data: Option<PathBuf>,
        /// A file that goes next to ONNX Runtime; repeatable
        #[arg(long, value_name = "FILE")]
        alongside: Vec<PathBuf>,
    },
    /// Generate index.json for the packs in the output directory
    Catalog {
        /// Address the packs will be downloadable from
        #[arg(long, value_name = "URL", default_value = "https://example.com/vert/")]
        base_url: String,
    },
}

fn main() {
    let cli = Cli::parse();
    let downloads = cli.downloads.clone().unwrap_or_else(|| {
        let root = std::env::var_os("VERT_ROOT").map(PathBuf::from);
        root.map_or_else(
            || PathBuf::from(".downloads"),
            |root| root.join(".downloads"),
        )
    });
    let date = cli.date.clone().or_else(vert_core::dict::today);
    let mut log = |message: &str| eprintln!("{message}");

    let result: BuildResult<()> = match &cli.command {
        Command::Dict { from, to, output } => {
            let out = output
                .clone()
                .unwrap_or_else(|| cli.out.join("dict").join(format!("{from}-{to}")));
            let options = dictionary::Options {
                kaikki: downloads.join("kaikki"),
                from: from.clone(),
                to: to.clone(),
                out,
                date,
            };
            dictionary::build(&options, &mut log).map(|stats| {
                log(&format!(
                    "{} entries, {} keys, {} form-of entries ({} resolved to a lemma), {} ms",
                    stats.entries,
                    stats.keys,
                    stats.form_of,
                    stats.resolved,
                    (stats.seconds * 1000.0) as u64
                ));
            })
        }
        Command::Pair {
            from,
            to,
            tier,
            version,
            dict,
        } => pair::build(
            &pair::Options {
                from: from.clone(),
                to: to.clone(),
                tier: tier.clone(),
                version: version.clone(),
                downloads: downloads.clone(),
                out: cli.out.clone(),
                date,
                dict: dict.clone(),
            },
            &mut log,
        )
        .map(|path| {
            log(&format!("wrote {}", path.display()));
        }),
        Command::Voice { voice, version } => voice::build(
            &voice::Options {
                voice: voice.clone(),
                version: version.clone(),
                downloads: downloads.clone(),
                out: cli.out.clone(),
                date,
            },
            &mut log,
        )
        .map(|path| {
            log(&format!("wrote {}", path.display()));
        }),
        Command::Runtime {
            platform,
            version,
            onnxruntime,
            espeak_lib,
            espeak_data,
            alongside,
        } => runtime::build(
            &runtime::Options {
                platform: platform.clone(),
                version: version.clone(),
                espeak_lib: espeak_lib.clone().unwrap_or_else(|| {
                    default_path(
                        "VERT_ESPEAK_LIB",
                        &runtime::default_espeak_library(platform),
                    )
                }),
                espeak_data: espeak_data.clone().unwrap_or_else(|| {
                    default_path("VERT_ESPEAK_DATA", runtime::DEFAULT_ESPEAK_DATA)
                }),
                onnxruntime: onnxruntime.clone().unwrap_or_else(|| {
                    default_path("VERT_ORT_LIB", &runtime::default_onnxruntime(platform))
                }),
                alongside: alongside.to_vec(),
                out: cli.out.clone(),
                date,
            },
            &mut log,
        )
        .map(|path| {
            log(&format!("wrote {}", path.display()));
        }),
        Command::Catalog { base_url } => catalog::build(&cli.out, base_url, date).map(|path| {
            log(&format!("wrote {}", path.display()));
        }),
    };

    if let Err(error) = result {
        eprintln!("vert-packer: {error}");
        std::process::exit(1);
    }
}

/// A path from the environment, or relative to the project root.
fn default_path(variable: &str, fallback: &str) -> PathBuf {
    if let Some(path) = std::env::var_os(variable) {
        return PathBuf::from(path);
    }
    match std::env::var_os("VERT_ROOT") {
        Some(root) => PathBuf::from(root).join(fallback),
        None => PathBuf::from(fallback),
    }
}
