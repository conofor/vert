//! The pack format through its public API: what is accepted and what is refused.

use std::ffi::OsStr;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vert_pack::hashing::{sha256, sha256_file};
use vert_pack::install::resolve_data_dir;
use vert_pack::manifest::{FileEntry, limits};
use vert_pack::{
    Catalog, CatalogEntry, Component, Compression, FormatError, InstallOptions, Manifest,
    PackArchive, PackError, PackInfo, PackKind, PackStore, PackWriter,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// `PackError` holds an I/O error and cannot be compared; compare messages.
macro_rules! assert_err {
    ($actual:expr, $($expected:tt)*) => {
        assert_eq!(
            $actual.to_string(),
            PackError::$($expected)*.to_string()
        )
    };
}

/// A directory that removes itself when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("vert-pack-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const LICENSES: &[u8] = b"Dictionary data: CC BY-SA 4.0, taken from kaikki.org.\n\
	Translation models: MPL-2.0, taken from Mozilla's Firefox Translations.\n\
	Voices: see the voice pack for the licence of each data set.\n\
	This file lists the licences of everything a pack contains.\n";
const DICT: &[u8] = b"keys and entries";
const DICT_PATH: &str = "dict/en-ru/keys.fst";
const MODEL_PATH: &str = "mt/en-ru/model.bin";
const X: &[u8] = b"x";

/// Something as big as a model: it spans several read buffers and does not
/// compress.
fn model() -> Vec<u8> {
    (0..700_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

fn pair_info(version: &str) -> PackInfo {
    PackInfo {
        id: "en-ru".into(),
        version: version.into(),
        kind: PackKind::Languages,
        languages: vec!["en".into(), "ru".into()],
        description: Some("Russian and English".into()),
        sources: Vec::new(),
        requires: Vec::new(),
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
                tier: Some("base-memory".into()),
            },
        ],
    }
}

/// Writes a valid pack and returns the manifest the archive ended up with.
fn write_pack(zip: &Path, version: &str, model: &[u8]) -> Manifest {
    let mut writer = PackWriter::create(zip).unwrap();
    writer
        .add_bytes("LICENSES.txt", LICENSES, Compression::Deflated)
        .unwrap();
    writer
        .add_bytes(DICT_PATH, DICT, Compression::Deflated)
        .unwrap();
    writer
        .add_bytes(MODEL_PATH, model, Compression::Stored)
        .unwrap();
    writer.finish(pair_info(version)).unwrap();
    PackArchive::open(zip).unwrap().manifest().clone()
}

/// An archive from raw entries, stored uncompressed.
fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, options).unwrap();
        } else {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

/// A correct manifest for the pair pack listing these files.
fn listing(files: &[(&str, &[u8])]) -> Manifest {
    Manifest {
        format: 1,
        info: pair_info("1.2.0"),
        files: files
            .iter()
            .map(|(path, bytes)| FileEntry {
                path: (*path).into(),
                size: bytes.len() as u64,
                sha256: sha256(bytes),
            })
            .collect(),
    }
}

/// Opens an archive that must be refused and returns why.
fn refusal(bytes: Vec<u8>) -> FormatError {
    match PackArchive::new(Cursor::new(bytes), Path::new("pack.zip")) {
        Err(PackError::Format(error)) => error,
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("the archive was accepted"),
    }
}

fn with_manifest(files: &[(&str, &[u8])], manifest: &Manifest) -> Vec<u8> {
    let json = serde_json::to_vec(manifest).unwrap();
    let mut entries: Vec<(&str, &[u8])> = files.to_vec();
    entries.push(("manifest.json", &json));
    archive(&entries)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn round_trip() {
    let dir = TempDir::new("round-trip");
    let model = model();
    let zip = dir.join("en-ru-1.2.0.zip");
    let manifest = write_pack(&zip, "1.2.0", &model);

    let mut pack = PackArchive::open(&zip).unwrap();
    assert_eq!(pack.manifest(), &manifest);
    assert_eq!(manifest.files.len(), 3);
    assert_eq!(manifest.files[2].size, model.len() as u64);
    assert_eq!(manifest.files[2].sha256, sha256(&model));

    let mut progress = Vec::new();
    pack.extract(&dir.join("unpacked"), &mut |step| progress.push(step))
        .unwrap();
    assert_eq!(
        fs::read(dir.join("unpacked/LICENSES.txt")).unwrap(),
        LICENSES
    );
    assert_eq!(
        fs::read(dir.join("unpacked").join(DICT_PATH)).unwrap(),
        DICT
    );
    assert_eq!(
        fs::read(dir.join("unpacked").join(MODEL_PATH)).unwrap(),
        model
    );
    let mut stored = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
    let mut manifest_json = Vec::new();
    stored
        .by_name("manifest.json")
        .unwrap()
        .read_to_end(&mut manifest_json)
        .unwrap();
    assert_eq!(
        fs::read(dir.join("unpacked/manifest.json")).unwrap(),
        manifest_json
    );
    assert_eq!(
        serde_json::from_slice::<Manifest>(&manifest_json).unwrap(),
        manifest
    );

    let last = progress.last().unwrap();
    assert_eq!((last.files, last.total_files), (3, 3));
    assert_eq!(last.bytes, last.total_bytes);
    assert_eq!(
        last.total_bytes,
        (LICENSES.len() + DICT.len() + model.len()) as u64
    );

    // The same files give the same archive, so its checksum can be published.
    let again = dir.join("again.zip");
    write_pack(&again, "1.2.0", &model);
    assert_eq!(fs::read(&zip).unwrap(), fs::read(&again).unwrap());

    // Text is compressed, the model is stored as it is.
    let sizes: Vec<(String, u64, u64)> = (0..stored.len())
        .map(|index| {
            let entry = stored.by_index_raw(index).unwrap();
            (
                entry.name().to_owned(),
                entry.size(),
                entry.compressed_size(),
            )
        })
        .collect();
    assert!(sizes[0].2 < sizes[0].1, "{sizes:?}");
    assert_eq!(sizes[2].2, sizes[2].1, "{sizes:?}");
    assert_eq!(sizes[2].0, MODEL_PATH);
}

#[test]
fn archive_must_match_its_manifest() {
    let model = model();
    let full = [
        ("LICENSES.txt", LICENSES),
        (DICT_PATH, DICT),
        (MODEL_PATH, model.as_slice()),
    ];
    let good = listing(&full);

    // A listed file that the archive does not hold.
    let mut without_model = full.to_vec();
    without_model.pop();
    assert_eq!(
        refusal(with_manifest(&without_model, &good)),
        FormatError::MissingFile {
            path: MODEL_PATH.into()
        }
    );

    // A file the manifest does not list.
    let mut extra = full.to_vec();
    extra.push(("extra.txt", X));
    assert_eq!(
        refusal(with_manifest(&extra, &good)),
        FormatError::UnexpectedFile {
            path: "extra.txt".into()
        }
    );

    // A path that would leave the pack directory, in the archive or in the manifest.
    let mut evil = full.to_vec();
    evil.push(("../evil", X));
    assert_eq!(
        refusal(with_manifest(&evil, &good)),
        FormatError::UnexpectedFile {
            path: "../evil".into()
        }
    );
    let mut evil_manifest = good.clone();
    evil_manifest.files.push(FileEntry {
        path: "../evil".into(),
        size: 1,
        sha256: sha256(X),
    });
    assert_eq!(
        refusal(with_manifest(&evil, &evil_manifest)),
        FormatError::BadPath("../evil".into())
    );

    // The manifest lists files only.
    let mut with_dir = vec![("dict/", b"".as_slice())];
    with_dir.extend_from_slice(&full);
    assert_eq!(
        refusal(with_manifest(&with_dir, &good)),
        FormatError::UnexpectedFile {
            path: "dict/".into()
        }
    );

    assert_eq!(refusal(archive(&full)), FormatError::ManifestMissing);
    // A size that differs from what the archive holds.
    let mut wrong = good.clone();
    wrong.files[0].size += 1;
    assert_eq!(
        refusal(with_manifest(&full, &wrong)),
        FormatError::SizeMismatch {
            path: "LICENSES.txt".into(),
            manifest: LICENSES.len() as u64 + 1,
            archive: LICENSES.len() as u64,
        }
    );
}

#[test]
fn damaged_file_is_caught_while_extracting() {
    let dir = TempDir::new("damaged");
    let model = model();
    let good = listing(&[
        ("LICENSES.txt", LICENSES),
        (DICT_PATH, DICT),
        (MODEL_PATH, model.as_slice()),
    ]);
    let good_json = serde_json::to_vec(&good).unwrap();
    let damaged = vec![
        ("LICENSES.txt", LICENSES),
        (DICT_PATH, &b"keys amd entries"[..]),
        (MODEL_PATH, model.as_slice()),
        ("manifest.json", good_json.as_slice()),
    ];
    let mut pack = PackArchive::new(Cursor::new(archive(&damaged)), Path::new("pack.zip")).unwrap();
    let target = dir.join("unpacked");
    let error = pack.extract(&target, &mut |_| {}).unwrap_err();
    assert_err!(
        error,
        Format(FormatError::ChecksumMismatch {
            path: DICT_PATH.into()
        })
    );
    // The manifest is written last, so the directory is not a pack.
    assert!(!target.join("manifest.json").exists());
}

#[test]
fn manifest_rules() {
    let model = model();
    let full = [
        ("LICENSES.txt", LICENSES),
        (DICT_PATH, DICT),
        (MODEL_PATH, model.as_slice()),
    ];
    let files: Vec<(&str, &[u8])> = full.to_vec();
    let mut with_evil = files.clone();
    with_evil.push(("../evil", X));

    let mut manifest = listing(&full);
    manifest.format = 2;
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::UnsupportedFormat { found: 2 }
    );

    let mut manifest = listing(&full);
    manifest.info.id = "../x".into();
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::BadId("../x".into())
    );

    let mut manifest = listing(&full);
    manifest.files.push(FileEntry {
        path: "../evil".into(),
        size: 1,
        sha256: sha256(X),
    });
    assert_eq!(
        refusal(with_manifest(&with_evil, &manifest)),
        FormatError::BadPath("../evil".into())
    );

    // The same path twice, also when only the case differs.
    let mut manifest = listing(&full);
    manifest.files.push(manifest.files[1].clone());
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::DuplicateFile {
            path: DICT_PATH.into()
        }
    );
    let mut manifest = listing(&full);
    let upper = manifest.files[1].path.to_ascii_uppercase();
    let mut again = manifest.files[1].clone();
    again.path = upper.clone();
    manifest.files.push(again);
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::DuplicateFile { path: upper }
    );

    // A file outside every component.
    let mut manifest = listing(&full);
    manifest.files.push(FileEntry {
        path: "root.txt".into(),
        size: 1,
        sha256: sha256(X),
    });
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::OrphanFile {
            path: "root.txt".into()
        }
    );

    // Without the licences the pack is not complete.
    let without: Vec<(&str, &[u8])> = full[1..].to_vec();
    let mut manifest = listing(&full);
    manifest.files.remove(0);
    assert_eq!(
        refusal(with_manifest(&without, &manifest)),
        FormatError::MissingLicenses
    );

    // Components inside each other.
    let mut manifest = listing(&full);
    manifest.info.components.push(Component::Data {
        name: "inner".into(),
        dir: "dict".into(),
    });
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::NestedComponents {
            inner: "dict/en-ru".into(),
            outer: "dict".into()
        }
    );

    // A malformed checksum.
    let mut manifest = listing(&full);
    manifest.files[2].sha256.truncate(63);
    assert_eq!(
        refusal(with_manifest(&files, &manifest)),
        FormatError::BadChecksum {
            path: MODEL_PATH.into()
        }
    );
}

