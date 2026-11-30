# Performance

[Overview](../README.md) · [Guide](guide.md) · [Verification](verification.md) · **Performance**

---

`examples/bench.rs` compresses and decompresses 4 MiB of synthetic text-like data (words
from a small vocabulary) and binary-like data (runs, repeats and noise) at several levels,
and reports the best of seven runs, while `examples/gzip_and_levels.rs` compares compression
ratios across levels `1`, `6`, `9`, and `12` alongside RFC 1952 `GzipHeader` metadata:

```sh
cargo run --release --example bench
cargo run --release --example gzip_and_levels
```

## Design highlights

- **Fast level 1 (`FastHashTable`)** uses a compact two-way hash table for rapid 4-byte
  match lookups.
- **Levels 2 to 9 (`HashChains`)** use 3-byte and 4-byte hash chains with 64-bit chunked
  match extension (`match_len`), greedy/lazy/two-step-lazy parsing, and statistical block
  splitting.
- **Near-optimal levels 10 to 12 (`compress_near_optimal`)** gather all strictly longer
  matches per position once per block, precomputing offset slots into compact 4-byte
  candidate records, and run 2, 3, or 4 iterative Huffman cost-refinement passes of
  minimum-cost forward dynamic programming with early fixed-point convergence.
- **Zero-allocation decompression (`Decompressor`)** uses inline two-level lookup tables,
  branchless 64-bit bit-buffer refills away from buffer ends, two-literal unrolling, and
  doubling `copy_within` match copies, plus slice-by-8 IEEE `CRC-32`.

## Throughput

Measured on one core of an Intel Xeon at 2.1 GHz, built for generic x86-64, in megabytes of
uncompressed data per second:

| Data | Level | Output size | Compress | Decompress |
|---|---|---|---|---|
| Text-like | 0 | 100.0% | 2,190 MB/s | 2,360 MB/s |
| Text-like | 2 | 23.5% | 71 MB/s | 301 MB/s |
| Text-like | 4 | 21.5% | 57 MB/s | 352 MB/s |
| Text-like | 6 | 20.2% | 35 MB/s | 406 MB/s |
| Text-like | 9 | 18.1% | 5 MB/s | 432 MB/s |
| Binary-like | 0 | 100.0% | 2,170 MB/s | 2,430 MB/s |
| Binary-like | 2 | 15.2% | 131 MB/s | 348 MB/s |
| Binary-like | 4 | 14.7% | 123 MB/s | 365 MB/s |
| Binary-like | 6 | 13.7% | 105 MB/s | 382 MB/s |
| Binary-like | 9 | 13.7% | 44 MB/s | 401 MB/s |

Levels 10 to 12 trade additional compression time (deep hash-chain candidate gathering and
multi-pass forward dynamic programming) for smaller output than level 9 on structured text
and archival payloads, while decompressing at full speed (~400+ MB/s) because the output is
standard DEFLATE.

## Compared with 0.1

Version 0.2 rewrote the crate as idiomatic Rust. Measured alternately with 0.1 on the same
machine:

| Data | Level | Compress | Decompress |
|---|---|---|---|
| Text-like | 2 | 20% faster | 37% faster |
| Text-like | 4 | 16% faster | 41% faster |
| Text-like | 6 | 9% faster | 54% faster |
| Text-like | 9 | 11% faster | 52% faster |
| Binary-like | 2 | 64% faster | 43% faster |
| Binary-like | 4 | 38% faster | 7% faster |
| Binary-like | 6 | 11% faster | 8% faster |
| Binary-like | 9 | 3% faster | 6% faster |

Level 0 is unchanged in both directions: it is limited by copying memory.

## Compared with libdeflate

C libdeflate uses processor-specific SIMD/BMI2 routines and unchecked word-wide match
copies, whereas `libdeflate_nrp` enforces `#![forbid(unsafe_code)]` with a safe 64-bit
interior fast loop and checked boundary fallback (see the
[Guide](guide.md#differences-from-libdeflate)).
