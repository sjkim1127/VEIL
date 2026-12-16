//! Deterministic datasets, each rendered as VEIL text and as JSON text from one
//! logical description so both texts denote the same value.
//!
//! `twitter_like` is synthetic: it imitates the shape of a social-media feed
//! (nesting, unicode, escapes, nulls) but is not real data.

use veil_format::{json, Document};

pub struct Dataset {
    pub name: &'static str,
    pub veil: String,
    pub json: String,
}

/// Text syntax being rendered.
#[derive(Clone, Copy, PartialEq)]
enum Syn {
    Veil,
    Json,
}

impl Syn {
    /// Separator between container members.
    fn sep(self) -> &'static str {
        match self {
            Syn::Veil => " ",
            Syn::Json => ",",
        }
    }

    /// Renders `key` (an identifier) and its already-rendered value.
    fn member(self, key: &str, value: &str) -> String {
        match self {
            Syn::Veil => format!("{key} = {value}"),
            Syn::Json => format!("\"{key}\":{value}"),
        }
    }

    fn object(self, members: &[String]) -> String {
        format!("{{ {} }}", members.join(self.sep()))
    }

    fn array(self, items: &[String]) -> String {
        format!("[{}]", items.join(self.sep()))
    }
}

fn records(s: Syn) -> String {
    let rows: Vec<String> = (0..60_000usize)
        .map(|i| {
            s.object(&[
                s.member("id", &i.to_string()),
                s.member("name", &format!("\"user-{i}\"")),
                s.member("active", if i % 2 == 0 { "true" } else { "false" }),
                s.member("score", &format!("{:.3}", i as f64 * 1.25)),
                s.member(
                    "tags",
                    &s.array(&["\"alpha\"".into(), "\"beta\"".into(), "\"gamma\"".into()]),
                ),
                s.member(
                    "note",
                    &format!("\"the quick brown fox jumps over the lazy dog {i}\""),
                ),
            ])
        })
        .collect();
    let mut out = s.object(&[s.member("records", &s.array(&rows))]);
    out.push('\n');
    out
}

fn numbers(s: Syn) -> String {
    let items: Vec<String> = (0..900_000usize)
        .map(|i| {
            if i % 10 == 0 {
                format!("{i}.25")
            } else {
                i.to_string()
            }
        })
        .collect();
    s.array(&items)
}

fn strings(s: Syn) -> String {
    let body = format!("\"{}\"", "x".repeat(10_000));
    s.array(&vec![body; 1_000])
}

fn twitter_like(s: Syn) -> String {
    let statuses: Vec<String> = (0..5_000usize)
        .map(|i| {
            let user = s.object(&[
                s.member("id", &(1_000_000 + i).to_string()),
                s.member("name", &format!("\"Jos\\u00e9 \\\"{i}\\\" 한글\"")),
                s.member("verified", if i % 7 == 0 { "true" } else { "false" }),
                s.member("followers", &(i * 37 % 100_000).to_string()),
                s.member("location", if i % 3 == 0 { "null" } else { "\"Seoul\"" }),
            ]);
            let tags: Vec<String> = (0..i % 4).map(|t| format!("\"tag{t}\"")).collect();
            s.object(&[
                s.member("id", &(900_000_000_000u64 + i as u64).to_string()),
                s.member(
                    "text",
                    &format!("\"line one\\nline two with a tab\\t and a quote \\\" and caf\\u00e9 {i} ☕\""),
                ),
                s.member("user", &user),
                s.member("hashtags", &s.array(&tags)),
                s.member("retweets", &(i % 500).to_string()),
                s.member("lat", &format!("{:.6}", 37.0 + i as f64 * 1e-4)),
                s.member("reply_to", if i % 5 == 0 { "12345" } else { "null" }),
            ])
        })
        .collect();
    s.object(&[s.member("statuses", &s.array(&statuses))])
}

fn deep_small(s: Syn) -> String {
    let items: Vec<String> = (0..200_000usize)
        .map(|i| s.object(&[s.member("a", &i.to_string())]))
        .collect();
    s.array(&items)
}

type Generator = fn(Syn) -> String;

pub fn all() -> Vec<Dataset> {
    let gens: [(&'static str, Generator); 5] = [
        ("records", records),
        ("numbers", numbers),
        ("strings", strings),
        ("twitter_like", twitter_like),
        ("deep_small", deep_small),
    ];
    gens.iter()
        .map(|&(name, f)| Dataset {
            name,
            veil: f(Syn::Veil),
            json: f(Syn::Json),
        })
        .collect()
}

pub fn check_equivalent(d: &Dataset) {
    let veil = Document::parse(&d.veil)
        .unwrap_or_else(|e| panic!("{}: veil text invalid: {e}", d.name))
        .to_owned();
    let json =
        json::from_json(&d.json).unwrap_or_else(|e| panic!("{}: json text invalid: {e}", d.name));
    assert!(
        veil == json,
        "{}: VEIL and JSON texts differ in value",
        d.name
    );
}
