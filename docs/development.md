# Developing Vert

## What it takes

Rust 1.100 or newer, and a C and a C++ compiler (GCC or Clang). Nothing else
has to be installed to build: X11, Wayland, OpenGL and the sound libraries are
opened at run time, and the speech engine comes with the speech pack.

```sh
cargo build --release --locked -p vert
cargo run -p vert -- кот -t en
cargo run -p vert                     # the desktop application
```

A build from the sources has no built-in address of the language pack
catalog. Point it at one before translating, with `VERT_CATALOG` or
`vert config set catalog`: the catalog of the releases is
`https://github.com/conofor/vert/releases/download/packs-v1/index.json`
(see [packs/README.md](../packs/README.md)).

## Checks

Run them all before pushing; GitHub runs the same on every push.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p vert-gui --all-targets --features dev --locked -- -D warnings
cargo test --workspace --locked
```

## The window without a screen

The `dev` feature of `vert-gui` adds hooks for scripts, read from the
environment. They are never in a release binary. The `gui_spike` example is
the window with them:

```sh
VERT_GUI_SCREENSHOT=shot.png VERT_GUI_EXIT_AFTER_MS=4000 \
  cargo run --release -p vert-gui --example gui_spike --features dev
```

| Variable | Does |
|---|---|
| `VERT_GUI_EXIT_AFTER_MS` | Close the window after this delay |
| `VERT_GUI_SCREENSHOT`, `VERT_GUI_SCREENSHOT_AT_MS` | Save a picture of the window to this file, at that moment |
| `VERT_GUI_REPORT` | Append `seconds rss_bytes cpu_ms frames` to this file once a second |
| `VERT_GUI_INPUT` | Put this text into the field and translate it at once |
| `VERT_GUI_SPEAK` | Pronounce the translation once it arrives |
| `VERT_GUI_FAKE_SPEAK` | Show the speaker as if the sound were playing |
| `VERT_GUI_OPEN` | Open a page by name: the history, the settings, a language list |
| `VERT_GUI_SLIDE` | How far the change of page has got, from 0 to 1 |
| `VERT_GUI_THEME` | `dark` or `light`, instead of the setting |
| `VERT_GUI_SIZE` | The size of the window, as `800x600` |
| `VERT_GUI_ICON`, `VERT_GUI_ICON_SIZE` | Save the mark of the window to a file, with this side in pixels |

On a machine without a display — a server, a container — put the window on a
virtual one so that nobody sees it:

```sh
xvfb-run -a -s "-screen 0 1280x900x24" \
  env VERT_GUI_SCREENSHOT=shot.png VERT_GUI_EXIT_AFTER_MS=4000 \
  cargo run --release -p vert-gui --example gui_spike --features dev
```

The hook reads the picture from the window itself, so it does not depend on
what the screen shows.

## The Windows program

`vert.exe` is cross-compiled on Linux; no Windows, and nothing of Microsoft,
is needed. The Rust target is `x86_64-pc-windows-gnullvm`, the flavour of
Windows that is built with the compilers of LLVM, and [Zig 0.17.1]
(https://ziglang.org/download) is the compiler of the C and C++ parts, the
linker and the resource compiler:

```sh
rustup target add x86_64-pc-windows-gnullvm
export ZIG=/path/to/zig           # 0.17.1; without it, zig is taken from PATH
. tools/windows/env.sh
cargo build --release --locked --target x86_64-pc-windows-gnullvm -p vert
# → target/x86_64-pc-windows-gnullvm/release/vert.exe
```

This is what the release workflow does. The kit in `tools/windows/` consists
of:

- `env.sh`: the variables the `cc` crate and cargo read for the target.
- `cc`, `cxx`: `zig cc` and `zig c++`, with what Rust names and wants evened
  out: the name of the target, the C run time of Zig in place of the one of
  GCC, the unwinder, static libraries handed over as files, the import
  library of `synchronization.dll` (`synchronization.def`) that the run time
  of Zig does not have.
- `fxtranslate-compat.h`: the translation engine allocates its buffers with
  `std::aligned_alloc`, which the C run time of Windows lacks; without this
  file its build gives up on its SIMD kernel, silently. `FXTRANSLATE_REQUIRE_SIMD`
  makes that a build error instead.
- `ar`, `rc`: `zig ar`, and `zig rc` called the way Microsoft's `rc.exe` is;
  `crates/vert/build.rs` uses it to put the icon and the version into the
  executable.
- `ico.py`: makes `packaging/windows/vert.ico` from PNG drawings of the mark.

The program needs Windows 10 or newer and nothing that is not part of it,
except for the speech: the speech runtime for Windows comes with the C++ run
time files that ONNX Runtime imports.

## The packs

[packs/README.md](../packs/README.md) says which packs there are, how they
are installed and published; [pack-format.md](pack-format.md) specifies the
format; `vert-packer` builds them.

## Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`), update the
   checksums if the catalog changed, and push.
2. Tag the commit with the same version and push the tag:
   `git tag v0.1.0 && git push origin v0.1.0`.
3. The *Release* workflow (`.github/workflows/release.yml`) runs the tests,
   builds the Linux program on Ubuntu 22.04 and the Windows program with Zig,
   starts the Windows one on a Windows machine of GitHub, and publishes
   `vert_<version>_amd64.deb`, `vert-linux-x86_64.tar.gz`,
   `vert-windows-x86_64.zip`, `SHA256SUMS` and `index.json`.

The *CI* workflow runs the checks on every push and every pull request, for
Linux and for the Windows target.
