//! Which language a text is in.
//!
//! The script of the letters is enough to tell the languages of this project
//! apart: Russian is written in Cyrillic and English in Latin. A language whose
//! script is shared with another installed language needs more than that; for
//! the moment such a text is reported as undecidable and the caller asks.

/// A writing system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// Russian, Ukrainian, Bulgarian and the like.
    Cyrillic,
    /// English, German, French and the like.
    Latin,
}

impl Script {
    /// The script a language is written in, when it is one of the two known.
    pub fn of(language: &str) -> Option<Script> {
        Some(match language {
            "ru" | "uk" | "be" | "bg" | "sr" | "mk" | "kk" | "ky" | "tg" | "mn" => Script::Cyrillic,
            "en" | "de" | "fr" | "es" | "it" | "pt" | "nl" | "sv" | "cs" | "pl" | "tr" | "ro"
            | "da" | "fi" | "no" | "hu" | "sk" | "sl" | "hr" | "lt" | "lv" => Script::Latin,
            _ => return None,
        })
    }
}

/// Counts the letters of `text` by script.
fn count(text: &str) -> (usize, usize) {
    let mut cyrillic = 0;
    let mut latin = 0;
    for ch in text.chars() {
        if ('\u{0400}'..='\u{04FF}').contains(&ch) {
            cyrillic += 1;
        } else if ch.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&ch) {
            latin += 1;
        }
    }
    (cyrillic, latin)
}

/// The script of `text`, when one of them clearly dominates.
pub fn script(text: &str) -> Option<Script> {
    let (cyrillic, latin) = count(text);
    match (cyrillic, latin) {
        (0, 0) => None,
        (cyrillic, latin) if cyrillic > latin => Some(Script::Cyrillic),
        (cyrillic, latin) if latin > cyrillic => Some(Script::Latin),
        _ => None,
    }
}

/// The language of `text`, chosen among `candidates`.
///
/// `None` when the text has no letters, mixes scripts evenly, or the remaining
/// candidates share a script.
pub fn detect<'a>(text: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let script = script(text)?;
    let mut matching = candidates
        .iter()
        .copied()
        .filter(|language| Script::of(language) == Some(script));
    let first = matching.next()?;
    match matching.next() {
        None => Some(first),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts() {
        assert_eq!(script("Привет, мир"), Some(Script::Cyrillic));
        assert_eq!(script("Hello, world"), Some(Script::Latin));
        assert_eq!(script("12345 !!!"), None);
        // The script that dominates a mixed text is the likely one.
        assert_eq!(script("Привет, hello"), Some(Script::Cyrillic));
        assert_eq!(script("аб cd"), None);
        assert_eq!(Script::of("ru"), Some(Script::Cyrillic));
        assert_eq!(Script::of("en"), Some(Script::Latin));
        assert_eq!(Script::of("xx"), None);
    }

    #[test]
    fn detection() {
        assert_eq!(detect("Привет", &["en", "ru"]), Some("ru"));
        assert_eq!(detect("Hello", &["en", "ru"]), Some("en"));
        // Two languages of one script cannot be told apart by script alone.
        assert_eq!(detect("Hallo", &["en", "de"]), None);
        assert_eq!(detect("Привет", &["en"]), None);
        assert_eq!(detect("...", &["en", "ru"]), None);
    }
}
