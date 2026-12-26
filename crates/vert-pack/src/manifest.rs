//! `manifest.json`: what a pack is and which files it contains.
//!
//! The manifest names the pack, says what it provides and lists every file
//! with its size and SHA-256 checksum. An archive is accepted only when it
//! matches its manifest exactly — no file missing, none extra, every size
//! equal — so a truncated download or a tampered file is refused before
//! anything is installed.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::FormatError;
use crate::hashing::is_sha256_hex;

/// The only format version defined so far.
pub const FORMAT: u32 = 1;
/// The file that describes the pack.
pub const MANIFEST_NAME: &str = "manifest.json";
/// The licences of everything a pack contains; every pack carries it.
pub const LICENSES_NAME: &str = "LICENSES.txt";

/// Upper bounds of format 1. An archive beyond them is treated as corrupt or
/// hostile instead of being read to the end.
pub mod limits {
    /// A manifest with thousands of file entries is a few hundred kilobytes.
    pub const MANIFEST_BYTES: u64 = 8 << 20;
    /// Files in one pack.
    pub const FILES: usize = 4096;
    /// The most the classic ZIP format can hold in one entry.
    pub const FILE_BYTES: u64 = u32::MAX as u64;
    /// Uncompressed size of a whole pack.
    pub const TOTAL_BYTES: u64 = 32 << 30;
}

/// What a pack adds to the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackKind {
    /// Dictionaries and translation models for a pair of languages.
    Languages,
    /// A voice that speaks one language.
    Voice,
    /// Files that several packs share, such as the phonemiser's data.
    Data,
}

/// One usable part of a pack, stored under its own directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Component {
    /// A dictionary for looking words up in the `from` language.
    Dictionary {
        /// Language of the words the user types.
        from: String,
        /// Language of the translations.
        to: String,
        /// Directory inside the pack.
        dir: String,
    },
    /// A model that translates sentences from `from` into `to`.
    Translation {
        /// Source language.
        from: String,
        /// Target language.
        to: String,
        /// Directory inside the pack.
        dir: String,
        /// Size class of the model, for example `base-memory`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tier: Option<String>,
    },
    /// A voice that reads text in `language` aloud.
    Voice {
        /// Language the voice speaks.
        language: String,
        /// Directory inside the pack.
        dir: String,
    },
    /// Shared data with no languages of its own.
    Data {
        /// Name, for example `espeak-ng-data`.
        name: String,
        /// Directory inside the pack.
        dir: String,
    },
}

impl Component {
    /// The directory inside the pack that holds the component.
    pub fn dir(&self) -> &str {
        match self {
            Component::Dictionary { dir, .. }
            | Component::Translation { dir, .. }
            | Component::Voice { dir, .. }
            | Component::Data { dir, .. } => dir,
        }
    }

    /// The languages the component is about.
    pub fn languages(&self) -> impl Iterator<Item = &str> {
        match self {
            Component::Dictionary { from, to, .. } | Component::Translation { from, to, .. } => {
                vec![from.as_str(), to.as_str()]
            }
            Component::Voice { language, .. } => vec![language.as_str()],
            Component::Data { .. } => Vec::new(),
        }
        .into_iter()
    }
}

/// Where the files of a pack come from and under which licence they are used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Name shown to the user.
    pub name: String,
    /// Page the data was taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// SPDX identifier or licence name.
    pub license: String,
    /// Date of the version that was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

/// The identity of a pack and what it provides. The same description appears
/// in the manifest and in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackInfo {
    /// Stable name, for example `en-ru`; see [`is_valid_id`].
    pub id: String,
    /// Version of the pack; see [`is_valid_version`].
    pub version: String,
    /// What the pack adds.
    pub kind: PackKind,
    /// Every language the pack is about, as ISO 639-1 or -3 codes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// One sentence for the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Where the contents come from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    /// The parts of the pack.
    #[serde(default)]
    pub components: Vec<Component>,
    /// Ids of packs that must be installed for this one to work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
}

