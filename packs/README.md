# Language packs

Vert comes without any language data. The dictionary, the translation models,
the voices and the speech runtime come in **packs**: ZIP archives that the
application downloads once, checks by size and SHA-256, and keeps in its data
directory. After that everything runs offline.

This directory holds the catalog (`index.json`) and these instructions. The
archives themselves are too large for git; they are attached to the release
named **Language packs** of this repository:

<https://github.com/conofor/vert/releases/tag/packs-v1>

## The packs

| Pack id | What it adds | Size |
|---|---|---|
| `en-ru` | English and Russian in both directions: the word dictionary (Wiktionary) and the sentence translation models | 68 MB |
| `voice-en-kristin` | English voice (female, US) | 58 MB |
| `voice-en-norman` | English voice (male, US) | 58 MB |
| `voice-ru-denis` | Russian voice (male) | 58 MB |
| `voice-ru-natasha` | Russian voice (female) | 58 MB |
| `tts-runtime-linux-x86_64` | What the voices need on Linux: ONNX Runtime, espeak-ng, the phonemiser data | 21 MB |
| `tts-runtime-windows-x86_64` | The same for Windows | 16 MB |

A voice pack requires the speech runtime of its platform; `vert lang add`
installs the runtime first, by itself.

## Add a language

**From the command line** (the application must be able to reach GitHub once):

```sh
vert lang add en-ru              # the dictionary and the sentence models
vert lang add voice-ru-denis     # a voice, with the speech runtime
vert lang list                   # what is available and what is installed
vert lang remove voice-ru-denis
```

**From a ZIP file**, without a catalog — for a computer that is offline.
Download the archives on another machine and give the file instead of the id:

```sh
vert lang add tts-runtime-windows-x86_64-1.0.0.zip
vert lang add voice-en-kristin-1.0.0.zip
```

**In the desktop application**: open Settings → Language packs → Reload
packs after installing from the command line.

The first line, `vert кошка -t en`, shows that it works; with a voice
installed, `vert cat -t ru --speak` pronounces the result.

## Where the packs live

In order: `$VERT_DATA_DIR` when it is set; else `vert-data/` next to the
executable when that directory exists (a portable setup); else the data
directory of the user — `~/.local/share/vert` on Linux,
`%LOCALAPPDATA%\vert` on Windows. Each pack is a folder under `packs/` there;
deleting the folder removes the pack.

## Your own catalog

`index.json` lists every pack with its id, version, size, checksum and
download address. The binaries are built with the address of this file in the
Language packs release, so `vert lang add` finds it without any setting.
To use another catalog — your own packs, a mirror, a directory on a disk:

```sh
vert config set catalog https://example.org/vert/index.json
VERT_CATALOG=/path/to/index.json vert lang add en-ru
```

A catalog can be an `https://` address, an `http://` address, a `file://`
address or a path; the addresses of the archives in it follow the same rules.

## Make a pack for another language

The format is specified in [docs/pack-format.md](../docs/pack-format.md), and the
`vert-packer` tool of this repository builds packs from sources that are free
to download: dictionaries from Wiktionary (kaikki.org), sentence models from
Firefox Translations, voices from Piper.

```sh
cargo run --release -p vert-packer -- pair --from en --to uk     # dictionary and models
cargo run --release -p vert-packer -- voice uk_UK-lesya-medium    # a voice
cargo run --release -p vert-packer -- catalog --base-url https://example.org/vert/
```

Put the archives and the `index.json` on any static host or GitHub release,
point a catalog at it as above, and `vert lang add <id>` installs it.

## Change the packs of this repository

Replace the archives in the Language packs release, keeping the tag
`packs-v1`: its address is compiled into every binary. Then regenerate
`index.json` in this directory with `vert-packer catalog`, giving the address
of the release as `--base-url`, and commit it. A new version of a pack is a
new archive with a new version number in the same release; applications pick
it up the next time `vert lang add` runs.
