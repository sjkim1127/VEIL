# VEIL performance log

Reproduce: `cargo bench --bench compare`. Machine: Apple M4 Pro, single thread, rustc 1.100.1.
Caveats: synthetic data (twitter_like is a synthetic imitation); "veil parse+index" builds a structural index while serde_json/simd-json build a full DOM, so compare against the "veil parse+to_owned" row for equal output; simd-json row includes the mandatory input copy.

## Baseline (2026-12-16)

```
all datasets verified equivalent (VEIL value == JSON value)

== records (veil 9.03 MiB, json 9.03 MiB, 44 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                     931.3         2.53x
veil parse+to_owned                  292.8         0.79x
serde_json::Value                    368.4         1.00x
simd-json owned (+input copy)        419.9         1.14x
peak heap MiB: veil 16.00 (index 14.65 = 960003 entries x 16)  serde_json 51.07  simd-json 124.01 (incl. input copy)

== numbers (veil 6.16 MiB, json 6.16 MiB, 64 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                     777.4         1.62x
veil parse+to_owned                  219.9         0.46x
serde_json::Value                    481.0         1.00x
simd-json owned (+input copy)        611.8         1.27x
peak heap MiB: veil 16.00 (index 13.73 = 900001 entries x 16)  serde_json 32.00  simd-json 113.20 (incl. input copy)

== strings (veil 9.54 MiB, json 9.54 MiB, 41 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                   27238.6         2.34x
veil parse+to_owned                10538.5         0.91x
serde_json::Value                  11636.2         1.00x
simd-json owned (+input copy)       4678.3         0.40x
peak heap MiB: veil 0.02 (index 0.02 = 1001 entries x 16)  serde_json 9.57  simd-json 35.22 (incl. input copy)

== twitter_like (veil 1.35 MiB, json 1.35 MiB, 200 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                     905.9         2.33x
veil parse+to_owned                  292.1         0.75x
serde_json::Value                    388.9         1.00x
simd-json owned (+input copy)        436.9         1.12x
peak heap MiB: veil 4.00 (index 2.02 = 132503 entries x 16)  serde_json 7.49  simd-json 17.59 (incl. input copy)

== deep_small (veil 2.76 MiB, json 2.76 MiB, 145 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                     690.8         4.39x
veil parse+to_owned                  178.6         1.13x
serde_json::Value                    157.5         1.00x
simd-json owned (+input copy)        236.2         1.50x
peak heap MiB: veil 16.00 (index 9.16 = 600001 entries x 16)  serde_json 128.74  simd-json 68.71 (incl. input copy)

lookup records[i].name on 'records' (2000 random i, ns/lookup, parsed doc already in memory)
  veil linear get/at       105056
  serde_json index             36
```

## Profile (Task 2)

Method: `xctrace` Time Profiler on a release+debuginfo build parsing the `records` and `numbers` datasets 60 times each; leaf-frame share of samples whose stack contains `veil_format` (619 and 449 samples; inlining blurs attribution, so treat as ranking, not exact cost).

`records` (9 MB mixed):

| Share | Leaf |
|---|---|
| 13.2% | `Parser::parse_value` |
| 9.7% | `is_ascii_alphanumeric` (bare-identifier key scan) |
| 9.5% | `find_string_special_impl` (NEON string scan) |
| 6.9% | `ptr::write::<Entry>` (index push) |
| 6.8% | `str::check_range` (char-boundary checks, key decode in duplicate check) |
| 5.2% + 4.7% | `Entry::subtree_end` + `check_duplicate_keys` |
| 3.7% | `skip_ws` |
| 2.6% | `scan_number` |

`numbers` (900k integers):

| Share | Leaf |
|---|---|
| 24.5% | `Parser::parse_value` |
| 19.8% | `scan_number` |
| 10.2% | `ptr::write::<Entry>` |
| 9.4% | slice `get` (bounds checks) |
| 6.9% | `skip_ws` |
| 5.6% + 4.2% + 2.4% + 2.4% | `Entry::raw_kind`, `Vec::len`, `Try::branch` (error plumbing), `push` |

