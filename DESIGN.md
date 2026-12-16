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

Planned extensions: optional hash index for object keys and an array element
offset table for constant-time access. Core `0.1` uses linear direct-child
iteration (still index-skipping, O(number of siblings)).

## 4. Zero-Copy and Allocation

- `Document<'a>` holds `&'a str` plus the index vector. It never copies the
  source document.
- Unescaped strings and keys return a borrowed slice; strings containing `\`
  are decoded into an owned `String` only when materialized.
- Numbers stay as source slices; `as_i64` / `as_f64` parse on demand.
- Parsing allocates only the index vector (plus a temporary hash set for large
  object duplicate checks and escaped-string decoding on access).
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

## 7. Measured Baseline

Environment: Apple M4 Pro (arm64), macOS 27.2.1, rustc 1.100.1, release build
with `lto = "thin"`, `codegen-units = 1`, single thread. These are development
measurements, not guarantees; datasets are synthetic and generated deterministically.

| Dataset | Size | Entries | Parse | Compact encode |
|---|---|---|---|---|
| 60k record objects with strings/arrays/numbers | 9.59 MB | 960,003 | 1,008.8 MiB/s | 2,560.3 MiB/s |
| 900k-number array | 6.19 MB | 900,001 | 890.4 MiB/s | 1,389.5 MiB/s |
| 1000 long unescaped strings (10 KB each) | 10.01 MB | 1,001 | 28,308.8 MiB/s | 47,424.4 MiB/s |

Reproduce with `cargo bench --bench throughput` (30 iterations after warm-up)
or `veil bench --iters N FILE`. The long-string result demonstrates the NEON
scanning fast path; mixed data is dominated by index construction, duplicate
checking and per-entry work, and the numeric array is entry-bound (about 7
bytes per entry).

Targets from the proposal: structural scanning > 5 GB/s, full parsing > 1 GB/s,
encoding > 1 GB/s, 16-byte entries. Core `0.1` meets the 16-byte entry size and
encoding target, and reaches approximately 1.06 GB/s decimal (1,009 MiB/s) on
the mixed dataset in this environment; the numeric-array case is below the
decimal 1 GB/s target at 0.93 GB/s (890 MiB/s). Structural scan alone is not yet
exposed as its own benchmark. No cross-format benchmark claim is made yet; that
requires running equivalent workloads against the comparison corpus.

## 8. Known Limitations and Roadmap

Implemented in Core `0.1`:

- Core grammar, UTF-8/escape/number validation, duplicate-key rejection, limits
- 16-byte structural index, borrowed `Document`/`ValueRef`, `Owned Value`
- Compact / Pretty / Canonical serialization, JSON conversion
- Scalar + NEON + AVX2 string scanner dispatch with equivalence tests
- CLI: encode, decode, validate, fmt, inspect, get, stats, bench

Deferred:

- Phase 4: On-Demand Reader, streaming/chunked validation, persistent `.veil.idx`
  index, optional hash/array lookup tables, CLI `index`, Serde integration
- Canonical number semantics decision against RFC 8785 (current exact decimal
  rules are provisional)
- Cross-format benchmark suite and fuzzing harness
- 64-bit index path for documents over 4 GiB

## 9. Non-Goals

VEIL is not a programming language, database engine, editor, web renderer,
schema language, plugin platform, compression format or distributed processing
system. Features are added only when a concrete need is demonstrated.
