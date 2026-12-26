//! The `vert lang <action>` commands: install, list, inspect and remove packs.

use std::collections::HashSet;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use vert_pack::catalog::Catalog;
use vert_pack::manifest::PackKind;
use vert_pack::{InstallOptions, PackStore};

use super::cli::LangAction;
use super::exit_code;

/// Handles `vert lang …` and returns the process exit code.
pub fn run(action: LangAction, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let store = PackStore::open();
    match action {
        LangAction::List => list(&store, out, err),
        LangAction::Add { id } => add(&store, &id, out, err),
        LangAction::Info { id } => info(&store, &id, out, err),
        LangAction::Remove { id } => remove(&store, &id, out, err),
    }
}

fn kind_name(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Languages => "languages",
        PackKind::Voice => "voice",
        PackKind::Data => "data",
    }
}

fn list(store: &PackStore, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match store.installed() {
        Ok(packs) if packs.is_empty() => {
            writeln!(out, "No language packs are installed.").ok();
            writeln!(err, "Install one with `vert lang add en-ru`.").ok();
            exit_code::OK
        }
        Ok(packs) => {
            for pack in packs {
                let info = &pack.manifest.info;
                let description = info.description.as_deref().unwrap_or("");
                writeln!(
                    out,
                    "{:<26} {:<8} {:<9} {:<10} {}",
                    info.id,
                    info.version,
                    kind_name(info.kind),
                    info.languages.join(","),
                    description
                )
                .ok();
            }
            exit_code::OK
        }
        Err(error) => engine_error(err, &error),
    }
}

fn add(store: &PackStore, id: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let path = Path::new(id);
    if path.is_file() {
        return install_file(store, path, out, err);
    }

    let Some(source) = catalog_source(
        std::env::var("VERT_CATALOG").ok(),
        vert_core::settings::Settings::load().catalog,
    ) else {
        writeln!(
            err,
            "vert: `{id}` is not a file, and no catalog is set.\n\
             Point one out with `vert config set catalog <address of index.json>`, \
             or pass the path of a `.zip`."
        )
        .ok();
        return exit_code::NO_PACK;
    };
    let catalog = match load_catalog(&source) {
        Ok(catalog) => catalog,
        Err(message) => {
            writeln!(err, "vert: {message}").ok();
            return exit_code::ENGINE;
        }
    };
    let cache = store
        .root()
        .parent()
        .map_or_else(|| PathBuf::from("cache"), |data| data.join("cache"));
    let result = {
        let mut walk = CatalogInstall {
            catalog: &catalog,
            store,
            cache: &cache,
            visiting: HashSet::new(),
            out,
            err,
        };
        walk.install(id)
    };
    match result {
        Ok(()) => exit_code::OK,
        Err(message) => {
            writeln!(err, "vert: {message}").ok();
            exit_code::ENGINE
        }
    }
}

