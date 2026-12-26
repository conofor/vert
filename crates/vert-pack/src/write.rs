//! Building a pack archive: the writer's half of the format.
//!
//! Files are added one by one and hashed while they are compressed; the
//! manifest that lists them is written last, once every checksum is known.
//! Archives are deterministic: the same files give the same bytes, so the
//! checksum of a pack in a catalog stays valid when it is rebuilt.

use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Read, Seek, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use zip::CompressionMethod;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::hashing::hex;
use crate::manifest::{
    FORMAT, FileEntry, LICENSES_NAME, MANIFEST_NAME, Manifest, PackInfo, is_valid_path,
};
use crate::{FormatError, PackError};

/// How much of a file is read at a time.
const CHUNK: usize = 256 << 10;

/// How a file is stored in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// DEFLATE, the default.
    Deflated,
    /// Unchanged, for files that are already compressed.
    Stored,
}

/// A pack archive under construction.
pub struct PackWriter<W: Write + Seek> {
    zip: ZipWriter<W>,
    files: Vec<FileEntry>,
}

impl PackWriter<BufWriter<File>> {
    /// Creates the archive at `path`, replacing a file that may be there.
    pub fn create(path: &Path) -> Result<Self, PackError> {
        let file = File::create(path).map_err(|source| PackError::io(path, source))?;
        Ok(Self::new(BufWriter::new(file)))
    }
}

impl<W: Write + Seek> PackWriter<W> {
    /// Wraps `inner`; nothing is written until a file is added.
    pub fn new(inner: W) -> Self {
        Self {
            zip: ZipWriter::new(inner),
            files: Vec::new(),
        }
    }

    /// Adds the contents of `bytes` under `path`.
    pub fn add_bytes(
        &mut self,
        path: &str,
        bytes: &[u8],
        compression: Compression,
    ) -> Result<(), PackError> {
        self.add(path, &mut Cursor::new(bytes), Path::new(path), compression)
    }

    /// Adds the file at `source` under `path`.
    pub fn add_from(
        &mut self,
        path: &str,
        source: &Path,
        compression: Compression,
    ) -> Result<(), PackError> {
        let file = File::open(source).map_err(|error| PackError::io(source, error))?;
        self.add(path, &mut BufReader::new(file), source, compression)
    }

    /// Adds whatever `source` yields under `path`; `origin` names the source in
    /// error messages.
    pub fn add(
        &mut self,
        path: &str,
        source: &mut dyn Read,
        origin: &Path,
        compression: Compression,
    ) -> Result<(), PackError> {
        if !is_valid_path(path) {
            return Err(FormatError::BadPath(path.to_owned()).into());
        }
        if path == MANIFEST_NAME {
            return Err(FormatError::BadPath(path.to_owned()).into());
        }
        if self
            .files
            .iter()
            .any(|file| file.path.eq_ignore_ascii_case(path))
        {
            return Err(FormatError::DuplicateFile {
                path: path.to_owned(),
            }
            .into());
        }

        // The highest level: packs are built once and downloaded many times.
        // A stored file has no level; the crate rejects one.
        let options = match compression {
            Compression::Deflated => SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(9)),
            Compression::Stored => {
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
            }
        };
        self.zip
            .start_file(path.to_owned(), options)
            .map_err(|error| PackError::Archive(error.to_string()))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; CHUNK];
        let mut size = 0u64;
        loop {
            let read = source
                .read(&mut buffer)
                .map_err(|error| PackError::io(origin, error))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            self.zip
                .write_all(&buffer[..read])
                .map_err(|error| PackError::Archive(error.to_string()))?;
            size += read as u64;
        }
        self.files.push(FileEntry {
            path: path.to_owned(),
            size,
            sha256: hex(&hasher.finalize()),
        });
        Ok(())
    }

    /// The files added so far.
    pub fn files(&self) -> &[FileEntry] {
        &self.files
    }

    /// Writes the manifest and closes the archive. The manifest is checked
    /// first, so a pack that the installer would refuse is never finished.
    pub fn finish(mut self, info: PackInfo) -> Result<W, PackError> {
        let manifest = Manifest {
            format: FORMAT,
            info,
            files: self.files,
        };
        manifest.validate()?;
        if !manifest.files.iter().any(|file| file.path == LICENSES_NAME) {
            return Err(FormatError::MissingLicenses.into());
        }
        let mut json = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| PackError::Archive(error.to_string()))?;
        json.push(b'\n');
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9));
        self.zip
            .start_file(MANIFEST_NAME.to_owned(), options)
            .map_err(|error| PackError::Archive(error.to_string()))?;
        self.zip
            .write_all(&json)
            .map_err(|error| PackError::Archive(error.to_string()))?;
        self.zip
            .finish()
            .map_err(|error| PackError::Archive(error.to_string()))
    }
}
