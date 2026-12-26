//! Building Vert language packs from the downloaded sources.
//!
//! * [`kaikki`] reads the Wiktionary dumps as kaikki.org writes them.
//! * [`dictionary`] turns two dumps into a dictionary component.
//! * [`pair`], [`voice`] and [`runtime`] write the packs themselves;
//!   [`catalog`] writes `index.json` for them.
//! * [`licenses`] holds the texts of `LICENSES.txt` and the voice licences.

pub mod catalog;
pub mod dictionary;
pub mod kaikki;
pub mod licenses;
pub mod pair;
pub mod runtime;
pub mod voice;

/// A build tool; errors are messages for the person running it.
pub type BuildResult<T> = Result<T, Box<dyn std::error::Error>>;
