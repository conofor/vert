# Vert language pack format, version 1

A language pack is a ZIP archive with a `manifest.json` at its root and a
`LICENSES.txt` next to it. It can add a language pair (dictionary and sentence
translation models), a voice for one language, or shared data such as the
speech runtime. Everything in a pack is a plain file under a directory: once
installed, files are read where they lie (through `mmap` where possible) and
nothing is unpacked again at start-up.

This document is the specification of format version 1 (`"format": 1`). The
reference implementation is the `vert-pack` crate (reader, writer, installer,
catalog), and `vert-packer` builds packs in this format.

## 1. Archive

- Extension `.zip`; names inside use `/` as separator.
- Entries are stored either uncompressed (`Stored`) or with deflate
  (`Deflated`). Other compression methods, encrypted entries, symbolic links and
  directory entries are refused.
- An archive is accepted only when it matches its manifest **exactly**: the
  same set of files, no extra entry, no missing entry, every size equal to the
  uncompressed size in the manifest, and every SHA-256 equal.
- `manifest.json` and `LICENSES.txt` are at the root; every other file lives
  under exactly one component directory.
- The whole archive is limited to 4096 files, 32 GiB uncompressed and
  `u32::MAX` bytes per file (the classic ZIP limit).

## 2. Manifest

`manifest.json` is UTF-8 JSON. Unknown fields are ignored, missing optional
fields take their defaults.

```json
{
  "format": 1,
  "id": "en-ru",
  "version": "1.0.0",
  "kind": "languages",
  "languages": ["en", "ru"],
  "description": "English and Russian: word dictionary and sentence translation",
  "sources": [
    {
      "name": "English and Russian Wiktionary via kaikki.org",
      "url": "https://kaikki.org/dictionary/English/",
      "license": "CC-BY-SA-4.0",
      "date": "2026-12-23"
    }
  ],
  "components": [
    { "type": "dictionary", "from": "en", "to": "ru", "dir": "dict/en-ru" },
    { "type": "translation", "from": "en", "to": "ru", "dir": "mt/en-ru", "tier": "base-memory" },
    { "type": "translation", "from": "ru", "to": "en", "dir": "mt/ru-en", "tier": "base-memory" }
  ],
  "requires": ["tts-runtime"],
  "files": [
    { "path": "LICENSES.txt", "size": 779, "sha256": "…64 hex digits…" }
  ]
}
```

### Top level

| Field | Type | Meaning |
|---|---|---|
| `format` | integer | Must be `1`. |
| `id` | string | Stable pack name. Lower-case letters, digits, `-`, `_`; 1–64 characters; starts and ends with a letter or digit. Used as a directory name, so it must be a valid one. |
| `version` | string | Version such as `1.0.0` or `1.2.0-beta.1`: starts with a digit, then letters, digits, `.`, `+`, `-`; at most 64 characters; no `..`. |
| `kind` | string | `languages`, `voice` or `data` (rules below). |
| `languages` | array of strings | Optional. ISO 639-1/639-3 codes: 2 or 3 ASCII letters each. |
| `description` | string | Optional. One line shown to the user. |
| `sources` | array | Optional. Origin and licence of the contents: `name`, optional `url`, `license` (SPDX id or name), optional `date`. |
| `components` | array | Non-empty. The usable parts, each under its own directory. |
| `requires` | array of ids | Optional. Packs that must be installed for this one to work. No pack can require itself. |
| `files` | array | Every file of the pack, including `LICENSES.txt` and (implicitly) itself is not listed. Each entry: `path`, `size`, `sha256`. |

### Paths, ids, limits

- A path inside the pack: `/`-separated parts of ASCII letters, digits, `.`,
  `_` and `-`; no empty part, no `.` or `..`; at most 255 characters per part
  and 512 in total. Case-insensitive duplicates are refused, so the pack means
  the same on case-insensitive file systems.
- `sha256` is 64 lower-case hex digits of the uncompressed contents.
- Limits: manifest up to 8 MiB, at most 4096 files, at most `u32::MAX` bytes per
  file, at most 32 GiB per pack.

### Component kinds

One JSON object per component, switched by `type`:

| `type` | Fields | Directory contents |
|---|---|---|
| `dictionary` | `from`, `to`, `dir` | Dictionary index (section 3) for looking up `from`-language words and showing `to`-language translations. |
| `translation` | `from`, `to`, `dir`, optional `tier` | Sentence translation model (section 4), e.g. `tier: "base-memory"`. |
| `voice` | `language`, `dir` | Piper VITS voice: `*.onnx` and `*.onnx.json` (section 5). |
| `data` | `name`, `dir` | Shared files, no language of their own: `onnxruntime/libonnxruntime.so`, `espeak-ng/lib/libespeak-ng.so.1`, `espeak-ng/data/**`, or `voice/…` files for a voice pack. |

Every component directory must be different and no component directory may
nest inside another; every file of the manifest must lie under exactly one
component directory (plus the two root files).

