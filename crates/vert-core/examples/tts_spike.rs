//! Measures the Piper voices: load time, synthesis time, memory; writes WAV files.
//!
//! ```text
//! cargo run --release --example tts_spike -- [voice ...]
//! ```
//!
//! Voices are read from `$VERT_DOWNLOADS/piper-voices/<voice>/` and the WAV files
//! are written to `.tmp/tts/`. Without arguments the default Russian and English
//! voices are synthesised.

use std::path::{Path, PathBuf};
use std::time::Instant;

use vert_core::stats::{format_bytes, mem_info};
use vert_core::tts::{Audio, TtsVoice, wav};

const RU_TEXTS: &[&str] = &[
    "кот",
    "Здравствуй, мир!",
    "Повторите, пожалуйста, помедленнее.",
];
const EN_TEXTS: &[&str] = &[
    "cat",
    "Hello, world!",
    "Could you repeat that more slowly, please?",
];

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn rss() -> u64 {
    mem_info().map_or(0, |m| m.rss)
}

fn main() {
    let voices: Vec<String> = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty() {
            ["ru_RU-irina-medium", "en_US-lessac-medium"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            args
        }
    };
    let root = std::env::var_os("VERT_DOWNLOADS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".downloads"))
        .join("piper-voices");
    let out_dir = PathBuf::from(".tmp/tts");
    std::fs::create_dir_all(&out_dir).expect("create output directory");

    println!(
        "{:<26} {:>8} {:>10} {:>9} {:>9} {:>9}",
        "voice", "load ms", "voice rss", "word ms", "phrase ms", "sent. ms"
    );
    for voice in &voices {
        let model = root.join(voice).join(format!("{voice}.onnx"));
        let texts = if voice.starts_with("ru") {
            RU_TEXTS
        } else {
            EN_TEXTS
        };

        let before = rss();
        let start = Instant::now();
        let loaded = match TtsVoice::load(&model) {
            Ok(loaded) => loaded,
            Err(error) => {
                eprintln!("{voice}: {error}");
                continue;
            }
        };
        let load_ms = ms(start.elapsed());
        let voice_rss = rss().saturating_sub(before);

        for text in texts {
            match loaded.phonemes(text) {
                Ok(sentences) => println!(
                    "    {:<40} {}",
                    format!("{voice} {text:?}"),
                    sentences
                        .iter()
                        .map(|s| s.join(" "))
                        .collect::<Vec<_>>()
                        .join(" | ")
                ),
                Err(error) => eprintln!("{voice}: {text:?}: {error}"),
            }
        }
        let mut times = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let start = Instant::now();
            let audio = match loaded.synthesize(text) {
                Ok(audio) => audio,
                Err(error) => {
                    eprintln!("{voice}: {text:?}: {error}");
                    continue;
                }
            };
            times.push(ms(start.elapsed()));
            let path = out_dir.join(format!("{voice}-{index}.wav"));
            if let Err(error) = wav::write(&path, &audio) {
                eprintln!("{}: {error}", path.display());
            }
            report(&format!("{}  {:?}", voice, text), &audio, &path);
        }
        let time = |index: usize| times.get(index).copied().unwrap_or(0.0);
        println!(
            "{:<26} {:>8.1} {:>10} {:>9.1} {:>9.1} {:>9.1}",
            voice,
            load_ms,
            format!("+{}", format_bytes(voice_rss)),
            time(0),
            time(1),
            time(2)
        );
    }
}

fn report(what: &str, audio: &Audio, path: &Path) {
    println!(
        "    {:<48} {:>5.2} s  peak {:.2}  → {}",
        what,
        audio.duration().as_secs_f64(),
        audio.peak(),
        path.display()
    );
}
