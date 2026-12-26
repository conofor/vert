//! Downloading the archive of a catalog entry.
//!
//! Addresses may be `http(s)://` or `file://`, so a catalog can also point at
//! packs next to it on a disk, which is how a local build is tried out.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::PackError;
use crate::catalog::CatalogEntry;
use crate::hashing::hex;

/// How much is read at a time.
const CHUNK: usize = 256 << 10;

/// Downloads the archive of `entry` into `directory`, checks its SHA-256 and
/// returns the file. `progress` is told the bytes so far and the total.
pub fn fetch(
    entry: &CatalogEntry,
    directory: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, PackError> {
    std::fs::create_dir_all(directory).map_err(|source| PackError::io(directory, source))?;
    let name = entry
        .url
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("pack.zip")
        .to_owned();
    let path = directory.join(&name);
    let mut reader = open(&entry.url)?;
    let total = reader.total.unwrap_or(entry.size);

    let mut file = File::create(&path).map_err(|source| PackError::io(&path, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = 0u64;
    loop {
        let read = reader
            .stream
            .read(&mut buffer)
            .map_err(|source| PackError::io(&path, source))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|source| PackError::io(&path, source))?;
        done += read as u64;
        progress(done, total);
    }
    file.sync_all()
        .map_err(|source| PackError::io(&path, source))?;
    drop(file);

    let digest = hex(&hasher.finalize());
    if digest != entry.sha256 {
        let _ = std::fs::remove_file(&path);
        return Err(PackError::Mismatch(format!(
            "{}: the download does not match the checksum of the catalog",
            entry.url
        )));
    }
    if done != entry.size {
        let _ = std::fs::remove_file(&path);
        return Err(PackError::Mismatch(format!(
            "{}: the download is {done} bytes, the catalog says {}",
            entry.url, entry.size
        )));
    }
    Ok(path)
}

/// Reads the text at `address`, e.g. `index.json` of a catalog.
pub fn fetch_text(address: &str) -> Result<String, PackError> {
    let mut reader = open(address)?;
    let mut text = String::new();
    reader
        .stream
        .read_to_string(&mut text)
        .map_err(|source| PackError::io(Path::new(address), source))?;
    Ok(text)
}

struct Reader {
    stream: Box<dyn Read>,
    total: Option<u64>,
}

/// Opens an address with the scheme it uses.
fn open(address: &str) -> Result<Reader, PackError> {
    if let Some(path) = address.strip_prefix("file://") {
        let path = PathBuf::from(path);
        let file = File::open(&path).map_err(|source| PackError::io(&path, source))?;
        let total = file.metadata().ok().map(|metadata| metadata.len());
        return Ok(Reader {
            stream: Box::new(file),
            total,
        });
    }
    if address.starts_with("http://") || address.starts_with("https://") {
        let response = ureq::agent()
            .get(address)
            .call()
            .map_err(|error| PackError::Download {
                url: address.to_owned(),
                message: error.to_string(),
            })?;
        let total = response
            .header("content-length")
            .and_then(|value| value.parse().ok());
        return Ok(Reader {
            stream: Box::new(response.into_reader()),
            total,
        });
    }
    Err(PackError::Download {
        url: address.to_owned(),
        message: "only http(s):// and file:// addresses are supported".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hashing::sha256;

    fn entry(url: String, bytes: &[u8]) -> CatalogEntry {
        CatalogEntry {
            info: crate::manifest::PackInfo {
                id: "test".into(),
                version: "1.0.0".into(),
                kind: crate::manifest::PackKind::Data,
                languages: Vec::new(),
                description: None,
                sources: Vec::new(),
                components: Vec::new(),
                requires: Vec::new(),
            },
            url,
            size: bytes.len() as u64,
            sha256: sha256(bytes),
        }
    }

    #[test]
    fn a_file_address_is_copied_and_checked() {
        let dir = std::env::temp_dir().join(format!("vert-download-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("pack.zip");
        std::fs::write(&source, b"pack bytes").unwrap();
        let address = format!("file://{}", source.display());
        let entry = entry(address, b"pack bytes");
        let mut steps = Vec::new();
        let path = fetch(&entry, &dir.join("cache"), &mut |done, total| {
            steps.push((done, total))
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"pack bytes");
        assert_eq!(steps.last(), Some(&(10, 10)));

        // A different checksum is refused and leaves no file behind.
        let mut wrong = entry.clone();
        wrong.sha256 = sha256(b"other");
        assert!(matches!(
            fetch(&wrong, &dir.join("cache"), &mut |_, _| {}),
            Err(PackError::Mismatch(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
