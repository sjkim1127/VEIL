# VEIL Performance Focus Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prove VEIL's speed with fair cross-parser benchmarks, speed up the parser hot path, and make repeated lookups cheap through an opt-in side index.

**Architecture:** A comparison bench generates the same logical dataset as VEIL text and JSON text and measures several parsers in one run. Parser optimizations are accepted only when the bench shows a gain. Lookup acceleration is a separate opt-in `Lookup` side table built from an existing `Document`; the 16-byte `Entry` and the on-disk/text format do not change.

**Tech Stack:** Rust 1.100.1 (pinned in `rust-toolchain.toml`), single crate `veil-format`. Dev-only: `serde_json`, `simd-json` (needs network for `cargo add`).

**Spec:** `docs/superpowers/specs/2026-12-16-performance-focus-design.md`

## Global Constraints

- No new runtime dependencies; competitors only under `[dev-dependencies]`.
- `unsafe` stays confined to `src/scanner/` SIMD backends.
- `Entry` stays exactly 16 bytes (`const _: () = assert!(size_of::<Entry>() == 16)`); text format and `SPEC.md` grammar unchanged.
- Validation strictness never weakens: `tests/conformance.rs`, `tests/malformed.rs`, `tests/invariants.rs`, `tests/roundtrip.rs` pass unchanged after every task.
- Everything in the repo is English. Gate for every task: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
- A performance claim is valid only if measured in the same bench run on the same machine.
- Default build and default API cost nothing for users who do not call the opt-in index.

## Review Focus

- Empty containers (`{}`, `[]`) in `Lookup`: count 0, `at` out of bounds, `get` key not found.
- Keys with escapes (`"a"`, `a`, `"a"` are the same key): indexed `get` must find them by decoded key like the linear `get`.
- Containers exactly at, one below and one above the lookup threshold (16).
- SIMD whitespace/digit scanning at 0..130-byte inputs, at chunk boundaries, and with non-ASCII bytes next to the boundary.
- Numbers: leading `-`, `0`, long digit runs, exponent/fraction forms must keep the same accept/reject behavior as before.

---

### Task 1: Fair comparison bench

**Files:**
- Modify: `Cargo.toml` (repository field → `https://github.com/sjkim1127/VEIL`; add `[dev-dependencies] serde_json`, `simd-json`; add `[[bench]] name = "compare" harness = false`)
- Create: `benches/datasets/mod.rs`, `benches/compare.rs`
- Keep: `benches/throughput.rs` unchanged

**Interfaces:**
- Produces (in `benches/datasets/mod.rs`): `pub struct Dataset { pub name: &'static str, pub veil: String, pub json: String }` and `pub fn all() -> Vec<Dataset>`. Datasets, deterministic and generated from one logical description so both texts mean the same value: `records` (60k objects with mixed fields), `numbers` (900k integers + floats), `strings` (1k × 10 KB), `twitter_like` (nested objects, unicode strings, escapes, nulls, bools; synthetic, deterministic, documented as such), `deep_small` (many tiny objects).
- Produces: `fn check_equivalent(d: &Dataset)` asserting `Document::parse(&d.veil)?.to_owned() == veil_format::json::from_json(&d.json)?` (`Value` implements `PartialEq`).

- [ ] **Step 1:** In `benches/compare.rs`, call `check_equivalent` for every dataset before timing; run `cargo bench --bench compare` and confirm it fails to compile/run until datasets exist (red).
- [ ] **Step 2:** Implement `datasets/mod.rs` so every dataset passes `check_equivalent`.
- [ ] **Step 3:** Measure per dataset, same iteration policy and warm-up for all contestants, reporting MiB/s of the parser's own input size and the ratio vs VEIL:
  - `veil parse` (`Document::parse`, full validation + index)
  - `serde_json` into `serde_json::Value` (from `&str`)
  - `simd-json` into `simd_json::OwnedValue`, input copied into a fresh `Vec<u8>` each iteration (copy cost included and stated in output, since it needs `&mut [u8]`)
  - `veil parse + to_owned` vs the two above (full-deserialization column)
- [ ] **Step 4:** Add lookup latency: on `records`, 10,000 `root["records"][i]["name"]` style lookups at pseudo-random `i` on a parsed document, VEIL `get/at` vs `serde_json::Value` indexing; report ns/lookup.
- [ ] **Step 5:** Add memory: a counting `#[global_allocator]` wrapper inside `compare.rs` records peak live bytes during one parse of each dataset; print peak MiB and, for VEIL, `entry_count * 16`.
- [ ] **Step 6:** Run `cargo bench --bench compare`, copy the output table into `docs/perf-log.md` under heading `## Baseline (2026-12-16)` with machine/CPU line (`sysctl -n machinedesc` or `uname -m` + chip) and commit message `bench: add cross-parser comparison`.
- [ ] **Step 7:** Gate command passes; commit `Cargo.toml`, `Cargo.lock`, `benches/`, `docs/perf-log.md`.

### Task 2: Locate the hot path

**Files:**
- Modify: `docs/perf-log.md`

