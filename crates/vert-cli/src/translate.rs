//! The `vert <TEXT>` and `vert dict <WORD>` commands.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Instant;

use vert_core::detect;
use vert_core::engine::{Engine, EngineError, Route, Settings, Translation};
use vert_core::lang::{BadLangCode, Lang};

use super::exit_code;

/// A translation request parsed from the command line.
#[derive(Debug, Clone)]
pub struct Request {
    /// Text to translate, or `-` for standard input.
    pub text: String,
    /// Target language code.
    pub to: Option<String>,
    /// Source language code; `None` means "detect".
    pub from: Option<String>,
    /// Print the result as JSON.
    pub json: bool,
    /// Show the detected language and dictionary entries.
    pub verbose: bool,
    /// Print timings and memory usage to stderr.
    pub stats: bool,
    /// Pronounce the translation.
    pub speak: bool,
    /// Write the pronunciation to this WAV file instead of playing it.
    pub wav: Option<PathBuf>,
    /// Cloud provider to use instead of the offline engine.
    pub cloud: Option<String>,
    /// Only look the text up in the dictionary.
    pub dictionary_only: bool,
}

impl Request {
    /// Builds a request for `vert dict <WORD>`.
    pub fn dictionary(word: String, to: Option<String>, from: Option<String>, json: bool) -> Self {
        Self {
            text: word,
            to,
            from,
            json,
            verbose: true,
            stats: false,
            speak: false,
            wav: None,
            cloud: None,
            dictionary_only: true,
        }
    }

    /// Parses the `--from` and `--to` language codes.
    fn languages(&self) -> Result<(Option<Lang>, Option<Lang>), BadLangCode> {
        let from = self.from.as_deref().map(Lang::from_str).transpose()?;
        let to = self.to.as_deref().map(Lang::from_str).transpose()?;
        Ok((from, to))
    }
}

/// Cloud providers accepted by `--cloud`.
const CLOUD_PROVIDERS: [&str; 2] = ["deepl", "openai"];

/// Runs a translation request and returns the process exit code.
pub fn run(req: Request, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let started = Instant::now();

    let (from, to) = match req.languages() {
        Ok(langs) => langs,
        Err(error) => {
            writeln!(err, "vert: {error}").ok();
            return exit_code::USAGE;
        }
    };
    if let Some(provider) = req.cloud.as_deref()
        && !CLOUD_PROVIDERS.contains(&provider)
    {
        writeln!(
            err,
            "vert: unknown cloud provider `{provider}` (expected {})",
            CLOUD_PROVIDERS.join(" or ")
        )
        .ok();
        return exit_code::USAGE;
    }

    let text = if req.text == "-" {
        match super::console::read_stdin() {
            Ok(text) => text,
            Err(_) => {
                writeln!(err, "vert: could not read standard input").ok();
                return exit_code::USAGE;
            }
        }
    } else {
        req.text.clone()
    };
    let text = text.trim();
    if text.is_empty() {
        writeln!(err, "vert: nothing to translate").ok();
        return exit_code::USAGE;
    }

    let saved = vert_core::settings::Settings::load();
    let settings = Settings {
        cloud: req.cloud.clone().or(saved.cloud),
        voices: saved.voices.into_iter().collect(),
        ..Settings::default()
    };
    let engine = match vert_core::packs::InstalledPacks::open() {
        Ok(packs) => Engine::with_packs(packs, settings),
        Err(error) => return engine_error(err, &EngineError::Packs(error)),
    };
    if engine.languages().is_empty() {
        writeln!(
            err,
            "vert: no language pack is installed; run `vert lang add en-ru`"
        )
        .ok();
        return exit_code::NO_PACK;
    }

    // The target language when it was not named: the other language of the
    // installed pair.
    let to = match to {
        Some(to) => to,
        None => match infer_target(&engine, text, from.as_ref()) {
            Some(to) => to,
            None => {
                writeln!(err, "vert: name the target language, e.g. `-t ru`").ok();
                return exit_code::USAGE;
            }
        },
    };
    // Text that is already in the target language, with its own language left
    // to detection, is meant for the other language.
    let (to, meant) = match from {
        None => match engine.turn_round(text, &to) {
            Some(other) => (other, Some(to)),
            None => (to, None),
        },
        Some(_) => (to, None),
    };
    if let Some(meant) = &meant {
        writeln!(
            err,
            "note: the text is {}, so it was translated into {}",
            meant.english_name(),
            to.english_name()
        )
        .ok();
    }

    if req.dictionary_only {
        return dictionary(&engine, text, &from, &to, &req, out, err);
    }

    let answer = match engine.translate(text, from.as_ref(), &to) {
        Ok(answer) => answer,
        Err(error) => return engine_error(err, &error),
    };

    if req.json {
        match serde_json::to_string_pretty(&answer) {
            Ok(json) => writeln!(out, "{json}").ok(),
            Err(error) => {
                writeln!(err, "vert: {error}").ok();
                return exit_code::ENGINE;
            }
        };
    } else {
        // The first line is always the translation itself, so that the output
        // can be piped; everything else goes to stderr.
        writeln!(out, "{}", answer.output).ok();
        let interactive = std::io::stderr().is_terminal();
        if req.verbose || (interactive && answer.route != Route::Model) {
            details(&answer, err);
        }
        for note in &answer.notes {
            writeln!(err, "note: {note}").ok();
        }
        // The answer was the correction of a misspelt word, not a translation:
        // the output is still useful (it is the word that was meant), but the
        // error says plainly that nothing was translated.
        if answer.route == Route::Dictionary
            && answer.dictionary.entries.is_empty()
            && answer.dictionary.reverse.is_empty()
        {
            if answer.dictionary.suggestions.is_empty() {
                writeln!(
                    err,
                    "vert: `{text}` is not in the dictionary and there is no model for {} → {}",
                    answer.from, answer.to
                )
                .ok();
                return exit_code::NO_PACK;
            }
            writeln!(
                err,
                "vert: `{text}` is not in the dictionary; shown above is the nearest word"
            )
            .ok();
        }
    }

    if req.speak {
        let code = speak(&engine, &answer, &req, err);
        if code != exit_code::OK {
            return code;
        }
    }
    if req.stats {
        report_stats(err, started);
    }
    exit_code::OK
}

