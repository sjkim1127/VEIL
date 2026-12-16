//! Cross-parser comparison: VEIL vs serde_json vs simd-json on equivalent data.
//!
//! Every dataset is generated once as VEIL text and once as JSON text from the
//! same logical description, and verified to decode to the same value before
//! any timing happens. All contestants validate their full input.

mod datasets;

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use datasets::Dataset;
use veil_format::Document;

struct Counting;
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            let now = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            if new_size >= layout.size() {
                let now = CURRENT.fetch_add(new_size - layout.size(), Ordering::Relaxed)
                    + (new_size - layout.size());
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// (peak, retained) live heap bytes above the starting level while running
/// `f` once: peak during the call, retained while its result is still alive.
fn peak_bytes<R>(f: impl FnOnce() -> R) -> (usize, usize) {
    let base = CURRENT.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    let peak = PEAK.load(Ordering::Relaxed);
    let retained = CURRENT.load(Ordering::Relaxed);
    drop(black_box(r));
    (peak.saturating_sub(base), retained.saturating_sub(base))
}

fn mib_per_s(bytes: usize, iters: usize, mut f: impl FnMut()) -> f64 {
    f(); // warm-up
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    let secs = start.elapsed().as_secs_f64();
    bytes as f64 / (1024.0 * 1024.0) * iters as f64 / secs
}

fn mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn iterations(bytes: usize) -> usize {
    (400 * 1024 * 1024 / bytes.max(1)).clamp(5, 200)
}

fn bench_parse(d: &Dataset) {
    let iters = iterations(d.json.len());
    println!(
        "\n== {} (veil {:.2} MiB, json {:.2} MiB, {} iterations) ==",
        d.name,
        mib(d.veil.len()),
        mib(d.json.len()),
        iters
    );

    let veil = mib_per_s(d.veil.len(), iters, || {
        black_box(Document::parse(black_box(&d.veil)).unwrap().entry_count());
    });
    let veil_owned = mib_per_s(d.veil.len(), iters, || {
        black_box(Document::parse(black_box(&d.veil)).unwrap().to_owned());
    });
    let serde = mib_per_s(d.json.len(), iters, || {
        black_box(serde_json::from_str::<serde_json::Value>(black_box(&d.json)).unwrap());
    });
    // simd-json mutates its input, so a fresh copy is part of every iteration.
    let simd = mib_per_s(d.json.len(), iters, || {
        let mut buf = black_box(&d.json).as_bytes().to_vec();
        black_box(simd_json::to_owned_value(&mut buf).unwrap());
    });

    println!(
        "{:<30}{:>12}{:>14}",
        "parse (MiB/s of own input)", "MiB/s", "vs serde_json"
    );
    for (name, v) in [
        ("veil parse+index", veil),
        ("veil parse+to_owned", veil_owned),
        ("serde_json::Value", serde),
        ("simd-json owned (+input copy)", simd),
    ] {
        println!("{name:<30}{v:>12.1}{:>13.2}x", v / serde);
    }

    let doc = Document::parse(&d.veil).unwrap();
    let veil_peak = peak_bytes(|| Document::parse(&d.veil).unwrap());
    let serde_peak = peak_bytes(|| serde_json::from_str::<serde_json::Value>(&d.json).unwrap());
    let simd_peak = peak_bytes(|| {
        let mut buf = d.json.as_bytes().to_vec();
        simd_json::to_owned_value(&mut buf).unwrap()
    });
    println!(
        "heap MiB peak/retained: veil {:.2}/{:.2} (index {:.2} = {} entries x 16)  serde_json {:.2}/{:.2}  simd-json {:.2}/{:.2} (incl. input copy)",
        mib(veil_peak.0),
        mib(veil_peak.1),
        mib(doc.entry_count() * 16),
        doc.entry_count(),
        mib(serde_peak.0),
        mib(serde_peak.1),
        mib(simd_peak.0),
        mib(simd_peak.1)
    );
}

/// Pseudo-random record indexes, deterministic.
fn indexes(n: usize, bound: usize) -> Vec<usize> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % bound as u64) as usize
        })
        .collect()
}

fn bench_lookup(d: &Dataset) {
    let count = 2_000;
    let doc = Document::parse(&d.veil).unwrap();
    let n = doc.root().get("records").unwrap().count().unwrap();
    let idx = indexes(count, n);
    let json: serde_json::Value = serde_json::from_str(&d.json).unwrap();

    let time = |f: &mut dyn FnMut() -> usize| {
        black_box(f());
        let start = Instant::now();
        let mut total = 0;
        for _ in 0..5 {
            total += f();
        }
        black_box(total);
        start.elapsed().as_secs_f64() * 1e9 / (5 * count) as f64
    };

    let mut veil = || {
        let records = doc.root().get("records").unwrap();
        idx.iter()
            .map(|&i| records.at(i).unwrap().get("name").unwrap().raw().len())
            .sum()
    };
    let lookup = doc.build_lookup();
    let mut veil_indexed = || {
        let records = doc.root().get_indexed(&lookup, "records").unwrap();
        idx.iter()
            .map(|&i| {
                records
                    .at_indexed(&lookup, i)
                    .unwrap()
                    .get_indexed(&lookup, "name")
                    .unwrap()
                    .raw()
                    .len()
            })
            .sum()
    };
    let mut serde = || {
        let records = &json["records"];
        idx.iter()
            .map(|&i| records[i]["name"].as_str().unwrap().len())
            .sum()
    };
    println!(
        "\nlookup records[i].name on '{}' ({} random i, ns/lookup, parsed doc already in memory)",
        d.name, count
    );
    println!("  veil linear get/at   {:>10.0}", time(&mut veil));
    println!("  veil indexed         {:>10.0}", time(&mut veil_indexed));
    println!("  serde_json index     {:>10.0}", time(&mut serde));

    let parse_start = Instant::now();
    for _ in 0..5 {
        black_box(Document::parse(&d.veil).unwrap().entry_count());
    }
    let parse_ms = parse_start.elapsed().as_secs_f64() * 1e3 / 5.0;
    let build_start = Instant::now();
    for _ in 0..5 {
        black_box(doc.build_lookup().heap_bytes());
    }
    let build_ms = build_start.elapsed().as_secs_f64() * 1e3 / 5.0;
    println!(
        "  lookup tables: {:.2} MiB, build {:.1} ms = {:.0}% of parse ({:.1} ms)",
        mib(lookup.heap_bytes()),
        build_ms,
        build_ms / parse_ms * 100.0,
        parse_ms
    );
}

/// `VEIL_DUMP_DATASETS=<dir>` writes the JSON texts (and `index.txt`) for the
/// C++ contestants in `bench-cpp/` and exits without benchmarking.
fn dump_datasets(dir: &str, all: &[Dataset]) {
    std::fs::create_dir_all(dir).unwrap();
    let mut index = String::new();
    for d in all {
        std::fs::write(format!("{dir}/{}.json", d.name), &d.json).unwrap();
        index.push_str(d.name);
        index.push('\n');
    }
    std::fs::write(format!("{dir}/index.txt"), index).unwrap();
}

fn main() {
    let all = datasets::all();
    if let Ok(dir) = std::env::var("VEIL_DUMP_DATASETS") {
        for d in &all {
            datasets::check_equivalent(d);
        }
        dump_datasets(&dir, &all);
        return;
    }
    for d in &all {
        datasets::check_equivalent(d);
    }
    println!("all datasets verified equivalent (VEIL value == JSON value)");
    for d in &all {
        bench_parse(d);
    }
    if let Some(d) = all.iter().find(|d| d.name == "records") {
        bench_lookup(d);
    }
}
