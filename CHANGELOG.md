# Changelog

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