Conclusions used for Tasks 3-5: whitespace is only 4-7%, so SIMD `skip_ws` is unlikely to clear the 3% gate; identifier scanning (~10% on records) and `scan_number` (~20% on numbers) are the larger targets; duplicate-key checking costs ~10% on records.

## Byte-class table for whitespace and identifiers (Task 3)

Measurement method from here on: best of N full runs of `cargo bench --bench compare` per variant, "veil parse+index" MiB/s (single runs vary by 10-30% on this machine, even for untouched datasets, so single runs are not used for decisions).

Change: one 256-entry static class table drives `skip_ws`, `is_ident_start`, `is_ident_continue` (replacing `is_ascii_alphanumeric` chains). A SIMD `skip_ws` was not attempted: the profile shows whitespace is 4-7% of parse time and typical runs are 0-1 bytes, below the 3% gate.

| dataset | before (best of 4) | after (best of 3) |
|---|---|---|
| records | 896 | 1008 |
| numbers | 766 | 783 |
| twitter_like | 893 | 1012 |
| deep_small | 671 | 750 |
| strings | 27299 | 28740 |

Kept. (An earlier best-of-4 "after" run was disturbed by background load and is discarded.)

## Number fast path: rejected (Task 4)

Remote A/B (`cargo xtask remote --base cfa138c --runs 5`, GitHub Actions, interleaved best of 5) for an integer fast path plus `digit_run` helper in `scan_number`:

| runner | numbers (veil index) | records (veil index) |
|---|---|---|
| macos-latest (Apple M1, aarch64) | 444.0 → 430.7 (-3.0%) | 559.9 → 523.0 (-6.6%) |
| ubuntu-latest (Xeon Platinum 8573C, x86_64) | 525.0 → 517.2 (-1.5%) | 634.3 → 636.6 (+0.4%) |

No gain on either runner, so the change was reverted (the 3% gate is not met). Runner noise is about ±5-10%: `deep_small`, which `scan_number` does not touch, read +13.9% on macOS and -5.3% on x86 in the same run. Differences under ~5% on shared runners are not decidable; only changes that move a dataset by clearly more than that are kept.

## Index pre-sizing and byte-wise key comparison (Task 5)

Changes (separate commits):
1. Unescaped duplicate-key candidates are compared as byte slices (no char-boundary checks) in `check_duplicate_keys`.
2. `parse` allocates the structural index with `capacity = min(input.len() / 6, limits.max_entries)` entries up front, avoiding repeated `Vec` growth and copies.

Remote A/B, GitHub Actions, interleaved best of 7, base `cff29dd` vs head `123ee46`, "veil parse+index":

| dataset | macos-latest (Apple M1, aarch64) | ubuntu-latest (Xeon Platinum 8573C, x86_64) |
|---|---|---|
| records | 528.8 → 804.2 (+52.1%) | 592.0 → 685.0 (+15.7%) |
| twitter_like | 654.3 → 744.7 (+13.8%) | 487.3 → 598.1 (+22.7%) |
| numbers | 450.1 → 548.8 (+21.9%) | 477.6 → 544.7 (+14.0%) |
| deep_small | 417.4 → 412.3 (-1.2%) | 427.7 → 474.9 (+11.0%) |
| strings | 20578 → 19500 (-5.2%, within noise; path untouched) | 21877 → 22155 (+1.3%) |

History: an intermediate `input.len() / 12` estimate gave records +10..44% but `numbers` -15.6% / -16.9% on macOS in two separate runs (900k entries exceed 540k pre-sized, forcing one large reallocation). Raising the estimate to `/ 6` removed that regression. Kept.

Trade-off: the index `Vec` now reserves up to ~2.7x the input size in capacity (16 bytes per 6 input bytes) even when fewer entries are used; untouched pages are not resident, but heap-capacity measurements (the counting allocator in `benches/compare.rs`) report the reserved size, so the "peak heap" numbers for large-string documents overstate real use.

## Opt-in `Lookup` (Task 6)

