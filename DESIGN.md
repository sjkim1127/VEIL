# VEIL Design Notes

Version: `0.1.0-draft`

## 1. Positioning

VEIL aims to keep text readability while approaching binary-format access
efficiency. The Core implementation deliberately stays small:

- no external runtime dependencies;
- single crate and single binary;
- strict grammar without backtracking;
- one-pass validation and index construction;
- a 16-byte structural entry per value/key;
- borrowed string access via `Cow<'a, str>`;
- isolated `unsafe` only in SIMD string scanning.

Core `0.1` is the Phase 1 + Phase 2 subset of the roadmap, with the NEON/AVX2
structural string scanner from Phase 3 included.

## 2. Parser Pipeline

```
Input bytes
  │  UTF-8 validation once (from_bytes) or &str input
  ▼
Structural scanner (scalar / NEON / AVX2)
  │  string quote/escape/control scanning, number and identifier lexing
  ▼
Grammar validator + structural index builder (recursive descent, depth-limited)
  │  one pre-order pass, index entries pushed as tokens are accepted
  ▼
Duplicate-key validation (decoded key equality; HashSet only above 16 members)
  ▼
Document { source: &str, entries: Vec<Entry> }
  ├── Borrowed access: ValueRef
  ├── Owned materialization on demand: Value
  └── Serialization: Compact / Pretty / Canonical
```

Design details:

- **Single pass.** The recursive-descent parser validates grammar while
  building entries. Containers reserve their entry first and fill `offset`,
  `len` and `subtree_end` on completion, so nested subtrees are contiguous.
- **No backtracking.** Every production decides from the current byte
  (`{`, `[`, `"`, digit/minus, `t/f/n`).
- **Depth bounded.** Container nesting is checked against
  `Limits::max_depth` before descending, so malformed deeply nested input
  returns `LimitExceeded` rather than overflowing the stack.
- **Duplicate keys.** Checked after parse completion by walking direct members
  through `subtree_end`. Objects with at most 16 members compare keys pairwise
  without allocation; larger objects use a `HashSet` of decoded keys. Keys are
  compared after unescaping, so `a`, `"a"` and `"\u0061"` collide correctly.
- **Limits.** Entry count, string/key token bytes and document length are
  checked during parsing. Offsets are 32-bit; documents over `u32::MAX` bytes
  are rejected.

## 3. Structural Index Layout

`Entry` is `#[repr(C)]` and compile-time asserted to be 16 bytes:

```
offset: u32 | len: u32 | subtree_end: u32 | kind: u8 | flags: u8 | reserved: u16
```

Key layout choices:

- `subtree_end` makes skipping an arbitrary value O(1) in index space without
  touching source bytes.
- Object keys are stored as first-class `Key` entries immediately before their
  value. This costs extra entries but keeps key ranges and escape flags
  available for lookup and canonical sorting without a separate side table.
- Flags pack escape presence (string/key) and boolean value, keeping the entry
  16 bytes without an enum padding penalty.
- `Document::validate()` checks kind validity, source UTF-8 boundaries,
  offset/length overflow, subtree bounds, and object key/value pairing.

Direct-child access (`get`, `at`, `count`) is linear in the number of siblings
(still index-skipping). For repeated access, `Document::build_lookup()` builds
the opt-in `Lookup` side table (section 3.1) without changing the index.

### 3.1 Opt-in `Lookup`

`Document::build_lookup()` returns a `Lookup` holding tables only for containers
with at least 16 direct children (`LOOKUP_THRESHOLD`): an element-offset table
for arrays (O(1) `at_indexed`), an open-addressing hash table for objects
(O(1) average `get_indexed`, keys hashed after unescaping) and the child count
(O(1) `count_indexed`). Keys are hashed with a per-`Lookup` random seed
(SipHash), so adversarial key sets cannot force quadratic build time. Smaller
containers use the linear path. Results and error kinds match
`get`/`at`/`count` exactly. A `Lookup` belongs to the document that built it
(identified by source address, length and entry count); with any other document
the indexed methods fall back to the linear path. The default path pays nothing.

## 4. Zero-Copy and Allocation

- `Document<'a>` holds `&'a str` plus the index vector. It never copies the
  source document.
- Unescaped strings and keys return a borrowed slice; strings containing `\`
  are decoded into an owned `String` only when materialized.
- Numbers stay as source slices; `as_i64` / `as_f64` parse on demand.
- Parsing allocates only the index vector (plus a temporary hash set for large
  object duplicate checks and escaped-string decoding on access). The vector
  is pre-sized from the input length.
- `Value` is the owned tree for mutation/serialization; `Document::to_owned()`
  materializes it recursively.

## 5. Scanner Backends and `unsafe`

The scanner contract is `find_string_special(&[u8]) -> usize`: return the first
`"`, `\` or byte `< 0x20`, else the slice length. `scan_string` then handles the
special byte (close, escape, or control-character error).

