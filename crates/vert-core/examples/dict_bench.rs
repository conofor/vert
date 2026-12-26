//! Looks words up in a built dictionary and measures the lookups.
//!
//! ```text
//! cargo run --release --example dict_bench -- <dict dir> [word ...]
//! ```
//!
//! Without words, a fixed list of English and Russian words is looked up; the
//! timing block runs every head word of the first language through the index.

use std::path::PathBuf;
use std::time::Instant;

use vert_core::dict::{Entry, Index, keys};

const WORDS: &[&str] = &[
    "cat",
    "cats",
    "deal",
    "committed",
    "running",
    "went",
    "mice",
    "hello",
    "biznс",
    "превет",
    "дело",
    "дела",
    "кошка",
    "кошек",
    "идти",
    "шёл",
    "красивее",
    "съешь",
    "жизнь",
    "бизнс",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next() else {
        eprintln!("usage: dict_bench <dict dir> [word ...]");
        std::process::exit(2);
    };
    let dir = PathBuf::from(dir);
    let words: Vec<String> = {
        let given: Vec<String> = args.collect();
        if given.is_empty() {
            WORDS.iter().map(|word| (*word).to_owned()).collect()
        } else {
            given
        }
    };

    let started = Instant::now();
    let index = Index::open(&dir).expect("the dictionary opens");
    let opening = started.elapsed();
    let meta = index.meta();
    println!(
        "opened in {:.2} ms: {} entries, {} keys, languages {:?}, built {}",
        opening.as_secs_f64() * 1000.0,
        meta.entries,
        meta.keys,
        meta.languages,
        meta.built.as_deref().unwrap_or("?")
    );

    for word in &words {
        println!("\n{}", "─".repeat(60));
        println!("{word}:");
        let mut found = false;
        for namespace in [
            keys::FROM_WORD,
            keys::FROM_FORM,
            keys::TO_WORD,
            keys::TO_FORM,
        ] {
            match index.lookup(namespace, word) {
                Ok(entries) if !entries.is_empty() => {
                    found = true;
                    for entry in entries.iter().take(3) {
                        if namespace == keys::FROM_FORM || namespace == keys::TO_FORM {
                            let tag = entry
                                .forms
                                .iter()
                                .find(|form| {
                                    vert_core::dict::normalize(&form.text)
                                        == vert_core::dict::normalize(word)
                                })
                                .map(|form| form.tags.join(" "))
                                .unwrap_or_default();
                            println!(
                                "  “{word}” is a form of {} ({}) {tag}",
                                entry.word,
                                entry.pos.name()
                            );
                        }
                        print_entry(entry, 6);
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("  {error}");
                    return;
                }
            }
        }
        match index.lookup(keys::REVERSE, word) {
            Ok(entries) if !entries.is_empty() => {
                found = true;
                for entry in entries.iter().take(5) {
                    println!("  ⇢ English entry translated to “{word}”:");
                    print_entry(entry, 2);
                }
            }
            Ok(_) => {}
            Err(error) => {
                eprintln!("  {error}");
                return;
            }
        }
        if !found {
            let suggestions = index.suggest(word);
            if suggestions.is_empty() {
                println!("  (not found)");
            } else {
                println!("  (not found) did you mean: {}?", suggestions.join(", "));
            }
        }
    }

    // Timing over every head word: the index is memory-mapped, so the first
    // touch of a page costs more than the lookups after it.
    let started = Instant::now();
    let mut words = Vec::new();
    let mut stream = index.complete(keys::FROM_WORD, "", usize::MAX).into_iter();
    words.extend(stream.by_ref().take(20_000));
    let listing = started.elapsed();
    let mut timings = Vec::with_capacity(words.len());
    for word in &words {
        let started = Instant::now();
        let ids = index.ids(keys::FROM_WORD, word).expect("lookup");
        std::hint::black_box(ids);
        timings.push(started.elapsed().as_secs_f64() * 1e6);
    }
    timings.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let percentile = |fraction: f64| timings[((timings.len() - 1) as f64 * fraction) as usize];
    println!(
        "\n{} keys listed in {:.1} ms; {} lookups: p50 {:.2} µs, p99 {:.2} µs",
        words.len(),
        listing.as_secs_f64() * 1000.0,
        timings.len(),
        percentile(0.5),
        percentile(0.99)
    );
}

fn print_entry(entry: &Entry, senses: usize) {
    let mut head = format!("    {}  {}", entry.word, entry.pos.name());
    if let Some(ipa) = &entry.ipa {
        head.push_str(&format!("  /{ipa}/"));
    }
    if let Some(gender) = entry.gender {
        head.push_str(&format!("  ({gender})"));
    }
    println!("{head}");
    for (index, sense) in entry.senses.iter().take(senses).enumerate() {
        let tags = if sense.tags.is_empty() {
            String::new()
        } else {
            format!("  [{}]", sense.tags.join(", "))
        };
        let translations = sense
            .translations
            .iter()
            .map(|translation| match translation.gender {
                Some(gender) => format!("{} ({gender})", translation.word),
                None => translation.word.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        if entry.lang == 0 {
            println!(
                "      {:>2}. {translations} — {}{tags}",
                index + 1,
                sense.gloss
            );
        } else {
            println!("      {:>2}. {}{tags}", index + 1, sense.gloss);
        }
        if let Some(example) = &sense.example {
            match &example.translation {
                Some(translation) => println!("          {} — {}", example.text, translation),
                None => println!("          {}", example.text),
            }
        }
    }
    if !entry.forms.is_empty() {
        let forms = entry
            .forms
            .iter()
            .map(|form| format!("{} ({})", form.text, form.tags.join(" ")))
            .collect::<Vec<_>>()
            .join(", ");
        println!("      forms: {forms}");
    }
}