#[test]
fn oversized_archives_are_refused_before_being_read() {
    let huge = vec![b' '; limits::MANIFEST_BYTES as usize + 1];
    assert_eq!(
        refusal(archive(&[("manifest.json", huge.as_slice())])),
        FormatError::ManifestTooLarge
    );

    let many = limits::FILES + 2;
    let names: Vec<String> = (0..many).map(|index| format!("f{index}")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), X)).collect();
    assert_eq!(
        refusal(archive(&entries)),
        FormatError::TooManyFiles { count: many }
    );
}

#[test]
fn writer_refuses_what_the_installer_would_refuse() {
    let dir = TempDir::new("writer");
    let zip = dir.join("pack.zip");

    let mut writer = PackWriter::create(&zip).unwrap();
    assert_err!(
        writer
            .add_bytes("../evil", X, Compression::Deflated)
            .unwrap_err(),
        Format(FormatError::BadPath("../evil".into()))
    );
    let mut writer = PackWriter::create(&zip).unwrap();
    assert_err!(
        writer
            .add_bytes("manifest.json", b"{}", Compression::Deflated)
            .unwrap_err(),
        Format(FormatError::BadPath("manifest.json".into()))
    );

    let mut writer = PackWriter::create(&zip).unwrap();
    writer
        .add_bytes(DICT_PATH, DICT, Compression::Deflated)
        .unwrap();
    assert_err!(
        writer
            .add_bytes("dict/en-ru/KEYS.FST", DICT, Compression::Deflated)
            .unwrap_err(),
        Format(FormatError::DuplicateFile {
            path: "dict/en-ru/KEYS.FST".into()
        })
    );

    let mut writer = PackWriter::create(&zip).unwrap();
    writer
        .add_bytes("LICENSES.txt", LICENSES, Compression::Deflated)
        .unwrap();
    writer
        .add_bytes(DICT_PATH, DICT, Compression::Deflated)
        .unwrap();
    writer
        .add_bytes("root.txt", X, Compression::Deflated)
        .unwrap();
    assert_err!(
        writer.finish(pair_info("1.0.0")).unwrap_err(),
        Format(FormatError::OrphanFile {
            path: "root.txt".into()
        })
    );

    let mut writer = PackWriter::create(&zip).unwrap();
    writer
        .add_bytes(DICT_PATH, DICT, Compression::Deflated)
        .unwrap();
    writer
        .add_bytes(MODEL_PATH, b"m", Compression::Deflated)
        .unwrap();
    assert_err!(
        writer.finish(pair_info("1.0.0")).unwrap_err(),
        Format(FormatError::MissingLicenses)
    );
}

