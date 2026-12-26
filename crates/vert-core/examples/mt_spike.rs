//! Measures the Firefox Translations models: load time, latency, memory and output.
//!
//! ```text
//! cargo run --release --example mt_spike -- [--show] [--json FILE] [pair:tier ...]
//! ```
//!
//! Models are read from `$VERT_DOWNLOADS/mozilla` (default: `.downloads/mozilla`).
//! Without arguments the tiers that Firefox ships on desktop are measured:
//! `en-ru:base` and `ru-en:base-memory`. Translations are printed for the first
//! `en-…` and the first `ru-…` model, or for all of them with `--show`. With
//! `--json` all translations are written to a file for `tools/score_mt.py`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vert_core::mt::{MtEngine, MtModel};
use vert_core::stats::{format_bytes, mem_info};

const EN_RU: &[&str] = &[
    "Hello! How are you?",
    "Good morning, did you sleep well?",
    "I would like a cup of coffee, please.",
    "Where is the nearest metro station?",
    "Could you repeat that more slowly, please?",
    "The weather is nice today, isn't it?",
    "I'm running late, the traffic is terrible.",
    "What time does the museum open?",
    "She has been working here for five years.",
    "Don't forget to buy bread and milk on your way home.",
    "This movie is much better than the book.",
    "My flight was delayed by three hours.",
    "Can I pay by card?",
    "He apologized for not calling earlier.",
    "The meeting has been moved to Thursday at 3 pm.",
    "If I had known, I would have come earlier.",
    "It's raining cats and dogs.",
    "The new update fixes a bug that caused the app to crash on startup.",
    "According to the report, unemployment fell to its lowest level in a decade.",
    "Please check your email for the confirmation link.",
    "How much does it cost to get to the city centre?",
    "I've lived in this neighbourhood since I was a child.",
    "Would you mind opening the window?",
    "Although the task seemed impossible at first, the team managed to finish it ahead of schedule.",
];

const RU_EN: &[&str] = &[
    "Привет! Как дела?",
    "Доброе утро, ты хорошо спал?",
    "Я хотел бы чашку кофе, пожалуйста.",
    "Где ближайшая станция метро?",
    "Повторите, пожалуйста, помедленнее.",
    "Сегодня хорошая погода, не так ли?",
    "Я опаздываю, пробки ужасные.",
    "Во сколько открывается музей?",
    "Она работает здесь уже пять лет.",
    "Не забудь купить хлеб и молоко по дороге домой.",
    "Этот фильм гораздо лучше книги.",
    "Мой рейс задержали на три часа.",
    "Можно заплатить картой?",
    "Он извинился за то, что не позвонил раньше.",
    "Собрание перенесли на четверг на три часа дня.",
    "Если бы я знал, я бы пришёл раньше.",
    "Льёт как из ведра.",
    "Новое обновление исправляет ошибку, из-за которой приложение вылетало при запуске.",
    "По данным отчёта, безработица снизилась до самого низкого уровня за десятилетие.",
    "Пожалуйста, проверьте свою электронную почту: там ссылка для подтверждения.",
    "Сколько стоит доехать до центра города?",
    "Я живу в этом районе с детства.",
    "Вы не против открыть окно?",
    "Хотя задача поначалу казалась невыполнимой, команда сумела закончить её досрочно.",
];

struct Row {
    spec: String,
    load_ms: f64,
    model_rss: u64,
    peak_rss: u64,
    min_ms: f64,
    median_ms: f64,
    mean_ms: f64,
    max_ms: f64,
    words_per_output: f64,
}

/// One translated sentence, for the `--json` dump consumed by `tools/score_mt.py`.
#[derive(serde::Serialize)]
struct Item {
    spec: String,
    src: String,
    hyp: String,
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn rss() -> u64 {
    mem_info().map_or(0, |m| m.rss)
}

fn sentences_for(spec: &str) -> &'static [&'static str] {
    let (src, _) = spec.split_once(':').expect("spec is `pair:tier`");
    if src.starts_with("en") { EN_RU } else { RU_EN }
}