/// Where the catalog is read from: the `VERT_CATALOG` variable, then the
/// `catalog` setting, then the address the release was built with. An empty
/// variable counts as one that is not set.
fn catalog_source(variable: Option<String>, setting: Option<String>) -> Option<String> {
    variable
        .filter(|value| !value.is_empty())
        .or(setting)
        .or_else(|| {
            vert_pack::catalog::DEFAULT_ADDRESS
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

fn load_catalog(source: &str) -> Result<Catalog, String> {
    if source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("file://")
    {
        let text = vert_pack::download::fetch_text(source).map_err(|error| error.to_string())?;
        Catalog::parse(&text).map_err(|error| error.to_string())
    } else {
        Catalog::load(Path::new(source)).map_err(|error| error.to_string())
    }
}

/// Installs one pack from a catalog together with everything it requires.
struct CatalogInstall<'a> {
    catalog: &'a Catalog,
    store: &'a PackStore,
    cache: &'a Path,
    /// Packs already visited while following requirements; breaks cycles.
    visiting: HashSet<String>,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
}

impl CatalogInstall<'_> {
    /// Installs a pack and everything it requires, requirements first.
    fn install(&mut self, id: &str) -> Result<(), String> {
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let entry = self
            .catalog
            .get(id)
            .or_else(|| self.catalog.get(&format!("{id}-{platform}")))
            .cloned()
            .ok_or_else(|| format!("the catalog has no pack `{id}`"))?;
        if !self.visiting.insert(entry.info.id.clone()) {
            return Ok(());
        }
        for required in &entry.info.requires {
            self.install(required)?;
        }
        if self
            .store
            .find(&entry.info.id)
            .map_err(|error| error.to_string())?
            .is_some()
        {
            writeln!(self.out, "{} is already installed.", entry.info.id).ok();
            return Ok(());
        }

        writeln!(
            self.err,
            "downloading {} {} ({:.1} MB)",
            entry.info.id,
            entry.info.version,
            entry.size as f64 / (1u64 << 20) as f64
        )
        .ok();
        let mut progress = ProgressLine::new();
        let path = vert_pack::download::fetch(&entry, self.cache, &mut |done, total| {
            progress.update(done, total)
        })
        .map_err(|error| error.to_string())?;
        progress.finish();

        let options = InstallOptions {
            replace: false,
            expected: Some((entry.info.id.clone(), entry.info.version.clone())),
        };
        let pack = self
            .store
            .install(&path, &options, &mut |step: vert_pack::Progress| {
                progress.update(step.bytes, step.total_bytes)
            })
            .map_err(|error| error.to_string());
        progress.finish();
        let pack = pack?;
        let _ = std::fs::remove_file(&path);
        let info = &pack.manifest.info;
        writeln!(
            self.out,
            "Installed {} {} ({}).",
            info.id,
            info.version,
            info.languages.join(", ")
        )
        .ok();
        Ok(())
    }
}

fn install_file(store: &PackStore, path: &Path, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut progress = ProgressLine::new();
    let installed = store.install(
        path,
        &Default::default(),
        &mut |step: vert_pack::Progress| progress.update(step.bytes, step.total_bytes),
    );
    progress.finish();
    match installed {
        Ok(pack) => {
            let info = &pack.manifest.info;
            writeln!(
                out,
                "Installed {} {} ({}).",
                info.id,
                info.version,
                info.languages.join(", ")
            )
            .ok();
            if !info.requires.is_empty() {
                writeln!(
                    err,
                    "This pack needs {}. Install it with `vert lang add {}`.",
                    info.requires.join(", "),
                    info.requires.join(" ")
                )
                .ok();
            }
            exit_code::OK
        }
        Err(error) => engine_error(err, &error),
    }
}

fn info(store: &PackStore, id: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let pack = match store.find(id) {
        Ok(Some(pack)) => pack,
        Ok(None) => {
            writeln!(err, "vert: `{id}` is not installed").ok();
            return exit_code::NO_PACK;
        }
        Err(error) => return engine_error(err, &error),
    };
    let info = &pack.manifest.info;
    writeln!(out, "{} {}", info.id, info.version).ok();
    writeln!(out, "  kind:        {}", kind_name(info.kind)).ok();
    if !info.languages.is_empty() {
        writeln!(out, "  languages:   {}", info.languages.join(", ")).ok();
    }
    if let Some(description) = &info.description {
        writeln!(out, "  description: {description}").ok();
    }
    for component in &info.components {
        match component {
            vert_pack::Component::Dictionary { from, to, dir } => {
                writeln!(out, "  dictionary:  {from} → {to}, dir {dir}")
            }
            vert_pack::Component::Translation {
                from,
                to,
                dir,
                tier,
            } => writeln!(
                out,
                "  translation: {from} → {to} ({}), dir {dir}",
                tier.as_deref().unwrap_or("?")
            ),
            vert_pack::Component::Voice { language, dir } => {
                writeln!(out, "  voice:       {language}, dir {dir}")
            }
            vert_pack::Component::Data { name, dir } => {
                writeln!(out, "  data:        {name}, dir {dir}")
            }
        }
        .ok();
    }
    for source in &info.sources {
        writeln!(out, "  source:      {} — {}", source.name, source.license).ok();
    }
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut pending = vec![pack.dir.clone()];
    while let Some(dir) = pending.pop() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                match entry.metadata() {
                    Ok(metadata) if metadata.is_dir() => pending.push(entry.path()),
                    Ok(metadata) => {
                        files += 1;
                        bytes += metadata.len();
                    }
                    Err(_) => {}
                }
            }
        }
    }
    writeln!(
        out,
        "  installed:   {} files, {:.1} MB in {}",
        files,
        bytes as f64 / (1u64 << 20) as f64,
        pack.dir.display()
    )
    .ok();
    if !info.requires.is_empty() {
        writeln!(out, "  requires:    {}", info.requires.join(", ")).ok();
    }
    exit_code::OK
}

fn remove(store: &PackStore, id: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match store.remove(id) {
        Ok(()) => {
            writeln!(out, "Removed pack {id}.").ok();
            exit_code::OK
        }
        Err(vert_pack::PackError::NotInstalled(_)) => {
            writeln!(err, "vert: `{id}` is not installed").ok();
            exit_code::NO_PACK
        }
        Err(error) => engine_error(err, &error),
    }
}

/// A progress line on standard error, only when a person is watching.
struct ProgressLine {
    terminal: bool,
    last: u64,
}

impl ProgressLine {
    fn new() -> Self {
        Self {
            terminal: std::io::stderr().is_terminal(),
            last: 0,
        }
    }

    fn update(&mut self, done: u64, total: u64) {
        if !self.terminal || (done < self.last + (1 << 20) && done != total) {
            return;
        }
        self.last = done;
        eprint!(
            "\r  {:.1} of {:.1} MB",
            done as f64 / (1u64 << 20) as f64,
            total as f64 / (1u64 << 20) as f64
        );
    }

    fn finish(&self) {
        if self.terminal {
            eprintln!();
        }
    }
}

fn engine_error(err: &mut dyn Write, error: &dyn std::fmt::Display) -> i32 {
    writeln!(err, "vert: {error}").ok();
    exit_code::ENGINE
}

#[cfg(test)]
mod tests {
    use super::catalog_source;

    #[test]
    fn the_variable_wins_over_the_setting_and_the_setting_over_the_default() {
        let built_in = vert_pack::catalog::DEFAULT_ADDRESS
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        assert_eq!(
            catalog_source(Some("one".into()), Some("two".into())),
            Some("one".into())
        );
        // An empty variable is the shell's way of clearing it, not an address.
        assert_eq!(
            catalog_source(Some(String::new()), Some("two".into())),
            Some("two".into())
        );
        assert_eq!(catalog_source(None, Some("two".into())), Some("two".into()));
        assert_eq!(catalog_source(Some("one".into()), None), Some("one".into()));
        assert_eq!(catalog_source(None, None), built_in);
    }
}