#[test]
fn install_list_replace_remove() {
    let dir = TempDir::new("install");
    let zip = dir.join("en-ru-1.2.0.zip");
    write_pack(&zip, "1.2.0", &model());

    let data = dir.join("data");
    let store = PackStore::new(&data);
    assert!(store.installed().unwrap().is_empty());
    assert_eq!(store.find("en-ru").unwrap(), None);

    let installed = store
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap();
    assert_eq!(installed.dir, data.join("packs/en-ru/1.2.0"));
    assert!(installed.dir.join("manifest.json").is_file());
    assert_eq!(fs::read(installed.dir.join(DICT_PATH)).unwrap(), DICT);

    let listed = store.installed().unwrap();
    assert_eq!(listed.as_slice(), std::slice::from_ref(&installed));
    assert_eq!(store.find("en-ru").unwrap(), Some(installed.clone()));
    assert_eq!(store.find("de-fr").unwrap(), None);

    // The same version is not installed over itself unless asked.
    let error = store
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap_err();
    assert_err!(
        error,
        AlreadyInstalled {
            id: "en-ru".into(),
            version: "1.2.0".into()
        }
    );

    // Another pack than the one asked for is refused before anything is written.
    let options = InstallOptions {
        replace: false,
        expected: Some(("de-fr".into(), "1.2.0".into())),
    };
    assert!(matches!(
        store.install(&zip, &options, &mut |_| {}),
        Err(PackError::Mismatch(_))
    ));

    let options = InstallOptions {
        replace: true,
        expected: Some(("en-ru".into(), "1.2.0".into())),
    };
    store.install(&zip, &options, &mut |_| {}).unwrap();
    let listed = store.installed().unwrap();
    assert_eq!(listed.as_slice(), std::slice::from_ref(&installed));
    assert_eq!(names_in(store.root()), ["en-ru"]);
    assert_eq!(
        names_in(&installed.dir),
        ["LICENSES.txt", "dict", "manifest.json", "mt"]
    );

    store.remove("en-ru").unwrap();
    assert!(store.installed().unwrap().is_empty());
    assert!(!data.join("packs/en-ru").exists());
    assert_err!(
        store.remove("en-ru").unwrap_err(),
        NotInstalled("en-ru".into())
    );
    assert_err!(
        store.remove("../escape").unwrap_err(),
        NotInstalled("../escape".into())
    );
}

