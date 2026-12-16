use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

use veil_format::{Document, Encoding};

fn make_records(count: usize) -> String {
    let mut out = String::from("{\nrecords = [\n");
    for i in 0..count {
        writeln!(
            out,
            "  {{ id = {i} name = \"user-{i}\" active = {} score = {:.3} \
             tags = [\"alpha\" \"beta\" \"gamma\"] \
             note = \"the quick brown fox jumps over the lazy dog {i}\" }}",
            i % 2 == 0,
            i as f64 * 1.25
        )
        .unwrap();
    }
    out.push_str("]\n}\n");
    out
}

fn make_strings(count: usize, len: usize) -> String {
    let body = "x".repeat(len);
    let mut out = String::from("[\n");
    for _ in 0..count {
        writeln!(out, "  \"{body}\"").unwrap();
    }
    out.push_str("]\n");
    out
}

fn make_numbers(count: usize) -> String {
    let mut out = String::from("[");
    for i in 0..count {
        if i > 0 {
            out.push(' ');
        }
        write!(out, "{i}").unwrap();
    }
    out.push(']');
    out
}

fn bench(name: &str, data: &str, iterations: usize) {
    let doc = Document::parse(data).expect("generated dataset must be valid");
    black_box(Document::parse(data).expect("warm-up").entry_count());
    let start = Instant::now();
    for _ in 0..iterations {
        let parsed = Document::parse(data).expect("generated dataset must be valid");
        black_box(parsed.entry_count());
    }
    let parse_secs = start.elapsed().as_secs_f64();
    let start = Instant::now();
    for _ in 0..iterations {
        black_box(doc.encode(Encoding::Compact).len());
    }
    let encode_secs = start.elapsed().as_secs_f64();
    let mib = data.len() as f64 / (1024.0 * 1024.0);
    let parse_mib_s = mib * iterations as f64 / parse_secs;
    let encode_mib_s = mib * iterations as f64 / encode_secs;
    println!(
        "{name:<16} bytes={:<9} entries={:<8} iterations={iterations:<4} \
         parse={parse_mib_s:>8.1} MiB/s encode={encode_mib_s:>8.1} MiB/s",
        data.len(),
        doc.entry_count()
    );
}

fn main() {
    let records = make_records(60_000);
    let strings = make_strings(1_000, 10_000);
    let numbers = make_numbers(900_000);
    bench("records", &records, 30);
    bench("strings", &strings, 30);
    bench("numbers", &numbers, 30);
}
