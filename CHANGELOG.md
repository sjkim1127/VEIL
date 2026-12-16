# Changelog

## Unreleased

- Parser: byte-class table for whitespace/identifier scanning, byte-wise
  duplicate-key comparison, index capacity estimated from input length.
- Added opt-in `Lookup` (`Document::build_lookup`, `ValueRef::{get,at,count}_indexed`)
  for O(1) array access, O(1) average object lookup and O(1) counts on
  containers with at least 16 children.
- Added `cargo bench --bench compare` (serde_json, simd-json), `cargo xtask`
  and a GitHub Actions A/B benchmark workflow; `docs/perf-log.md` records all
  experiments, including rejected ones.
- Fixed the `repository` URL in `Cargo.toml`.
- Benchmarks: `cargo xtask cpp` compares against C++ simdjson and yyjson
  (`bench-cpp/`, pinned and checksum-verified sources); `xtask` and the bench
  workflow hardened (pipefail, restricted permissions and validated inputs,
  cleanup of temporary worktrees/branches, unique run branches, `xtask clean`).

## 0.1.0-draft

Initial Core implementation.

- Core grammar parser and validator (UTF-8, strings/escapes/surrogates, JSON
  numbers, duplicate decoded keys, limits).
- 16-byte structural index and `Document` / `ValueRef` borrowed access.
- Owned `Value` model, `Compact` / `Pretty` / `Canonical` encoders.
- JSON conversion preserving number spellings and rejecting duplicate keys.
- Scalar, AArch64 NEON and x86-64 AVX2 string scanner backends with dispatch.
- CLI: `encode`, `decode`, `validate`, `fmt`, `inspect`, `get`, `stats`, `bench`.
- Specification (`SPEC.md`), design notes (`DESIGN.md`), conformance and
  round-trip tests, reproducible throughput bench.
