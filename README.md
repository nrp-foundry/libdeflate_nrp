# libdeflate_nrp

**DEFLATE, zlib, and gzip compression in pure, safe `#![no_std]` Rust, bit-identical to libdeflate.**

**Overview** · [Guide](docs/guide.md) · [Verification](docs/verification.md) · [Performance](docs/performance.md)

---

libdeflate_nrp is a native Rust port of Eric Biggers's
[libdeflate](https://github.com/ebiggers/libdeflate) v1.26. Its compressor produces the
same streams as libdeflate, byte for byte, at levels 0 and 2 to 9, includes a fast
hash-table matchfinder at level 1, and provides near-optimal iterative cost-model
(Viterbi / forward DP) match parsing at levels 10 to 12. Its decompressor accepts and
rejects the same streams libdeflate does.

## Highlights

- **Bit-identical output & near-optimal levels.** Every stream at levels 0 and 2 to 9
  matches libdeflate's at the same level (for formats such as OpenEXR's DWA compression),
  while levels 10 to 12 (`Level::BEST`) run multi-pass forward dynamic programming for
  maximum compression density.

- **Full RFC 1952 `GzipHeader` metadata.** Emit and parse `MTIME`, `OS`, `XFL`, `FEXTRA`,
  `FNAME`, `FCOMMENT`, and verified 16-bit `FHCRC` header checksums.

- **Exact, zero-allocation decompression.** Valid streams decompress to the same bytes, and
  damaged ones fail with the same error, using compact two-level inline tables with zero
  heap allocations.

- **Zero dependencies & `#![no_std]`.** Uses `core` and `alloc` only: no C compiler, no
  build script, verified on 32-bit bare-metal ARM (`thumbv7em-none-eabihf`) and `wasm32`.

- **No `unsafe` code.** Enforced by `#![forbid(unsafe_code)]`.

## Installation

```toml
[dependencies]
libdeflate_nrp = "0.4"
```

## Quick start

```rust
use libdeflate_nrp::{
    Error, GzipHeader, Level, gzip_compress_with_header, gzip_decompress_with_header,
    zlib_compress, zlib_compress_bound, zlib_decompress,
};

let data = b"to be or not to be, that is the question; ".repeat(100);

let stream = zlib_compress(&data, Level::DEFAULT);
assert!(stream.len() <= zlib_compress_bound(data.len()));

let mut decompressed = vec![0; data.len()];
let result = zlib_decompress(&stream, &mut decompressed).unwrap();
assert_eq!(result.bytes_written, data.len());
assert_eq!(decompressed, data);

// Near-optimal compression with RFC 1952 gzip metadata and 16-bit header CRC:
let header = GzipHeader {
    mtime: 1_700_000_000,
    os: 3,
    xfl: 2,
    name: Some(b"hamlet.txt".to_vec()),
    header_crc: true,
    ..GzipHeader::default()
};
let gz = gzip_compress_with_header(&data, Level::BEST, &header);
let (res, parsed) = gzip_decompress_with_header(&gz, &mut decompressed).unwrap();
assert_eq!(res.bytes_written, data.len());
assert_eq!(parsed, header);

// An output buffer that is too small is reported, not overrun.
let mut short = vec![0; data.len() - 1];
assert_eq!(zlib_decompress(&stream, &mut short), Err(Error::InsufficientSpace));
```

## Scope

Raw DEFLATE, zlib, and RFC 1952 gzip streams in both directions, with `GzipHeader` metadata,
Adler-32 and CRC-32 checksums, reusable `Compressor` and `Decompressor` types, slice-based
`*_compress_into`, and bounded `*_decompress_vec` helpers across all compression levels
`0..=12`.

For general-purpose streaming zlib compression where libdeflate's block format is not needed,
[miniz_nrp](https://github.com/nrp-foundry/miniz_nrp) is an alternative.

## Licence

MIT, as libdeflate is; see [`LICENSE`](LICENSE), which keeps libdeflate's copyright notices.

Bug reports and contributions are welcome, above all any stream that libdeflate_nrp
compresses or decompresses differently from libdeflate.
