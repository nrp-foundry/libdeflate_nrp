//! End-user example comparing compression levels `1`, `6`, `9`, and `12` and demonstrating
//! RFC 1952 [`GzipHeader`] metadata compression, inspection, and decompression.
//!
//! ```sh
//! cargo run --release --example gzip_and_levels
//! ```

use libdeflate_nrp::{
    Compressor, GzipHeader, Level, deflate_compress, deflate_decompress_vec,
    gzip_compress_bound_with_header, gzip_compress_with_header, gzip_decompress_with_header,
    gzip_parse_header,
};

fn build_structured_payload() -> Vec<u8> {
    let mut out = Vec::with_capacity(64 * 1024);
    for id in 0..450u32 {
        let tier = match id % 4 {
            0 => "standard",
            1 => "priority",
            2 => "archival",
            _ => "realtime",
        };
        let region = match id % 3 {
            0 => "ap-southeast-2",
            1 => "eu-central-1",
            _ => "us-east-1",
        };
        let record = format!(
            "{{\"id\":{id},\"service\":\"telemetry-ingest\",\"tier\":\"{tier}\",\
             \"region\":\"{region}\",\"active\":true,\"window_bytes\":32768,\
             \"checksum\":\"ieee-crc32\"}}\n"
        );
        out.extend_from_slice(record.as_bytes());
    }
    out
}

fn main() {
    let payload = build_structured_payload();
    println!("Structured payload: {} bytes\n", payload.len());

    println!("Level | Strategy                         | Deflate Size | Ratio");
    println!("------+----------------------------------+--------------+-------");
    let levels = [
        (Level::L1, "Fast two-way hash table"),
        (Level::L6, "Default lazy hash chains"),
        (Level::L9, "Deep two-step lazy hash chains"),
        (Level::L12, "Near-optimal iterative forward DP"),
    ];

    let mut prev_len = usize::MAX;
    for (level, description) in levels {
        let compressed = deflate_compress(&payload, level);
        let decoded = deflate_decompress_vec(&compressed, payload.len()).unwrap();
        assert_eq!(decoded, payload);
        assert!(compressed.len() <= prev_len);
        prev_len = compressed.len();

        let ratio = 100.0 * compressed.len() as f64 / payload.len() as f64;
        println!(
            "{:>5} | {:<32} | {:>7} B    | {:>5.2}%",
            level.get(),
            description,
            compressed.len(),
            ratio
        );
    }

    // Build an RFC 1952 gzip member with full header metadata and 16-bit FHCRC.
    let header = GzipHeader {
        mtime: 1_763_900_000,
        os: 3,  // Unix
        xfl: 2, // maximum compression
        extra: Some(b"NR\x04\x00v0.3".to_vec()),
        name: Some(b"telemetry.jsonl".to_vec()),
        comment: Some(b"Near-optimal level 12 archive with FHCRC".to_vec()),
        header_crc: true,
    };

    let bound = gzip_compress_bound_with_header(payload.len(), &header);
    let gz = gzip_compress_with_header(&payload, Level::BEST, &header);
    assert!(gz.len() <= bound);

    // Reusable Compressor writing directly into a caller-provided slice produces identical bytes.
    let mut compressor = Compressor::new(Level::BEST);
    let mut slice_buf = vec![0u8; bound];
    let written = compressor
        .gzip_compress_into_with_header(&payload, &mut slice_buf, &header)
        .unwrap();
    assert_eq!(&slice_buf[..written], gz.as_slice());

    // Inspect the header without decompressing the body.
    let (parsed_only, header_bytes) = gzip_parse_header(&gz).unwrap();
    assert_eq!(parsed_only, header);

    // Decompress the full member and verify FHCRC, CRC32, ISIZE, and header metadata.
    let mut restored = vec![0u8; payload.len()];
    let (decompressed, decoded_header) = gzip_decompress_with_header(&gz, &mut restored).unwrap();
    assert_eq!(decompressed.bytes_read, gz.len());
    assert_eq!(decompressed.bytes_written, payload.len());
    assert_eq!(restored, payload);
    assert_eq!(decoded_header, header);

    println!("\nRFC 1952 Gzip Member:");
    println!(
        "  Total size:   {} bytes (header: {} bytes, bound: {} bytes)",
        gz.len(),
        header_bytes,
        bound
    );
    println!(
        "  File name:    {}",
        core::str::from_utf8(decoded_header.name.as_deref().unwrap()).unwrap()
    );
    println!(
        "  Comment:      {}",
        core::str::from_utf8(decoded_header.comment.as_deref().unwrap()).unwrap()
    );
    println!(
        "  MTIME / OS:   {} / {} (FHCRC verified: {})",
        decoded_header.mtime, decoded_header.os, decoded_header.header_crc
    );
}
