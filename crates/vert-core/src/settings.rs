//! The user's settings, stored in `config.json` in the data directory.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Everything the application remembers between runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Language of the interface: `en` or `ru`.
    pub ui_lang: String,
    /// Where `index.json` of the pack catalog is: an address or a file path.
    pub catalog: Option<String>,
    /// Preferred voice pack per language, e.g. `ru` → `voice-ru-natasha`.
    pub voices: BTreeMap<String, String>,
    /// Cloud provider used unless `--cloud` says otherwise.
    pub cloud: Option<String>,
    /// Colour variant of the window: `system`, `dark` or `light`.
    pub theme: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_lang: "en".into(),
            catalog: None,
            voices: BTreeMap::new(),
            cloud: None,
            theme: None,
        }
    }
}

impl Settings {
    /// The settings file of the user's data directory.
    pub fn path() -> PathBuf {
        crate::packs::InstalledPacks::data_dir().join("config.json")
    }

    /// Reads the settings; a missing or broken file gives the defaults, so a
    /// hand-edited mistake never keeps the application from starting.
    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Writes the settings back.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        let mut json = serde_json::to_vec_pretty(self).map_err(|error| error.to_string())?;
        json.push(b'\n');
        std::fs::write(&path, json).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// The value of a setting as it is typed and shown: `ui_lang`, `catalog`,
    /// `cloud`, `theme`, `voice.<language>`; `None` when it is not set.
    pub fn get(&self, key: &str) -> Option<String> {
        match key {
            "ui_lang" => Some(self.ui_lang.clone()),
            "catalog" => self.catalog.clone(),
            "cloud" => self.cloud.clone(),
            "theme" => self.theme.clone(),
            _ => key
                .strip_prefix("voice.")
                .and_then(|language| self.voices.get(language).cloned()),
        }
    }

    /// Whether `key` names a setting, whether or not it has a value now.
    pub fn knows(key: &str) -> bool {
        matches!(key, "ui_lang" | "catalog" | "cloud" | "theme")
            || key
                .strip_prefix("voice.")
                .is_some_and(|language| !language.is_empty())
    }

    /// Every setting as `(name, value)`, for `vert config` without arguments.
    pub fn list(&self) -> Vec<(String, Option<String>)> {
        let mut rows = vec![
            ("ui_lang".to_owned(), Some(self.ui_lang.clone())),
            ("catalog".to_owned(), self.catalog.clone()),
            ("cloud".to_owned(), self.cloud.clone()),
            ("theme".to_owned(), self.theme.clone()),
        ];
        for language in self.voices.keys() {
            rows.push((
                format!("voice.{language}"),
                self.voices.get(language).cloned(),
            ));
        }
        rows
    }

    /// Changes one setting; returns an error for unknown names and bad values.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        match key {
            "ui_lang" => {
                if !matches!(value, "en" | "ru") {
                    return Err("ui_lang is `en` or `ru`".into());
                }
                self.ui_lang = value.to_owned();
            }
            "catalog" => {
                if value.is_empty() {
                    self.catalog = None;
                } else if value.starts_with("http://")
                    || value.starts_with("https://")
                    || std::path::Path::new(value).is_file()
                {
                    self.catalog = Some(value.to_owned());
                } else {
                    return Err(
                        "catalog is an address (http… ) or the path of an index.json".into(),
                    );
                }
            }
            "cloud" => {
                if value.is_empty() {
                    self.cloud = None;
                } else if matches!(value, "deepl" | "openai") {
                    self.cloud = Some(value.to_owned());
                } else {
                    return Err("cloud is `deepl`, `openai` or empty".into());
                }
            }
            "theme" => {
                if value.is_empty() {
                    self.theme = None;
                } else if matches!(value, "system" | "dark" | "light") {
                    self.theme = Some(value.to_owned());
                } else {
                    return Err("theme is `system`, `dark` or `light`".into());
                }
            }
            _ => {
                let Some(language) = key.strip_prefix("voice.") else {
                    return Err(format!(
                        "unknown setting `{key}`; the settings are ui_lang, catalog, cloud, theme and voice.<language>"
                    ));
                };
                if !vert_pack::manifest::is_valid_id(value) {
                    return Err(format!("`{value}` is not a pack id"));
                }
                if language.is_empty() {
                    return Err("say the language: `voice.ru`".into());
                }
                self.voices.insert(language.to_owned(), value.to_owned());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_can_be_changed_and_read_back() {
        let mut settings = Settings::default();
        assert_eq!(settings.ui_lang, "en");
        settings.set("ui_lang", "ru").unwrap();
        assert_eq!(settings.get("ui_lang").as_deref(), Some("ru"));
        settings
            .set("catalog", "https://example.com/vert/index.json")
            .unwrap();
        settings.set("cloud", "deepl").unwrap();
        settings.set("voice.ru", "voice-ru-natasha").unwrap();
        settings.set("theme", "dark").unwrap();
        assert_eq!(settings.get("theme").as_deref(), Some("dark"));
        assert!(settings.set("theme", "baroque").is_err());
        assert_eq!(
            settings.get("voice.ru").as_deref(),
            Some("voice-ru-natasha")
        );
        assert!(settings.set("ui_lang", "de").is_err());
        assert!(settings.set("cloud", "google").is_err());
        assert!(settings.set("voice.ru", "not an id").is_err());
        assert!(settings.set("nothing", "x").is_err());

        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }

    #[test]
    fn broken_values_are_refused() {
        let mut settings = Settings::default();
        assert!(
            settings
                .set("catalog", "ftp://example.com/index.json")
                .is_err()
        );
        assert!(settings.set("voice.", "voice-en-kristin").is_err());
        settings.set("cloud", "").unwrap();
        assert_eq!(settings.cloud, None);
    }
}