**Interfaces:** Produces a ranked list of where parse time goes for `records` and `numbers`, which Tasks 3–5 use to choose what to optimize.

- [ ] **Step 1:** Profile `records` and `numbers` parse (`cargo bench` already builds with `debug = true`; use `samply`/`cargo flamegraph` or `xcrun xctrace` if available, otherwise per-phase `Instant` timing in a throwaway local patch, not committed).
- [ ] **Step 2:** Record in `docs/perf-log.md` the top 5 costs with percentages (expected candidates: `skip_ws`, `scan_number`, `push`/limit checks, `finish`, `check_duplicate_keys`, `Vec` growth).
- [ ] **Step 3:** Commit `docs/perf-log.md` only.

### Task 3: Whitespace and structural scanning

**Files:**
- Modify: `src/scanner/scalar.rs` (keep `skip_ws` as the reference), `src/scanner/dispatch.rs`, `src/scanner/neon.rs`, `src/scanner/avx2.rs`, `src/scanner/mod.rs`
- Test: `src/scanner/mod.rs` `#[cfg(test)]` module

**Interfaces:**
- Produces: `pub(crate) fn skip_ws(input: &[u8], pos: usize) -> usize` in `scanner/mod.rs` dispatching to a SIMD backend with an unchanged contract (returns first index ≥ `pos` that is not whitespace per `SPEC.md`, or `input.len()`); the scalar version stays as `scalar::skip_ws` and is the oracle. Include the whitespace set exactly as the scalar one defines it (including whatever it does with comments, if the grammar has them).

- [ ] **Step 1:** Test `skip_ws_backends_agree`: for lengths 0..130, with a run of whitespace of every length and a non-whitespace byte (ASCII, `0x80`, `0x00`) at every position, assert dispatched `skip_ws` equals `scalar::skip_ws` for every start `pos`. Run it: it must pass trivially against the scalar-only dispatch (guards the refactor).
- [ ] **Step 2:** Add NEON (`aarch64`) and AVX2 (`x86_64`, runtime-detected like `find_string_special`) implementations; only take the SIMD path when ≥ 16 bytes remain, with a short scalar fast path first for the common 0–1 whitespace bytes case (records are mostly single-space separated, so a SIMD call per token may lose).
- [ ] **Step 3:** Run tests, then `cargo bench --bench compare`; append results to `docs/perf-log.md` as `## skip_ws SIMD`.
- [ ] **Step 4:** Keep only if `records` or `numbers` parse improves ≥ 3% and no dataset regresses > 2%; otherwise `git checkout` the scanner files and log the negative result in `perf-log.md`. Gate passes; commit.

### Task 4: Number fast path

**Files:**
- Modify: `src/scanner/scalar.rs` (`scan_number`), possibly `src/scanner/{neon,avx2,dispatch,mod}.rs` for a digit-run helper
- Test: `src/scanner/mod.rs` tests plus a table test in `tests/malformed.rs` style only if existing tests do not already cover the cases below

**Interfaces:**
- Produces: `pub(crate) fn scan_number(input: &[u8], start: usize) -> Result<usize, Error>` with an identical accept/reject set and identical error kinds/offsets to the current one. If a digit-run helper is added: `pub(crate) fn digit_run_len(input: &[u8]) -> usize` (number of leading `b'0'..=b'9'`), with scalar oracle and SIMD backends agreeing as in Task 3.

- [ ] **Step 1:** Before changing anything, add `scan_number_matches_reference` that keeps a copy of the current implementation as a test-only oracle and compares result and error (kind + offset) over: `0`, `-0`, `-`, `01`, `1.`, `1.5`, `1e5`, `1E+5`, `1e`, `-1.5e-3`, 1..40-digit runs, number followed by each delimiter (` `, `]`, `}`, `\n`, EOF), and non-ASCII after the digits.
- [ ] **Step 2:** Optimize per the Task 2 profile (single-digit and short-integer fast path first; SIMD digit run only if the profile shows long runs matter).
- [ ] **Step 3:** Run tests and bench; log in `perf-log.md`; same keep/revert rule as Task 3; gate; commit.

### Task 5: Allocation and per-entry overhead

**Files:**
- Modify: `src/parser/mod.rs` (`parse`, `Parser::push`, `Parser::finish`, `check_duplicate_keys` only if Task 2 ranks it)
- Test: existing suites

**Interfaces:** `parser::parse(input: &str, limits: Limits) -> Result<Vec<Entry>, Error>` signature unchanged; all `Limits` checks still enforced with the same error kinds (`tests/malformed.rs`, `tests/invariants.rs` pin them).

- [ ] **Step 1:** Add `limit_errors_unchanged` test if `tests/malformed.rs` lacks one each for `max_entries`, `max_depth`, `max_string_bytes`, `max_document_bytes`; run to confirm green before the change.
- [ ] **Step 2:** Apply the top item(s) from Task 2 that are not covered by Tasks 3–4 (candidates: pre-size `entries` from an input-length heuristic such as `input.len() / 8` capped by `limits.max_entries`; hoist the limit check out of the per-entry path by checking once per container/batch; avoid the `Entry::new(0,0,0,..)` placeholder write where possible). One change per commit.
- [ ] **Step 3:** Bench after each change, log in `perf-log.md`, keep/revert by the Task 3 rule; gate; commit each kept change separately.

