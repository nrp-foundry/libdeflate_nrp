//! Integration tests for APIs, RFC 1952 gzip headers, CRC-32, Levels `0..=12`, `*_into`, and
//! `*_decompress_vec`.

mod made_up;

use libdeflate_nrp::{
    Compressor, Decompressed, Decompressor, Error, GzipHeader, Level, adler32, adler32_update,
    crc32, crc32_update, deflate_compress, deflate_compress_bound, deflate_compress_into,
    deflate_decompress, deflate_decompress_vec, gzip_compress, gzip_compress_bound,
    gzip_compress_bound_with_header, gzip_compress_into, gzip_compress_into_with_header,
    gzip_compress_with_header, gzip_decompress, gzip_decompress_vec,
    gzip_decompress_vec_with_header, gzip_decompress_with_header, gzip_parse_header, zlib_compress,
    zlib_compress_bound, zlib_compress_into, zlib_decompress, zlib_decompress_vec,
};

const CONST_DEFLATE_BOUND: usize = deflate_compress_bound(1024);
const CONST_ZLIB_BOUND: usize = zlib_compress_bound(1024);
const CONST_GZIP_BOUND: usize = gzip_compress_bound(1024);
const CONST_DECOMPRESSOR: Decompressor = Decompressor::new();

#[test]
fn const_bounds_and_const_decompressor() {
    const {
        assert!(CONST_DEFLATE_BOUND > 1024);
        assert!(CONST_ZLIB_BOUND == CONST_DEFLATE_BOUND + 6);
        assert!(CONST_GZIP_BOUND == CONST_DEFLATE_BOUND + 18);
    }
    assert_eq!(deflate_compress_bound(usize::MAX), usize::MAX);
    assert_eq!(zlib_compress_bound(usize::MAX), usize::MAX);
    assert_eq!(gzip_compress_bound(usize::MAX), usize::MAX);

    let mut dec = CONST_DECOMPRESSOR;
    let stream = deflate_compress(b"const decompressor check", Level::DEFAULT);
    let mut out = [0u8; 32];
    let res = dec.deflate_decompress(&stream, &mut out).unwrap();
    assert_eq!(&out[..res.bytes_written], b"const decompressor check");
}

#[test]
fn compress_into_and_decompress_vec_across_formats_and_levels() {
    let payload: Vec<u8> = (0..12_000u32)
        .map(|i| {
            if i % 97 < 60 {
                b'a' + (i % 7) as u8
            } else {
                (i.wrapping_mul(2_654_435_761) >> 24) as u8
            }
        })
        .collect();

    let mut comp = Compressor::default();
    let mut dec = Decompressor::default();
    assert_ne!(format!("{comp:?}"), "");
    assert_ne!(format!("{dec:?}"), "");

    for raw_level in 0..=12 {
        let level = Level::new(raw_level).unwrap();
        comp.set_level(level);

        // Raw DEFLATE
        let expected_d = deflate_compress(&payload, level);
        let mut exact_d = vec![0u8; expected_d.len()];
        assert_eq!(
            deflate_compress_into(&payload, &mut exact_d, level),
            Ok(expected_d.len())
        );
        assert_eq!(exact_d, expected_d);
        assert_eq!(
            comp.deflate_compress_into(&payload, &mut exact_d),
            Ok(expected_d.len())
        );
        assert_eq!(exact_d, expected_d);
        let mut short_d = vec![0u8; expected_d.len() - 1];
        assert_eq!(
            deflate_compress_into(&payload, &mut short_d, level),
            Err(Error::InsufficientSpace)
        );
        // Huge max_len (usize::MAX) must not over-allocate or OOM.
        assert_eq!(
            deflate_decompress_vec(&expected_d, usize::MAX).unwrap(),
            payload
        );
        assert_eq!(
            dec.deflate_decompress_vec(&expected_d, payload.len())
                .unwrap(),
            payload
        );
        assert_eq!(
            deflate_decompress_vec(&expected_d, payload.len() - 1),
            Err(Error::InsufficientSpace)
        );

        // Zlib
        let expected_z = zlib_compress(&payload, level);
        let mut exact_z = vec![0u8; expected_z.len()];
        assert_eq!(
            zlib_compress_into(&payload, &mut exact_z, level),
            Ok(expected_z.len())
        );
        assert_eq!(exact_z, expected_z);
        assert_eq!(
            comp.zlib_compress_into(&payload, &mut exact_z),
            Ok(expected_z.len())
        );
        assert_eq!(
            zlib_compress_into(&payload, &mut exact_z[..expected_z.len() - 1], level),
            Err(Error::InsufficientSpace)
        );
        assert_eq!(
            zlib_decompress_vec(&expected_z, usize::MAX).unwrap(),
            payload
        );
        assert_eq!(
            zlib_decompress_vec(&expected_z, payload.len() - 1),
            Err(Error::InsufficientSpace)
        );

        // Gzip
        let expected_g = gzip_compress(&payload, level);
        assert!(expected_g.len() <= gzip_compress_bound(payload.len()));
        let mut exact_g = vec![0u8; expected_g.len()];
        assert_eq!(
            gzip_compress_into(&payload, &mut exact_g, level),
            Ok(expected_g.len())
        );
        assert_eq!(exact_g, expected_g);
        assert_eq!(comp.gzip_compress(&payload), expected_g);
        assert_eq!(
            comp.gzip_compress_into(&payload, &mut exact_g),
            Ok(expected_g.len())
        );
        assert_eq!(
            gzip_compress_into(&payload, &mut exact_g[..expected_g.len() - 1], level),
            Err(Error::InsufficientSpace)
        );
        assert_eq!(
            gzip_decompress_vec(&expected_g, usize::MAX).unwrap(),
            payload
        );
        assert_eq!(
            gzip_decompress_vec(&expected_g, payload.len() - 1),
            Err(Error::InsufficientSpace)
        );
    }
}

