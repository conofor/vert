//! Builds a voice pack from a downloaded Piper voice.

use std::fs;
use std::path::PathBuf;

use vert_pack::{Component, Compression, PackInfo, PackKind, PackWriter, Source};

use crate::{BuildResult, licenses};

/// What to build.
pub struct Options {
    /// Voice directory name, e.g. `ru_RU-denis-medium`.
    pub voice: String,
    pub version: String,
    pub downloads: PathBuf,
    pub out: PathBuf,
    pub date: Option<String>,
}

/// The parts of a voice directory name: `ru_RU-denis-medium`.
struct VoiceName {
    language: String,
    region: String,
    name: String,
    quality: String,
}

impl VoiceName {
    fn parse(directory: &str) -> BuildResult<Self> {
        let (locale, rest) = directory
            .split_once('-')
            .ok_or_else(|| format!("`{directory}` is not a voice directory name"))?;
        let (language, region) = locale
            .split_once('_')
            .ok_or_else(|| format!("`{directory}` does not start with a locale"))?;
        let (name, quality) = rest
            .rsplit_once('-')
            .ok_or_else(|| format!("`{directory}` does not end with a quality"))?;
        if language.len() != 2 || !language.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err(format!("`{language}` is not a language code").into());
        }
        Ok(Self {
            language: language.to_owned(),
            region: region.to_owned(),
            name: name.to_owned(),
            quality: quality.to_owned(),
        })
    }

    /// Pack id: `voice-ru-denis`.
    fn id(&self) -> String {
        format!("voice-{}-{}", self.language, self.name)
    }
}

/// Builds the pack and returns the path of the archive.
pub fn build(options: &Options, log: &mut dyn FnMut(&str)) -> BuildResult<PathBuf> {
    let parsed = VoiceName::parse(&options.voice)?;
    let licence = licenses::voice(&options.voice).ok_or_else(|| {
        format!(
            "no licence is recorded for `{}`; add it to the table in licenses.rs",
            options.voice
        )
    })?;
    let source_dir = options.downloads.join("piper-voices").join(&options.voice);
    let files = [".onnx", ".onnx.json"];
    for suffix in files {
        let path = source_dir.join(format!("{}{suffix}", options.voice));
        if !path.is_file() {
            return Err(format!("missing {}", path.display()).into());
        }
    }

    let id = parsed.id();
    fs::create_dir_all(&options.out)?;
    let zip_path = options.out.join(format!("{id}-{}.zip", options.version));
    let language_name = match parsed.language.as_str() {
        "ru" => "Russian",
        "en" => "English",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        other => other,
    };
    let info = PackInfo {
        id: id.clone(),
        version: options.version.clone(),
        kind: PackKind::Voice,
        languages: vec![parsed.language.clone()],
        description: Some(format!(
            "{language_name} voice `{}` ({} quality)",
            parsed.name, parsed.quality
        )),
        sources: vec![Source {
            name: format!("Piper voice {}", options.voice),
            url: Some("https://huggingface.co/rhasspy/piper-voices".into()),
            license: licence.spdx.into(),
            date: options.date.clone(),
        }],
        components: vec![Component::Voice {
            language: parsed.language.clone(),
            dir: "voice".into(),
        }],
        // A voice needs ONNX Runtime and the phonemiser to be heard.
        requires: vec!["tts-runtime".into()],
    };

    let mut writer = PackWriter::create(&zip_path)?;
    writer.add_bytes(
        "LICENSES.txt",
        licenses::voice_pack(&options.voice, licence).as_bytes(),
        Compression::Deflated,
    )?;
    for suffix in files {
        let file = format!("{}{suffix}", options.voice);
        writer.add_from(
            &format!("voice/{file}"),
            &source_dir.join(&file),
            Compression::Deflated,
        )?;
    }
    let file = writer.finish(info)?;
    let file = file.into_inner().map_err(|error| error.to_string())?;
    file.sync_all()?;
    log(&format!(
        "voice {} ({} {}, quality {})",
        options.voice, parsed.language, parsed.region, parsed.quality
    ));
    Ok(zip_path)
}
