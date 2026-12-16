# VEIL performance focus (design)

Status: approved by the maintainer on 2026-12-16 (short design).

## Intent

Stop adding features. Make VEIL small, fast and provably correct, so it has a
defensible reason to exist next to JSON: parse speed comparable to simdjson,
and a clear advantage on repeated lookups through a reusable structural index.

## Goals

- Reproducible, fair benchmarks against other parsers on equivalent data and
  equivalent validation, covering parse, validate, key lookup, full
  deserialization, index size and peak memory.
- Faster parsing of structural tokens, whitespace and numbers (the current
  bottleneck: records ~945 MiB/s, numbers ~843 MiB/s; strings are already
  ~29 GiB/s).
- Cheaper repeated access: O(1) container count; optional O(1) array access and
  O(1) average object lookup.
- Correct repository metadata and README claims backed by measured numbers.

## Non-goals

Streaming parser, serde integration, persistent index, on-demand reader, any
new format feature.

## Anti-goals

- Runtime dependencies. Competitors are `[dev-dependencies]` of the bench only.
- Larger default index. Auxiliary indexes are opt-in.
- Speed gained by weaker validation, or any change that breaks conformance,
  malformed and invariant tests.
- Performance claims that were not measured on the same machine in the same run.

## Approaches considered

1. Benchmarks first, then hot-path optimization, then opt-in indexes (chosen).
   Every later change is justified by numbers.
2. Optimize first, benchmark later. Rejected: no evidence, risk of tuning the
   wrong thing.
3. Redesign the index format (compact/adaptive entries) now. Deferred: it is a
   format-level change; revisit only if measurements show memory is the
   limiting factor.

## Plan outline

1. Bench harness: pure-Rust competitors (`serde_json`, `simd-json`) as
   dev-dependencies; C/C++ competitors (simdjson, yyjson) via a separate
   optional script, not part of the default build. Datasets: synthetic plus
   realistic (twitter/canada-like). Report MiB/s, index bytes, peak memory.
2. Parser hot path: SIMD structural/whitespace scanning, number fast path,
   fewer allocations. One change per step, bench after each, results recorded.
3. Reuse path: container count in O(1); opt-in array offset table and object
   hash index.
4. Housekeeping: `repository` field set to `https://github.com/sjkim1127/VEIL`;
   README performance section replaced by the measured comparison table.

## Decisions made without the maintainer (my calls)

- C/C++ competitors stay outside the default build (recommended option in the
  conversation, accepted by "go ahead").

## Left to the builder

Dataset choice details, exact SIMD scanning technique, hash/offset table
layout and how the opt-in is exposed in the API.
