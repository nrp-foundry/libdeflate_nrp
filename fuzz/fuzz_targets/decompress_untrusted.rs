#![no_main]
#![forbid(unsafe_code)]

use libdeflate_nrp::{
    Decompressor, deflate_decompress_vec, gzip_decompress_vec, gzip_decompress_vec_with_header,
    gzip_parse_header, zlib_decompress_vec,
};
use libfuzzer_sys::fuzz_target;

const MAX_OUT: usize = 64 * 1024;

fuzz_target!(|data: &[u8]| {
    let mut dec = Decompressor::new();
    let mut small = [0u8; 256];

    let _ = deflate_decompress_vec(data, MAX_OUT);
    let _ = zlib_decompress_vec(data, MAX_OUT);
    let _ = gzip_decompress_vec(data, MAX_OUT);
    let _ = gzip_parse_header(data);
    let _ = gzip_decompress_vec_with_header(data, MAX_OUT);

    let _ = dec.deflate_decompress(data, &mut small);
    let _ = dec.zlib_decompress(data, &mut small);
    let _ = dec.gzip_decompress(data, &mut small);
    let _ = dec.gzip_decompress_with_header(data, &mut small);
});
