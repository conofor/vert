//! Builds a language-pair pack: the dictionary and the translation models.

use std::fs;
use std::path::{Path, PathBuf};

use vert_pack::{Component, Compression, PackInfo, PackKind, PackWriter, Source};

use crate::{BuildResult, dictionary, licenses};

/// What to build.
pub struct Options {
    pub from: String,
    pub to: String,
    /// Model size class from the Mozilla registry, e.g. `base-memory`.
    pub tier: String,
    pub version: String,
    pub downloads: PathBuf,
    pub out: PathBuf,
    pub date: Option<String>,
    /// A dictionary component to reuse instead of building one.
    pub dict: Option<PathBuf>,
}

/// Every file below `root` as (path inside the pack, path on disk), sorted.
fn files_under(root: &Path) -> BuildResult<Vec<(String, PathBuf)>> {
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
                found.push((relative, path));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Copies a directory tree, file by file.
fn copy_directory(from: &Path, to: &Path) -> BuildResult<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copies the model files of one direction into `staging/mt/<from>-<to>`.
fn stage_models(
    downloads: &Path,
    from: &str,
    to: &str,
    tier: &str,
    staging: &Path,
) -> BuildResult<String> {
    let name = format!("{from}-{to}");
    let source = downloads.join("mozilla").join(format!("{name}-{tier}"));
    if !source.is_dir() {
        return Err(format!("no model for {name} tier {tier} at {}", source.display()).into());
    }
    let target = staging.join("mt").join(&name);
    fs::create_dir_all(&target)?;
    let mut shortlist = None;
    for entry in fs::read_dir(&source)? {
        let path = entry?.path();
        let Some(file) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        let wanted = file == "model.intgemm.alphas.bin"
            || file == "vocab.spm"
            || (file.starts_with("lex.") && file.ends_with(".s2t.bin"));
        if !wanted {
            continue;
        }
        if file.starts_with("lex.") {
            shortlist = Some(file.clone());
        }
        fs::copy(&path, target.join(&file))?;
    }
    if shortlist.is_none() {
        return Err(format!("no lexical shortlist in {}", source.display()).into());
    }
    let config = serde_json::json!({
        "from": from,
        "to": to,
        "tier": tier,
        "model": "model.intgemm.alphas.bin",
        "vocab": "vocab.spm",
        "shortlist": shortlist,
    });
    let mut json = serde_json::to_vec_pretty(&config)?;
    json.push(b'\n');
    fs::write(target.join("config.json"), json)?;
    Ok(format!("mt/{name}"))
}

/// Builds the pack and returns the path of the archive.
pub fn build(options: &Options, log: &mut dyn FnMut(&str)) -> BuildResult<PathBuf> {
    let id = format!("{}-{}", options.from, options.to);
    fs::create_dir_all(&options.out)?;
    let zip_path = options.out.join(format!("{id}-{}.zip", options.version));
    let from_name = dictionary::language_name(&options.from)
        .ok_or_else(|| format!("unknown language `{}`", options.from))?
        .to_owned();
    let to_name = dictionary::language_name(&options.to)
        .ok_or_else(|| format!("unknown language `{}`", options.to))?
        .to_owned();

    let staging = options.out.join(format!(".staging-{id}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;

    let result = build_into(options, &id, &staging, &from_name, &to_name, &zip_path, log);
    let _ = fs::remove_dir_all(&staging);
    result.map(|()| zip_path)
}

fn build_into(
    options: &Options,
    id: &str,
    staging: &Path,
    from_name: &str,
    to_name: &str,
    zip_path: &Path,
    log: &mut dyn FnMut(&str),
) -> BuildResult<()> {
    // 1. The dictionary, or a finished one.
    let dict_out = staging.join("dict").join(id);
    match &options.dict {
        Some(done) => {
            copy_directory(done, &dict_out)?;
            log(&format!("dictionary: copied from {}", done.display()));
        }
        None => {
            let stats = dictionary::build(
                &dictionary::Options {
                    kaikki: options.downloads.join("kaikki"),
                    from: options.from.clone(),
                    to: options.to.clone(),
                    out: dict_out,
                    date: options.date.clone(),
                },
                log,
            )?;
            log(&format!(
                "dictionary: {} entries ({} + {}), {} keys",
                stats.entries, stats.first, stats.second, stats.keys
            ));
        }
    }
    let mut components = vec![Component::Dictionary {
        from: options.from.clone(),
        to: options.to.clone(),
        dir: format!("dict/{id}"),
    }];

    // 2. Translation models, both directions.
    for (from, to) in [
        (options.from.clone(), options.to.clone()),
        (options.to.clone(), options.from.clone()),
    ] {
        let dir = stage_models(&options.downloads, &from, &to, &options.tier, staging)?;
        log(&format!("models for {from}->{to}"));
        components.push(Component::Translation {
            from,
            to,
            dir,
            tier: Some(options.tier.clone()),
        });
    }

    // 3. Licences.
    fs::write(
        staging.join("LICENSES.txt"),
        licenses::pair(
            &options.from,
            &options.to,
            from_name,
            to_name,
            &options.tier,
        ),
    )?;

    // 4. The archive.
    let info = PackInfo {
        id: id.to_owned(),
        version: options.version.clone(),
        kind: PackKind::Languages,
        languages: vec![options.from.clone(), options.to.clone()],
        description: Some(format!(
            "{from_name} and {to_name}: word dictionary and sentence translation"
        )),
        sources: vec![
            Source {
                name: format!("{from_name} and {to_name} Wiktionary via kaikki.org"),
                url: Some(format!("https://kaikki.org/dictionary/{from_name}/")),
                license: "CC-BY-SA-4.0".into(),
                date: options.date.clone(),
            },
            Source {
                name: format!("Mozilla Firefox Translations models, tier {}", options.tier),
                url: Some("https://github.com/mozilla/firefox-translations-models".into()),
                license: "MPL-2.0".into(),
                date: options.date.clone(),
            },
        ],
        components,
        requires: Vec::new(),
    };
    let mut writer = PackWriter::create(zip_path)?;
    for (path, source) in files_under(staging)? {
        writer.add_from(&path, &source, Compression::Deflated)?;
    }
    // The writer hands back its buffered file: flush it and make sure it is on
    // disk before the archive is published.
    let file = writer.finish(info)?;
    let file = file.into_inner().map_err(|error| error.to_string())?;
    file.sync_all()?;
    Ok(())
}