/// The contents of `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Version of the format this manifest is written in.
    pub format: u32,
    /// The pack itself.
    #[serde(flatten)]
    pub info: PackInfo,
    /// Every file of the pack, including [`LICENSES_NAME`].
    pub files: Vec<FileEntry>,
}

/// One file of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path inside the pack with `/` as separator; see [`is_valid_path`].
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256 of the contents, 64 lower-case hex digits.
    pub sha256: String,
}

/// A pack id: `en-ru`, `voice-ru-ru-denis`. Lower-case letters, digits, `-` and
/// `_`, starting and ending with a letter or a digit, so that it is safe as a
/// directory name and in a URL.
pub fn is_valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && is_lowercase_digit(bytes[0])
        && is_lowercase_digit(bytes[bytes.len() - 1])
        && bytes
            .iter()
            .all(|byte| is_lowercase_digit(*byte) || *byte == b'-' || *byte == b'_')
}

/// A pack version: `1.0.0`, `1.2.0-beta.1`. Starts with a digit, letters and
/// `.`, `-`, `+` after it, never two dots in a row, so that it cannot be a
/// path.
pub fn is_valid_version(version: &str) -> bool {
    let bytes = version.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_digit()
        && !version.contains("..")
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b".+-".contains(byte))
}

/// An ISO 639-1 or ISO 639-3 code: two or three letters.
pub fn is_valid_language_code(code: &str) -> bool {
    matches!(code.len(), 2 | 3) && code.bytes().all(|byte| byte.is_ascii_alphabetic())
}

