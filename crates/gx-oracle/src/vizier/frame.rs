//! `gx-oracle::vizier::frame`: the persistent batch transport
//! ([docs/compliance.md](../../../../docs/compliance.md#the-engine-neutral-compliance-suite)).
//!
//! The runner opens with `MTCB 2`; the adapter answers `READY 2 N` and N bytes
//! of capability metadata. Each `CASE ID N` frame carries N bytes of case text
//! and gets one `RESULT ID CODE N` frame back. Every payload is followed by a
//! line feed that its count leaves out. Header lines and payloads are bounded
//! before anything is allocated for them; a clean end of input between frames
//! ends the session.

use super::{Code, text::MAX_CASE_BYTES};
use std::io::{self, BufRead, Read, Write};

/// The longest header line read, its line feed included.
const MAX_HEADER: u64 = 64;

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// One header line without its line feed; `None` at a clean end of input.
fn header(r: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    r.by_ref().take(MAX_HEADER).read_until(b'\n', &mut buf)?;
    if buf.is_empty() {
        return Ok(None);
    }
    if buf.pop() != Some(b'\n') {
        return Err(bad("a header line over its bound or cut short"));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| bad("a header that is not UTF-8"))
}

/// Exactly `n` payload bytes and the line feed after them.
fn payload(r: &mut impl BufRead, n: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; n + 1];
    r.read_exact(&mut buf)?;
    if buf.pop() != Some(b'\n') {
        return Err(bad("a payload without its trailing line feed"));
    }
    Ok(buf)
}

/// Runs one batch session: `run` answers each case with a code and the bytes
/// to return (an observation, or one diagnostic line).
pub fn serve(
    r: &mut impl BufRead,
    w: &mut impl Write,
    metadata: &str,
    mut run: impl FnMut(&[u8]) -> (Code, Vec<u8>),
) -> io::Result<()> {
    match header(r)?.as_deref() {
        Some("MTCB 2") => {}
        other => return Err(bad(format!("expected `MTCB 2`, got {other:?}"))),
    }
    writeln!(w, "READY 2 {}\n{metadata}", metadata.len())?;
    w.flush()?;
    while let Some(line) = header(r)? {
        let mut f = line.split(' ');
        let (Some("CASE"), Some(id), Some(n), None) = (f.next(), f.next(), f.next(), f.next())
        else {
            return Err(bad(format!("expected a CASE frame, got {line:?}")));
        };
        let id: u64 = id.parse().map_err(|_| bad("a request id"))?;
        let n: usize = n.parse().map_err(|_| bad("a byte count"))?;
        if n > MAX_CASE_BYTES {
            return Err(bad(format!("a case of {n} bytes")));
        }
        let body = payload(r, n)?;
        let (code, out) = run(&body);
        writeln!(w, "RESULT {id} {} {}", code as u8, out.len())?;
        w.write_all(&out)?;
        w.write_all(b"\n")?;
        w.flush()?;
    }
    Ok(())
}
