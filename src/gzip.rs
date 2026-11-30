//! RFC 1952 gzip member header metadata and parsing.

use alloc::vec::Vec;

use crate::{Error, crc32};

pub(crate) const MIN_GZIP_HEADER: usize = 10;
pub(crate) const GZIP_TRAILER: usize = 8;
pub(crate) const FLG_FHCRC: u8 = 0x02;
pub(crate) const FLG_FEXTRA: u8 = 0x04;
pub(crate) const FLG_FNAME: u8 = 0x08;
pub(crate) const FLG_FCOMMENT: u8 = 0x10;
const FLG_RESERVED: u8 = 0xE0;

/// Metadata from an RFC 1952 gzip member header.
///
/// Used with [`gzip_compress_with_header`](crate::gzip_compress_with_header),
/// [`gzip_compress_into_with_header`](crate::gzip_compress_into_with_header),
/// [`gzip_parse_header`], and [`gzip_decompress_with_header`](crate::gzip_decompress_with_header)
/// to read and write optional `FEXTRA`, `FNAME`, `FCOMMENT`, and `FHCRC` fields alongside the
/// `MTIME`, `XFL`, and `OS` header bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GzipHeader {
    /// Modification time in seconds since the Unix epoch (`MTIME`), or `0` if none is recorded.
    pub mtime: u32,
    /// Operating system / filesystem identifier (`OS`, e.g., `3` for Unix or `0xFF` for unknown).
    pub os: u8,
    /// Compressor-specific extra flags (`XFL`, e.g., `2` for slowest/best, `4` for fastest, `0`
    /// otherwise).
    pub xfl: u8,
    /// Optional binary extra field (`FEXTRA`), truncated to `u16::MAX` bytes if longer when
    /// encoding.
    pub extra: Option<Vec<u8>>,
    /// Optional original file name (`FNAME`), stored in ISO 8859-1 (Latin-1) without a trailing
    /// NUL byte; serialized with a terminating `0x00` byte (truncating at any interior `0x00`).
    pub name: Option<Vec<u8>>,
    /// Optional member comment (`FCOMMENT`), stored in ISO 8859-1 (Latin-1) without a trailing
    /// NUL byte; serialized with a terminating `0x00` byte (truncating at any interior `0x00`).
    pub comment: Option<Vec<u8>>,
    /// Whether the header includes a 16-bit header CRC (`FHCRC`), computed as the low 16 bits of
    /// the IEEE CRC-32 over all preceding header bytes.
    pub header_crc: bool,
}

impl Default for GzipHeader {
    fn default() -> Self {
        Self {
            mtime: 0,
            os: 0xFF,
            xfl: 0,
            extra: None,
            name: None,
            comment: None,
            header_crc: false,
        }
    }
}

impl GzipHeader {
    /// Additional bytes beyond the fixed 10-byte RFC 1952 header required to encode this header.
    #[inline]
    pub(crate) fn extra_encoded_len(&self) -> usize {
        let mut add = 0usize;
        if let Some(extra) = &self.extra {
            add = add.saturating_add(2 + extra.len().min(u16::MAX as usize));
        }
        if let Some(name) = &self.name {
            let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            add = add.saturating_add(len + 1);
        }
        if let Some(comment) = &self.comment {
            let len = comment
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(comment.len());
            add = add.saturating_add(len + 1);
        }
        if self.header_crc {
            add = add.saturating_add(2);
        }
        add
    }
}

