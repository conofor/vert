//! The errors of the pack format.

use std::path::PathBuf;

use crate::manifest::{FORMAT, LICENSES_NAME, MANIFEST_NAME, limits};

/// The archive or its manifest does not follow the pack format.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FormatError {
    #[error("the archive has no {MANIFEST_NAME}")]
    ManifestMissing,
    #[error("{MANIFEST_NAME} appears more than once")]
    ManifestDuplicated,
    #[error("{MANIFEST_NAME} is larger than {} bytes", limits::MANIFEST_BYTES)]
    ManifestTooLarge,
    #[error("{MANIFEST_NAME} is not valid JSON: {0}")]
    ManifestJson(String),
    #[error("the catalog is not valid JSON: {0}")]
    CatalogJson(String),
    #[error("pack format {found} is not supported; this program reads format {FORMAT}")]
    UnsupportedFormat { found: u32 },
    #[error("`{0}` is not a valid pack id")]
    BadId(String),
    #[error("`{0}` is not a valid pack version")]
    BadVersion(String),
    #[error("`{0}` is not a language code")]
    BadLanguage(String),
    #[error("`{0}` is not a valid path inside a pack")]
    BadPath(String),
    #[error("`{path}` is listed twice")]
    DuplicateFile { path: String },
    #[error("`{path}` lies in no component of the pack")]
    OrphanFile { path: String },
    #[error("the component `{0}` has no files")]
    EmptyComponent(String),
    #[error("the component `{inner}` lies inside `{outer}`")]
    NestedComponents { inner: String, outer: String },
    #[error("the component `{0}` is listed twice")]
    DuplicateComponent(String),
    #[error("pack `{id}`, component `{component}`: {reason}")]
    BadComponent {
        id: String,
        component: String,
        reason: String,
    },
    #[error("pack `{id}`: {reason}")]
    BadKind { id: String, reason: String },
    #[error("the pack has no files")]
    NoFiles,
    #[error(
        "the pack lists {count} files, more than the {} allowed",
        limits::FILES
    )]
    TooManyFiles { count: usize },
    #[error("`{path}` is {size} bytes, more than a file may be")]
    FileTooLarge { path: String, size: u64 },
    #[error("the pack is {size} bytes uncompressed, more than a pack may be")]
    PackTooLarge { size: u64 },
    #[error("the pack has no {LICENSES_NAME}")]
    MissingLicenses,
    #[error("`{path}` has a malformed SHA-256 checksum")]
    BadChecksum { path: String },
    #[error("`{path}` is listed in the manifest but missing from the archive")]
    MissingFile { path: String },
    #[error("the archive contains `{path}`, which the manifest does not list")]
    UnexpectedFile { path: String },
    #[error("`{path}` is not a regular file")]
    NotAFile { path: String },
    #[error("`{path}` is {manifest} bytes in the manifest but {archive} in the archive")]
    SizeMismatch {
        path: String,
        manifest: u64,
        archive: u64,
    },
    #[error("`{path}` is compressed with a method that is not supported")]
    UnsupportedCompression { path: String },
    #[error("`{path}` is encrypted")]
    Encrypted { path: String },
    #[error("`{path}` does not match its SHA-256 checksum")]
    ChecksumMismatch { path: String },
    #[error("`{path}` cannot be read from the archive: {message}")]
    Corrupt { path: String, message: String },
    #[error("`{0}` is not the address of an archive")]
    BadUrl(String),
    #[error("pack `{0}` is listed twice")]
    DuplicateCatalogEntry(String),
}

/// Everything that can go wrong while reading, installing or building a pack.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PackError {
    /// A file could not be read or written; `path` is the file.
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The archive does not follow the format or does not match its manifest.
    #[error(transparent)]
    Format(#[from] FormatError),
    /// The ZIP layer itself refused: a broken archive, an entry that cannot be written.
    #[error("{0}")]
    Archive(String),
    /// A valid pack, but not the one that was asked for.
    #[error("{0}")]
    Mismatch(String),
    /// The archive could not be downloaded.
    #[error("cannot download {url}: {message}")]
    Download { url: String, message: String },
    #[error("pack `{id}` version {version} is already installed")]
    AlreadyInstalled { id: String, version: String },
    #[error("pack `{0}` is not installed")]
    NotInstalled(String),
    /// An installed pack cannot be read.
    #[error("{path} is not a readable pack: {message}")]
    Broken { path: PathBuf, message: String },
}

impl PackError {
    /// An I/O error concerning the file at `path`.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// `?` for I/O errors, naming the file they concern.
pub(crate) trait At<T> {
    fn at(self, path: &std::path::Path) -> Result<T, PackError>;
}

impl<T> At<T> for Result<T, std::io::Error> {
    fn at(self, path: &std::path::Path) -> Result<T, PackError> {
        self.map_err(|source| PackError::io(path, source))
    }
}