#[test]
fn failed_update_keeps_the_installed_pack() {
    let dir = TempDir::new("update");
    let zip = dir.join("good.zip");
    let model = model();
    write_pack(&zip, "1.2.0", &model);

    // The same pack with one file damaged and the manifest of the good one.
    let mut good = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
    let mut manifest = Vec::new();
    good.by_name("manifest.json")
        .unwrap()
        .read_to_end(&mut manifest)
        .unwrap();
    let damaged = dir.join("damaged.zip");
    fs::write(
        &damaged,
        archive(&[
            ("LICENSES.txt", LICENSES),
            (DICT_PATH, &b"keys amd entries"[..]),
            (MODEL_PATH, model.as_slice()),
            ("manifest.json", manifest.as_slice()),
        ]),
    )
    .unwrap();

    let store = PackStore::new(dir.join("data"));
    store
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap();
    let options = InstallOptions {
        replace: true,
        expected: None,
    };
    assert_err!(
        store.install(&damaged, &options, &mut |_| {}).unwrap_err(),
        Format(FormatError::ChecksumMismatch {
            path: DICT_PATH.into()
        })
    );

    // The old pack is complete and nothing was left behind.
    let pack = store.find("en-ru").unwrap().unwrap();
    assert_eq!(fs::read(pack.dir.join(DICT_PATH)).unwrap(), DICT);
    assert_eq!(names_in(store.root()), ["en-ru"]);
    assert_eq!(names_in(pack.dir.parent().unwrap()), ["1.2.0"]);
}

