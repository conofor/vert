//! The data directory: where packs are installed, and how.
//!
//! A pack is installed by unpacking it into a staging directory next to its
//! destination and renaming that directory into place once every file has been
//! written and checked. A rename within one file system is atomic, so an
//! installed pack is always complete, and a failed install leaves whatever was
//! installed before untouched.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::PackError;
use crate::archive::{PackArchive, Progress};
use crate::error::At;
use crate::manifest::{MANIFEST_NAME, Manifest, is_valid_id};

/// Packs live in `<data>/packs/<id>/<version>/`.
pub const PACKS_DIR: &str = "packs";
const STAGING: &str = ".staging-";
const REPLACED: &str = ".replaced-";
/// What an interrupted install leaves behind is removed once it is this old.
const STALE: Duration = Duration::from_secs(60 * 60);

/// What the installer may be asked for.
#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Replace a pack with the same id and version that is already installed.
    pub replace: bool,
    /// Accept only this id and version, for example the ones named by a catalog.
    pub expected: Option<(String, String)>,
}

/// A pack that is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPack {
    /// Its manifest.
    pub manifest: Manifest,
    /// The directory it was unpacked into.
    pub dir: PathBuf,
}

/// The packs of one data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackStore {
    root: PathBuf,
}

impl PackStore {
    /// The store in `data_dir`.
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            root: data_dir.as_ref().join(PACKS_DIR),
        }
    }

    /// The store of the user's data directory; see [`default_data_dir`].
    pub fn open() -> Self {
        Self::new(default_data_dir())
    }

    /// The directory that holds the packs.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the given version of a pack is installed.
    pub fn dir(&self, id: &str, version: &str) -> PathBuf {
        self.root.join(id).join(version)
    }

    /// Every installed pack, sorted by id and version. A pack whose manifest
    /// cannot be read is an error; it can still be removed with
    /// [`PackStore::remove`].
    pub fn installed(&self) -> Result<Vec<InstalledPack>, PackError> {
        let mut packs = Vec::new();
        for id in subdirectories(&self.root)? {
            for version in subdirectories(&id)? {
                packs.push(load_pack(&version)?);
            }
        }
        packs.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
        Ok(packs)
    }

    /// The installed pack with this id, if there is one.
    pub fn find(&self, id: &str) -> Result<Option<InstalledPack>, PackError> {
        // Several versions of one pack are only left behind by an interrupted
        // update; the last one is the newest.
        Ok(self
            .installed()?
            .into_iter()
            .rfind(|pack| pack.manifest.info.id == id))
    }

    /// Installs the pack archive at `archive`, reporting `progress` as files
    /// are written.
    pub fn install(
        &self,
        archive: &Path,
        options: &InstallOptions,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<InstalledPack, PackError> {
        let mut archive = PackArchive::open(archive)?;
        let info = archive.manifest().info.clone();
        if let Some((id, version)) = &options.expected
            && (&info.id, &info.version) != (id, version)
        {
            return Err(PackError::Mismatch(format!(
                "{} is pack `{}` version {}, not `{}` version {}",
                archive.name().display(),
                info.id,
                info.version,
                id,
                version
            )));
        }
        let target = self.dir(&info.id, &info.version);
        if target.exists() && !options.replace {
            return Err(PackError::AlreadyInstalled {
                id: info.id.clone(),
                version: info.version.clone(),
            });
        }

        fs::create_dir_all(&self.root).at(&self.root)?;
        self.clean_stale();
        let staging = self.root.join(format!("{STAGING}{}-{}", info.id, unique()));
        let installed = archive
            .extract(&staging, progress)
            .and_then(|()| activate(&staging, &target));
        if installed.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        installed?;

        // One version of a pack at a time. A failure here only means that the
        // old version stays until the next install.
        for version in subdirectories(&self.root.join(&info.id)).unwrap_or_default() {
            if version != target {
                let _ = fs::remove_dir_all(&version);
            }
        }
        Ok(InstalledPack {
            manifest: archive.manifest().clone(),
            dir: target,
        })
    }

    /// Removes every version of the pack with this id.
    pub fn remove(&self, id: &str) -> Result<(), PackError> {
        if !is_valid_id(id) {
            return Err(PackError::NotInstalled(id.to_owned()));
        }
        let dir = self.root.join(id);
        if !dir.is_dir() {
            return Err(PackError::NotInstalled(id.to_owned()));
        }
        fs::remove_dir_all(&dir).at(&dir)
    }

    /// Deletes what interrupted installs left behind, once it is stale.
    fn clean_stale(&self) {
        for id in entries(&self.root) {
            for dir in entries(&id).into_iter().chain([id]) {
                let leftover = dir
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.starts_with(STAGING) || name.starts_with(REPLACED));
                if leftover && dir.is_dir() && older_than(&dir, STALE) {
                    let _ = fs::remove_dir_all(&dir);
                }
            }
        }
    }
}