#[test]
fn level_one_compresses_and_crosses_windows_and_blocks() {
    let text = b"fast hash table compression at level 1 repeats phrases across 32 KiB windows! "
        .repeat(4800);
    assert!(text.len() > 350_000);

    let compressed = zlib_compress(&text, Level::FASTEST);
    assert!(
        compressed.len() < text.len() / 5,
        "level 1 should compress repetitive text well: {} vs {}",
        compressed.len(),
        text.len()
    );
    let round_tripped = zlib_decompress_vec(&compressed, text.len()).unwrap();
    assert_eq!(round_tripped, text);
}

#[test]
fn gzip_rfc1952_optional_headers_and_validation() {
    let data = b"RFC 1952 gzip payload with FEXTRA, FNAME, FCOMMENT, and FHCRC!";
    let raw_deflate = deflate_compress(data, Level::DEFAULT);

    // Build a gzip member containing FTEXT | FHCRC | FEXTRA | FNAME | FCOMMENT.
    let flg: u8 = 0x01 | 0x02 | 0x04 | 0x08 | 0x10;
    let mut member = vec![
        0x1F, 0x8B, 0x08, flg, 0x78, 0x56, 0x34, 0x12, // MTIME
        0x00, 0x03, // XFL, OS (Unix)
    ];
    // FEXTRA: 5 bytes
    let extra = b"extra";
    member.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    member.extend_from_slice(extra);
    // FNAME: zero-terminated
    member.extend_from_slice(b"example.txt\0");
    // FCOMMENT: zero-terminated
    member.extend_from_slice(b"file comment here\0");
    // FHCRC: low 16 bits of CRC-32 of header bytes so far
    let hcrc = (crc32(&member) as u16).to_le_bytes();
    let hcrc_pos = member.len();
    member.extend_from_slice(&hcrc);
    // Body + trailer
    member.extend_from_slice(&raw_deflate);
    member.extend_from_slice(&crc32(data).to_le_bytes());
    member.extend_from_slice(&(data.len() as u32).to_le_bytes());

    let mut out = vec![0u8; data.len()];
    assert_eq!(
        gzip_decompress(&member, &mut out),
        Ok(Decompressed {
            bytes_read: member.len(),
            bytes_written: data.len(),
        })
    );
    assert_eq!(&out, data);
    assert_eq!(gzip_decompress_vec(&member, 1024).unwrap(), data);

    // Concatenated two-member gzip stream read sequentially via bytes_read.
    let second_data = b"second gzip member";
    let mut two_members = member.clone();
    two_members.extend_from_slice(&gzip_compress(second_data, Level::L1));
    let mut buf = [0u8; 128];
    let first = gzip_decompress(&two_members, &mut buf).unwrap();
    assert_eq!(&buf[..first.bytes_written], data);
    let second = gzip_decompress(&two_members[first.bytes_read..], &mut buf).unwrap();
    assert_eq!(&buf[..second.bytes_written], second_data);
    assert_eq!(first.bytes_read + second.bytes_read, two_members.len());

    // Corrupt FHCRC -> BadData
    let mut wrong_header_crc = member.clone();
    wrong_header_crc[hcrc_pos] ^= 1;
    assert_eq!(
        gzip_decompress(&wrong_header_crc, &mut out),
        Err(Error::BadData)
    );

    // Corrupt CRC32 trailer -> BadData
    let mut wrong_trailer_crc = member.clone();
    let len = wrong_trailer_crc.len();
    wrong_trailer_crc[len - 8] ^= 1;
    assert_eq!(
        gzip_decompress(&wrong_trailer_crc, &mut out),
        Err(Error::BadData)
    );

    // Corrupt ISIZE trailer -> BadData
    let mut bad_isize = member.clone();
    bad_isize[len - 4] ^= 1;
    assert_eq!(gzip_decompress(&bad_isize, &mut out), Err(Error::BadData));

    // Reserved FLG bits -> BadData
    let mut bad_flg = gzip_compress(data, Level::DEFAULT);
    bad_flg[3] |= 0x20;
    assert_eq!(gzip_decompress(&bad_flg, &mut out), Err(Error::BadData));

    // Wrong magic / compression method / too short -> BadData
    let mut bad_magic = gzip_compress(data, Level::DEFAULT);
    bad_magic[1] = 0x00;
    assert_eq!(gzip_decompress(&bad_magic, &mut out), Err(Error::BadData));
    let mut bad_cm = gzip_compress(data, Level::DEFAULT);
    bad_cm[2] = 9;
    assert_eq!(gzip_decompress(&bad_cm, &mut out), Err(Error::BadData));
    assert_eq!(
        gzip_decompress(&member[..17], &mut out),
        Err(Error::BadData)
    );

    // Truncated optional headers -> BadData
    for cut in 10..hcrc_pos + 2 {
        assert_eq!(
            gzip_decompress(&member[..cut + 8], &mut out),
            Err(Error::BadData)
        );
    }
}