`Document::build_lookup()` builds per-container tables only for containers with at least 16 direct children (array element offsets, open-addressing key hash, child count). `ValueRef::{get,at,count}_indexed` use it; results and error kinds are identical to the linear methods (`tests/lookup_index.rs`). The structural index and text format are unchanged.

`records[i].name`, 2000 pseudo-random `i`, parsed document already in memory (local Apple M4 Pro run, single machine, ns per lookup):

| path | ns/lookup |
|---|---|
| veil linear `get`/`at` | 76,682 |
| veil `*_indexed` | 14 |
| serde_json `Value` indexing | 17 |

Cost: tables 0.23 MiB for the 9 MiB `records` document (960k entries); build 1.1 ms = 14% of one parse (7.6 ms). The linear path remains the default and costs nothing.

## Release of oversized index capacity (Task 7)

After the `len / 6` pre-size, `parse` calls `shrink_to_fit` when capacity exceeds twice the entry count (a 10 KB string document reserved ~25 MiB of address space for 2 entries). Remote A/B (base `205a105`, head `adfd040`, best of 7): every dataset within +/-3% on both runners (no regression; strings +0.7%/+2.7%). Kept.

## Final (Task 7)

Remote run, best of 7 interleaved, revision `adfd040`, GitHub Actions. The full contestant tables (veil index / to_owned / serde_json / simd-json, x86_64 Intel Xeon 6975P-C and aarch64 Apple M1 virtual) and the memory and lookup tables are published in `DESIGN.md` section 7 and summarized in `README.md`. Overall change since the first comparison bench (`19a2fb5` vs `205a105`, "veil parse+index"):

| dataset | x86_64 | aarch64 |
|---|---|---|
| records | +26.3% | +110.2% |
| twitter_like | +29.5% | +38.0% |
| numbers | +7.0% | +13.6% |
| deep_small | +8.8% | -0.3% |
| strings | +1.9% | +5.0% |

## Evidence for the published tables (review follow-up)

Raw output of the remote runs the DESIGN.md/README.md numbers come from. Run IDs can be re-fetched with `gh run view <id>` / `gh run download <id>` while GitHub retains artifacts.

### Final contestant tables: run 49762396253, `cargo xtask remote --base 205a105 --runs 7`, head adfd040

