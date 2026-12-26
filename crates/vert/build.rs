//! The icon and the version information of vert.exe.
//!
//! Only for the Windows target: Explorer, the taskbar and the Properties
//! dialog read them from the executable. The resources are described in a
//! small script made here (the version comes from Cargo.toml) and compiled by
//! the first resource compiler that is found:
//!
//! * `RC_<target>` or `RC`, called the way Microsoft's `rc.exe` is (which
//!   `zig rc` and `llvm-rc` understand too) — what `tools/windows/env.sh` sets;
//! * `ZIG`, the zig executable, through `zig rc`;
//! * on a Windows with the GNU tool chain, the `windres` of the target;
//! * on a Windows with the Microsoft tool chain, the `rc.exe` of the Windows SDK.
//!
//! Without any of them the executable is built without its icon, and a
//! warning says so.

use std::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/vert.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("../../packaging/windows/vert.ico");
    let script = out.join("vert.rc");
    std::fs::write(&script, resource_script(&icon)).expect("vert.rc is written");

    let compiled = compile(&script, &out).and_then(name_by_format);
    match compiled {
        Ok(file) => println!("cargo:rustc-link-arg-bins={}", file.display()),
        Err(why) => println!("cargo:warning=vert.exe is built without its icon: {why}"),
    }
}

/// The resource script: the icon, and the version properties.
fn resource_script(icon: &Path) -> String {
    let variable = |name: &str| env::var(name).unwrap_or_default();
    let (major, minor, patch) = (
        variable("CARGO_PKG_VERSION_MAJOR"),
        variable("CARGO_PKG_VERSION_MINOR"),
        variable("CARGO_PKG_VERSION_PATCH"),
    );
    // The fourth number, when the pre-release part is one (`1.2.3-4`).
    let build = variable("CARGO_PKG_VERSION_PRE")
        .parse::<u32>()
        .unwrap_or(0);
    let version = variable("CARGO_PKG_VERSION");
    let description = variable("CARGO_PKG_DESCRIPTION");
    // In the strings of a resource script a backslash has to be doubled.
    let shown = |text: &str| text.replace('\\', "\\\\");
    let mut script = String::new();
    write!(
        script,
        "1 ICON \"{}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {major}, {minor}, {patch}, {build}\n\
         PRODUCTVERSION {major}, {minor}, {patch}, {build}\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         BEGIN\n\
         \x20 BLOCK \"StringFileInfo\"\n\
         \x20 BEGIN\n\
         \x20 \x20 BLOCK \"040904b0\"\n\
         \x20 \x20 BEGIN\n",
        shown(&icon.display().to_string())
    )
    .unwrap();
    for (key, value) in [
        ("FileDescription", description.as_str()),
        ("FileVersion", version.as_str()),
        ("ProductName", "Vert"),
        ("ProductVersion", version.as_str()),
        ("OriginalFilename", "vert.exe"),
    ] {
        writeln!(
            script,
            "\x20 \x20 \x20 VALUE \"{key}\", \"{}\"",
            shown(value)
        )
        .unwrap();
    }
    writeln!(
        script,
        "\x20 \x20 END\n\
         \x20 END\n\
         \x20 BLOCK \"VarFileInfo\"\n\
         \x20 BEGIN\n\
         \x20 \x20 VALUE \"Translation\", 0x409, 1200\n\
         \x20 END\n\
        END"
    )
    .unwrap();
    script
}

/// Runs `command` (a program with its arguments, the way an environment
/// variable gives it) and says what went wrong otherwise.
fn execute(command: &str, arguments: &[&str]) -> Result<(), String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let Some((program, first)) = words.split_first() else {
        return Err("`RC` names no program".to_owned());
    };
    let status = Command::new(program)
        .args(first)
        .args(arguments)
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

/// Compiles `script` and returns the file that came out of it.
fn compile(script: &Path, out: &Path) -> Result<PathBuf, String> {
    let target = env::var("TARGET").unwrap();
    let file = out.join("vert.o");
    let script = script.to_string_lossy();
    let file_name = file.to_string_lossy();

    // The compiler named for the target, or for every target, in the manner
    // of rc.exe: its output is a resource file whatever the name says.
    let names = [format!("RC_{target}"), "RC".to_owned()];
    let given = names
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.trim().is_empty()));
    if let Some(command) = given
        && execute(&command, &["/fo", &file_name, &script]).is_ok()
    {
        return Ok(file);
    }
    // Zig, which brings its own resource compiler.
    if let Ok(zig) = env::var("ZIG")
        && execute(
            &zig,
            &["rc", "/:target", "x86_64", "/fo", &file_name, &script],
        )
        .is_ok()
    {
        return Ok(file);
    }
    // The GNU tool chain of the target.
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let windres = format!("{arch}-w64-mingw32-windres");
    if execute(&windres, &["-i", &script, "-O", "coff", "-o", &file_name]).is_ok() {
        return Ok(file);
    }
    // The Windows SDK, on Windows itself: rc.exe is in a versioned directory.
    if let Some(rc) = windows_sdk_rc()
        && execute(&rc, &["/fo", &file_name, &script]).is_ok()
    {
        return Ok(file);
    }
    Err(format!(
        "no resource compiler was found (set RC, ZIG or {}, or build on Windows with its SDK)",
        windres
    ))
}

/// The file with its extension saying what it holds: linkers pick resource
/// files and object files by name.
fn name_by_format(file: PathBuf) -> Result<PathBuf, String> {
    let mut start = [0_u8; 2];
    std::fs::File::open(&file)
        .and_then(|mut opened| std::io::Read::read_exact(&mut opened, &mut start))
        .map_err(|error| format!("{}: {error}", file.display()))?;
    // An object file for x86-64 begins with its machine type, 0x8664; a
    // resource file begins with zero sizes.
    if start == [0x64, 0x86] {
        return Ok(file);
    }
    let resources = file.with_extension("res");
    std::fs::rename(&file, &resources).map_err(|error| error.to_string())?;
    Ok(resources)
}

/// `rc.exe` of the newest Windows SDK, when it is installed.
#[cfg(windows)]
fn windows_sdk_rc() -> Option<String> {
    let roots = [
        env::var("WindowsSdkDir").ok(),
        env::var("ProgramFiles(x86)")
            .ok()
            .map(|programs| format!("{programs}\\Windows Kits\\10")),
    ];
    let mut newest: Option<(Vec<u32>, PathBuf)> = None;
    for root in roots.into_iter().flatten() {
        let bin = PathBuf::from(&root).join("bin");
        let Ok(versions) = std::fs::read_dir(&bin) else {
            continue;
        };
        for version in versions.flatten() {
            let rc = version.path().join("x64").join("rc.exe");
            if !rc.is_file() {
                continue;
            }
            let numbers: Vec<u32> = version
                .file_name()
                .to_string_lossy()
                .split('.')
                .filter_map(|part| part.parse().ok())
                .collect();
            if newest.as_ref().is_none_or(|(best, _)| numbers > *best) {
                newest = Some((numbers, rc));
            }
        }
    }
    newest.map(|(_, rc)| rc.display().to_string())
}

#[cfg(not(windows))]
fn windows_sdk_rc() -> Option<String> {
    None
}