/// Loads the model, translates the sentence set and returns the measurements
/// together with the translations.
fn measure(spec: &str, dir: &Path, print_outputs: bool) -> Option<(Row, Vec<Item>)> {
    let sentences = sentences_for(spec);
    let rss_before = rss();
    let load = Instant::now();
    let engine = MtEngine::load(dir)
        .map_err(|error| eprintln!("{spec}: {error}"))
        .ok()?;
    let load_ms = ms(load.elapsed());
    let model_rss = rss().saturating_sub(rss_before);

    let mut times = Vec::with_capacity(sentences.len());
    let mut items = Vec::with_capacity(sentences.len());
    let mut words = 0;
    if print_outputs {
        println!("===== {spec}  ({})", dir.display());
    }
    for sentence in sentences {
        let start = Instant::now();
        let hyp = engine.translate(sentence);
        times.push(ms(start.elapsed()));
        words += hyp.split_whitespace().count();
        if print_outputs {
            println!("  {sentence} → {hyp}");
        }
        items.push(Item {
            spec: spec.to_string(),
            src: sentence.to_string(),
            hyp,
        });
    }
    let peak_rss = mem_info()
        .map_or(0, |m| m.peak_rss)
        .saturating_sub(rss_before);
    drop(engine);

    times.sort_by(|a, b| a.partial_cmp(b).expect("finite times"));
    let row = Row {
        spec: spec.to_string(),
        load_ms,
        model_rss,
        peak_rss,
        min_ms: times[0],
        median_ms: times[times.len() / 2],
        mean_ms: times.iter().sum::<f64>() / times.len() as f64,
        max_ms: times[times.len() - 1],
        words_per_output: words as f64 / sentences.len() as f64,
    };
    Some((row, items))
}

fn main() {
    let mut show = false;
    let mut specs = Vec::new();
    let mut json_path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--show" => show = true,
            "--json" => json_path = args.next(),
            other => specs.push(other.to_string()),
        }
    }
    if specs.is_empty() {
        specs = ["en-ru:base", "ru-en:base-memory"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    let root = std::env::var_os("VERT_DOWNLOADS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".downloads"))
        .join("mozilla");

    let mut shown = HashSet::new();
    let mut rows = Vec::new();
    let mut items = Vec::new();
    for spec in &specs {
        let direction = if spec.starts_with("en") { "en" } else { "ru" };
        let print_outputs = show || shown.insert(direction);
        if let Some((row, translated)) =
            measure(spec, &root.join(spec.replace(':', "-")), print_outputs)
        {
            rows.push(row);
            items.extend(translated);
        }
    }

    println!();
    println!(
        "{:<22} {:>8} {:>10} {:>10} {:>8} {:>8} {:>8} {:>8} {:>9}",
        "model", "load ms", "model rss", "peak rss", "min ms", "median", "mean", "max", "words/out"
    );
    for row in &rows {
        println!(
            "{:<22} {:>8.1} {:>10} {:>10} {:>8.1} {:>8.1} {:>8.1} {:>8.1} {:>9.1}",
            row.spec,
            row.load_ms,
            format!("+{}", format_bytes(row.model_rss)),
            format!("+{}", format_bytes(row.peak_rss)),
            row.min_ms,
            row.median_ms,
            row.mean_ms,
            row.max_ms,
            row.words_per_output
        );
    }
    if let Some(path) = json_path {
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&items).expect("serialisable"),
        )
        .expect("write json");
        eprintln!("translations written to {path}");
    }

    // The threaded model: the first call loads the model on the worker thread.
    let first = &specs[0];
    let probe = if first.starts_with("en") {
        "Nice to meet you."
    } else {
        "Очень приятно."
    };
    let model =
        MtModel::with_idle_timeout(root.join(first.replace(':', "-")), Duration::from_secs(2));
    let start = Instant::now();
    let cold = model.translate(probe).expect("the model loads");
    let cold_ms = ms(start.elapsed());
    let start = Instant::now();
    let warm = model.translate(probe).expect("the model is loaded");
    let warm_ms = ms(start.elapsed());
    println!();
    println!(
        "threaded {first}: first call {cold_ms:.1} ms (load + translate), warm call {warm_ms:.1} ms, loaded = {}",
        model.is_loaded()
    );
    println!("  {probe} → {cold} | {warm}");
    let rss_loaded = rss();
    std::thread::sleep(Duration::from_millis(2600));
    println!(
        "  after 2.6 s idle: loaded = {}, rss {} → {}",
        model.is_loaded(),
        format_bytes(rss_loaded),
        format_bytes(rss())
    );
}
