//! Output sink for [`super::Trainer`]: raw file, streaming zstd file, or buffer.

use std::fs::File;
use std::io::Write;

use gx_log::train::ZstdWriter;

/// Where a [`super::Trainer`] writes completed game frames: directly to a file
/// (zstd-compressed for `.zst` paths, raw otherwise) or into an in-memory
/// buffer for parallel seed workers (`pair --jobs`).
pub(super) enum Sink {
    File(File),
    Zstd(ZstdWriter<File>),
    Buf(Vec<u8>),
}

impl Sink {
    pub(super) fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Sink::File(f) => f.write_all(data),
            Sink::Zstd(z) => z.write_all(data),
            Sink::Buf(b) => {
                b.extend_from_slice(data);
                Ok(())
            }
        }
    }

    pub(super) fn finish(self) -> std::io::Result<()> {
        match self {
            Sink::File(mut f) => f.flush(),
            Sink::Zstd(z) => z.finish().and_then(|mut f| f.flush()),
            Sink::Buf(_) => Ok(()),
        }
    }
}