#[test]
fn empty_inputs_round_trip_all_formats() {
    for raw_level in 0..=12 {
        let level = Level::new(raw_level).unwrap();
        let stream_d = deflate_compress(b"", level);
        let stream_z = zlib_compress(b"", level);
        let stream_g = gzip_compress(b"", level);

        assert_eq!(deflate_decompress_vec(&stream_d, 0).unwrap(), b"");
        assert_eq!(zlib_decompress_vec(&stream_z, 0).unwrap(), b"");
        assert_eq!(gzip_decompress_vec(&stream_g, 0).unwrap(), b"");

        let mut empty_buf = [];
        assert_eq!(
            deflate_decompress(&stream_d, &mut empty_buf)
                .unwrap()
                .bytes_written,
            0
        );
        assert_eq!(
            zlib_decompress(&stream_z, &mut empty_buf)
                .unwrap()
                .bytes_written,
            0
        );
        assert_eq!(
            gzip_decompress(&stream_g, &mut empty_buf)
                .unwrap()
                .bytes_written,
            0
        );
    }

    assert_eq!(adler32(b""), adler32_update(1, b""));
    assert_eq!(crc32(b""), crc32_update(0, b""));
}

#[test]
fn near_optimal_levels_10_to_12_roundtrip_all_patterns() {
    let mut rng = made_up::Random { state: 0xDEAD_BEEF };
    let mut patterns: Vec<Vec<u8>> = (0..24).map(|_| made_up::make_data(&mut rng)).collect();
    let mut multi_regime = Vec::new();
    multi_regime.extend_from_slice(&patterns[0]);
    multi_regime.extend_from_slice(&b"structured block boundary transition; ".repeat(400));
    multi_regime.extend(core::iter::repeat_n(0xAAu8, 12_000));
    patterns.push(multi_regime);

    let mut comp = Compressor::new(Level::L10);
    for (idx, data) in patterns.iter().enumerate() {
        for level in [Level::L10, Level::L11, Level::L12] {
            comp.set_level(level);
            let d = deflate_compress(data, level);
            assert!(d.len() <= deflate_compress_bound(data.len()));
            assert_eq!(comp.deflate_compress(data), d);
            assert_eq!(
                deflate_decompress_vec(&d, data.len()).unwrap(),
                *data,
                "deflate pattern {idx} at level {level}"
            );

            let z = zlib_compress(data, level);
            assert!(z.len() <= zlib_compress_bound(data.len()));
            assert_eq!(comp.zlib_compress(data), z);
            assert_eq!(
                zlib_decompress_vec(&z, data.len()).unwrap(),
                *data,
                "zlib pattern {idx} at level {level}"
            );

            let g = gzip_compress(data, level);
            assert!(g.len() <= gzip_compress_bound(data.len()));
            assert_eq!(comp.gzip_compress(data), g);
            assert_eq!(
                gzip_decompress_vec(&g, data.len()).unwrap(),
                *data,
                "gzip pattern {idx} at level {level}"
            );
        }
    }
}

