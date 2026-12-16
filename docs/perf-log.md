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
