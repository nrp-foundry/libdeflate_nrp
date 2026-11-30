//! Deterministic in-tree fuzz-smoke suite feeding 700+ adversarial, truncated, bit-flipped,
//! crafted, and pseudo-random inputs across all decompression, header-parsing, and roundtrip
//! invariants on stable Rust.

use libdeflate_nrp::{
    Compressor, Decompressor, Error, GzipHeader, Level, deflate_compress, deflate_compress_bound,
    deflate_decompress_vec, gzip_compress_bound_with_header, gzip_compress_with_header,
    gzip_decompress_vec, gzip_decompress_vec_with_header, gzip_parse_header, zlib_compress,
    zlib_compress_bound, zlib_decompress_vec,
};

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn fill(&mut self, buf: &mut [u8]) {
        for b in buf {
            *b = (self.next_u64() >> 56) as u8;
        }
    }
}

fn exercise_untrusted(dec: &mut Decompressor, data: &[u8]) {
    const MAX_OUT: usize = 32 * 1024;
    let mut small = [0u8; 128];

    let _ = deflate_decompress_vec(data, MAX_OUT);
    let _ = zlib_decompress_vec(data, MAX_OUT);
    let _ = gzip_decompress_vec(data, MAX_OUT);
    let _ = gzip_parse_header(data);
    let _ = gzip_decompress_vec_with_header(data, MAX_OUT);

    let _ = dec.deflate_decompress(data, &mut small);
    let _ = dec.zlib_decompress(data, &mut small);
    let _ = dec.gzip_decompress(data, &mut small);
    let _ = dec.gzip_decompress_with_header(data, &mut small);
}

#[test]
fn deterministic_adversarial_and_corrupted_stream_fuzz_smoke() {
    let mut rng = Rng(0x2026_1123_5EED_CAFE);
    let mut dec = Decompressor::new();
    let mut cases_run = 0usize;

    // 1. 250 purely random & header-prefixed adversarial inputs (valid magic + fuzzed body).
    for case in 0..250u32 {
        let len = (rng.next_u32() as usize) % 512;
        let mut buf = vec![0u8; len];
        rng.fill(&mut buf);
        match case % 4 {
            0 if buf.len() >= 2 => {
                // Valid zlib header prefix
                buf[0] = 0x78;
                buf[1] = 0x9C;
            }
            1 if buf.len() >= 10 => {
                // Gzip magic + random FLG (including FEXTRA/FNAME/FCOMMENT/FHCRC)
                buf[0] = 0x1F;
                buf[1] = 0x8B;
                buf[2] = 0x08;
                buf[3] &= 0x1F;
            }
            2 if !buf.is_empty() => {
                // Dynamic Huffman final block prefix
                buf[0] = (buf[0] & !0x07) | 0b101;
            }
            _ => {}
        }
        exercise_untrusted(&mut dec, &buf);
        cases_run += 1;
    }

    // 2. 350 mutated/truncated/bit-flipped copies of valid streams across levels 0, 1, 6, 9, 12.
    let base_payload: Vec<u8> = (0..2048u32)
        .map(|i| {
            if i % 19 < 12 {
                b'a' + (i % 6) as u8
            } else {
                (i.wrapping_mul(73)) as u8
            }
        })
        .collect();

    let rich_hdr = GzipHeader {
        mtime: 1_700_000_123,
        os: 3,
        xfl: 2,
        extra: Some(b"fuzz-extra".to_vec()),
        name: Some(b"fuzz.dat".to_vec()),
        comment: Some(b"adversarial mutation target".to_vec()),
        header_crc: true,
    };

    for raw_level in [0u8, 1, 6, 9, 10, 11, 12] {
        let level = Level::new(raw_level).unwrap();
        let streams = [
            deflate_compress(&base_payload, level),
            zlib_compress(&base_payload, level),
            gzip_compress_with_header(&base_payload, level, &rich_hdr),
        ];

        for stream in &streams {
            // Truncations across header, interior blocks, and trailer
            for _ in 0..8 {
                let cut = (rng.next_u32() as usize) % (stream.len() + 1);
                exercise_untrusted(&mut dec, &stream[..cut]);
                cases_run += 1;
            }
            // Single and multi-bit flips
            for _ in 0..9 {
                let mut mutated = stream.clone();
                let flips = 1 + (rng.next_u32() % 4);
                for _ in 0..flips {
                    let pos = (rng.next_u32() as usize) % mutated.len();
                    let bit = rng.next_u32() & 7;
                    mutated[pos] ^= 1u8 << bit;
                }
                exercise_untrusted(&mut dec, &mutated);
                cases_run += 1;
            }
        }
    }

    // 3. Zip-bomb protection check: huge compression ratio rejected by max_len without OOM.
    let zeros_64k = vec![0u8; 65_536];
    let tiny_bomb = deflate_compress(&zeros_64k, Level::BEST);
    assert_eq!(
        deflate_decompress_vec(&tiny_bomb, 1024),
        Err(Error::InsufficientSpace)
    );
    cases_run += 1;

    assert!(
        cases_run >= 550,
        "expected >= 550 fuzz cases, ran {cases_run}"
    );
}