#[test]
fn near_optimal_levels_10_to_12_beat_level_9_on_structured_text() {
    use core::fmt::Write;

    let mut json_corpus = String::new();
    for i in 0..400u32 {
        let kind = ["alpha", "beta", "gamma", "delta"][(i % 4) as usize];
        let status = ["ok", "pending", "cached"][(i % 3) as usize];
        writeln!(
            json_corpus,
            "{{\"seq\":{i},\"kind\":\"{kind}\",\"status\":\"{status}\",\
             \"metrics\":{{\"latency_ms\":{},\"retries\":{}}}}}",
            (i * 17) % 250,
            i % 5
        )
        .unwrap();
    }
    let json_corpus = json_corpus.into_bytes();

    let prose_corpus = {
        const WORDS: [&str; 16] = [
            "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "near", "optimal",
            "dynamic", "parser", "huffman", "block", "match", "offset",
        ];
        let mut s = 42u64;
        let mut buf = Vec::with_capacity(48_000);
        while buf.len() < 48_000 {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            buf.extend_from_slice(WORDS[(s >> 60) as usize].as_bytes());
            buf.push(if (s >> 56).trailing_zeros() >= 3 {
                b'.'
            } else {
                b' '
            });
        }
        buf
    };

    let mut xml_str = String::new();
    for i in 0..250u32 {
        writeln!(
            xml_str,
            "<entry index=\"{i}\" category=\"archive\"><title>Document {m}</title>\
             <summary>Repeated structured XML element payload {k}</summary></entry>",
            m = i % 19,
            k = i % 7
        )
        .unwrap();
    }
    let xml_corpus = xml_str.into_bytes();

    for (name, corpus) in [
        ("json", &json_corpus),
        ("prose", &prose_corpus),
        ("xml", &xml_corpus),
    ] {
        let size_l9 = deflate_compress(corpus, Level::L9).len();
        let size_l10 = deflate_compress(corpus, Level::L10).len();
        let size_l11 = deflate_compress(corpus, Level::L11).len();
        let size_l12 = deflate_compress(corpus, Level::L12).len();

        assert!(
            size_l10 <= size_l9,
            "{name}: L10 ({size_l10}) must be <= L9 ({size_l9})"
        );
        assert!(
            size_l11 <= size_l9,
            "{name}: L11 ({size_l11}) must be <= L9 ({size_l9})"
        );
        assert!(
            size_l12 <= size_l9,
            "{name}: L12 ({size_l12}) must be <= L9 ({size_l9})"
        );
        assert!(
            size_l12 < size_l9,
            "{name}: L12 ({size_l12}) should strictly beat L9 ({size_l9})"
        );
    }
}

