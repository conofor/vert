//! Builds the speech runtime pack: ONNX Runtime, espeak-ng and its data.

use std::fs;
use std::path::{Path, PathBuf};

use vert_pack::{Component, Compression, PackInfo, PackKind, PackWriter, Source};

use crate::{BuildResult, licenses};

/// What to build.
pub struct Options {
    /// Platform of the libraries: `linux-x86_64` or `windows-x86_64`.
    pub platform: String,
    pub version: String,
    /// The espeak-ng library (`libespeak-ng.so.1` or `espeak-ng.dll`), built
    /// from the source named in the licences of the pack.
    pub espeak_lib: PathBuf,
    /// The `espeak-ng-data` directory that belongs to that build.
    pub espeak_data: PathBuf,
    /// The ONNX Runtime library from its release (`libonnxruntime.so` or
    /// `onnxruntime.dll`).
    pub onnxruntime: PathBuf,
    /// Files that go next to ONNX Runtime. On Windows that is the C++ run
    /// time of Microsoft it needs (`msvcp140.dll` and the rest), so that the
    /// speech works on a Windows where it is not installed.
    pub alongside: Vec<PathBuf>,
    pub out: PathBuf,
    pub date: Option<String>,
}

/// Where the libraries live inside the pack.
struct Layout {
    /// The platforms this is, as the installer names them.
    platform: &'static str,
    onnxruntime: &'static str,
    espeak: &'static str,
}

/// Where the espeak-ng build of the development project puts the phonemiser
/// data, relative to its root.
pub const DEFAULT_ESPEAK_DATA: &str = ".sysroot/opt/espeak-ng/share/espeak-ng-data";

/// The ONNX Runtime library of a platform inside the development project,
/// relative to its root; the options of `vert-packer runtime` take any path.
pub fn default_onnxruntime(platform: &str) -> String {
    match platform {
        "windows-x86_64" => ".sysroot/opt/onnxruntime-windows/onnxruntime.dll",
        _ => ".sysroot/usr/lib/onnxruntime/libonnxruntime.so",
    }
    .to_owned()
}

/// The espeak-ng library of a platform inside the development project.
pub fn default_espeak_library(platform: &str) -> String {
    match platform {
        "windows-x86_64" => ".sysroot/opt/espeak-ng-windows/lib/espeak-ng.dll",
        _ => ".sysroot/opt/espeak-ng/lib/libespeak-ng.so.1",
    }
    .to_owned()
}

/// The layout of a platform.
fn layout(platform: &str) -> Option<Layout> {
    [
        Layout {
            platform: "linux-x86_64",
            onnxruntime: "onnxruntime/libonnxruntime.so",
            espeak: "espeak-ng/lib/libespeak-ng.so.1",
        },
        Layout {
            platform: "windows-x86_64",
            onnxruntime: "onnxruntime/onnxruntime.dll",
            espeak: "espeak-ng/lib/espeak-ng.dll",
        },
    ]
    .into_iter()
    .find(|layout| layout.platform == platform)
}

/// Every file below `root` as (path inside the pack, path on disk), sorted.
fn walk(root: &Path, prefix: &str) -> BuildResult<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)?
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                found.push((format!("{prefix}/{relative}"), path));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Builds the pack and returns the path of the archive.
pub fn build(options: &Options, log: &mut dyn FnMut(&str)) -> BuildResult<PathBuf> {
    let Some(layout) = layout(&options.platform) else {
        return Err(format!(
            "unknown platform `{}` (linux-x86_64 or windows-x86_64)",
            options.platform
        )
        .into());
    };
    let mut files = vec![&options.espeak_lib, &options.onnxruntime];
    files.extend(options.alongside.iter());
    for path in files {
        if !path.is_file() {
            return Err(format!("missing {}", path.display()).into());
        }
    }
    if !options.espeak_data.is_dir() {
        return Err(format!("missing {}", options.espeak_data.display()).into());
    }

    let id = format!("tts-runtime-{}", options.platform);
    fs::create_dir_all(&options.out)?;
    let zip_path = options.out.join(format!("{id}-{}.zip", options.version));
    let mut writer = PackWriter::create(&zip_path)?;
    writer.add_bytes(
        "LICENSES.txt",
        licenses::runtime(&options.platform).as_bytes(),
        Compression::Deflated,
    )?;
    writer.add_from(
        layout.onnxruntime,
        &options.onnxruntime,
        Compression::Deflated,
    )?;
    for file in &options.alongside {
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{}: no file name", file.display()))?;
        writer.add_from(&format!("onnxruntime/{name}"), file, Compression::Deflated)?;
    }
    writer.add_from(layout.espeak, &options.espeak_lib, Compression::Deflated)?;
    let mut files = 0usize;
    let mut skipped = 0usize;
    for (path, source) in walk(&options.espeak_data, "espeak-ng/data")? {
        // Voice variants live in directories the pack format does not allow
        // (`!v`); espeak-ng does not need them for plain voices.
        if !vert_pack::manifest::is_valid_path(&path) {
            skipped += 1;
            continue;
        }
        writer.add_from(&path, &source, Compression::Deflated)?;
        files += 1;
    }
    if skipped > 0 {
        log(&format!(
            "skipped {skipped} espeak-ng files whose names the pack format does not allow"
        ));
    }

    let info = PackInfo {
        id: id.clone(),
        version: options.version.clone(),
        kind: PackKind::Data,
        languages: Vec::new(),
        description: Some(format!(
            "Speech runtime for {}: ONNX Runtime, espeak-ng and the phonemiser data",
            options.platform
        )),
        sources: vec![
            Source {
                name: "ONNX Runtime".into(),
                url: Some("https://github.com/microsoft/onnxruntime".into()),
                license: "MIT".into(),
                date: options.date.clone(),
            },
            Source {
                name: "espeak-ng 1.52.0".into(),
                url: Some("https://github.com/espeak-ng/espeak-ng".into()),
                license: "GPL-3.0".into(),
                date: options.date.clone(),
            },
            Source {
                name: "libsonic".into(),
                url: Some("https://github.com/waywardgeek/sonic".into()),
                license: "Apache-2.0".into(),
                date: options.date.clone(),
            },
        ]
        .into_iter()
        // What goes next to ONNX Runtime has a source of its own.
        .chain((!options.alongside.is_empty()).then(|| Source {
            name: "Microsoft Visual C++ 2022 Redistributable (x64)".into(),
            url: Some("https://aka.ms/vs/17/release/vc_redist.x64".into()),
            license: "Microsoft Visual C++ Redistributable licence".into(),
            date: options.date.clone(),
        }))
        .collect(),
        components: vec![
            Component::Data {
                name: "onnxruntime".into(),
                dir: "onnxruntime".into(),
            },
            Component::Data {
                name: "espeak-ng".into(),
                dir: "espeak-ng".into(),
            },
        ],
        requires: Vec::new(),
    };
    let file = writer.finish(info)?;
    let file = file.into_inner().map_err(|error| error.to_string())?;
    file.sync_all()?;
    log(&format!(
        "runtime {}: {files} espeak-ng data files",
        options.platform
    ));
    Ok(zip_path)
}