### Task 6: Opt-in `Lookup` side index

**Files:**
- Create: `src/index/lookup_table.rs` (module `index::lookup_table`)
- Modify: `src/index/mod.rs` (declare module), `src/lib.rs` (`pub use index::lookup_table::Lookup;`), `src/document.rs` (new methods)
- Test: `tests/lookup_index.rs`

**Interfaces:**
- Produces (public API, `src/document.rs`):
  - `impl<'a> Document<'a> { pub fn build_lookup(&self) -> Lookup }`
  - `impl<'d, 'a> ValueRef<'d, 'a> { pub fn get_indexed(&self, lookup: &Lookup, key: &str) -> Result<ValueRef<'d, 'a>, Error>; pub fn at_indexed(&self, lookup: &Lookup, index: usize) -> Result<ValueRef<'d, 'a>, Error>; pub fn count_indexed(&self, lookup: &Lookup) -> Result<usize, Error> }`
  - `pub struct Lookup` with `pub fn heap_bytes(&self) -> usize`.
- Semantics: results and error kinds are identical to `get`/`at`/`count`. Containers with fewer than `LOOKUP_THRESHOLD: usize = 16` direct children are not tabulated (the linear path is used); larger arrays store a child-entry-index table (O(1) `at`), larger objects store an open-addressing hash table keyed by the decoded key (O(1) average `get`), and every tabulated container stores its child count (O(1) `count`). A `Lookup` is only valid for the `Document` that built it; document this and `debug_assert` that the entry count matches.

- [ ] **Step 1:** Write `tests/lookup_index.rs` with these tests, each asserting indexed results equal the linear ones:
  - `indexed_matches_linear_on_generated_documents`: arrays/objects of sizes 0, 1, 15, 16, 17, 1000; every index and every key, plus a missing key and `at(len)`.
  - `escaped_keys_found_by_decoded_form`: object with ≥ 17 members where one key is written `"a"` and looked up as `"a"`.
  - `nested_containers_and_counts`: nested large arrays inside large objects; `count_indexed` at every container.
  - `type_mismatch_errors_match`: `get_indexed` on an array, `at_indexed` on an object, `count_indexed` on a scalar return the same `ErrorKind`s as the linear methods.
- [ ] **Step 2:** Run `cargo test --test lookup_index`; expect compile failure (types missing).
- [ ] **Step 3:** Implement `Lookup`, `build_lookup` (single pass over `entries`, using `subtree_end` to skip, cost O(entries)), and the three `*_indexed` methods; locating a container's table by entry index may use a sorted `Vec<(u32, u32)>` with binary search. Hash: any fast non-DoS-critical 64-bit hash over the decoded key bytes (unescaped keys hash their raw slice, escaped keys are decoded first); no new dependencies.
- [ ] **Step 4:** Run `cargo test` fully; expect PASS.
- [ ] **Step 5:** Extend `benches/compare.rs`: add a `veil lookup_indexed` column to the lookup-latency table and report `Lookup::heap_bytes()` and `build_lookup` time as % of parse time. Log in `perf-log.md`.
- [ ] **Step 6:** Gate; commit `feat: opt-in lookup index`.

### Task 7: Publish the numbers

**Files:**
- Modify: `README.md`, `DESIGN.md` (sections on benchmarks and roadmap), `CHANGELOG.md`
- Test: none (docs); verify numbers against `docs/perf-log.md`

**Interfaces:** Consumes the final `cargo bench --bench compare` table.

- [ ] **Step 1:** Re-run `cargo bench --bench compare` on the final tree; paste the table (MiB/s, ratio, ns/lookup, peak MiB, index bytes) into `docs/perf-log.md` as `## Final`.
- [ ] **Step 2:** Replace the performance section of `README.md` and `DESIGN.md` with that table, the machine description, the reproduction command, and one sentence per caveat: synthetic data, single thread, simd-json input-copy included, simdjson/yyjson not included. Remove or qualify any statement not backed by the table (e.g. "29 GB/s" is a long-string-only number).
- [ ] **Step 3:** Update the DESIGN.md "Deferred" list to mark the optional hash/array lookup table as implemented as the opt-in `Lookup`; add a CHANGELOG entry.
- [ ] **Step 4:** Gate; commit `docs: publish measured benchmarks`.

---

## Self-review

- Spec coverage: fair benchmarks (T1), hot-path (T2–5), O(1) count / array / object lookup opt-in (T6), repository field and README claims (T1, T7). C/C++ competitors are out of the default build by design and are only named as excluded in T7 caveats.
- O(1) count: implemented through the opt-in table instead of the entry's `reserved` field to avoid a format change (spec anti-goal: no larger default index, no format change).
- Names consistent: `Lookup`, `build_lookup`, `get_indexed`, `at_indexed`, `count_indexed`, `LOOKUP_THRESHOLD`, `Dataset`, `check_equivalent`.