/// The language to translate into when `-t` is missing.
fn infer_target(engine: &Engine, text: &str, from: Option<&Lang>) -> Option<Lang> {
    let languages = engine.languages();
    let from = match from {
        Some(from) => from.clone(),
        None => {
            let candidates: Vec<&str> = languages.iter().map(String::as_str).collect();
            Lang::new(detect::detect(text, &candidates)?)
        }
    };
    let others: Vec<&String> = languages
        .iter()
        .filter(|language| *language != from.code())
        .collect();
    match others.as_slice() {
        [only] => Some(Lang::new((*only).clone())),
        _ => None,
    }
}

/// `vert dict`: the dictionary entry alone.
fn dictionary(
    engine: &Engine,
    text: &str,
    from: &Option<Lang>,
    to: &Lang,
    req: &Request,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let languages = engine.languages();
    let from = match from {
        Some(from) => from.clone(),
        None => {
            let candidates: Vec<&str> = languages.iter().map(String::as_str).collect();
            match detect::detect(text, &candidates) {
                Some(language) => Lang::new(language),
                None => {
                    writeln!(
                        err,
                        "vert: the language of `{text}` is unclear; name it with `-f`"
                    )
                    .ok();
                    return exit_code::USAGE;
                }
            }
        }
    };
    let lookup = match engine.lookup(text, &from, to) {
        Ok(lookup) => lookup,
        Err(error) => return engine_error(err, &error),
    };
    if req.json {
        let json = serde_json::json!({
            "input": text,
            "from": from.code(),
            "to": to.code(),
            "as_form": lookup.as_form,
            "entries": lookup.entries,
            "reverse": lookup.reverse,
            "suggestions": lookup.suggestions,
        });
        match serde_json::to_string_pretty(&json) {
            Ok(json) => writeln!(out, "{json}").ok(),
            Err(error) => {
                writeln!(err, "vert: {error}").ok();
                return exit_code::ENGINE;
            }
        };
        return exit_code::OK;
    }

    if lookup.entries.is_empty() && lookup.reverse.is_empty() {
        writeln!(out, "(not found)").ok();
        if !lookup.suggestions.is_empty() {
            writeln!(out, "did you mean: {}?", lookup.suggestions.join(", ")).ok();
        }
        return exit_code::OK;
    }
    if lookup.as_form
        && let Some(entry) = lookup.entries.first()
    {
        writeln!(
            out,
            "{} is a form of {} ({})",
            text,
            entry.word,
            entry.pos.name()
        )
        .ok();
    }
    for entry in &lookup.entries {
        show_entry(entry, out);
    }
    for entry in &lookup.reverse {
        writeln!(out, "⇢ {}", entry.word).ok();
        show_entry(entry, out);
    }
    exit_code::OK
}

/// The answer and how it was made, for a person at a terminal.
fn details(answer: &Translation, err: &mut dyn Write) {
    writeln!(
        err,
        "# {} → {}: {}",
        answer.from,
        answer.to,
        answer.route.name()
    )
    .ok();
    let lookup = &answer.dictionary;
    if lookup.as_form
        && let Some(entry) = lookup.entries.first()
    {
        let tags = entry
            .forms
            .iter()
            .find(|form| {
                vert_core::dict::normalize(&form.text) == vert_core::dict::normalize(&answer.input)
            })
            .map(|form| form.tags.join(" "))
            .unwrap_or_default();
        if tags.is_empty() {
            writeln!(err, "# `{}` is a form of {}", answer.input, entry.word).ok();
        } else {
            writeln!(
                err,
                "# `{}` is a form of {} ({tags})",
                answer.input, entry.word
            )
            .ok();
        }
    }
    if answer.route == Route::Dictionary {
        for entry in &lookup.entries {
            show_entry(entry, err);
        }
        for entry in &lookup.reverse {
            writeln!(err, "⇢ {}", entry.word).ok();
            show_entry(entry, err);
        }
    }
    if !lookup.suggestions.is_empty() {
        writeln!(err, "# did you mean: {}?", lookup.suggestions.join(", ")).ok();
    }
}