#[test]
fn installing_a_new_version_removes_the_old_ones() {
    let dir = TempDir::new("versions");
    let store = PackStore::new(dir.join("data"));
    let model = model();
    // Two versions at once is what an interrupted update leaves behind.
    for version in ["1.9.0", "1.10.0"] {
        let zip = dir.join(&format!("en-ru-{version}.zip"));
        write_pack(&zip, version, &model);
        PackArchive::open(&zip)
            .unwrap()
            .extract(&store.dir("en-ru", version), &mut |_| {})
            .unwrap();
    }
    assert_eq!(store.installed().unwrap().len(), 2);
    assert_eq!(
        store.find("en-ru").unwrap().unwrap().manifest.info.version,
        "1.10.0"
    );

    let zip = dir.join("en-ru-2.0.0.zip");
    write_pack(&zip, "2.0.0", &model);
    store
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap();
    let installed = store.installed().unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].manifest.info.version, "2.0.0");
    assert_eq!(names_in(&store.root().join("en-ru")), ["2.0.0"]);
}

#[test]
fn broken_pack_is_reported_and_removable() {
    let dir = TempDir::new("broken");
    let zip = dir.join("pack.zip");
    write_pack(&zip, "1.2.0", &model());
    let store = PackStore::new(dir.join("data"));
    let installed = store
        .install(&zip, &InstallOptions::default(), &mut |_| {})
        .unwrap();

    fs::write(installed.dir.join("manifest.json"), b"{").unwrap();
    assert!(matches!(store.installed(), Err(PackError::Broken { .. })));
    assert!(matches!(store.find("en-ru"), Err(PackError::Broken { .. })));

    // Removal does not need the manifest.
    store.remove("en-ru").unwrap();
    assert!(store.installed().unwrap().is_empty());
}