/// A path inside a pack: `/`-separated parts of ASCII letters, digits, `.`,
/// `_` and `-`; no empty part, no `.`, no `..`. Such a path means the same on
/// every file system and cannot leave the pack directory.
pub fn is_valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('/').all(|part| {
            !part.is_empty()
                && part.len() <= 255
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
}

/// A digit or a lower-case letter.
fn is_lowercase_digit(byte: u8) -> bool {
    byte.is_ascii_digit() || byte.is_ascii_lowercase()
}

/// Whether `path` lies directly inside the directory `dir` or below it.
fn is_under(path: &str, dir: &str) -> bool {
    path.len() > dir.len() && path.starts_with(dir) && path.as_bytes()[dir.len()] == b'/'
}

impl PackInfo {
    /// Checks the description against the rules of the format.
    pub fn validate(&self) -> Result<(), FormatError> {
        if !is_valid_id(&self.id) {
            return Err(FormatError::BadId(self.id.clone()));
        }
        if !is_valid_version(&self.version) {
            return Err(FormatError::BadVersion(self.version.clone()));
        }
        for required in &self.requires {
            if !is_valid_id(required) {
                return Err(FormatError::BadComponent {
                    id: self.id.clone(),
                    component: required.clone(),
                    reason: "a required pack must be named by a valid pack id".to_owned(),
                });
            }
            if *required == self.id {
                return Err(FormatError::BadComponent {
                    id: self.id.clone(),
                    component: required.clone(),
                    reason: "a pack cannot require itself".to_owned(),
                });
            }
        }
        for language in &self.languages {
            if !is_valid_language_code(language) {
                return Err(FormatError::BadLanguage(language.clone()));
            }
        }

        let dirs: Vec<&str> = self.components.iter().map(Component::dir).collect();
        for (index, component) in self.components.iter().enumerate() {
            let dir = component.dir();
            if !is_valid_path(dir) {
                return Err(FormatError::BadPath(dir.to_owned()));
            }
            if dirs[..index].contains(&dir) {
                return Err(FormatError::DuplicateComponent(dir.to_owned()));
            }
            for outer in &dirs[..index] {
                if is_under(dir, outer) {
                    return Err(FormatError::NestedComponents {
                        inner: dir.to_owned(),
                        outer: (*outer).to_owned(),
                    });
                }
                if is_under(outer, dir) {
                    return Err(FormatError::NestedComponents {
                        inner: (*outer).to_owned(),
                        outer: dir.to_owned(),
                    });
                }
            }
            for language in component.languages() {
                if !self.languages.iter().any(|known| known == language) {
                    return Err(FormatError::BadComponent {
                        id: self.id.clone(),
                        component: dir.to_owned(),
                        reason: format!(
                            "its language `{language}` is not among the pack's languages"
                        ),
                    });
                }
            }
        }

        let bad = |reason: &str| FormatError::BadKind {
            id: self.id.clone(),
            reason: reason.to_owned(),
        };
        let has = |kind: fn(&Component) -> bool| self.components.iter().any(kind);
        match self.kind {
            PackKind::Languages => {
                if self.languages.len() < 2 {
                    return Err(bad("a language pack covers at least two languages"));
                }
                if !has(|component| {
                    matches!(
                        component,
                        Component::Dictionary { .. } | Component::Translation { .. }
                    )
                }) {
                    return Err(bad(
                        "a language pack needs a dictionary or a translation model",
                    ));
                }
                if has(|component| matches!(component, Component::Voice { .. })) {
                    return Err(bad("a language pack does not contain voices"));
                }
            }
            PackKind::Voice => {
                let voices = has(|component| matches!(component, Component::Voice { .. }));
                let others = has(|component| {
                    matches!(
                        component,
                        Component::Dictionary { .. } | Component::Translation { .. }
                    )
                });
                if !voices || others || self.languages.len() != 1 {
                    return Err(bad("a voice pack holds exactly one voice for one language"));
                }
            }
            PackKind::Data => {
                if self.components.is_empty()
                    || !self
                        .components
                        .iter()
                        .all(|component| matches!(component, Component::Data { .. }))
                {
                    return Err(bad("a data pack holds only shared data"));
                }
            }
        }
        Ok(())
    }
}

impl Manifest {
    /// Checks the manifest against the rules of the format.
    pub fn validate(&self) -> Result<(), FormatError> {
        if self.format != FORMAT {
            return Err(FormatError::UnsupportedFormat { found: self.format });
        }
        self.info.validate()?;
        if self.files.is_empty() {
            return Err(FormatError::NoFiles);
        }
        if self.files.len() > limits::FILES {
            return Err(FormatError::TooManyFiles {
                count: self.files.len(),
            });
        }

        let mut used = vec![false; self.info.components.len()];
        let mut seen = HashSet::with_capacity(self.files.len());
        let mut licenses = false;
        let mut total = 0u64;
        for file in &self.files {
            if !is_valid_path(&file.path) {
                return Err(FormatError::BadPath(file.path.clone()));
            }
            // Two files that differ only in case would overwrite each other on
            // Windows and macOS.
            if !seen.insert(file.path.to_ascii_lowercase()) {
                return Err(FormatError::DuplicateFile {
                    path: file.path.clone(),
                });
            }
            if file.size > limits::FILE_BYTES {
                return Err(FormatError::FileTooLarge {
                    path: file.path.clone(),
                    size: file.size,
                });
            }
            total += file.size;
            if !is_sha256_hex(&file.sha256) {
                return Err(FormatError::BadChecksum {
                    path: file.path.clone(),
                });
            }
            if file.path == LICENSES_NAME {
                licenses = true;
                continue;
            }
            let owner = self
                .info
                .components
                .iter()
                .position(|component| is_under(&file.path, component.dir()));
            match owner {
                Some(index) => used[index] = true,
                None => {
                    return Err(FormatError::OrphanFile {
                        path: file.path.clone(),
                    });
                }
            }
        }
        if total > limits::TOTAL_BYTES {
            return Err(FormatError::PackTooLarge { size: total });
        }
        if !licenses {
            return Err(FormatError::MissingLicenses);
        }
        for (component, used) in self.info.components.iter().zip(used) {
            if !used {
                return Err(FormatError::EmptyComponent(component.dir().to_owned()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_versions() {
        assert!(is_valid_id("en-ru"));
        assert!(is_valid_id("voice-ru_ru-denis"));
        assert!(is_valid_id("tts1"));
        for bad in ["", "-en", "en-", "EN-RU", "en/ru", "..", "en.ru", "a b"] {
            assert!(!is_valid_id(bad), "{bad:?}");
        }
        assert!(is_valid_version("1.0.0"));
        assert!(is_valid_version("1.2.0-beta.1"));
        assert!(is_valid_version("0.1+build.5"));
        for bad in ["", "v1", "1..0", "1/0", "1.0 "] {
            assert!(!is_valid_version(bad), "{bad:?}");
        }
        assert!(is_valid_language_code("en"));
        assert!(is_valid_language_code("ckt"));
        assert!(!is_valid_language_code("e"));
        assert!(!is_valid_language_code("english"));
        assert!(!is_valid_language_code("e1"));
    }

    #[test]
    fn paths() {
        assert!(is_valid_path("dict/en-ru/keys.fst"));
        assert!(is_valid_path("LICENSES.txt"));
        assert!(is_valid_path("voice/.hidden"));
        for bad in [
            "",
            "/absolute",
            "dir//file",
            "dir/",
            "../evil",
            "dir/../../evil",
            "dir\\file",
            "C:/file",
            "файл",
            "dir/./file",
        ] {
            assert!(!is_valid_path(bad), "{bad:?}");
        }
    }

    fn component(dir: &str) -> Component {
        Component::Data {
            name: dir.to_owned(),
            dir: dir.to_owned(),
        }
    }

    fn info(kind: PackKind, components: Vec<Component>) -> PackInfo {
        PackInfo {
            id: "test".into(),
            version: "1.0.0".into(),
            kind,
            languages: Vec::new(),
            description: None,
            sources: Vec::new(),
            requires: Vec::new(),
            components,
        }
    }

    fn file(path: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            size: 1,
            sha256: "0".repeat(64),
        }
    }

    #[test]
    fn components_cannot_nest_or_repeat() {
        let mut pack = info(
            PackKind::Data,
            vec![
                component("a"),
                component("a/b"),
                component("c"),
                component("c"),
            ],
        );
        assert!(matches!(
            pack.validate(),
            Err(FormatError::NestedComponents { .. })
        ));
        pack.components = vec![component("a"), component("b"), component("b")];
        assert_eq!(
            pack.validate(),
            Err(FormatError::DuplicateComponent("b".into()))
        );
        pack.components = vec![component("a"), component("b")];
        assert_eq!(pack.validate(), Ok(()));
    }

    #[test]
    fn every_file_belongs_to_a_component() {
        let mut manifest = Manifest {
            format: FORMAT,
            info: info(PackKind::Data, vec![component("a"), component("b")]),
            files: vec![file("LICENSES.txt"), file("a/one"), file("b/two")],
        };
        assert_eq!(manifest.validate(), Ok(()));
        manifest.files.push(file("root.txt"));
        assert_eq!(
            manifest.validate(),
            Err(FormatError::OrphanFile {
                path: "root.txt".into()
            })
        );
        manifest.files.pop();
        manifest.files.remove(2);
        assert_eq!(
            manifest.validate(),
            Err(FormatError::EmptyComponent("b".into()))
        );
        manifest.files.remove(0);
        assert_eq!(manifest.validate(), Err(FormatError::MissingLicenses));
    }

    #[test]
    fn json_round_trip() {
        let json = r#"{
			"format": 1,
			"id": "en-ru",
			"version": "1.0.0",
			"kind": "languages",
			"languages": ["en", "ru"],
			"components": [
				{"type": "dictionary", "from": "en", "to": "ru", "dir": "dict/en-ru"},
				{"type": "translation", "from": "ru", "to": "en", "dir": "mt/ru-en", "tier": "base-memory"},
				{"type": "data", "name": "espeak-ng-data", "dir": "espeak-ng-data"}
			],
			"files": [{"path": "LICENSES.txt", "size": 12, "sha256": "ab"}]
		}"#;
        let manifest: Manifest = serde_json::from_str(json).unwrap();
        assert_eq!(manifest.info.id, "en-ru");
        assert_eq!(manifest.info.components.len(), 3);
        assert_eq!(manifest.files[0].size, 12);
        // Unknown fields are ignored, so a newer pack still opens.
        let newer = json.replace("\"format\": 1", "\"format\": 1, \"future\": true");
        assert!(serde_json::from_str::<Manifest>(&newer).is_ok());
        // And the description alone reads back from a catalog entry.
        let info: PackInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info, manifest.info);
    }
}