/// Validates and skips an RFC 1952 gzip header at the start of `input` with zero heap
/// allocations, returning the byte offset immediately after the header.
pub(crate) fn skip_gzip_header(input: &[u8]) -> Result<usize, Error> {
    if input.len() < MIN_GZIP_HEADER {
        return Err(Error::BadData);
    }
    if input[0] != 0x1F || input[1] != 0x8B || input[2] != 8 {
        return Err(Error::BadData);
    }
    let flg = input[3];
    if flg & FLG_RESERVED != 0 {
        return Err(Error::BadData);
    }

    let mut pos = MIN_GZIP_HEADER;
    if flg & FLG_FEXTRA != 0 {
        let len_bytes = input.get(pos..pos + 2).ok_or(Error::BadData)?;
        let xlen = usize::from(u16::from_le_bytes([len_bytes[0], len_bytes[1]]));
        pos += 2;
        if xlen > input.len().saturating_sub(pos) {
            return Err(Error::BadData);
        }
        pos += xlen;
    }
    if flg & FLG_FNAME != 0 {
        let nul = input
            .get(pos..)
            .ok_or(Error::BadData)?
            .iter()
            .position(|&b| b == 0)
            .ok_or(Error::BadData)?;
        pos += nul + 1;
    }
    if flg & FLG_FCOMMENT != 0 {
        let nul = input
            .get(pos..)
            .ok_or(Error::BadData)?
            .iter()
            .position(|&b| b == 0)
            .ok_or(Error::BadData)?;
        pos += nul + 1;
    }
    if flg & FLG_FHCRC != 0 {
        let crc_bytes = input.get(pos..pos + 2).ok_or(Error::BadData)?;
        let expected_hcrc = u16::from_le_bytes([crc_bytes[0], crc_bytes[1]]);
        let actual_hcrc = crc32(&input[..pos]) as u16;
        if actual_hcrc != expected_hcrc {
            return Err(Error::BadData);
        }
        pos += 2;
    }
    Ok(pos)
}

/// Parses the RFC 1952 gzip member header at the start of `input`, returning the decoded
/// [`GzipHeader`] metadata and the number of header bytes consumed.
///
/// If `FLG.FHCRC` is set, the 16-bit header CRC is verified against the low 16 bits of the IEEE
/// CRC-32 over all preceding header bytes.
///
/// # Errors
///
/// [`Error::BadData`] if `input` is shorter than a complete gzip header, does not begin with the
/// gzip magic bytes (`0x1F 0x8B`) and DEFLATE method (`8`), sets reserved `FLG` bits, truncates
/// an optional header field, or fails `FHCRC` verification.
pub fn gzip_parse_header(input: &[u8]) -> Result<(GzipHeader, usize), Error> {
    if input.len() < MIN_GZIP_HEADER {
        return Err(Error::BadData);
    }
    if input[0] != 0x1F || input[1] != 0x8B || input[2] != 8 {
        return Err(Error::BadData);
    }
    let flg = input[3];
    if flg & FLG_RESERVED != 0 {
        return Err(Error::BadData);
    }

    let mtime = u32::from_le_bytes([input[4], input[5], input[6], input[7]]);
    let xfl = input[8];
    let os = input[9];
    let mut pos = MIN_GZIP_HEADER;

    let extra = if flg & FLG_FEXTRA != 0 {
        let len_bytes = input.get(pos..pos + 2).ok_or(Error::BadData)?;
        let xlen = usize::from(u16::from_le_bytes([len_bytes[0], len_bytes[1]]));
        pos += 2;
        let data = input.get(pos..pos + xlen).ok_or(Error::BadData)?;
        pos += xlen;
        Some(data.to_vec())
    } else {
        None
    };

    let name = if flg & FLG_FNAME != 0 {
        let rest = input.get(pos..).ok_or(Error::BadData)?;
        let nul = rest.iter().position(|&b| b == 0).ok_or(Error::BadData)?;
        let data = rest[..nul].to_vec();
        pos += nul + 1;
        Some(data)
    } else {
        None
    };

    let comment = if flg & FLG_FCOMMENT != 0 {
        let rest = input.get(pos..).ok_or(Error::BadData)?;
        let nul = rest.iter().position(|&b| b == 0).ok_or(Error::BadData)?;
        let data = rest[..nul].to_vec();
        pos += nul + 1;
        Some(data)
    } else {
        None
    };

    let header_crc = flg & FLG_FHCRC != 0;
    if header_crc {
        let crc_bytes = input.get(pos..pos + 2).ok_or(Error::BadData)?;
        let expected_hcrc = u16::from_le_bytes([crc_bytes[0], crc_bytes[1]]);
        let actual_hcrc = crc32(&input[..pos]) as u16;
        if actual_hcrc != expected_hcrc {
            return Err(Error::BadData);
        }
        pos += 2;
    }

    Ok((
        GzipHeader {
            mtime,
            os,
            xfl,
            extra,
            name,
            comment,
            header_crc,
        },
        pos,
    ))
}
