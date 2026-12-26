# Vert

[![CI](https://github.com/conofor/vert/actions/workflows/ci.yml/badge.svg)](https://github.com/conofor/vert/actions/workflows/ci.yml)
[![Release](https://github.com/conofor/vert/actions/workflows/release.yml/badge.svg)](https://github.com/conofor/vert/actions/workflows/release.yml)

**Vert is an offline translator for Linux and Windows.** One program of about
12 MB: a command-line tool when it is given arguments, a desktop application
when it is started without any. English ↔ Russian is the pair it comes with. A word
is looked up in a real dictionary, a sentence is translated by a neural
network model, and either can be spoken aloud — all on your own machine.
Nothing leaves it unless you ask for a cloud service.

## What it does

- **Words** are looked up in a dictionary built from Wiktionary: meanings,
  translations, gender, IPA, inflected forms, reverse lookup and "did you
  mean" suggestions for typos (English ↔ Russian, 124 504 entries).
- **Sentences** are translated by the offline neural models of Mozilla Firefox
  Translations, in both directions.
- **Pronunciation** comes from Piper neural voices with the espeak-ng
  phonemiser. A voice loads on the first click and is unloaded again after a
  minute of idleness.
- **The language is detected** when the source is left to *Detect*, and text
  that turns out to be in the target language is translated the other way.
- **The cloud, only when asked**: DeepL or any OpenAI-compatible service give
  the best quality for a sentence; any failure falls back to the offline
  answer, and nothing is ever sent while you type.
- **Language packs** are ZIP archives with a manifest checked by SHA-256,
  installed atomically and removed as easily. A release knows where to find
  them, so `vert lang add en-ru` is all it takes.
- **A desktop application** with its own window frame, a dark and a light
  variant, an interface in English or in Russian, a dictionary panel,
  pronunciation of either side, and the history and the settings as pages of
  the same window. It is drawn with OpenGL, so it also runs where there is no
  GPU, and it takes no CPU while nothing happens.
- **Private by design**: no account, no telemetry, no network at all once the
  packs are installed. The history is a file on your disk.

## Pictures

![The window with a word looked up](docs/screenshots/light-word.png)

| | |
|---|---|
| ![Settings, a page of the window](docs/screenshots/light-settings.png) | ![History, a page of the window](docs/screenshots/dark-history.png) |
| ![The list of the source language](docs/screenshots/light-languages.png) | ![A sentence translated](docs/screenshots/light-sentence.png) |
| ![A notice at the bottom of the window](docs/screenshots/light-notice.png) | ![The dark variant, while a word is spoken](docs/screenshots/dark-speaking.png) |

## Install

The releases are built by GitHub from the sources in this repository:
<https://github.com/conofor/vert/releases>. Every release has a Debian
package, an archive for any other Linux, and a ZIP for Windows, with
`SHA256SUMS` next to them. The network is used only to download the program
and the language packs.

### Debian, Ubuntu, Mint

```sh
sudo apt install ./vert_0.1.0_amd64.deb
vert lang add en-ru               # the dictionary and both translation models, 68 MB
vert lang add voice-en-kristin    # a voice for English; any of the voices below
vert lang add voice-ru-denis      # a voice for Russian
```

The package puts the program in `/usr/bin`, the icon and the entry of the
application menu where the desktop finds them, and a manual page (`man vert`).
`sudo apt remove vert` takes it out again. It is built on Ubuntu 22.04 and
installs on any distribution with glibc 2.35 or newer: Ubuntu 22.04, Linux
Mint 21, Debian 12, Fedora 36, Arch, openSUSE Tumbleweed and their
successors.

### Other Linux

```sh
curl -LO https://github.com/conofor/vert/releases/latest/download/vert-linux-x86_64.tar.gz
tar -xzf vert-linux-x86_64.tar.gz
cd vert-*-linux-x86_64
./install.sh                      # into ~/.local without root: the program, the menu entry, the manual page
```

`install.sh` puts the program into `~/.local/bin`, its icon, the entry of the
application menu (where it appears as *Vert*) and the manual page. To take
them out again, delete `~/.local/bin/vert`, `~/.local/share/applications/vert.desktop`,
`~/.local/share/man/man1/vert.1` and the `vert.png` files under
`~/.local/share/icons/hicolor/*/apps/`. A directory of your choice can be
given instead: `./install.sh /opt/vert`.

At run time Linux needs what a desktop has anyway: X11 or Wayland, OpenGL (a
software renderer is enough), and for the sound ALSA, PulseAudio or PipeWire.

### Windows

Unzip `vert-windows-x86_64.zip` wherever you like and start `vert.exe`. A
shortcut on the desktop or in the Start menu can point at it; nothing is
registered in the system, and deleting the file removes the program. Windows
10 and newer, 64-bit.

In a terminal, `vert` needs no console window of its own: a run with
arguments attaches the one it was started from (PowerShell, Windows Terminal,
Git Bash). In `cmd.exe` the prompt returns before the translation is printed;
`start /wait vert кот -t en` waits for it.

The settings, the history and the packs are kept in `%LOCALAPPDATA%\vert`.

### From the sources

Rust 1.100 or newer and a C and a C++ compiler are all it takes. Nothing else
has to be installed: X11, OpenGL and the sound libraries are opened at run
time, and the speech engine comes with the speech pack.

```sh
git clone https://github.com/conofor/vert.git
cd vert
cargo build --release --locked -p vert      # → target/release/vert
./target/release/vert --version
```

The Windows program is cross-compiled from Linux with Zig;
[docs/development.md](docs/development.md) says how, and everything else about
working on the code.

## Language packs

| Pack | Size | What it brings |
|---|---|---|
| `en-ru` | 68 MB | English ↔ Russian: the dictionary and both translation models |
| `voice-en-kristin`, `voice-en-norman` | 58 MB each | Voices for English |
| `voice-ru-denis`, `voice-ru-natasha` | 58 MB each | Voices for Russian |
| `tts-runtime-linux-x86_64`, `tts-runtime-windows-x86_64` | 21 MB, 16 MB | The speech engine for a platform: ONNX Runtime and espeak-ng; installed together with the first voice |

```sh
vert lang list                 # what is installed
vert lang add en-ru            # from the catalog, with a progress line
vert lang add ./en-ru-1.0.0.zip   # or straight from an archive
vert lang info en-ru           # contents, sources and licences of a pack
vert lang remove voice-ru-natasha
```

The packs live in the *data directory*, together with the settings and the
history: `$VERT_DATA_DIR` when it is set, else `vert-data/` next to the
binary when that directory exists, else `~/.local/share/vert` on Linux and
`%LOCALAPPDATA%\vert` on Windows. A pack is a directory of its own there;
`vert lang remove` deletes it.

A release knows the catalog of the project: a static `index.json` in the
directory [packs/](packs/) that names every pack with its size and checksum
and is published with the archives. `VERT_CATALOG` or
`vert config set catalog <address>` points at another one, and the format is
in [docs/pack-format.md](docs/pack-format.md).

## Using it

### Command line

```sh
vert "Привет, мир" -t en                 # the source language is detected
vert "The cat sleeps on the windowsill." -t ru
vert кот                                  # one word: the dictionary entry
vert cats -t ru                           # an inflected form, found via its lemma
vert catt -t ru                           # a typo: suggests "cat"
vert "Hello, how are you?" -t ru --speak  # translate and pronounce
vert "Hello" -t ru --speak --wav hello.wav
vert "дело" -t en --json                  # machine-readable result
vert "текст" -t en --cloud deepl          # the cloud, with an offline fallback
vert -t en --stats "предложение"          # timings and memory on stderr
echo "text" | vert - -t ru                # "-" reads standard input
vert dict кошка                          # only the dictionary entry
vert audio                               # how this desktop can play sound
vert audio --test                        # the same, then a short chime
vert gui                                 # the same as starting without arguments
```

The first line of standard output is always the translation, so the result can
be piped; notes, the dictionary panel and timings go to standard error. With
`--verbose` (`-v`) the dictionary entries are printed as well. Exit codes:
`0` success, `2` usage, `3` no pack or no such pair, `4` engine error.

**Cloud services.** `--cloud deepl` or `--cloud openai` sends the text to the
provider and prints its answer; without a key or without a network the offline
answer is used and a note says so. The keys are read from the environment and
are never written to disk: `DEEPL_API_KEY`, and `OPENAI_API_KEY` for any
OpenAI-compatible service, with `VERT_OPENAI_URL` and `VERT_OPENAI_MODEL`
naming another one.

### Desktop application

Start `vert` with no arguments, or choose it in the application menu. The
window has its own frame and title bar (drag to move, double-click to
maximise, buttons to minimise, maximise and close). The title bar carries the
history and the settings as two buttons next to the status pill. A bar below
names the two languages, tells which one the text turned out to be in, and
shows the shortcut of the round button. Under it, one card holds the text to
translate and, below it, the translation in large type; a line on the left
joins the two, and the round accent button sits halfway down that line.

Type a word or a sentence and press that button or `Ctrl+Enter`: a word is
looked up in the dictionary, a sentence goes to the translation model, and the
button shows a spinner while the engine works. Nothing is sent and nothing
runs while you are still typing. With *Detect* as the source, text in the
target language turns the direction around by itself. The dictionary card
below shows meanings, gender, IPA, forms and an example for words. Under the
translation there are icon buttons to pronounce it and to copy it to the
system clipboard; hovering any icon button shows its name. Text can be pasted
into the field with `Ctrl+V`, and the usual `Ctrl+A`, `Ctrl+C` and `Ctrl+X`
work in it too. Without a language pack the window says so and shows the
command that installs one.

**Pronunciation.** The speaker under the text reads it in the language it is
written in (detected when the source is *Detect*); the one under the
translation reads the translation. The voice is loaded on the first click —
the button shows a spinner — and while the sound plays it turns into dancing
bars; click it again to stop. The sound is played inside the application:
on Linux through ALSA and, when that has no route, through PulseAudio, on
Windows through its multimedia layer — all loaded at run time, so nothing has
to be installed and PipeWire and PulseAudio desktops work too. On Linux,
when neither can, the sound is handed to an installed audio program
(`pw-play`, `paplay`, `aplay`, `ffplay`, `mpv`, …). If nothing can play it, a
notice slides up from the bottom of the window and says what was tried and
where the sound was saved (`speech.wav` in the data directory), with a button
to open it. `VERT_AUDIO_DEVICE` names another ALSA device (`hw:0`, `pulse`,
`pipewire`). `vert audio` shows what the computer offers; `vert audio --test`
plays a chime.

**History** keeps the last 100 translations in `history.jsonl` in the data
directory, newest first. A click on one puts its text back into the field, in
its direction, and shows the translation again.

**Settings and history are pages of the window**, not windows over it: one
slides in while the translation slides out, and the arrow at the left of the
title bar (or `Esc`) comes back. The field of the translation keeps its text
and takes the keyboard back. The settings stand in three groups: the interface
language (English or Russian), the theme (system, dark or light) and the cloud
provider; the voice of each language; and the installed packs with a reload
button.

| Key | Does |
|---|---|
| `Ctrl+Enter` | Translate |
| `Ctrl+Shift+S` | Swap the two languages, like the `⇄` button |
| `Ctrl+,` | Open the settings; press again to come back |
| `Esc` | Close the list that is open; on the history or the settings go back; close a notice; otherwise clear the field |

### Settings

The settings page of the window and the `config` command change the same
settings, kept in `config.json` in the data directory:

```sh
vert config set ui_lang ru               # `en` (the default) or `ru`
vert config set theme dark               # `system` (the default), `dark` or `light`
vert config set cloud deepl              # `deepl`, `openai`, or empty for offline only
vert config set voice.ru voice-ru-denis  # the voice of a language, by pack id
vert config set catalog ""               # back to the catalog of the release
vert config get theme
vert config list
```

### Environment variables

| Variable | Does |
|---|---|
| `VERT_DATA_DIR` | The data directory: packs, settings, history |
| `VERT_CATALOG` | The catalog to install packs from, instead of the setting and the built-in one |
| `VERT_AUDIO_DEVICE` | The ALSA device to play on, on Linux (`hw:0`, `pulse`, `pipewire`) |
| `DEEPL_API_KEY`, `OPENAI_API_KEY` | The keys of the cloud providers |
| `VERT_OPENAI_URL`, `VERT_OPENAI_MODEL` | Another OpenAI-compatible service and its model (`gpt-4o-mini` by default) |
| `VERT_ORT_LIB`, `VERT_ORT_THREADS` | Another ONNX Runtime library; the threads it may use |
| `VERT_ESPEAK_LIB`, `VERT_ESPEAK_DATA` | Another espeak-ng library and its data, instead of the speech pack |

## How it works

The engine chooses the way by what the text is. One word, or up to three, is
looked up in the dictionary first: a hit gives the translations of the first
sense, with the whole entry to show; a miss gives the suggestions for a typo.
Everything else goes to the translation model. The language is told by the
script of the text and by its letter triples. The heavy parts — a translation
model of 46 to 78 MB, a voice of about 100 MB with its engine — are loaded
on first use and let go of after 45 and 60 seconds of idleness, with the
memory returned to the operating system.

## Performance

Measured on the development machine (i5-8265U, 8 threads), Linux, release
build, a fresh process per run.

| Scenario | Time | Peak memory |
|---|---|---|
| Word, dictionary (`cat` en→ru) | 2 ms | 7.0 MB |
| Word with a typo (`catt`, suggestions) | 4–5 ms | 8.7 MB |
| Inflected form (`cats`) | 2 ms | 7.2 MB |
| Word ru→en (`кошка`) | 2 ms | 8.0 MB |
| Sentence, model included | 264–305 ms | 84.7 MB |

The window appears about 190 ms after the program is started. While nothing
happens it uses no processor time at all. Its memory was measured in a
container whose OpenGL is a software renderer: 114.5 MB, 64.5 MB of which
belong to that renderer. On a desktop with a GPU the figure is expected to be
around 50 MB.

## Adding a language

A language pair needs a kaikki.org dump for the source language, Mozilla
translation models for both directions, and `vert-packer`:

```sh
cargo run --release -p vert-packer -- pair --from de --to en
```

`vert-packer` builds the dictionary index, both model directories, LICENSES.txt
and the ZIP, then `vert-packer catalog` writes the `index.json` that goes with
the archives. Voice packs are built from Piper voice directories with
`vert-packer voice <name>`. See [docs/pack-format.md](docs/pack-format.md)
for the format and [packs/README.md](packs/README.md) for how packs are
published and installed.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

GitHub runs the same on every push and every pull request.

```
crates/vert-core      engine without UI: dictionary reader, routing, MT, cloud, speech, settings
crates/vert-pack      pack format: manifest, archive, installer, catalog, writer
crates/vert-packer    build packs from downloaded sources (kaikki, Mozilla models, Piper voices)
crates/vert-cli       clap grammar, translation, lang and config commands
crates/vert-gui       egui/eframe application: custom frame, the translation, history and settings pages
crates/vert           the single binary: CLI with arguments, GUI without
docs/                 pack format, development notes, screenshots
packs/                the catalog of the language packs, and how they are installed and published
packaging/linux/      the desktop entry, the icons, the manual page and install.sh of a release
packaging/debian/     how the Debian package is made from a release binary
packaging/windows/    the icon of vert.exe
tools/                the catalog script of the release workflow; the cross-compilation of vert.exe
```

[docs/development.md](docs/development.md) describes how to work on the code,
how `vert.exe` is cross-compiled, and how a release is made.

### Making a release

1. Set the version in `Cargo.toml` and push it.
2. Tag the commit with the same version and push the tag: `git tag v0.1.0 &&
   git push origin v0.1.0`. The *Release* workflow runs the tests, builds the
   Linux and the Windows program, tries the Windows one on a machine with
   Windows, and publishes `vert_<version>_amd64.deb`,
   `vert-linux-x86_64.tar.gz`, `vert-windows-x86_64.zip`, `SHA256SUMS` and
   `index.json` on the page of that release.
3. The language packs are published once, in the release called `packs-v1`
   that the workflow creates. Its address is compiled into every binary, so
   `vert lang add` finds the packs; [packs/README.md](packs/README.md) says
   how they are put there and changed.

## Licence

The code is under the MIT licence or the Apache Licence 2.0, at your choice;
see [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE). The
window bundles the Inter font (Regular and SemiBold, SIL Open Font License
1.1, see `crates/vert-gui/assets/LICENSE-Inter.txt`) and DejaVu Sans
(Bitstream Vera licence, for Cyrillic and IPA coverage). Pack contents carry
their own licences, listed in each pack's `LICENSES.txt` and `manifest.json`:
dictionary data from Wiktionary via kaikki.org is CC-BY-SA-4.0 (the dictionary
index is a derivative work published under the same licence), translation
models are MPL-2.0, voices are CC0, CC-BY-4.0 or public domain, espeak-ng is
GPLv3 and ONNX Runtime is MIT; both are separate shared libraries loaded at
run time. The speech runtime for Windows also carries four files of the
Microsoft Visual C++ Redistributable, which ONNX Runtime imports, under the
licence terms of Microsoft that allow distributing them with a program.
