//! `index.json`: the catalog of the packs that can be downloaded.
//!
//! The catalog is a static file that can live on any web server. `vert lang
//! add <id>` looks the id up in it, downloads the archive, checks that its
//! SHA-256 is the one the catalog names and installs it.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::archive::PackArchive;
use crate::hashing::{is_sha256_hex, sha256_file};
use crate::manifest::{FORMAT, PackInfo};
use crate::{FormatError, PackError};

/// Where `index.json` is read when neither the `VERT_CATALOG` variable nor
/// the `catalog` setting names one: `VERT_CATALOG_URL`, as it was set when
/// this crate was compiled. The release workflow sets it to the catalog that
/// is published with the language packs, so that `vert lang add <id>` works
/// on a fresh installation; a build without it has no default.
pub const DEFAULT_ADDRESS: Option<&'static str> = option_env!("VERT_CATALOG_URL");

/// The contents of `index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    /// Version of the catalog format; the same number as the pack format.
    pub format: u32,
    /// When the catalog was generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// The packs, at most one version of each.
    #[serde(default)]
    pub packs: Vec<CatalogEntry>,
}

/// One pack of the catalog: its description and where its archive is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    /// The pack.
    #[serde(flatten)]
    pub info: PackInfo,
    /// Address of the archive.
    pub url: String,
    /// Size of the archive in bytes.
    pub size: u64,
    /// SHA-256 of the archive file.
    pub sha256: String,
}

impl CatalogEntry {
    /// Describes the archive at `archive`: reads its manifest, measures and
    /// hashes the file. `url` is where it will be downloadable.
    pub fn of_archive(archive: &Path, url: String) -> Result<Self, PackError> {
        let pack = PackArchive::open(archive)?;
        let size = fs::metadata(archive)
            .map_err(|source| PackError::io(archive, source))?
            .len();
        Ok(Self {
            info: pack.manifest().info.clone(),
            url,
            size,
            sha256: sha256_file(archive)?,
        })
    }
}

impl Catalog {
    /// Reads the catalog from JSON and checks it.
    pub fn parse(json: &str) -> Result<Self, FormatError> {
        let catalog: Catalog = serde_json::from_str(json)
            .map_err(|error| FormatError::CatalogJson(error.to_string()))?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Reads the catalog file at `path`.
    pub fn load(path: &Path) -> Result<Self, PackError> {
        let json = fs::read_to_string(path).map_err(|source| PackError::io(path, source))?;
        Self::parse(&json).map_err(PackError::Format)
    }

    /// The catalog as JSON, ready for `index.json`.
    pub fn to_json(&self) -> Result<String, PackError> {
        serde_json::to_string_pretty(self).map_err(|error| PackError::Archive(error.to_string()))
    }

    /// The entry of the pack with this id.
    pub fn get(&self, id: &str) -> Option<&CatalogEntry> {
        self.packs.iter().find(|entry| entry.info.id == id)
    }

    /// Checks the catalog against the rules of the format.
    pub fn validate(&self) -> Result<(), FormatError> {
        if self.format != FORMAT {
            return Err(FormatError::UnsupportedFormat { found: self.format });
        }
        let mut ids = HashSet::new();
        for entry in &self.packs {
            entry.info.validate()?;
            if !ids.insert(entry.info.id.as_str()) {
                return Err(FormatError::DuplicateCatalogEntry(entry.info.id.clone()));
            }
            let address = entry.url.starts_with("https://")
                || entry.url.starts_with("http://")
                || entry.url.starts_with("file://");
            if !address {
                return Err(FormatError::BadUrl(entry.url.clone()));
            }
            if !is_sha256_hex(&entry.sha256) {
                return Err(FormatError::BadChecksum {
                    path: entry.url.clone(),
                });
            }
        }
        Ok(())
    }
}
