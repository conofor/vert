//! Turning installed packs into the files the engine needs.

use std::path::{Path, PathBuf};

use vert_pack::manifest::Component;
use vert_pack::{InstalledPack, PackStore};

/// The packs that are installed.
#[derive(Debug, Clone)]
pub struct InstalledPacks {
    packs: Vec<InstalledPack>,
}

/// Where the speech runtime lives, when it is installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TtsPaths {
    /// The ONNX Runtime library.
    pub onnxruntime: Option<PathBuf>,
    /// The espeak-ng library.
    pub espeak_library: Option<PathBuf>,
    /// The `espeak-ng-data` directory.
    pub espeak_data: Option<PathBuf>,
}

impl InstalledPacks {
    /// The data directory of the user: `VERT_DATA_DIR`, a portable directory
    /// next to the executable, or the system's place for application data.
    pub fn data_dir() -> PathBuf {
        vert_pack::install::default_data_dir()
    }

    /// The packs of the user's data directory.
    pub fn open() -> Result<Self, vert_pack::PackError> {
        Ok(Self {
            packs: PackStore::open().installed()?,
        })
    }

    /// The packs given.
    pub fn new(packs: Vec<InstalledPack>) -> Self {
        Self { packs }
    }

    /// Every installed pack.
    pub fn packs(&self) -> &[InstalledPack] {
        &self.packs
    }

    /// Every language an installed pack provides, sorted and without repeats.
    pub fn languages(&self) -> Vec<String> {
        let mut languages: Vec<String> = self
            .packs
            .iter()
            .flat_map(|pack| pack.manifest.info.languages.iter().cloned())
            .collect();
        languages.sort();
        languages.dedup();
        languages
    }

    /// The directory of a dictionary that covers `from` and `to`, either way
    /// round.
    pub fn dictionary(&self, from: &str, to: &str) -> Option<PathBuf> {
        self.find(|component| match component {
            Component::Dictionary { from: a, to: b, .. } => {
                (a == from && b == to) || (a == to && b == from)
            }
            _ => false,
        })
    }

    /// The directory of the translation model for exactly `from` → `to`.
    pub fn translation(&self, from: &str, to: &str) -> Option<PathBuf> {
        self.find(|component| match component {
            Component::Translation { from: a, to: b, .. } => a == from && b == to,
            _ => false,
        })
    }

    /// Every language an installed voice speaks, sorted and without repeats.
    pub fn voice_languages(&self) -> Vec<String> {
        let mut languages: Vec<String> = self
            .packs
            .iter()
            .flat_map(|pack| pack.manifest.info.components.iter())
            .filter_map(|component| match component {
                Component::Voice { language, .. } => Some(language.clone()),
                _ => None,
            })
            .collect();
        languages.sort();
        languages.dedup();
        languages
    }

    /// The installed voices that speak `language`: the id of the pack and the
    /// directory of the voice, in id order.
    pub fn voices(&self, language: &str) -> Vec<(String, PathBuf)> {
        let mut packs: Vec<&InstalledPack> = self.packs.iter().collect();
        packs.sort_by(|a, b| a.manifest.info.id.cmp(&b.manifest.info.id));
        packs
            .iter()
            .filter_map(|pack| {
                pack.manifest
                    .info
                    .components
                    .iter()
                    .find(|component| {
                        matches!(component, Component::Voice { language: a, .. } if a == language)
                    })
                    .map(|component| {
                        (
                            pack.manifest.info.id.clone(),
                            pack.dir.join(component.dir()),
                        )
                    })
            })
            .collect()
    }

    /// The directory of the voice that speaks `language`: the pack `preferred`
    /// names, when it is installed, else the first voice in id order.
    pub fn voice(&self, language: &str, preferred: Option<&str>) -> Option<PathBuf> {
        let voices = self.voices(language);
        voices
            .iter()
            .find(|(id, _)| Some(id.as_str()) == preferred)
            .or(voices.first())
            .map(|(_, dir)| dir.clone())
    }

    /// The speech runtime, with the paths of its files.
    pub fn tts_paths(&self) -> TtsPaths {
        let Some(runtime) = self.find(|component| {
            matches!(component, Component::Data { name, .. } if name == "onnxruntime" || name == "espeak-ng")
        }) else {
            return TtsPaths::default();
        };
        let root = runtime.parent().map(Path::to_path_buf).unwrap_or_default();
        let onnxruntime = find_file(&root, |name| {
            name.starts_with(std::env::consts::DLL_PREFIX)
                && name.contains("onnxruntime")
                && name.ends_with(std::env::consts::DLL_SUFFIX)
        });
        let espeak_library = find_file(&root, |name| {
            name.starts_with(std::env::consts::DLL_PREFIX) && name.contains("espeak-ng")
        });
        let espeak_data = find_data_dir(&root);
        TtsPaths {
            onnxruntime,
            espeak_library,
            espeak_data,
        }
    }

    /// The directory of the first pack (in id order) with a matching component.
    fn find(&self, matches: impl Fn(&Component) -> bool) -> Option<PathBuf> {
        let mut packs: Vec<&InstalledPack> = self.packs.iter().collect();
        packs.sort_by(|a, b| a.manifest.info.id.cmp(&b.manifest.info.id));
        for pack in packs {
            for component in &pack.manifest.info.components {
                if matches(component) {
                    return Some(pack.dir.join(component.dir()));
                }
            }
        }
        None
    }
}

/// The first file below `root` whose name passes `test`.
fn find_file(root: &Path, test: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() && depth < 2 => pending.push((path, depth + 1)),
                Ok(kind) if kind.is_file() && test(&name) => return Some(path),
                _ => {}
            }
        }
    }
    None
}

/// The `espeak-ng-data` directory below `root`: the one that holds `phondata`.
fn find_data_dir(root: &Path) -> Option<PathBuf> {
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = pending.pop() {
        if dir.join("phondata").is_file() {
            return Some(dir);
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if depth < 2 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push((entry.path(), depth + 1));
            }
        }
    }
    None
}
