//! `vert-pack` — the language pack format.
//!
//! A pack is a ZIP archive with a `manifest.json` that lists every file
//! together with its size and SHA-256. Installing a pack means checking that
//! manifest against the archive and unpacking it into the data directory, where
//! the files are used in place (memory-mapped) without any further conversion.
//!
//! * [`manifest`] describes the manifest; [`PackArchive`] opens and checks an
//!   archive; [`PackStore`] installs, lists and removes packs.
//! * [`Catalog`] is `index.json`, the list of packs that can be downloaded.
//! * [`PackWriter`] builds an archive; `vert-packer` is its user.

pub mod archive;
pub mod catalog;
pub mod download;
pub mod error;
pub mod hashing;
pub mod install;
pub mod manifest;
pub mod write;

pub use archive::{PackArchive, Progress};
pub use catalog::{Catalog, CatalogEntry};
pub use error::{FormatError, PackError};
pub use install::{InstallOptions, InstalledPack, PackStore, default_data_dir};
pub use manifest::{Component, FileEntry, Manifest, PackInfo, PackKind, Source};
pub use write::{Compression, PackWriter};
