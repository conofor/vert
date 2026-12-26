//! Generates `index.json`, the catalog of the packs in a directory.

use std::fs;
use std::path::{Path, PathBuf};

use vert_pack::catalog::{Catalog, CatalogEntry};
use vert_pack::manifest::FORMAT;

use crate::BuildResult;

/// Writes `<out>/index.json` for every `.zip` in `out` and returns its path.
pub fn build(out: &Path, base_url: &str, date: Option<String>) -> BuildResult<PathBuf> {
    let mut packs = Vec::new();
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".zip") || !entry.file_type()?.is_file() {
            continue;
        }
        let url = format!("{}/{}", base_url.trim_end_matches('/'), name);
        packs.push(CatalogEntry::of_archive(&entry.path(), url)?);
    }
    packs.sort_by(|a, b| a.info.id.cmp(&b.info.id));

    let catalog = Catalog {
        format: FORMAT,
        updated: date,
        packs,
    };
    catalog.validate()?;
    let mut json = catalog.to_json()?;
    json.push('\n');
    let path = out.join("index.json");
    fs::write(&path, json)?;
    Ok(path)
}
