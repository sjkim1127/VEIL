# VEIL

**Vectorized Encoding with Indexed Layout** — a high-performance, human-readable
text document format built for zero-copy access and structural indexing.

```veil
{
  project = "VEIL"
  version = "0.1.0"
  language = "Rust"
  stable = false
  features = ["simd" "zero-copy" "indexing"]
}
```

VEIL keeps a small, unambiguous grammar (JSON-compatible data model, no commas
or colons) while exposing a compact 16-byte structural index so consumers can
skip subtrees, borrow strings directly from the source buffer and convert
numbers lazily.

## Quick start

```sh
cargo build --release
cargo test
cargo bench --bench throughput
```

Library usage:

```rust
use veil_format::Document;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"
    {
        name = "VEIL"
        version = 1
        active = true
    }
    "#;

    let doc = Document::parse(source)?;
    let name = doc.root().get("name")?.as_str()?;
    println!("{name}");
    Ok(())
}
```

## Core capabilities

- **Grammar** — objects, arrays, strings, numbers, booleans, null; `=` between
  key and value; whitespace-separated members/elements; no commas/semicolons;
  layout-insensitive; comments not supported.
- **Validation** — UTF-8, JSON-compatible string escapes and surrogate pairs,
  JSON number syntax, duplicate key detection after unescaping, nesting/entry/
  string/document limits.
- **Structural index** — 16-byte entries with `offset`, `len`, `subtree_end`,
  `kind`, `flags`; pre-order entries per value and object key; O(1) subtree
  skip; key lookup and array access; `Document::validate()` checks invariants.
- **Zero-copy** — `ValueRef::as_str()` returns `Cow::Borrowed` for unescaped
  strings; numbers stay raw and convert on demand (`as_i64`, `as_f64`).
- **Serialization** — `Compact`, `Pretty`, and deterministic `Canonical`
  (sorted keys, normalized strings and exact decimal numbers).
- **Scanner** — scalar, AArch64 NEON and x86-64 AVX2 backends with runtime
  dispatch and scalar-equivalence tests.
- **JSON interchange** — `json::from_json` / `json::to_json`, preserving
  number spellings and rejecting duplicate keys.

See [SPEC.md](SPEC.md) for the normative grammar, data model, index layout,
canonical rules and extension reservations, and [DESIGN.md](DESIGN.md) for
architecture notes and measured baseline.

## CLI

```sh
veil encode input.json -o output.veil   # compact VEIL (add --pretty)
veil decode input.veil -o output.json
veil validate document.veil
veil fmt document.veil                  # pretty; --compact / --canonical, -w
veil inspect document.veil              # structural index table
veil get document.veil project.name     # path: a.b[0]["key.with.dots"]
veil stats document.veil
veil bench --iters 50 document.veil
```

File arguments default to stdin and outputs default to stdout; `-` also means
stdin.

## Status

Version `0.1.0-draft`, Core implementation. Implemented: grammar, validation,
structural index, borrowed/owned access, all three serialization modes, JSON
conversion, scalar/NEON/AVX2 scanner, CLI.

Planned extensions (not in Core `0.1`): On-Demand Reader, streaming/chunked
processing, persistent `.veil.idx` index, optional hash/array lookup tables,
Serde integration, language bindings, and final canonical-number alignment with
RFC 8785. `SPEC.md` marks canonical number rules as provisional.

Canonical key ordering uses decoded UTF-8 byte order (Unicode scalar value
order), and numbers are normalized with exact decimal arithmetic rather than
binary64 rounding; both differences from RFC 8785 are intentional and tracked
for a future decision.

## License

Apache-2.0 (see `LICENSE`). The original proposal listed MIT as proposed; the
repository contains an Apache-2.0 license file and `Cargo.toml` matches it.
