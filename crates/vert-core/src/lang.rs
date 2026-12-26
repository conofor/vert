//! Language codes and names.
//!
//! A language is identified by its ISO 639 code as used by the model registry and
//! the packs: two letters where a two-letter code exists (`en`, `ru`), three
//! letters otherwise (`ckt`). Codes are stored lower-case.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// An ISO 639-1/639-3 language code.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Lang(String);

impl Lang {
    /// Creates a language code, normalising it to lower-case.
    pub fn new(code: impl Into<String>) -> Self {
        Lang(code.into().trim().to_lowercase())
    }

    /// The language code, e.g. `ru`.
    pub fn code(&self) -> &str {
        &self.0
    }

    /// English name of some common languages; the code itself for the rest.
    pub fn english_name(&self) -> &str {
        match self.0.as_str() {
            "en" => "English",
            "ru" => "Russian",
            "de" => "German",
            "es" => "Spanish",
            "fr" => "French",
            "it" => "Italian",
            "pt" => "Portuguese",
            "pl" => "Polish",
            "uk" => "Ukrainian",
            "tr" => "Turkish",
            "zh" => "Chinese",
            "ja" => "Japanese",
            "ko" => "Korean",
            "ar" => "Arabic",
            "hi" => "Hindi",
            _ => &self.0,
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Error returned for language codes that are not 2 or 3 ASCII letters.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a language code (expected 2 or 3 letters, e.g. `en`, `ru`)")]
pub struct BadLangCode(String);

impl FromStr for Lang {
    type Err = BadLangCode;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let code = s.trim().to_lowercase();
        let valid = matches!(code.len(), 2 | 3) && code.chars().all(|c| c.is_ascii_alphabetic());
        if valid {
            Ok(Lang(code))
        } else {
            Err(BadLangCode(s.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codes_case_insensitively() {
        assert_eq!("RU".parse::<Lang>().unwrap().code(), "ru");
        assert_eq!(" ckt ".parse::<Lang>().unwrap().code(), "ckt");
        assert!("russian".parse::<Lang>().is_err());
        assert!("".parse::<Lang>().is_err());
        assert!("e1".parse::<Lang>().is_err());
    }

    #[test]
    fn names_known_languages() {
        assert_eq!(Lang::new("ru").english_name(), "Russian");
        assert_eq!(Lang::new("xyz").english_name(), "xyz");
    }
}
