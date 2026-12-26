//! Verifies that the model and the voice go back to the operating system after
//! the idle timeout.
//!
//! ```text
//! VERT_DATA_DIR=.tmp/data cargo run --release --example engine_idle
//! ```

use std::time::{Duration, Instant};

use vert_core::engine::{Engine, Settings};
use vert_core::lang::Lang;
use vert_core::packs::InstalledPacks;

fn rss_mb() -> f64 {
    vert_core::stats::mem_info().map_or(0.0, |info| info.rss as f64 / (1u64 << 20) as f64)
}

fn main() {
    let settings = Settings {
        model_idle: Duration::from_secs(3),
        voice_idle: Duration::from_secs(3),
        ..Settings::default()
    };
    let engine = Engine::with_packs(InstalledPacks::open().expect("packs"), settings);
    let (en, ru) = (Lang::new("en"), Lang::new("ru"));
    println!("start: {:.1} MB", rss_mb());

    let answer = engine
        .translate("The cat sleeps on the windowsill.", Some(&en), &ru)
        .expect("a sentence");
    println!("translated “{}” ({:.1} MB)", answer.output, rss_mb());
    assert!(engine.model_loaded(&en, &ru), "the model should be loaded");

    let audio = engine.speak("ru", &answer.output).expect("speech");
    println!(
        "spoke {:.1} s of audio ({:.1} MB)",
        audio.duration().as_secs_f64(),
        rss_mb()
    );
    assert!(engine.voice_loaded(), "the voice should be loaded");

    let started = Instant::now();
    while (engine.model_loaded(&en, &ru) || engine.voice_loaded())
        && started.elapsed() < Duration::from_secs(30)
    {
        engine.release_idle();
        std::thread::sleep(Duration::from_millis(500));
    }
    println!(
        "after {:.1} s idle: model loaded {}, voice loaded {}, {:.1} MB",
        started.elapsed().as_secs_f64(),
        engine.model_loaded(&en, &ru),
        engine.voice_loaded(),
        rss_mb()
    );
    assert!(
        !engine.model_loaded(&en, &ru),
        "the model should be unloaded"
    );
    assert!(!engine.voice_loaded(), "the voice should be unloaded");
    println!("idle release works");
}
