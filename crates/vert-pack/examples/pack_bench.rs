//! Measures building, checking and installing a pack of a realistic size.
//!
//! ```text
//! cargo run --release --example pack_bench -- [directory]
//! ```
//!
//! A pack with two translation models (34 and 35 MB, incompressible), a voice
//! (63 MB) and a dictionary (15 MB of text) is written, opened and installed.
//! Files are created in `directory`, or the temporary directory.

use std::path::PathBuf;
use std::time::Instant;

use vert_pack::{
    Component, Compression, InstallOptions, PackArchive, PackInfo, PackKind, PackStore, PackWriter,
};

/// A small, fast generator of incompressible bytes.
struct Noise(u64);

impl Noise {
    fn bytes(&mut self, target: &mut [u8], compressible: bool) {
        for slot in target.iter_mut() {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            *slot = if compressible {
                b"abcdefghijklmnopqrstuvwxyz ,.\n"[(self.0 >> 33) as usize % 29]
            } else {
                (self.0 >> 33) as u8
            };
        }
    }
}

struct Source {
    noise: Noise,
    len: u64,
    compressible: bool,
}

impl std::io::Read for Source {
    fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
        if self.len == 0 {
            return Ok(0);
        }
        let take = target.len().min(self.len as usize);
        self.noise.bytes(&mut target[..take], self.compressible);
        self.len -= take as u64;
        Ok(take)
    }
}

fn source(len: u64, compressible: bool) -> Source {
    Source {
        noise: Noise(0x9E37_79B9_7F4A_7C15),
        len,
        compressible,
    }
}

/// The peak resident set size of this process, from `/proc`.
fn peak_rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmHWM:")
                .and_then(|rest| rest.trim().split(' ').next())
                .and_then(|kb| kb.parse::<f64>().ok())
        })
        .map_or(f64::NAN, |kb| kb / 1024.0)
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("pack-bench");
    std::fs::create_dir_all(&dir).expect("directory");
    let zip = dir.join("en-ru-1.0.0.zip");

    let files: [(&str, u64, bool, Compression); 5] = [
        ("LICENSES.txt", 4_000, true, Compression::Deflated),
        (
            "dict/en-ru/entries.bin",
            15_000_000,
            true,
            Compression::Deflated,
        ),
        (
            "mt/en-ru/model.intgemm.alphas.bin",
            33_600_000,
            false,
            Compression::Deflated,
        ),
        (
            "mt/ru-en/model.intgemm.alphas.bin",
            35_200_000,
            false,
            Compression::Stored,
        ),
        ("voice/model.onnx", 63_000_000, false, Compression::Deflated),
    ];
    let info = PackInfo {
        id: "en-ru".into(),
        version: "1.0.0".into(),
        kind: PackKind::Languages,
        languages: vec!["en".into(), "ru".into()],
        description: None,
        sources: Vec::new(),
        components: vec![
            Component::Dictionary {
                from: "en".into(),
                to: "ru".into(),
                dir: "dict/en-ru".into(),
            },
            Component::Translation {
                from: "en".into(),
                to: "ru".into(),
                dir: "mt/en-ru".into(),
                tier: None,
            },
            Component::Data {
                name: "mt".into(),
                dir: "mt/ru-en".into(),
            },
            Component::Data {
                name: "voice".into(),
                dir: "voice".into(),
            },
        ],
        requires: Vec::new(),
    };

    let started = Instant::now();
    let mut writer = PackWriter::create(&zip).unwrap();
    for (path, len, compressible, compression) in files {
        writer
            .add(path, &mut source(len, compressible), &zip, compression)
            .unwrap();
    }
    writer.finish(info).unwrap();
    let built = started.elapsed();
    let zip_bytes = std::fs::metadata(&zip).unwrap().len();
    println!(
        "built {} files, {:.1} MB → {:.1} MB zip in {:.2} s",
        files.len(),
        files.iter().map(|file| file.1).sum::<u64>() as f64 / 2f64.powi(20),
        zip_bytes as f64 / 2f64.powi(20),
        built.as_secs_f64()
    );

    let started = Instant::now();
    let archive = PackArchive::open(&zip).unwrap();
    println!(
        "opened and checked against the manifest in {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    drop(archive);

    let started = Instant::now();
    let installed = PackStore::new(dir.join("data"))
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap();
    println!(
        "installed into {} in {:.2} s",
        installed.dir.display(),
        started.elapsed().as_secs_f64()
    );
    let started = Instant::now();
    let packs = PackStore::new(dir.join("data")).installed().unwrap();
    println!(
        "listed {} pack(s) in {:.2} ms; peak rss {:.1} MB",
        packs.len(),
        started.elapsed().as_secs_f64() * 1000.0,
        peak_rss_mb()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
