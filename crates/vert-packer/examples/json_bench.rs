//! Times the parts of reading a kaikki dump: reading lines, finding the
//! interesting ones and parsing them.
//!
//! ```text
//! cargo run --profile release-debug --example json_bench -- <dump> [megabytes]
//! ```

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::time::Instant;

use vert_packer::kaikki::SourceEntry;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: json_bench <dump> [megabytes]");
        std::process::exit(2);
    };
    let limit: u64 = args
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);
    let file = File::open(&path).expect("the dump opens");
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut line = String::new();
    let (mut bytes, mut lines, mut form_of, mut translated) = (0u64, 0u64, 0u64, 0u64);

    let started = Instant::now();
    let mut scan_time = std::time::Duration::ZERO;
    let mut parse_time = std::time::Duration::ZERO;
    let mut parses = 0u64;
    let mut entries = 0u64;
    while bytes < limit * 1_000_000 {
        line.clear();
        if reader.read_line(&mut line).expect("reading") == 0 {
            break;
        }
        bytes += line.len() as u64;
        lines += 1;
        let scan = Instant::now();
        let has_form_of = line.contains("\"form_of\"");
        let has_ru = !has_form_of && line.contains("\"code\": \"ru\"");
        scan_time += scan.elapsed();
        if has_form_of {
            form_of += 1;
            continue;
        }
        if !has_ru {
            continue;
        }
        translated += 1;
        let parse = Instant::now();
        let source: SourceEntry = serde_json::from_str(&line).expect("a kaikki line");
        let built = vert_packer::kaikki::translated(&source, "ru");
        parse_time += parse.elapsed();
        parses += 1;
        entries += u64::from(built.is_some());
    }
    let total = started.elapsed();
    println!(
        "{lines} lines, {:.0} MB: {:.2} s ({:.1} MB/s)\n  \
         scanning: {:.2} s\n  parsing and building {parses} entries: {:.2} s ({entries} kept)",
        bytes as f64 / 1e6,
        total.as_secs_f64(),
        bytes as f64 / total.as_secs_f64() / 1e6,
        scan_time.as_secs_f64(),
        parse_time.as_secs_f64(),
    );
    println!("  form_of lines {form_of}, translated lines {translated}");
}