```
[ab-macos-latest] machine: Apple M1 (Virtual) / macos / aarch64
[ab-macos-latest] base 205a105 vs head adfd040, best of 7 interleaved runs, MiB/s
[ab-macos-latest] | dataset | row | base | head | change |
[ab-macos-latest] |---|---|---|---|---|
[ab-macos-latest] | deep_small | veil index | 434.4 | 458.1 | +5.5% |
[ab-macos-latest] | deep_small | veil to_owned | 111.9 | 115.2 | +2.9% |
[ab-macos-latest] | numbers | veil index | 561.2 | 571.1 | +1.8% |
[ab-macos-latest] | numbers | veil to_owned | 116.2 | 116.9 | +0.6% |
[ab-macos-latest] | records | veil index | 851.9 | 849.5 | -0.3% |
[ab-macos-latest] | records | veil to_owned | 223.2 | 220.8 | -1.1% |
[ab-macos-latest] | strings | veil index | 20366.6 | 20505.4 | +0.7% |
[ab-macos-latest] | strings | veil to_owned | 6490.7 | 6633.1 | +2.2% |
[ab-macos-latest] | twitter_like | veil index | 773.2 | 769.4 | -0.5% |
[ab-macos-latest] | twitter_like | veil to_owned | 224.8 | 223.3 | -0.7% |
[ab-macos-latest] head, all contestants (MiB/s of own input):
[ab-macos-latest] | dataset | veil index | veil to_owned | serde_json | simd-json |
[ab-macos-latest] |---|---|---|---|---|
[ab-macos-latest] | deep_small | 458.1 | 115.2 | 85.7 | 144.0 |
[ab-macos-latest] | numbers | 571.1 | 116.9 | 350.8 | 372.8 |
[ab-macos-latest] | records | 849.5 | 220.8 | 272.8 | 267.2 |
[ab-macos-latest] | strings | 20505.4 | 6633.1 | 6438.8 | 2850.3 |
[ab-macos-latest] | twitter_like | 769.4 | 223.3 | 271.8 | 307.1 |
[ab-ubuntu-latest] machine: Intel(R) Xeon(R) 6975P-C / linux / x86_64
[ab-ubuntu-latest] base 205a105 vs head adfd040, best of 7 interleaved runs, MiB/s
[ab-ubuntu-latest] | dataset | row | base | head | change |
[ab-ubuntu-latest] |---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | veil index | 602.3 | 602.4 | +0.0% |
[ab-ubuntu-latest] | deep_small | veil to_owned | 105.6 | 106.0 | +0.4% |
[ab-ubuntu-latest] | numbers | veil index | 750.5 | 738.5 | -1.6% |
[ab-ubuntu-latest] | numbers | veil to_owned | 148.7 | 148.4 | -0.2% |
[ab-ubuntu-latest] | records | veil index | 863.5 | 865.4 | +0.2% |
[ab-ubuntu-latest] | records | veil to_owned | 193.8 | 193.3 | -0.3% |
[ab-ubuntu-latest] | strings | veil index | 24782.0 | 25448.5 | +2.7% |
[ab-ubuntu-latest] | strings | veil to_owned | 6768.3 | 6968.0 | +3.0% |
[ab-ubuntu-latest] | twitter_like | veil index | 691.2 | 694.4 | +0.5% |
[ab-ubuntu-latest] | twitter_like | veil to_owned | 187.0 | 184.0 | -1.6% |
[ab-ubuntu-latest] head, all contestants (MiB/s of own input):
[ab-ubuntu-latest] | dataset | veil index | veil to_owned | serde_json | simd-json |
[ab-ubuntu-latest] |---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | 602.4 | 106.0 | 67.4 | 102.0 |
[ab-ubuntu-latest] | numbers | 738.5 | 148.4 | 323.5 | 251.1 |
[ab-ubuntu-latest] | records | 865.4 | 193.3 | 245.7 | 184.3 |
[ab-ubuntu-latest] | strings | 25448.5 | 6968.0 | 5553.8 | 2201.8 |
[ab-ubuntu-latest] | twitter_like | 694.4 | 184.0 | 263.0 | 230.5 |
```

### Overall change since first comparison bench: run 49760216622, base 19a2fb5, head 205a105