/// One entry as a person reads it.
fn show_entry(entry: &vert_core::dict::Entry, out: &mut dyn Write) {
    let mut head = format!("{}  {}", entry.word, entry.pos.name());
    if let Some(ipa) = &entry.ipa {
        head.push_str(&format!("  /{ipa}/"));
    }
    if let Some(gender) = entry.gender {
        head.push_str(&format!("  ({gender})"));
    }
    writeln!(out, "{head}").ok();
    for (index, sense) in entry.senses.iter().enumerate() {
        let tags = if sense.tags.is_empty() {
            String::new()
        } else {
            format!("  [{}]", sense.tags.join(", "))
        };
        let translations = sense
            .translations
            .iter()
            .map(|translation| match translation.gender {
                Some(gender) => format!("{} ({gender})", translation.word),
                None => translation.word.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        if entry.lang == 0 && !translations.is_empty() {
            writeln!(
                out,
                "  {:>2}. {translations} — {}{tags}",
                index + 1,
                sense.gloss
            )
            .ok();
        } else {
            writeln!(out, "  {:>2}. {}{tags}", index + 1, sense.gloss).ok();
        }
        if let Some(example) = &sense.example {
            match &example.translation {
                Some(translation) => writeln!(out, "      {} — {}", example.text, translation).ok(),
                None => writeln!(out, "      {}", example.text).ok(),
            };
        }
    }
    if !entry.forms.is_empty() {
        let forms = entry
            .forms
            .iter()
            .map(|form| format!("{} ({})", form.text, form.tags.join(" ")))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(out, "  forms: {forms}").ok();
    }
}

/// Synthesises the translation and plays or saves it.
fn speak(engine: &Engine, answer: &Translation, req: &Request, err: &mut dyn Write) -> i32 {
    let started = Instant::now();
    let audio = match engine.speak(answer.to.code(), &answer.output) {
        Ok(audio) => audio,
        Err(error) => {
            writeln!(err, "vert: {error}").ok();
            return exit_code::ENGINE;
        }
    };
    let duration = audio.duration();
    match &req.wav {
        Some(path) => match vert_core::tts::wav::write(path, &audio) {
            Ok(()) => {
                writeln!(
                    err,
                    "wrote {} ({:.1} s, {:.0} ms)",
                    path.display(),
                    duration.as_secs_f64(),
                    started.elapsed().as_secs_f64() * 1000.0
                )
                .ok();
                exit_code::OK
            }
            Err(error) => {
                writeln!(err, "vert: {}: {error}", path.display()).ok();
                exit_code::ENGINE
            }
        },
        None => play(&audio, duration, started, err),
    }
}

/// Hands the audio to the system's player.
fn play(
    audio: &vert_core::tts::Audio,
    duration: std::time::Duration,
    started: Instant,
    err: &mut dyn Write,
) -> i32 {
    let stop = vert_core::sound::Stop::default();
    match vert_core::sound::play(audio, &stop) {
        Ok(_) => {}
        Err(failure) => {
            writeln!(err, "vert: the sound could not be played").ok();
            for (way, why) in &failure.attempts {
                writeln!(err, "vert:   {way}: {why}").ok();
            }
            writeln!(
                err,
                "vert: run `vert audio` to see what this desktop offers, or save the sound with `--wav out.wav`"
            )
            .ok();
            return exit_code::ENGINE;
        }
    }
    writeln!(
        err,
        "spoke {:.1} s of audio ({:.0} ms)",
        duration.as_secs_f64(),
        started.elapsed().as_secs_f64() * 1000.0
    )
    .ok();
    exit_code::OK
}

/// Reports an engine error with the exit code it calls for.
fn engine_error(err: &mut dyn Write, error: &EngineError) -> i32 {
    writeln!(err, "vert: {error}").ok();
    for note in error_notes(error) {
        writeln!(err, "note: {note}").ok();
    }
    error.exit_code()
}

fn error_notes(error: &EngineError) -> Vec<String> {
    match error {
        EngineError::NoPair { .. } => vec![
            "the installed pack has no model for this direction".to_owned(),
            "install a pack that covers it with `vert lang add`".to_owned(),
        ],
        _ => Vec::new(),
    }
}

/// Prints timings and memory usage; only meaningful for the current process.
pub fn report_stats(err: &mut dyn Write, started: Instant) {
    let elapsed = started.elapsed();
    let (rss, peak) = vert_core::stats::mem_info()
        .map(|m| {
            (
                vert_core::stats::format_bytes(m.rss),
                vert_core::stats::format_bytes(m.peak_rss),
            )
        })
        .unwrap_or_else(|| ("n/a".into(), "n/a".into()));
    writeln!(
        err,
        "# time: {:.1} ms   rss: {rss}   peak rss: {peak}",
        elapsed.as_secs_f64() * 1000.0
    )
    .ok();
}