/// `(id, version)` for sorting; versions are ordered by number, so `1.10.0`
/// follows `1.9.0`.
fn sort_key(pack: &InstalledPack) -> (&String, (u64, u64, u64, String)) {
    (
        &pack.manifest.info.id,
        version_key(&pack.manifest.info.version),
    )
}

fn version_key(version: &str) -> (u64, u64, u64, String) {
    let leading = |part: &str| -> u64 {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap_or(u64::MAX)
    };
    let mut parts = version.splitn(3, '.');
    let major = parts.next().map(leading).unwrap_or(0);
    let minor = parts.next().map(leading).unwrap_or(0);
    let patch = parts.next().map(leading).unwrap_or(0);
    (major, minor, patch, version.to_owned())
}

/// Moves `staging` to `target`. A pack already at `target` is kept aside until
/// the move has succeeded and put back if it has not.
fn activate(staging: &Path, target: &Path) -> Result<(), PackError> {
    sync_dir(staging);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }
    if !target.exists() {
        let moved = fs::rename(staging, target).at(staging);
        sync_dir(target.parent().unwrap_or(target));
        return moved;
    }

    let aside = target.with_file_name(format!("{REPLACED}{}", unique()));
    fs::rename(target, &aside).at(target)?;
    let moved = fs::rename(staging, target);
    if moved.is_err() {
        let _ = fs::rename(&aside, target);
    }
    sync_dir(target.parent().unwrap_or(target));
    moved.at(staging)?;
    let _ = fs::remove_dir_all(&aside);
    Ok(())
}

/// Makes a directory's recent changes durable where the system allows it.
fn sync_dir(dir: &Path) {
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
}

/// A name for a directory that exists nowhere else.
fn unique() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{}-{nanos}", std::process::id())
}

fn older_than(dir: &Path, age: Duration) -> bool {
    fs::metadata(dir)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|since| since > age)
}

/// What lies in `dir`; nothing if it cannot be read.
fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

/// The visible subdirectories of `dir`; none if `dir` does not exist.
fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>, PackError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(PackError::io(dir, error)),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.at(dir)?;
        let path = entry.path();
        let visible = !entry.file_name().to_string_lossy().starts_with('.');
        if visible && entry.file_type().at(&path)?.is_dir() {
            dirs.push(path);
        }
    }
    Ok(dirs)
}

fn load_pack(dir: &Path) -> Result<InstalledPack, PackError> {
    let broken = |message: String| PackError::Broken {
        path: dir.to_path_buf(),
        message,
    };
    let bytes = fs::read(dir.join(MANIFEST_NAME)).map_err(|error| broken(error.to_string()))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|error| broken(error.to_string()))?;
    manifest
        .validate()
        .map_err(|error| broken(error.to_string()))?;
    Ok(InstalledPack {
        manifest,
        dir: dir.to_path_buf(),
    })
}

/// The directory the application keeps its data in.
///
/// 1. `VERT_DATA_DIR`, when it is set.
/// 2. `vert-data` next to the executable, when that directory exists: a
///    portable installation.
/// 3. The operating system's place for application data, for example
///    `~/.local/share/vert`. Where there is none, `vert-data` next to the
///    executable is created.
pub fn default_data_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    resolve_data_dir(
        std::env::var_os("VERT_DATA_DIR").as_deref(),
        &exe_dir,
        platform_data_dir(),
    )
}

/// The decision of [`default_data_dir`] with its inputs made explicit.
pub fn resolve_data_dir(env: Option<&OsStr>, exe_dir: &Path, platform: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = env.filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    let portable = exe_dir.join("vert-data");
    if portable.is_dir() || platform.is_none() {
        return portable;
    }
    platform.unwrap_or_default()
}

#[cfg(windows)]
fn platform_data_dir() -> Option<PathBuf> {
    // The local part of the user's profile: the packs are large and belong
    // to this computer, not to a roaming profile.
    std::env::var_os("LOCALAPPDATA")
        .filter(|base| !base.is_empty())
        .or_else(|| std::env::var_os("APPDATA").filter(|base| !base.is_empty()))
        .map(|base| PathBuf::from(base).join("vert"))
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Library/Application Support/vert"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_dir() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("XDG_DATA_HOME").filter(|base| !base.is_empty()) {
        return Some(PathBuf::from(base).join("vert"));
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(".local/share/vert"))
}

#[cfg(not(any(unix, windows)))]
fn platform_data_dir() -> Option<PathBuf> {
    None
}
