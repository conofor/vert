//! The `LICENSES.txt` of each kind of pack, and the licence of each voice.

/// The licence of a Piper voice, from the `MODEL_CARD` that comes with it.
pub struct VoiceLicence {
    /// Voice directory name, e.g. `ru_RU-denis-medium`.
    pub voice: &'static str,
    /// SPDX identifier or licence name.
    pub spdx: &'static str,
    /// Data set the voice was trained on.
    pub dataset: &'static str,
}

/// Voices whose data may be redistributed.
///
/// Left out on purpose: `ru_RU-irina-medium` (the model card names no licence),
/// `ru_RU-ruslan-medium` (CC BY-NC-SA 4.0: not for commercial use) and the
/// `lessac`, `amy` and `hfc` voices, whose data sets are under the Blizzard
/// licence or otherwise restricted.
const VOICES: &[VoiceLicence] = &[
    VoiceLicence {
        voice: "ru_RU-denis-medium",
        spdx: "CC0-1.0",
        dataset: "denis",
    },
    VoiceLicence {
        voice: "ru_RU-dmitri-medium",
        spdx: "CC0-1.0",
        dataset: "dmitri",
    },
    VoiceLicence {
        voice: "ru_RU-natasha-medium",
        spdx: "CC-BY-4.0",
        dataset: "natasha",
    },
    VoiceLicence {
        voice: "en_US-kristin-medium",
        spdx: "Public-Domain",
        dataset: "kristin",
    },
    VoiceLicence {
        voice: "en_US-norman-medium",
        spdx: "Public-Domain",
        dataset: "norman",
    },
    VoiceLicence {
        voice: "en_US-ljspeech-medium",
        spdx: "Public-Domain",
        dataset: "LJSpeech",
    },
];

/// The licence of a voice, when it may be redistributed.
pub fn voice(name: &str) -> Option<&'static VoiceLicence> {
    VOICES.iter().find(|licence| licence.voice == name)
}

fn header(title: &str) -> String {
    format!(
        "{title}\n\
         \n\
         This file lists the sources and licences of everything in this pack.\n"
    )
}

/// The licences of a language-pair pack.
pub fn pair(from: &str, to: &str, from_name: &str, to_name: &str, tier: &str) -> String {
    format!(
        "{}\n\
         Dictionary data\n\
         \x20 Source: {from_name} and {to_name} Wiktionary entries, via kaikki.org\n\
         \x20         https://kaikki.org/dictionary/{from_name}/\n\
         \x20         https://kaikki.org/dictionary/{to_name}/\n\
         \x20 License: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)\n\
         \x20          https://creativecommons.org/licenses/by-sa/4.0/\n\
         \x20 The dictionary index ({from}-{to}) is a derivative work of Wiktionary and is\n\
         \x20 published under the same licence.\n\
         \n\
         Translation models\n\
         \x20 Source: Mozilla Firefox Translations, model registry, tier `{tier}`\n\
         \x20         https://github.com/mozilla/firefox-translations-models\n\
         \x20 License: Mozilla Public License 2.0 (MPL-2.0)\n\
         \x20          https://www.mozilla.org/MPL/2.0/\n",
        header(&format!("Vert language pack {from}-{to}")),
    )
}

/// The licences of a voice pack.
pub fn voice_pack(name: &str, licence: &VoiceLicence) -> String {
    format!(
        "{}\n\
         Voice\n\
         \x20 Source: Piper voice {name}, from rhasspy/piper-voices\n\
         \x20         https://huggingface.co/rhasspy/piper-voices\n\
         \x20 License: {spdx}\n\
         \x20 Training data: the `{dataset}` data set; see the model card of the voice.\n\
         \n\
         The phonemiser this voice needs is part of the `tts-runtime` pack, which\n\
         contains espeak-ng (GNU GPL version 3) and ONNX Runtime (MIT).\n",
        header(&format!("Vert voice pack {name}")),
        spdx = licence.spdx,
        dataset = licence.dataset,
    )
}

/// The licences of the speech runtime pack.
pub fn runtime(platform: &str) -> String {
    // How the espeak-ng library was built for the platform.
    let build = match platform {
        "windows-x86_64" => {
            "Built from the files of that source, unchanged, as a shared library made\n\
             \x20 with Zig 0.17.1: pcaudiolib (it is only needed for playing sound) and\n\
             \x20 the asynchronous synthesis left out, libsonic compiled in.\n"
        }
        _ => {
            "Built with the CMake build of that source, as a shared library, with\n\
             \x20 pcaudiolib (it is only needed for playing sound) left out and libsonic\n\
             \x20 compiled in.\n"
        }
    };
    let alongside = platform.starts_with("windows").then_some(
        "LLVM C++ library (libc++ 22.1.8, compiled into espeak-ng.dll)\n\
         \x20 Source: https://github.com/llvm/llvm-project, as shipped with Zig 0.17.1\n\
         \x20 License: Apache License 2.0 with LLVM exceptions\n\
         \x20          https://llvm.org/LICENSE.txt\n\
         \n\
         Microsoft Visual C++ 2022 Redistributable (x64)\n\
         \x20 Files: msvcp140.dll, msvcp140_1.dll, vcruntime140.dll, vcruntime140_1.dll,\n\
         \x20        which ONNX Runtime needs.\n\
         \x20 Source: https://aka.ms/vs/17/release/vc_redist.x64.exe (its package\n\
         \x20        vcRuntimeMinimum_x64.msi)\n\
         \x20 License: the licence terms of Microsoft Visual Studio, which permit\n\
         \x20          distributing these files with a program:\n\
         \x20          https://visualstudio.microsoft.com/license-terms/\n\
         \n\
         ",
    );
    format!(
        "{}\n\
         ONNX Runtime\n\
         \x20 Source: Microsoft ONNX Runtime, https://github.com/microsoft/onnxruntime\n\
         \x20 License: MIT\n\
         \n\
         espeak-ng\n\
         \x20 Source: espeak-ng 1.52.0, https://github.com/espeak-ng/espeak-ng\n\
         \x20         Debian source package espeak-ng_1.52.0+dfsg.orig.tar.gz\n\
         \x20         https://deb.debian.org/debian/pool/main/e/espeak-ng/\n\
         \x20 License: GNU General Public License version 3 (GPL-3.0)\n\
         \x20          https://www.gnu.org/licenses/gpl-3.0.html\n\
         \x20 {build}\
         \x20 The complete corresponding source is the tarball named above; the lines\n\
         \x20 above are all of how it was built.\n\
         \n\
         libsonic (compiled into libespeak-ng)\n\
         \x20 Source: https://github.com/waywardgeek/sonic\n\
         \x20 License: Apache License 2.0\n\
         \n\
         espeak-ng-data (the phonemiser's dictionaries)\n\
         \x20 Part of espeak-ng; GPL-3.0, as above.\n\
         \n\
         {}Platform: {platform}\n",
        header("Vert speech runtime"),
        alongside.unwrap_or_default(),
    )
}