#[test]
fn deterministic_roundtrip_and_gzip_header_fuzz_smoke() {
    let mut rng = Rng(0xA11C_E551_B1E5_0012);
    let mut comp = Compressor::new(Level::DEFAULT);

    for round in 0..160u32 {
        let level = Level::new((round % 13) as u8).unwrap();
        comp.set_level(level);

        let len = match round % 6 {
            0 => 0,
            1 => 1 + (rng.next_u32() as usize % 24),
            2 => 25 + (rng.next_u32() as usize % 300),
            3 => 300 + (rng.next_u32() as usize % 3000),
            4 => 4096 + (rng.next_u32() as usize % 6000),
            _ => 33_000 + (rng.next_u32() as usize % 4000),
        };

        let mut payload = Vec::with_capacity(len);
        let pattern = round % 4;
        while payload.len() < len {
            match pattern {
                0 => payload.push((rng.next_u32() & 0xFF) as u8),
                1 => payload.push(b'a' + (rng.next_u32() % 5) as u8),
                2 => {
                    let b = (rng.next_u32() & 0xFF) as u8;
                    let run = (1 + rng.next_u32() % 64) as usize;
                    payload.extend(core::iter::repeat_n(b, run.min(len - payload.len())));
                }
                _ => {
                    if payload.len() < 32 || rng.next_u32().is_multiple_of(3) {
                        payload.push(b'0' + (rng.next_u32() % 10) as u8);
                    } else {
                        let dist = 1 + (rng.next_u32() as usize % payload.len().min(8192));
                        let copy_len = (3 + rng.next_u32() as usize % 90).min(len - payload.len());
                        for _ in 0..copy_len {
                            payload.push(payload[payload.len() - dist]);
                        }
                    }
                }
            }
        }

        let d = comp.deflate_compress(&payload);
        assert!(d.len() <= deflate_compress_bound(payload.len()));
        assert_eq!(deflate_decompress_vec(&d, payload.len()).unwrap(), payload);

        let z = comp.zlib_compress(&payload);
        assert!(z.len() <= zlib_compress_bound(payload.len()));
        assert_eq!(zlib_decompress_vec(&z, payload.len()).unwrap(), payload);

        let flags = rng.next_u32() as u8;
        let header = GzipHeader {
            mtime: rng.next_u32(),
            os: (rng.next_u32() & 0xFF) as u8,
            xfl: (rng.next_u32() & 0x06) as u8,
            extra: (flags & 1 != 0).then(|| vec![flags, level.get(), 0x42]),
            name: (flags & 2 != 0).then(|| format!("item_{round}.bin").into_bytes()),
            comment: (flags & 4 != 0).then(|| format!("level {level} round {round}").into_bytes()),
            header_crc: flags & 8 != 0,
        };

        let gz = comp.gzip_compress_with_header(&payload, &header);
        assert!(gz.len() <= gzip_compress_bound_with_header(payload.len(), &header));
        let (parsed, _) = gzip_parse_header(&gz).unwrap();
        assert_eq!(parsed, header);
        let (decoded, parsed2) = gzip_decompress_vec_with_header(&gz, payload.len()).unwrap();
        assert_eq!(decoded, payload);
        assert_eq!(parsed2, header);
    }
}