#[test]
fn catalog() {
    let dir = TempDir::new("catalog");
    let zip = dir.join("en-ru-1.2.0.zip");
    write_pack(&zip, "1.2.0", &model());
    let entry =
        CatalogEntry::of_archive(&zip, "https://example.com/vert/en-ru-1.2.0.zip".into()).unwrap();
    assert_eq!(entry.info, pair_info("1.2.0"));
    assert_eq!(entry.size, fs::metadata(&zip).unwrap().len());
    assert_eq!(entry.sha256, sha256_file(&zip).unwrap());

    let mut catalog = Catalog {
        format: 1,
        updated: Some("2026-12-21".into()),
        packs: vec![entry],
    };
    assert_eq!(
        Catalog::parse(&catalog.to_json().unwrap()).unwrap(),
        catalog
    );
    assert_eq!(catalog.get("en-ru"), Some(&catalog.packs[0]));
    assert_eq!(catalog.get("de-fr"), None);

    let index = dir.join("index.json");
    fs::write(&index, catalog.to_json().unwrap()).unwrap();
    assert_eq!(Catalog::load(&index).unwrap(), catalog);

    let duplicated = {
        let mut other = catalog.clone();
        other.packs.push(other.packs[0].clone());
        other
    };
    assert_eq!(
        Catalog::parse(&duplicated.to_json().unwrap()),
        Err(FormatError::DuplicateCatalogEntry("en-ru".into()))
    );
    catalog.packs[0].url = "ftp://example.com/en-ru.zip".into();
    assert_eq!(
        Catalog::parse(&catalog.to_json().unwrap()),
        Err(FormatError::BadUrl("ftp://example.com/en-ru.zip".into()))
    );
    catalog.packs[0].url = "https://example.com/en-ru.zip".into();
    catalog.packs[0].sha256.truncate(63);
    assert_eq!(
        Catalog::parse(&catalog.to_json().unwrap()),
        Err(FormatError::BadChecksum {
            path: "https://example.com/en-ru.zip".into()
        })
    );
    assert!(matches!(
        Catalog::parse("not json"),
        Err(FormatError::CatalogJson(_))
    ));
}

#[test]
fn data_dir_precedence() {
    let dir = TempDir::new("data-dir");
    let platform = Some(PathBuf::from("/platform/vert"));
    let exe = dir.join("bin");

    // 1. The variable wins; an empty one counts as unset.
    assert_eq!(
        resolve_data_dir(Some(OsStr::new("/env")), &exe, platform.clone()),
        PathBuf::from("/env")
    );
    assert_eq!(
        resolve_data_dir(Some(OsStr::new("")), &exe, platform.clone()),
        PathBuf::from("/platform/vert")
    );
    // 2. `vert-data` next to the executable when it exists.
    assert_eq!(
        resolve_data_dir(None, &exe, platform.clone()),
        PathBuf::from("/platform/vert")
    );
    fs::create_dir_all(exe.join("vert-data")).unwrap();
    assert_eq!(
        resolve_data_dir(None, &exe, platform),
        exe.join("vert-data")
    );
    // Without a platform directory, the one next to the executable is made.
    fs::remove_dir(exe.join("vert-data")).unwrap();
    assert_eq!(resolve_data_dir(None, &exe, None), exe.join("vert-data"));
}
