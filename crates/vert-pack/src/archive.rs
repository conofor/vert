//! Opening a pack archive and checking it against its manifest.

use std::fs::File;
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zip::CompressionMethod;
use zip::ZipArchive;

use crate::hashing::hex;
use crate::manifest::{FileEntry, MANIFEST_NAME, Manifest, limits};
use crate::{FormatError, PackError};

/// How much is decompressed at a time.
const CHUNK: usize = 256 << 10;

/// A pack archive whose manifest has been read and whose entries match it.
///
/// Nothing but the manifest is decompressed until [`PackArchive::extract`].
pub struct PackArchive<R> {
    zip: ZipArchive<R>,
    manifest: Manifest,
    /// The manifest as it was stored; it is copied into the installed pack.
    manifest_bytes: Vec<u8>,
    name: PathBuf,
}

/// How far an extraction has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Files written so far.
    pub files: usize,
    /// Files in the pack.
    pub total_files: usize,
    /// Bytes written so far.
    pub bytes: u64,
    /// Uncompressed size of the pack.
    pub total_bytes: u64,
}

fn zip_error(error: zip::result::ZipError) -> PackError {
    PackError::Archive(error.to_string())
}

impl PackArchive<BufReader<File>> {
    /// Opens the archive at `path` and reads its manifest.
    pub fn open(path: &Path) -> Result<Self, PackError> {
        let file = File::open(path).map_err(|source| PackError::io(path, source))?;
        Self::new(BufReader::new(file), path)
    }
}

impl<R: Read + Seek> PackArchive<R> {
    /// Reads the manifest of the archive in `reader` and checks that the archive
    /// matches it. `name` is the archive's file name, for error messages.
    pub fn new(reader: R, name: &Path) -> Result<Self, PackError> {
        let mut zip = ZipArchive::new(reader)
            .map_err(|error| PackError::Archive(format!("{}: {error}", name.display())))?;
        if zip.len() > limits::FILES + 1 {
            return Err(FormatError::TooManyFiles { count: zip.len() }.into());
        }
        let manifest_index = zip
            .index_for_name(MANIFEST_NAME)
            .ok_or(FormatError::ManifestMissing)?;
        {
            let entry = zip.by_index_raw(manifest_index).map_err(zip_error)?;
            if entry.is_dir() || entry.is_symlink() {
                return Err(FormatError::NotAFile {
                    path: MANIFEST_NAME.to_owned(),
                }
                .into());
            }
            if entry.encrypted() {
                return Err(FormatError::Encrypted {
                    path: MANIFEST_NAME.to_owned(),
                }
                .into());
            }
            if entry.size() > limits::MANIFEST_BYTES {
                return Err(FormatError::ManifestTooLarge.into());
            }
        }

        // One byte more than the limit tells apart a manifest at the limit from
        // an entry that inflates to more than its header claims.
        let mut manifest_bytes = Vec::new();
        let read = zip
            .by_index(manifest_index)
            .map_err(zip_error)?
            .take(limits::MANIFEST_BYTES + 1)
            .read_to_end(&mut manifest_bytes);
        match read {
            Err(error) => {
                return Err(FormatError::Corrupt {
                    path: MANIFEST_NAME.to_owned(),
                    message: error.to_string(),
                }
                .into());
            }
            Ok(read) if read as u64 > limits::MANIFEST_BYTES => {
                return Err(FormatError::ManifestTooLarge.into());
            }
            _ => {}
        }
        let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|error| FormatError::ManifestJson(error.to_string()))?;
        manifest.validate()?;
        check_entries(&mut zip, &manifest)?;