- `scalar`: portable byte loop, always available.
- `neon`: AArch64 baseline NEON, processes 16 bytes per iteration with
  `vceqq_u8` / `vcltq_u8` and `vmaxvq_u8`.
- `avx2`: x86-64 32 bytes per iteration with `_mm256_cmpeq_epi8` /
  `_mm256_subs_epu8` saturation test; selected with
  `is_x86_feature_detected!("avx2")`.
- `dispatch`: compile-time NEON on AArch64; runtime AVX2 check on x86-64;
  scalar fallback elsewhere.

Safety contract for `unsafe`:

- All vector loads are unaligned reads strictly within the provided slice;
  loop bounds guarantee `i + vector_len <= input.len()`.
- The AVX2 function requires AVX2 availability, checked in `dispatch` before
  the call.
- NEON is part of the AArch64 architecture baseline; no runtime check is
  needed.
- Backend equivalence is tested against scalar for every length and special
  byte position (unit tests in `src/scanner/mod.rs`).

## 6. Serialization

- `Compact` and `Pretty` preserve source scalar/key spellings for Document
  encoding; Pretty uses two-space indentation and one member per line.
- `Canonical` decodes keys/strings and normalizes numbers exactly (see SPEC
  section 6.3). Sorting is by decoded UTF-8 bytes, which is scalar-value order.
- Owned `Value` encoding always emits canonical string escaping and unquoted
  simple keys.
- Number canonicalization uses exact decimal arithmetic over digit strings and
  arbitrary-size exponent strings, so it never rounds through `f64` and never
  overflows on large exponents.

## 7. Measurements

All numbers are single-threaded, synthetic and deterministic. They are
development measurements, not guarantees. Reproduce with
`cargo bench --bench compare` (local) or `cargo xtask remote --base <rev>`
(GitHub Actions, interleaved A/B, best of N; see `docs/perf-log.md` for every
experiment including the rejected ones).

### 7.1 Cross-parser comparison

Equivalent data: each dataset is generated as VEIL text and JSON text from one
description and verified to decode to the same value before timing. All
contestants validate their full input. MiB/s of each parser's own input;
GitHub Actions shared runners, best of 5, revision `a10e109` (same parser code
as `adfd040`; run 49776376904). All columns of one table were measured on the
same machine in the same job (`cargo xtask cpp`). simdjson v5.4.1 (DOM API with
a reused parser) and yyjson 0.13.0 (default read, DOM freed per iteration) are
built from pinned, checksum-verified sources by `bench-cpp/run.sh`.

x86_64 (Intel Xeon 6975P-C, linux):

| Dataset | veil parse+index | veil parse+`to_owned` | serde_json `Value` | simd-json owned (+input copy) | simdjson dom | yyjson |
|---|---|---|---|---|---|---|
| records (9 MiB) | 885 | 196 | 245 | 182 | 2,341 | 2,026 |
| twitter_like (1.4 MiB) | 724 | 185 | 260 | 229 | 1,886 | 1,580 |
| numbers (6 MiB) | 750 | 148 | 327 | 250 | 912 | 972 |
| deep_small (2.8 MiB) | 607 | 106 | 66 | 103 | 1,240 | 1,264 |
| strings (9.5 MiB) | 26,349 | 7,130 | 5,622 | 2,204 | 7,926 | 2,873 |

aarch64 (Apple M1 virtual, macOS; this runner is noisier, up to +/-30% between
identical runs):

| Dataset | veil parse+index | veil parse+`to_owned` | serde_json `Value` | simd-json owned (+input copy) | simdjson dom | yyjson |
|---|---|---|---|---|---|---|
| records | 751 | 185 | 217 | 221 | 1,588 | 1,605 |
| twitter_like | 693 | 190 | 255 | 275 | 1,384 | 1,660 |
| numbers | 416 | 103 | 346 | 352 | 693 | 1,214 |
| deep_small | 373 | 93 | 80 | 135 | 833 | 960 |
| strings | 19,153 | 5,963 | 6,065 | 2,718 | 5,057 | 3,612 |

How to read this:

- `veil parse+index` validates and builds a structural index; it does not
  materialize values. serde_json and simd-json build a full owned tree. The
  like-for-like comparison with their output is the `to_owned` column, where
  VEIL is about 10-30% slower on records and twitter_like, clearly faster on
  many-small-objects, about even on long strings on arm (+3%, inside the
  noise) and about 25% faster on x86, and 2.2x (x86) to 3x (arm) slower on large
  number arrays (numbers are kept as text and parsed lazily, so `to_owned` pays for
  materializing 900k numbers).
- VEIL's advantage is that the index is built once, borrowed zero-copy, and
  reused (7.2), not that materialization is faster.
