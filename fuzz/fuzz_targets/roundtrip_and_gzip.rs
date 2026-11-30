#![no_main]
#![forbid(unsafe_code)]

use libdeflate_nrp::{
    Compressor, GzipHeader, Level, deflate_compress, deflate_compress_bound, deflate_decompress_vec,
    gzip_compress_bound_with_header, gzip_compress_with_header, gzip_decompress_vec_with_header,
    gzip_parse_header, zlib_compress, zlib_compress_bound, zlib_decompress_vec,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 8 {
        return;
    }
    let level = Level::new(data[0] % 13).unwrap();
    let mode = data[1] % 4;
    let flags = data[2];
    let payload = &data[8..];

    match mode {
        0 => {
            let compressed = deflate_compress(payload, level);
            assert!(compressed.len() <= deflate_compress_bound(payload.len()));
            let decoded = deflate_decompress_vec(&compressed, payload.len()).unwrap();
            assert_eq!(decoded, payload);
        }
        1 => {
            let compressed = zlib_compress(payload, level);
            assert!(compressed.len() <= zlib_compress_bound(payload.len()));
            let decoded = zlib_decompress_vec(&compressed, payload.len()).unwrap();
            assert_eq!(decoded, payload);
        }
        _ => {
            let split = payload.len().min(usize::from(data[3]) % 32);
            let header = GzipHeader {
                mtime: u32::from_le_bytes([data[4], data[5], data[6], data[7]]),
                os: data[2],
                xfl: data[3] & 0x06,
                extra: (flags & 1 != 0).then(|| payload[..split].to_vec()),
                name: (flags & 2 != 0).then(|| {
                    payload[..split]
                        .iter()
                        .copied()
                        .filter(|&b| b != 0)
                        .collect()
                }),
                comment: (flags & 4 != 0).then(|| {
                    payload[..split]
                        .iter()
                        .copied()
                        .filter(|&b| b != 0)
                        .collect()
                }),
                header_crc: flags & 8 != 0,
            };
            let compressed = if mode == 2 {
                gzip_compress_with_header(payload, level, &header)
            } else {
                Compressor::new(level).gzip_compress_with_header(payload, &header)
            };
            assert!(compressed.len() <= gzip_compress_bound_with_header(payload.len(), &header));
            let (parsed, hdr_len) = gzip_parse_header(&compressed).unwrap();
            assert!(hdr_len >= 10);
            assert_eq!(parsed, header);
            let (decoded, parsed2) =
                gzip_decompress_vec_with_header(&compressed, payload.len()).unwrap();
            assert_eq!(decoded, payload);
            assert_eq!(parsed2, header);
        }
    }
});