### Rules by `kind`

- `languages` — must have at least one `dictionary` or `translation`
  component; no `voice` component; `languages` should name the pair.
- `voice` — exactly one `voice` component, exactly one language in
  `languages`.
- `data` — only `data` components.

### LICENSES.txt

Every pack carries a plain-text `LICENSES.txt` listing sources and licences
of all its contents. It is mandatory; a pack without it is rejected. The
packer generates it together with the manifest.

## 3. Dictionary (`dict/<from>-<to>/`)

A dictionary maps words and their inflected forms to entries with meanings,
translations, grammar and pronunciation. It is built with `vert-packer dict`
or `vert-packer pair` and read with `mmap` by `vert-core::dict`.

Files:

| File | Contents |
|---|---|
| `keys.fst` | An FST map (`fst::Map`) from key to entry id. Key = one namespace byte + `0x1f` + normalized word. |
| `entries.bin` | Postcard-encoded entries, concatenated. |
| `offsets.bin` | Little-endian `u32` offsets into `entries.bin`; entry `i` spans `offsets[i]..offsets[i+1]`. Entry 0 starts at 0, so the file has `len(entries)+1` offsets and the first must be 0. |
| `lists.bin` | Little-endian `u32` element ids of one list after another (forms, translations, suggestions' word lists). |
| `list-offsets.bin` | Little-endian `u32` offsets into `lists.bin`, same layout as `offsets.bin`. |
| `meta.json` | Human-readable description: `format` (1), `languages`, `entries`, `keys`, `built` (date), `sources` (array of strings). |

Key namespaces:

| Byte | Name | Meaning |
|---|---|---|
| `a` (`0x61`) | `FROM_WORD` | Normalized head word → entry. |
| `b` (`0x62`) | `FROM_FORM` | Normalized inflected form → entry (the form's lemma). |
| `r` (`0x72`) | `REVERSE` | Normalized translation word → entry (reverse lookup). |
| `c` (`0x63`) | `TO_WORD` | Normalized target-language head word (for completion). |
| `d` (`0x64`) | `TO_FORM` | Normalized target-language form (for completion). |

Normalization (`vert_core::dict::normalize`): Unicode NFD, combining marks
removed, lowercase, `ё` → `е`, `’` → `'`, only letters, digits, spaces,
hyphens and apostrophes kept, runs of spaces collapsed, trimmed.

Each key maps to list(s) of entry ids; the id points into `offsets.bin`.
Entry record (`vert_core::dict::Entry`, postcard):

- `word: String`, `lang: u8` (index into `meta.languages`), `pos: Pos` (noun,
  verb, adjective, adverb, pronoun, numeral, preposition, conjunction,
  interjection, particle, name, other).
- `ipa: Option<String>`, `gender: Option<Gender>` (m/f/n/pl), `forms: Vec<Form>`
  (text, tags), `senses: Vec<Sense>` (translations — word, optional tags;
  glosses; up to two examples — text and optional English translation).
- A `form_of` entry (e.g. plural or past tense) is stored as its own entry
  under `FROM_FORM` keys, and its word resolves to the lemma entry.

Reading rules: open checks file presence, `meta.json` format, that
`offsets.bin` starts at 0 and is monotonic, and that every offset is within
`entries.bin`; a damaged dictionary returns a clear error instead of reading
out of bounds.

## 4. Sentence translation model (`mt/<from>-<to>/`)

The model files are the Firefox Translations ones (Marian, intgemm quantized),
loaded with `fxtranslate` through `mmap`:

| File | Meaning |
|---|---|
| `model.intgemm.alphas.bin` | Quantized transformer weights. |
| `vocab.spm` | SentencePiece vocabulary. |
| `lex.50.50.<from><to>.s2t.bin` | Shortlist of candidate translations. |
| `config.json` | `from`, `to`, `model`, `vocab`, `shortlist`, `tier`. |

```json
{
  "from": "en", "to": "ru",
  "model": "model.intgemm.alphas.bin",
  "vocab": "vocab.spm",
  "shortlist": "lex.50.50.enru.s2t.bin",
  "tier": "base-memory"
}
```

One pack usually carries both directions (`mt/en-ru`, `mt/ru-en`). Models are
read-only and may be shared between processes. Tier `base-memory` is the
default choice: 68.8 MB in memory both ways, better quality than `base`.

## 5. Voice packs (`voice/`)

A Piper VITS voice is a `.onnx` model plus its `.onnx.json` configuration, named
after the voice, for example:

```text
voice/ru_RU-denis-medium.onnx
voice/ru_RU-denis-medium.onnx.json
```

`requires` lists the speech runtime pack id (the installer resolves the
platform suffix, e.g. `tts-runtime` → `tts-runtime-linux-x86_64` or
`tts-runtime-windows-x86_64`).

The speech runtime pack (`kind: data`) holds the ONNX Runtime library, the
espeak-ng library and the espeak-ng data tree `espeak-ng/data/**`; the
phonemizer needs a file named `phondata` in the data directory. The library
files are named as the platform expects them: `onnxruntime/libonnxruntime.so`
and `espeak-ng/lib/libespeak-ng.so.1` on Linux, `onnxruntime/onnxruntime.dll`
and `espeak-ng/lib/espeak-ng.dll` on Windows, where the four files of the C++
run time of Microsoft that ONNX Runtime imports (`msvcp140.dll`,
`msvcp140_1.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`) go next to it. The
application finds the files by these names below the pack directory. Both
native libraries are loaded with `dlopen` at first use, never at start-up.

## 6. Catalog (`index.json`)

A catalog is one static JSON file listing available packs, served over HTTP(S)
or as a local file (`file://` address or a path).

```json
{
  "format": 1,
  "updated": "2026-12-23",
  "packs": [
    {
      "id": "en-ru",
      "version": "1.0.0",
      "kind": "languages",
      "languages": ["en", "ru"],
      "description": "English and Russian: word dictionary and sentence translation",
      "sources": [ … ],
      "components": [ … ],
      "requires": [ … ],
      "url": "https://example.org/packs/en-ru-1.0.0.zip",
      "size": 67662520,
      "sha256": "be8454d6…"
    }
  ]
}
```

Each entry contains all `PackInfo` fields (same as the manifest) plus `url`
(`http://`, `https://` or `file://`), `size` in bytes and `sha256` of the
archive. `vert lang add <id>` downloads the archive, checks size and SHA-256,
installs it together with the packs it `requires`, and skips packs already
installed. `vert-packer catalog` writes `index.json` for a `dist/` directory;
`--base-url https://…` sets the URL prefix.

The address of the catalog is taken, in this order, from the `VERT_CATALOG`
variable, the `catalog` setting (`vert config set catalog <address>`) and the
address the release was built with: `VERT_CATALOG_URL` at compile time, which
the release workflow of the repository sets to the catalog published with the
packs. A build without it has no default, and the variable or the setting has
to name one.

## 7. Installation on disk

The default data directory is, in order:

1. `$VERT_DATA_DIR` when set;
2. `vert-data/` next to the executable, when that directory exists (portable
   mode);
3. the per-user data directory: `$XDG_DATA_HOME/vert` (or
   `~/.local/share/vert`) on Linux, `%LOCALAPPDATA%\vert` on Windows,
   `~/Library/Application Support/vert` on macOS.

Layout:

```text
<data>/
  packs/
    <id>/
      <version>/
        manifest.json
        LICENSES.txt
        … unpacked files …
  config.json
  history.jsonl
  cache/
```

Installation steps:

1. The archive is opened and checked against its manifest.
2. Files are streamed into `<data>/packs/.staging-<id>-<pid>-<nanos>/`, hashing
   as they are written, then `fsync`ed. `manifest.json` is written last.
3. The staging directory is renamed to `<data>/packs/<id>/`. With
   `replace: true` an installed version is moved aside to
   `.replaced-<id>-<pid>-<nanos>` and restored if the rename fails, so an
   interrupted update keeps the old pack.
4. One version per pack id is kept: after a successful install every other
   version of the same pack is removed. Installing the same version over
   itself is refused unless `replace` is requested (`InstallOptions`).
   Leftover staging directories are cleaned on the next install.

Removing a pack deletes `<data>/packs/<id>/`. Nothing outside the packs
directory is touched.

## 8. Building packs

The sources of the first packs are free to download:

- Dictionaries: the machine-readable extracts of Wiktionary that kaikki.org
  publishes (CC-BY-SA); `vert-packer dict` turns a dump into a dictionary
  component (section 3).
- Sentence models: the Firefox Translations models of Mozilla (MPL-2.0 and
  CC-BY-SA, see the `sources` of the pack), `base-memory` by default.
- Voices: the Piper voices (VITS models trained on public domain or CC BY
  data).
- The speech runtime: the ONNX Runtime release of Microsoft (MIT) and
  espeak-ng (GPL-3.0).

`vert-packer` builds the packs from a directory of downloaded sources:

```sh
vert-packer pair --from en --to ru              # languages pack: dictionary and models
vert-packer voice ru_RU-denis-medium            # voice pack
vert-packer runtime --platform linux-x86_64     # speech runtime for a platform
vert-packer catalog --base-url https://example.org/vert/
```

`vert-packer dict` builds only the dictionary component (used with
`pair --dict <dir>` to reuse it). Building the same inputs twice produces the
same archive (fixed timestamps, sorted files, compressed with deflate level 9).
Every pack carries a `LICENSES.txt` that names its sources and licences.

The catalog is published next to the archives: `catalog` writes an
`index.json` whose `url` of every pack is the base address and the file name.
A GitHub release serves them well (`https://github.com/NAME/REPOSITORY/releases/download/TAG/`),
as the repository of Vert does; see `packs/README.md` there.