- simdjson's DOM parse (validate + build a tape) is the closest counterpart of
  `veil parse+index`: neither materializes values. Against it VEIL is
  currently **slower** on structure-heavy data: about 2.6x on records and
  twitter_like, 2.0x on many small objects, 1.2x on number arrays (x86_64;
  about 2.1x on records/twitter_like on arm). yyjson is in the same range as
  simdjson. VEIL is ahead only on long unescaped strings (3.3x on x86_64,
  where the NEON/AVX2 string scan skips straight to the closing quote). So the
  parse speed is not yet "comparable to simdjson"; the remaining gap is
  structural scanning (per-token work in the parser, 16-byte entry writes),
  not string handling.
- simd-json here is the owned-value API and includes the mandatory input copy;
  its tape API is not compared. Runners differ between runs (CPU models vary),
  so absolute numbers are comparable only within one table.
- Shared-runner noise is roughly +/-5% on the Linux runner and up to +/-30% on
  the macOS runner; changes below that are not decidable.

Performance work since the first comparison bench (A/B in one run, `19a2fb5`
vs `205a105`, "veil parse+index", x86 / arm): records +26% (x86) /
+110% (arm), twitter_like +30% / +38%, numbers +7% / +14%, deep_small +9% /
~0%, strings +2% / +5%. Changes kept: one byte-class table for whitespace and
identifier scanning, byte-wise duplicate-key comparison, index capacity
estimated from input length (and released again when far above the entry
count). Rejected after measurement: SIMD whitespace scan (whitespace is 4-7% of
parse time), integer fast path in `scan_number` (no gain).

### 7.2 Repeated access

`records[i].name` for 2000 pseudo-random `i` on a parsed 9 MiB document
(960k entries); local Apple M4 Pro, ns per lookup:

| Path | ns/lookup |
|---|---|
| veil linear `get`/`at` | 72,180 |
| veil `*_indexed` (opt-in `Lookup`) | 14 |
| serde_json `Value` indexing | 16 |

The `Lookup` for that document is 0.23 MiB and takes about 16% of one parse
(1.2 ms vs 7.4 ms) to build.

### 7.3 Memory

Heap MiB, `peak / retained after parse`, counting allocator, local run
(`records`, `numbers`, `deep_small`, `twitter_like` datasets; `strings` last):

| Dataset | veil | serde_json | simd-json (incl. input copy) |
|---|---|---|---|
| records | 24.1 / 24.1 | 51.1 / 51.1 | 124.0 / 30.8 |
| numbers | 16.4 / 16.4 | 32.0 / 32.0 | 113.2 / 20.6 |
| deep_small | 14.7 / 14.7 | 128.7 / 128.7 | 68.7 / 20.0 |
| twitter_like | 3.6 / 3.6 | 7.5 / 7.5 | 17.6 / 4.2 |
| strings | 25.4 / 0.02 | 9.6 / 9.6 | 35.2 / 9.6 |

The index is 16 bytes per entry (14.7 MiB for the 960k-entry `records`
document, 9.2 MiB for `deep_small`'s 600k entries); on short-token data it is
larger than the source text (6 MiB source, 13.7 MiB index for `numbers`). The
index `Vec` is reserved up front at one entry per 6 input bytes (at most 4M
entries = 64 MiB; it grows beyond that if needed); untouched
reserved pages are not resident, and the reservation is released after parsing
when it exceeds twice the entry count, but between 1x and 2x of the needed
capacity can stay reserved (`records`: 24.1 MiB reserved for 14.7 MiB used).
The `strings` peak is that transient reservation (virtual, untouched).

## 8. Known Limitations and Roadmap

Implemented in Core `0.1`:

- Core grammar, UTF-8/escape/number validation, duplicate-key rejection, limits
- 16-byte structural index, borrowed `Document`/`ValueRef`, `Owned Value`
- Compact / Pretty / Canonical serialization, JSON conversion
- Scalar + NEON + AVX2 string scanner dispatch with equivalence tests
- CLI: encode, decode, validate, fmt, inspect, get, stats, bench

Deferred:

- Phase 4: On-Demand Reader, streaming/chunked validation, persistent `.veil.idx`
  index, CLI `index`, Serde integration (the optional hash/array lookup tables
  exist as the opt-in `Lookup`, section 3.1)
- Canonical number semantics decision against RFC 8785 (current exact decimal
  rules are provisional)
- A fuzzing harness (the cross-parser comparison suite, including C++ simdjson
  and yyjson, exists, see section 7)
- 64-bit index path for documents over 4 GiB

## 9. Non-Goals

VEIL is not a programming language, database engine, editor, web renderer,
schema language, plugin platform, compression format or distributed processing
system. Features are added only when a concrete need is demonstrated.