        Ok(Self {
            zip,
            manifest,
            manifest_bytes,
            name: name.to_path_buf(),
        })
    }

    /// The manifest, already checked.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The name the archive was opened under.
    pub fn name(&self) -> &Path {
        &self.name
    }

    /// Copies the files into `dir`, checking every checksum and reporting
    /// `progress` after each file. The directory receives exactly the files the
    /// manifest lists and nothing else.
    pub fn extract(
        &mut self,
        dir: &Path,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), PackError> {
        std::fs::create_dir_all(dir).map_err(|source| PackError::io(dir, source))?;
        let total_files = self.manifest.files.len();
        let total_bytes: u64 = self.manifest.files.iter().map(|file| file.size).sum();
        let mut bytes = 0;
        for (files, file) in self.manifest.files.iter().enumerate() {
            // The path was checked, so it stays inside `dir`.
            let target = dir.join(&file.path);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|source| PackError::io(parent, source))?;
            }
            let digest = write_file(&mut self.zip, file, &target)?;
            if digest != file.sha256 {
                return Err(FormatError::ChecksumMismatch {
                    path: file.path.clone(),
                }
                .into());
            }
            bytes += file.size;
            progress(Progress {
                files: files + 1,
                total_files,
                bytes,
                total_bytes,
            });
        }
        let path = dir.join(MANIFEST_NAME);
        let mut copy = File::create(&path).map_err(|source| PackError::io(&path, source))?;
        copy.write_all(&self.manifest_bytes)
            .map_err(|source| PackError::io(&path, source))?;
        copy.sync_all()
            .map_err(|source| PackError::io(&path, source))?;
        Ok(())
    }
}

/// Decompresses one entry of `zip` into `target`, hashing it on the way.
fn write_file<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    file: &FileEntry,
    target: &Path,
) -> Result<String, PackError> {
    let mut output = File::create(target).map_err(|source| PackError::io(target, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut written = 0u64;
    {
        let mut entry = zip.by_name(&file.path).map_err(zip_error)?;
        loop {
            let read = match entry.read(&mut buffer) {
                Err(error) => {
                    return Err(FormatError::Corrupt {
                        path: file.path.clone(),
                        message: error.to_string(),
                    }
                    .into());
                }
                Ok(read) => read,
            };
            if read == 0 {
                break;
            }
            written += read as u64;
            if written > file.size {
                return Err(FormatError::SizeMismatch {
                    path: file.path.clone(),
                    manifest: file.size,
                    archive: written,
                }
                .into());
            }
            hasher.update(&buffer[..read]);
            output
                .write_all(&buffer[..read])
                .map_err(|source| PackError::io(target, source))?;
        }
    }
    if written != file.size {
        return Err(FormatError::SizeMismatch {
            path: file.path.clone(),
            manifest: file.size,
            archive: written,
        }
        .into());
    }
    // The file has to be on disk before the pack directory is renamed into
    // place; otherwise a power loss could leave an installed pack without it.
    output
        .sync_all()
        .map_err(|source| PackError::io(target, source))?;
    Ok(hex(&hasher.finalize()))
}

/// Checks that the archive holds exactly the files the manifest lists.
fn check_entries<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    manifest: &Manifest,
) -> Result<(), PackError> {
    let mut manifests = 0usize;
    for index in 0..zip.len() {
        // Metadata only: nothing is decompressed here.
        let entry = zip.by_index_raw(index).map_err(zip_error)?;
        let name = entry.name();
        if name == MANIFEST_NAME {
            manifests += 1;
            continue;
        }
        let Some(file) = manifest.files.iter().find(|file| file.path == name) else {
            return Err(FormatError::UnexpectedFile {
                path: name.to_owned(),
            }
            .into());
        };
        if entry.is_dir() || entry.is_symlink() {
            return Err(FormatError::NotAFile {
                path: name.to_owned(),
            }
            .into());
        }
        if entry.encrypted() {
            return Err(FormatError::Encrypted {
                path: name.to_owned(),
            }
            .into());
        }
        match entry.compression() {
            CompressionMethod::Stored | CompressionMethod::Deflated => {}
            _ => {
                return Err(FormatError::UnsupportedCompression {
                    path: name.to_owned(),
                }
                .into());
            }
        }
        if entry.size() != file.size {
            return Err(FormatError::SizeMismatch {
                path: name.to_owned(),
                manifest: file.size,
                archive: entry.size(),
            }
            .into());
        }
    }
    if manifests != 1 {
        return Err(if manifests == 0 {
            FormatError::ManifestMissing
        } else {
            FormatError::ManifestDuplicated
        }
        .into());
    }
    if let Some(file) = manifest
        .files
        .iter()
        .find(|file| zip.index_for_name(&file.path).is_none())
    {
        return Err(FormatError::MissingFile {
            path: file.path.clone(),
        }
        .into());
    }
    Ok(())
}
