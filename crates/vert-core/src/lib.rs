//! `vert-core` — the translation engine without any UI.
//!
//! The engine is organised around one idea: do as little as possible, as late as
//! possible. A dictionary lookup memory-maps an index and decodes one record; the
//! neural translation model and the speech synthesiser are loaded on first use on
//! their own threads and dropped again after an idle timeout, so the memory they
//! use goes back to the operating system.

pub mod cloud;
pub mod detect;
pub mod dict;
pub mod engine;
pub mod lang;
pub mod packs;
pub mod settings;
pub mod stats;

#[cfg(feature = "tts")]
pub mod sound;

#[cfg(feature = "tts")]
pub mod speech;

#[cfg(feature = "mt")]
pub mod mt;

#[cfg(feature = "tts")]
pub mod tts;