#[test]
fn gzip_header_metadata_roundtrip_bounds_and_validation() {
    let payload = b"RFC 1952 GzipHeader metadata roundtrip test payload! ".repeat(50);

    let def = GzipHeader::default();
    assert_eq!(def.mtime, 0);
    assert_eq!(def.os, 0xFF);
    assert_eq!(def.xfl, 0);
    assert!(!def.header_crc);
    let gz_def = gzip_compress_with_header(&payload, Level::DEFAULT, &def);
    let (parsed_def, hdr_len_def) = gzip_parse_header(&gz_def).unwrap();
    assert_eq!(hdr_len_def, 10);
    assert_eq!(parsed_def, def);

    let rich = GzipHeader {
        mtime: 0x1234_5678,
        os: 3,
        xfl: 2,
        extra: Some(vec![0xAB, 0xCD, 0x02, 0x00, 0xEE, 0xFF]),
        name: Some(b"caf\xe9-report.txt".to_vec()),
        comment: Some(b"r\xe9sum\xe9 archive member".to_vec()),
        header_crc: true,
    };

    let bound = gzip_compress_bound_with_header(payload.len(), &rich);
    assert_eq!(
        gzip_compress_bound_with_header(usize::MAX, &rich),
        usize::MAX
    );
    let gz_rich = gzip_compress_with_header(&payload, Level::BEST, &rich);
    assert!(gz_rich.len() <= bound);

    let (parsed_rich, hdr_len) = gzip_parse_header(&gz_rich).unwrap();
    assert_eq!(parsed_rich, rich);
    assert_eq!(
        gzip_parse_header(&gz_rich[..hdr_len]).unwrap(),
        (rich.clone(), hdr_len)
    );

    let mut exact = vec![0u8; gz_rich.len()];
    assert_eq!(
        gzip_compress_into_with_header(&payload, &mut exact, Level::BEST, &rich),
        Ok(gz_rich.len())
    );
    assert_eq!(exact, gz_rich);

    let mut comp = Compressor::new(Level::BEST);
    assert_eq!(comp.gzip_compress_with_header(&payload, &rich), gz_rich);
    exact.fill(0);
    assert_eq!(
        comp.gzip_compress_into_with_header(&payload, &mut exact, &rich),
        Ok(gz_rich.len())
    );
    assert_eq!(exact, gz_rich);

    for short_len in [0, 5, 10, hdr_len - 1, gz_rich.len() - 1] {
        let mut short = vec![0u8; short_len];
        assert_eq!(
            gzip_compress_into_with_header(&payload, &mut short, Level::BEST, &rich),
            Err(Error::InsufficientSpace),
            "short_len={short_len}"
        );
    }

    let mut out = vec![0u8; payload.len()];
    let (dec_res, dec_hdr) = gzip_decompress_with_header(&gz_rich, &mut out).unwrap();
    assert_eq!(dec_res.bytes_read, gz_rich.len());
    assert_eq!(dec_res.bytes_written, payload.len());
    assert_eq!(out, payload);
    assert_eq!(dec_hdr, rich);

    let (vec_out, vec_hdr) = gzip_decompress_vec_with_header(&gz_rich, payload.len()).unwrap();
    assert_eq!(vec_out, payload);
    assert_eq!(vec_hdr, rich);

    let mut decompressor = Decompressor::new();
    out.fill(0);
    let (_, reuse_hdr) = decompressor
        .gzip_decompress_with_header(&gz_rich, &mut out)
        .unwrap();
    assert_eq!(reuse_hdr, rich);

    for idx in 0..hdr_len {
        let mut tampered = gz_rich.clone();
        tampered[idx] ^= 0x01;
        assert_eq!(
            gzip_parse_header(&tampered),
            Err(Error::BadData),
            "tampered header byte {idx}"
        );
        assert_eq!(
            gzip_decompress_with_header(&tampered, &mut out),
            Err(Error::BadData),
            "tampered decompress byte {idx}"
        );
    }

    let nul_hdr = GzipHeader {
        name: Some(b"clean.bin\0ignored".to_vec()),
        comment: Some(b"note\0ignored".to_vec()),
        extra: Some(Vec::new()),
        header_crc: true,
        ..GzipHeader::default()
    };
    let gz_nul = gzip_compress_with_header(b"ok", Level::L1, &nul_hdr);
    let (decoded_payload, parsed_nul) = gzip_decompress_vec_with_header(&gz_nul, 16).unwrap();
    assert_eq!(decoded_payload, b"ok");
    assert_eq!(parsed_nul.name.as_deref(), Some(&b"clean.bin"[..]));
    assert_eq!(parsed_nul.comment.as_deref(), Some(&b"note"[..]));
    assert_eq!(parsed_nul.extra.as_deref(), Some(&b""[..]));
}
