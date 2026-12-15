//! Native zstd framing for `gxtrain/1` corpora at rest (`.gxtrain.zst`).

use std::borrow::Cow;
use std::io::{self, Write};

use super::Refused;

/// Standard zstd frame magic (RFC 8878), used for `.gxtrain.zst` files at rest.
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// Default zstd compression level for `.gxtrain.zst` files.
pub const ZSTD_LEVEL: i32 = 3;

/// Whether `bytes` begins with a standard zstd frame header.
pub fn is_zstd(bytes: &[u8]) -> bool {
    bytes.starts_with(&ZSTD_MAGIC)
}

/// Compresses raw `gxtrain/1` bytes into a single standard zstd frame at [`ZSTD_LEVEL`].
pub fn compress(raw: &[u8]) -> io::Result<Vec<u8>> {
    zstd::stream::encode_all(raw, ZSTD_LEVEL)
}

/// Returns `bytes` borrowed when raw, or decompressed when framed with zstd.
/// A malformed or truncated zstd stream is refused as [`Refused::Format`].
pub fn decompress(bytes: &[u8]) -> Result<Cow<'_, [u8]>, Refused> {
    if !is_zstd(bytes) {
        return Ok(Cow::Borrowed(bytes));
    }
    zstd::stream::decode_all(bytes)
        .map(Cow::Owned)
        .map_err(|_| Refused::Format)
}

/// Streaming deterministic zstd writer for `.gxtrain.zst` files at rest.
///
/// Always uses single-threaded encoding at [`ZSTD_LEVEL`] so identical input
/// byte streams produce bit-for-bit identical `.gxtrain.zst` outputs.
pub struct ZstdWriter<W: Write>(zstd::stream::Encoder<'static, W>);

impl<W: Write> ZstdWriter<W> {
    /// Opens a zstd encoder over `inner` at [`ZSTD_LEVEL`].
    pub fn new(inner: W) -> io::Result<Self> {
        Ok(Self(zstd::stream::Encoder::new(inner, ZSTD_LEVEL)?))
    }

    /// Flushes and finalises the zstd frame, returning the inner writer.
    pub fn finish(self) -> io::Result<W> {
        self.0.finish()
    }
}

impl<W: Write> Write for ZstdWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