```
[ab-macos-latest] machine: Apple M1 (Virtual) / macos / aarch64
[ab-macos-latest] base 19a2fb5 vs head 205a105, best of 7 interleaved runs, MiB/s
[ab-macos-latest] | dataset | row | base | head | change |
[ab-macos-latest] |---|---|---|---|---|
[ab-macos-latest] | deep_small | veil index | 402.2 | 400.9 | -0.3% |
[ab-macos-latest] | deep_small | veil to_owned | 106.2 | 109.2 | +2.8% |
[ab-macos-latest] | numbers | veil index | 414.5 | 470.9 | +13.6% |
[ab-macos-latest] | numbers | veil to_owned | 132.8 | 107.6 | -19.0% |
[ab-macos-latest] | records | veil index | 402.0 | 845.0 | +110.2% |
[ab-macos-latest] | records | veil to_owned | 168.1 | 223.7 | +33.1% |
[ab-macos-latest] | strings | veil index | 19826.2 | 20811.7 | +5.0% |
[ab-macos-latest] | strings | veil to_owned | 6423.4 | 6170.8 | -3.9% |
[ab-macos-latest] | twitter_like | veil index | 526.7 | 727.0 | +38.0% |
[ab-macos-latest] | twitter_like | veil to_owned | 183.6 | 206.2 | +12.3% |
[ab-macos-latest] | dataset | veil index | veil to_owned | serde_json | simd-json |
[ab-macos-latest] |---|---|---|---|---|
[ab-macos-latest] | deep_small | 400.9 | 109.2 | 81.3 | 128.0 |
[ab-macos-latest] | numbers | 470.9 | 107.6 | 335.8 | 352.3 |
[ab-macos-latest] | records | 845.0 | 223.7 | 263.8 | 236.5 |
[ab-macos-latest] | strings | 20811.7 | 6170.8 | 5865.5 | 2648.8 |
[ab-macos-latest] | twitter_like | 727.0 | 206.2 | 242.5 | 295.7 |
[ab-ubuntu-latest] machine: AMD EPYC 9V74 80-Core Processor / linux / x86_64
[ab-ubuntu-latest] base 19a2fb5 vs head 205a105, best of 7 interleaved runs, MiB/s
[ab-ubuntu-latest] | dataset | row | base | head | change |
[ab-ubuntu-latest] |---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | veil index | 522.3 | 568.2 | +8.8% |
[ab-ubuntu-latest] | deep_small | veil to_owned | 58.0 | 121.5 | +109.5% |
[ab-ubuntu-latest] | numbers | veil index | 602.5 | 644.7 | +7.0% |
[ab-ubuntu-latest] | numbers | veil to_owned | 168.3 | 170.8 | +1.5% |
[ab-ubuntu-latest] | records | veil index | 693.1 | 875.2 | +26.3% |
[ab-ubuntu-latest] | records | veil to_owned | 157.7 | 214.5 | +36.0% |
[ab-ubuntu-latest] | strings | veil index | 42225.4 | 43020.0 | +1.9% |
[ab-ubuntu-latest] | strings | veil to_owned | 8856.8 | 8765.4 | -1.0% |
[ab-ubuntu-latest] | twitter_like | veil index | 596.5 | 772.5 | +29.5% |
[ab-ubuntu-latest] | twitter_like | veil to_owned | 193.8 | 208.4 | +7.5% |
[ab-ubuntu-latest] | dataset | veil index | veil to_owned | serde_json | simd-json |
[ab-ubuntu-latest] |---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | 568.2 | 121.5 | 35.3 | 119.9 |
[ab-ubuntu-latest] | numbers | 644.7 | 170.8 | 318.2 | 204.0 |
[ab-ubuntu-latest] | records | 875.2 | 214.5 | 239.0 | 190.5 |
[ab-ubuntu-latest] | strings | 43020.0 | 8765.4 | 5793.2 | 2439.3 |
[ab-ubuntu-latest] | twitter_like | 772.5 | 208.4 | 258.2 | 265.2 |
```

### Memory and lookup (local Apple M4 Pro, `cargo bench --bench compare`, revision adfd040 + bench change to report retained heap)

```
heap MiB peak/retained: veil 24.08/24.08  serde_json 51.07/51.07  simd-json 124.01/30.76 (incl. input copy)   [records]
heap MiB peak/retained: veil 16.43/16.43  serde_json 32.00/32.00  simd-json 113.20/20.60 (incl. input copy)   [numbers]
heap MiB peak/retained: veil 25.44/0.02  serde_json 9.57/9.57  simd-json 35.22/9.56 (incl. input copy)        [strings]
heap MiB peak/retained: veil 3.60/3.60  serde_json 7.49/7.49  simd-json 17.59/4.21 (incl. input copy)         [twitter_like]
heap MiB peak/retained: veil 14.69/14.69  serde_json 128.74/128.74  simd-json 68.71/20.03 (incl. input copy)  [deep_small]
lookups (ns/lookup, 2000 random i): linear 76,682 (first run) / 157,666 (second run), indexed 14 / 21, serde_json 17 / 18
lookup tables: 0.23 MiB; build 1.1 ms = 14% of parse (first run), 2.9 ms = 28% (second run, SipHash not yet applied)
```

Note: the lookup numbers vary between local runs (linear 76,682 vs 157,666 ns); DESIGN.md/README.md quote the first run and the order of magnitude (about 5,000x) is stable.

## Review-driven fixes

- `Lookup` carries a document fingerprint (source address, length, entry count); a mismatch falls back to the linear path (previously a release build could panic or return wrong counts).
- Object keys in `Lookup` use a per-instance random SipHash seed. Reproduction with 32,768 FNV-colliding keys: build 274 ms (vs 0.35 ms for ordinary keys); after the fix 1.1 ms (ordinary keys 0.74 ms, so ordinary-key build is about 2x slower than with FNV).
- Up-front index reservation capped at 4M entries (64 MiB).

After the SipHash change (local rerun): linear 72,180 ns, indexed 14 ns, serde_json 16 ns; tables 0.23 MiB, build 1.2 ms = 16% of parse (7.4 ms). DESIGN.md/README.md quote this run.

## C++ contestants and tooling hardening

Run 49776376904 (`cargo xtask remote --base bfe6bcd --runs 5`, head a10e109, GitHub Actions). The parser code is unchanged between bfe6bcd and a10e109, so the A/B part doubles as a noise check: x86_64 within +/-2.2%, macOS between -23.9% and +33.2%.

```
[ab-macos-latest] machine: Apple M1 (Virtual) / macos / aarch64
[ab-macos-latest] base bfe6bcd vs head a10e109, best of 5 interleaved runs, MiB/s
[ab-macos-latest] | dataset | row | base | head | change |
[ab-macos-latest] |---|---|---|---|---|
[ab-macos-latest] | deep_small | veil index | 409.7 | 313.9 | -23.4% |
[ab-macos-latest] | deep_small | veil to_owned | 95.1 | 72.4 | -23.9% |
[ab-macos-latest] | numbers | veil index | 547.5 | 551.5 | +0.7% |
[ab-macos-latest] | numbers | veil to_owned | 104.5 | 97.3 | -6.9% |
[ab-macos-latest] | records | veil index | 697.6 | 708.3 | +1.5% |
[ab-macos-latest] | records | veil to_owned | 186.0 | 211.5 | +13.7% |
[ab-macos-latest] | strings | veil index | 14258.9 | 18994.0 | +33.2% |
[ab-macos-latest] | strings | veil to_owned | 4856.9 | 5456.6 | +12.3% |
[ab-macos-latest] | twitter_like | veil index | 668.9 | 636.2 | -4.9% |
[ab-macos-latest] | twitter_like | veil to_owned | 185.9 | 168.1 | -9.6% |
[ab-macos-latest] head, all contestants (MiB/s of own input):
[ab-macos-latest] | dataset | veil index | veil to_owned | serde_json | simd-json | simdjson dom | yyjson |
[ab-macos-latest] |---|---|---|---|---|---|---|
[ab-macos-latest] | deep_small | 313.9 | 72.4 | 52.4 | 90.0 | - | - |
[ab-macos-latest] | numbers | 551.5 | 97.3 | 292.9 | 301.3 | - | - |
[ab-macos-latest] | records | 708.3 | 211.5 | 221.0 | 232.8 | - | - |
[ab-macos-latest] | strings | 18994.0 | 5456.6 | 5909.0 | 2359.1 | - | - |
[ab-macos-latest] | twitter_like | 636.2 | 168.1 | 199.1 | 215.7 | - | - |
[ab-ubuntu-latest] machine: AMD EPYC 9V74 80-Core Processor / linux / x86_64
[ab-ubuntu-latest] base bfe6bcd vs head a10e109, best of 5 interleaved runs, MiB/s
[ab-ubuntu-latest] | dataset | row | base | head | change |
[ab-ubuntu-latest] |---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | veil index | 570.0 | 574.7 | +0.8% |
[ab-ubuntu-latest] | deep_small | veil to_owned | 121.6 | 121.5 | -0.1% |
[ab-ubuntu-latest] | numbers | veil index | 642.0 | 640.7 | -0.2% |
[ab-ubuntu-latest] | numbers | veil to_owned | 170.8 | 170.0 | -0.5% |
[ab-ubuntu-latest] | records | veil index | 875.0 | 874.4 | -0.1% |
[ab-ubuntu-latest] | records | veil to_owned | 213.4 | 213.7 | +0.1% |
[ab-ubuntu-latest] | strings | veil index | 42311.5 | 42265.8 | -0.1% |
[ab-ubuntu-latest] | strings | veil to_owned | 8800.6 | 8982.9 | +2.1% |
[ab-ubuntu-latest] | twitter_like | veil index | 773.6 | 773.9 | +0.0% |
[ab-ubuntu-latest] | twitter_like | veil to_owned | 209.0 | 204.4 | -2.2% |
[ab-ubuntu-latest] head, all contestants (MiB/s of own input):
[ab-ubuntu-latest] | dataset | veil index | veil to_owned | serde_json | simd-json | simdjson dom | yyjson |
[ab-ubuntu-latest] |---|---|---|---|---|---|---|
[ab-ubuntu-latest] | deep_small | 574.7 | 121.5 | 36.8 | 120.7 | - | - |
[ab-ubuntu-latest] | numbers | 640.7 | 170.0 | 320.1 | 206.2 | - | - |
[ab-ubuntu-latest] | records | 874.4 | 213.7 | 238.7 | 189.1 | - | - |
[ab-ubuntu-latest] | strings | 42265.8 | 8982.9 | 5894.2 | 2490.8 | - | - |
[ab-ubuntu-latest] | twitter_like | 773.9 | 204.4 | 260.5 | 265.0 | - | - |
[cpp-macos-latest] machine: Apple M1 (Virtual) / macos / aarch64
[cpp-macos-latest] simdjson v5.4.1, yyjson 0.13.0
[cpp-macos-latest] best of 5 runs, MiB/s of own input
[cpp-macos-latest] | dataset | veil index | veil to_owned | serde_json | simd-json | simdjson dom | yyjson |
[cpp-macos-latest] |---|---|---|---|---|---|---|
[cpp-macos-latest] | deep_small | 373.2 | 92.5 | 79.8 | 135.4 | 832.5 | 960.2 |
[cpp-macos-latest] | numbers | 416.2 | 102.6 | 346.2 | 352.1 | 693.2 | 1213.7 |
[cpp-macos-latest] | records | 750.6 | 184.7 | 216.7 | 220.8 | 1588.3 | 1604.5 |
[cpp-macos-latest] | strings | 19152.7 | 5963.3 | 6065.2 | 2717.7 | 5056.5 | 3611.7 |
[cpp-macos-latest] | twitter_like | 693.3 | 189.9 | 255.1 | 274.7 | 1383.7 | 1659.9 |
[cpp-ubuntu-latest] machine: Intel(R) Xeon(R) 6975P-C / linux / x86_64
[cpp-ubuntu-latest] simdjson v5.4.1, yyjson 0.13.0
[cpp-ubuntu-latest] best of 5 runs, MiB/s of own input
[cpp-ubuntu-latest] | dataset | veil index | veil to_owned | serde_json | simd-json | simdjson dom | yyjson |
[cpp-ubuntu-latest] |---|---|---|---|---|---|---|
[cpp-ubuntu-latest] | deep_small | 607.0 | 106.2 | 65.5 | 103.1 | 1240.4 | 1263.5 |
[cpp-ubuntu-latest] | numbers | 749.7 | 148.2 | 327.1 | 250.4 | 911.6 | 971.7 |
[cpp-ubuntu-latest] | records | 884.9 | 195.6 | 245.1 | 181.8 | 2341.1 | 2026.1 |
[cpp-ubuntu-latest] | strings | 26348.8 | 7129.6 | 5621.6 | 2204.1 | 7926.3 | 2873.4 |
[cpp-ubuntu-latest] | twitter_like | 724.4 | 185.4 | 259.9 | 228.7 | 1886.3 | 1579.5 |
```

Findings: simdjson DOM and yyjson are 2-2.6x faster than VEIL parse+index on structure-heavy data on x86_64, 1.2x on number arrays; VEIL is 3.3x ahead on long strings.
Hardening: pipefail + `permissions: contents: read` + validated base/runs in bench.yml; xtask returns errors instead of exiting so Drop guards remove the temporary worktree and the remote branch; branch names carry a timestamp; revisions are validated and resolved with `rev-parse --verify --end-of-options`; dirty working trees are labelled `+dirty`; empty results are an error; `cargo xtask clean` removes leftover bench/* branches.
