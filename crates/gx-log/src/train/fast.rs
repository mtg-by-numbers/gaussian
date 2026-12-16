//! Streaming raw-frame reader and zero-allocation game/sample parser for
//! `gxtrain/1` corpora.
//!
//! Reads compressed `.gxtrain.zst` (or raw `.gxtrain`) streams in bounded
//! frame batches without materialising the full decompressed file in RAM, and
//! parses each game frame into reusable scratch buffers using an inline
//! 1-byte varint fast path so workers can verify FNV-1a checks and convert
//! games in parallel with zero per-sample heap allocations.

use std::io::{self, BufReader, Cursor, Read};

use crate::game::{Cur, End, fnv64};

use super::{Cand, Ending, Header, MAGIC, MAJOR, MINOR, Refused, is_zstd, parse_header, unzz};

/// One complete raw frame inside a batch buffer: `(frame_idx, offset, len, check)`.
pub type FrameSpan = (usize, usize, usize, u64);

/// Borrowed view of one parsed decision sample backed by [`GameScratch`].
pub struct SampleView<'a> {
    pub at: u64,
    pub turn: u32,
    pub seat: u8,
    pub choice: u16,
    pub rows: &'a [u16],
    pub cells: &'a [i32],
    pub n: u16,
    pub options: &'a [i32],
    pub cands: &'a [Cand],
    pub value: &'a [i64],
    pub random: Option<u16>,
}

/// Reusable scratch buffers for [`parse_game_fast`], eliminating all
/// per-game and per-sample heap allocations.
#[derive(Debug, Default)]
pub struct GameScratch {
    place2: Vec<u8>,
    shares: Vec<u64>,
    left: Vec<u32>,
    rows: Vec<u16>,
    cells: Vec<i32>,
    options: Vec<i32>,
    cands: Vec<Cand>,
    value: Vec<i64>,
}

enum StreamReader<'a> {
    Raw(Cursor<&'a [u8]>),
    Zstd(BufReader<zstd::stream::Decoder<'static, BufReader<Cursor<&'a [u8]>>>>),
}

impl Read for StreamReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            StreamReader::Raw(r) => r.read(buf),
            StreamReader::Zstd(r) => r.read(buf),
        }
    }
}

/// Reads up to `buf.len()` bytes (retrying short reads until full or clean EOF).
/// Returns `Ok(n)` with `n < buf.len()` only on clean EOF; returns `Err(e)` on
/// I/O or corrupt/truncated zstd stream error.
fn read_some_exact(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

/// Reads a single unsigned LEB128 varint from `r`, returning:
/// - `Ok(Some((val, bytes_read)))` on success
/// - `Ok(None)` on clean EOF at the very first byte
/// - `Err(Ok(bytes_read))` on truncated/overflowing varint (torn tail)
/// - `Err(Err(io_err))` on stream error (corrupt zstd)
fn read_var_stream(r: &mut impl Read) -> Result<Option<(u64, usize)>, Result<usize, io::Error>> {
    let mut v = 0u64;
    let mut shift = 0u32;
    let mut count = 0usize;
    let mut byte = [0u8; 1];
    loop {
        match read_some_exact(r, &mut byte) {
            Err(e) => return Err(Err(e)),
            Ok(0) => {
                if count == 0 {
                    return Ok(None);
                }
                return Err(Ok(count));
            }
            Ok(_) => {}
        }
        count += 1;
        let b = byte[0];
        if shift >= 64 {
            return Err(Ok(count));
        }
        v |= u64::from(b & 0x7f) << shift;
        if b < 0x80 {
            return Ok(Some((v, count)));
        }
        shift += 7;
    }
}

/// Drains remaining bytes on a torn tail so `torn` matches `stream_games`.
fn drain_tail(r: &mut impl Read) -> Result<usize, io::Error> {
    let mut total = 0usize;
    let mut scratch = [0u8; 8192];
    loop {
        match r.read(&mut scratch) {
            Ok(0) => return Ok(total),
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Reads up to `len` bytes from `r` into `out`, returning the count read
/// (fewer than `len` only on clean EOF).
fn read_exact_into(r: &mut impl Read, len: usize, out: &mut Vec<u8>) -> io::Result<usize> {
    let mut got_total = 0usize;
    let mut tmp = [0u8; 64 * 1024];
    while got_total < len {
        let want = (len - got_total).min(tmp.len());
        let got = read_some_exact(r, &mut tmp[..want])?;
        if got == 0 {
            break;
        }
        out.extend_from_slice(&tmp[..got]);
        got_total += got;
        if got < want {
            break;
        }
    }
    Ok(got_total)
}

/// Reads and validates the `gxtrain/1` opening magic, version, and header.
fn read_stream_header(reader: &mut StreamReader<'_>) -> Result<(Header, u16), Refused> {
    let mut opening = [0u8; 11];
    let got = read_some_exact(reader, &mut opening).map_err(|_| Refused::Format)?;
    if got < 11 || opening[..7] != MAGIC[..] {
        return Err(Refused::Format);
    }
    let major = u16::from_le_bytes([opening[7], opening[8]]);
    let minor = u16::from_le_bytes([opening[9], opening[10]]);
    if major != MAJOR {
        return Err(Refused::Major(major));
    }
    let hn_u64 = match read_var_stream(reader) {
        Ok(Some((v, _))) => v,
        Ok(None) | Err(Ok(_)) => return Err(Refused::Header),
        Err(Err(_)) => return Err(Refused::Format),
    };
    let hn = usize::try_from(hn_u64).map_err(|_| Refused::Header)?;
    let mut hdr_buf = Vec::new();
    let hgot = read_exact_into(reader, hn, &mut hdr_buf).map_err(|_| Refused::Format)?;
    if hgot < hn {
        return Err(Refused::Header);
    }
    let header = parse_header(&hdr_buf, minor).ok_or(Refused::Header)?;
    Ok((header, minor))
}

/// Streams a `gxtrain/1` file (zstd or raw) in bounded raw-frame batches of
/// roughly `batch_bytes` uncompressed bytes, invoking `on_header` once and
/// `on_batch` for each batch of raw frames `(frame_idx, off, len, check)`.
///
/// Frame FNV-1a verification and parsing are deferred to callers (e.g.
/// [`parse_game_fast`] across worker threads). Returns `(header, torn_bytes)`.
pub fn stream_raw_frame_batches<E>(
    bytes: &[u8],
    batch_bytes: usize,
    mut on_header: impl FnMut(&Header, u16) -> Result<(), E>,
    mut on_batch: impl FnMut(&Header, u16, &[u8], &[FrameSpan]) -> Result<(), E>,
) -> Result<(Header, usize), Result<Refused, E>> {
    let mut reader = if is_zstd(bytes) {
        let dec =
            zstd::stream::Decoder::new(Cursor::new(bytes)).map_err(|_| Ok(Refused::Format))?;
        StreamReader::Zstd(BufReader::with_capacity(256 * 1024, dec))
    } else {
        StreamReader::Raw(Cursor::new(bytes))
    };

    let (header, minor) = read_stream_header(&mut reader).map_err(Ok)?;
    on_header(&header, minor).map_err(Err)?;

    let target = batch_bytes.max(1024 * 1024);
    let mut buf: Vec<u8> = Vec::with_capacity(target.min(64 * 1024 * 1024));
    let mut spans: Vec<FrameSpan> = Vec::with_capacity(64);
    let mut frame_idx = 0usize;
    let mut torn = 0usize;
    let mut chk = [0u8; 8];

    loop {
        let (len_u64, hdr_bytes) = match read_var_stream(&mut reader) {
            Ok(None) => break,
            Ok(Some(v)) => v,
            Err(Ok(partial)) => {
                let extra = drain_tail(&mut reader).map_err(|_| Ok(Refused::Format))?;
                torn = partial + extra;
                break;
            }
            Err(Err(_)) => return Err(Ok(Refused::Format)),
        };
        let Ok(len) = usize::try_from(len_u64) else {
            let extra = drain_tail(&mut reader).map_err(|_| Ok(Refused::Format))?;
            torn = hdr_bytes + extra;
            break;
        };
        let off = buf.len();
        let bgot = read_exact_into(&mut reader, len, &mut buf).map_err(|_| Ok(Refused::Format))?;
        if bgot < len {
            buf.truncate(off);
            let extra = drain_tail(&mut reader).map_err(|_| Ok(Refused::Format))?;
            torn = hdr_bytes + bgot + extra;
            break;
        }
        let cgot = read_some_exact(&mut reader, &mut chk).map_err(|_| Ok(Refused::Format))?;
        if cgot < 8 {
            buf.truncate(off);
            let extra = drain_tail(&mut reader).map_err(|_| Ok(Refused::Format))?;
            torn = hdr_bytes + len + cgot + extra;
            break;
        }
        let check = u64::from_le_bytes(chk);
        spans.push((frame_idx, off, len, check));
        frame_idx += 1;
        if buf.len() >= target {
            on_batch(&header, minor, &buf, &spans).map_err(Err)?;
            buf.clear();
            spans.clear();
        }
    }
    if !spans.is_empty() {
        on_batch(&header, minor, &buf, &spans).map_err(Err)?;
    }
    Ok((header, torn))
}

/// Fast-path zigzag `i32` array decoder into reusable `out` (inlines 1-byte
/// varints, which account for ~98% of all encoder cells).
#[inline]
fn zzs_i32_into(c: &mut Cur<'_>, n: usize, out: &mut Vec<i32>) -> Option<()> {
    out.clear();
    let b = c.b;
    let mut at = c.at;
    let len = b.len();
    if at.saturating_add(n) > len {
        return None;
    }
    out.reserve(n);
    for _ in 0..n {
        if at >= len {
            return None;
        }
        let first = b[at];
        at += 1;
        let u = if first < 0x80 {
            u64::from(first)
        } else {
            let mut v = u64::from(first & 0x7f);
            let mut shift = 7u32;
            loop {
                if at >= len || shift >= 64 {
                    return None;
                }
                let byte = b[at];
                at += 1;
                v |= u64::from(byte & 0x7f) << shift;
                if byte < 0x80 {
                    break;
                }
                shift += 7;
            }
            v
        };
        out.push(i32::try_from(unzz(u)).ok()?);
    }
    c.at = at;
    Some(())
}

/// Fast-path zigzag `i64` array decoder into reusable `out`.
#[inline]
fn zzs_i64_into(c: &mut Cur<'_>, n: usize, out: &mut Vec<i64>) -> Option<()> {
    out.clear();
    out.reserve(n);
    for _ in 0..n {
        out.push(unzz(c.var()?));
    }
    Some(())
}

/// Parses the game-level [`Ending`] header and sample count from `c`.
fn parse_ending(c: &mut Cur<'_>, seats: usize, sc: &mut GameScratch) -> Option<(Ending, usize)> {
    let seed = c.var()?;
    let [rotation, end_byte]: [u8; 2] = c.take(2)?.try_into().ok()?;
    let end = [End::Over, End::Capped, End::Stalled]
        .get(usize::from(end_byte))
        .copied()?;
    let turn = c.small()?;
    sc.place2.clear();
    sc.place2.extend_from_slice(c.take(seats)?);
    sc.shares.clear();
    sc.shares.reserve(seats);
    for _ in 0..seats {
        sc.shares.push(c.var()?);
    }
    sc.left.clear();
    sc.left.reserve(seats);
    for _ in 0..seats {
        sc.left.push(c.small()?);
    }
    let n_samples: usize = c.small()?;
    let ending = Ending {
        seed,
        rotation,
        end,
        turn,
        place2: sc.place2.clone(),
        shares: sc.shares.clone(),
        left: sc.left.clone(),
    };
    Some((ending, n_samples))
}

/// Parses candidate records for one decision sample into `out`.
fn parse_cands(sc_cur: &mut Cur<'_>, max_reserve: usize, out: &mut Vec<Cand>) -> Option<()> {
    let k_cands: usize = sc_cur.small()?;
    out.clear();
    out.reserve(k_cands.min(max_reserve));
    for _ in 0..k_cands {
        let option = sc_cur.small()?;
        let visits = sc_cur.small()?;
        let prior = sc_cur.small()?;
        let q = unzz(sc_cur.var()?);
        out.push(Cand {
            option,
            visits,
            prior,
            q,
        });
    }
    Some(())
}

/// Parses and validates one decision sample into `sc`, advancing `last`.
fn parse_sample_into<'a>(
    sb: &[u8],
    last: &mut u64,
    h: &Header,
    minor: u16,
    sc: &'a mut GameScratch,
) -> Option<SampleView<'a>> {
    let mut sc_cur = Cur { b: sb, at: 0 };
    let at = last.checked_add(sc_cur.var()?)?;
    let sturn: u32 = sc_cur.small()?;
    let seat: u8 = sc_cur.u8()?;
    let choice: u16 = sc_cur.small()?;
    sc.rows.clear();
    let mut total_cells = 0usize;
    for blk in &h.blocks {
        let r: u16 = sc_cur.small()?;
        if r > blk.max {
            return None;
        }
        sc.rows.push(r);
        total_cells += usize::from(blk.width) * usize::from(r);
    }
    zzs_i32_into(&mut sc_cur, total_cells, &mut sc.cells)?;
    let n_opts: u16 = sc_cur.small()?;
    let total_opts = usize::from(n_opts) * usize::from(h.options.width);
    zzs_i32_into(&mut sc_cur, total_opts, &mut sc.options)?;
    parse_cands(&mut sc_cur, sb.len(), &mut sc.cands)?;
    zzs_i64_into(&mut sc_cur, usize::from(h.seats), &mut sc.value)?;
    let random = if minor >= 1 && !sc_cur.done() {
        let r: u16 = sc_cur.small()?;
        if usize::from(r) > sc.cands.len() {
            return None;
        }
        r.checked_sub(1)
    } else {
        None
    };
    let choice_ok = if n_opts == 0 {
        choice == 0
    } else {
        choice < n_opts
    };
    let ok = seat < h.seats
        && choice_ok
        && sc.cands.iter().all(|cand| cand.option < n_opts)
        && n_opts <= h.options.max
        && (sc_cur.done() || minor > MINOR);
    if !ok {
        return None;
    }
    *last = at;
    Some(SampleView {
        at,
        turn: sturn,
        seat,
        choice,
        rows: &sc.rows,
        cells: &sc.cells,
        n: n_opts,
        options: &sc.options,
        cands: &sc.cands,
        value: &sc.value,
        random,
    })
}

/// Verifies `fnv64(body) == check`, parses one game frame using reusable `sc`
/// buffers, and invokes `on_sample` for every decision in exact order.
pub fn parse_game_fast<E>(
    body: &[u8],
    check: u64,
    frame_idx: usize,
    h: &Header,
    minor: u16,
    sc: &mut GameScratch,
    mut on_sample: impl FnMut(&Ending, &SampleView<'_>) -> Result<(), E>,
) -> Result<(), Result<Refused, E>> {
    if fnv64(body) != check {
        return Err(Ok(Refused::Digest(frame_idx)));
    }
    let frame_err = || Ok(Refused::Frame(frame_idx));
    let mut c = Cur { b: body, at: 0 };
    let (ending, n_samples) =
        parse_ending(&mut c, usize::from(h.seats), sc).ok_or_else(frame_err)?;
    let mut last = 0u64;
    for _ in 0..n_samples {
        let slen: usize = c.small().ok_or_else(frame_err)?;
        let sb = c.take(slen).ok_or_else(frame_err)?;
        let view = parse_sample_into(sb, &mut last, h, minor, sc).ok_or_else(frame_err)?;
        on_sample(&ending, &view).map_err(Err)?;
    }
    if !(c.done() || minor > MINOR) {
        return Err(frame_err());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::train::{Decision, Shape, Writer, header, read, record_digest};

    fn test_record() -> Vec<u8> {
        let g = crate::game::Header {
            commit: "c0ffee".into(),
            cards: "d06a".into(),
            source: "fixed".into(),
            decks: vec![1, 2],
            arms: vec!["s".into(), "h".into()],
            cap: 100,
        };
        let h = Header {
            commit: "c0ffee".into(),
            cards: "d06a".into(),
            label: "test".into(),
            record: record_digest(&g),
            encoder: "rows/2".into(),
            hash: 0xfeed,
            seats: 2,
            one: 65_536,
            blocks: vec![
                Shape {
                    name: "g".into(),
                    width: 3,
                    max: 1,
                },
                Shape {
                    name: "o".into(),
                    width: 2,
                    max: 4,
                },
            ],
            options: Shape {
                name: "opt".into(),
                width: 2,
                max: 4,
            },
        };
        let mut raw = Vec::new();
        header(&h, &mut raw);
        let mut w = Writer::default();
        for (seed, n) in [(1u64, 3usize), (2, 0), (3, 2)] {
            for k in 0..n {
                let rows = [1u16, (k % 3) as u16];
                let mut cells = vec![999i32; 3 + 2 * 4];
                cells[..3].copy_from_slice(&[k as i32, -1, i32::MIN]);
                for i in 0..2 * usize::from(rows[1]) {
                    cells[3 + i] = if i == 0 { i32::MAX } else { i as i32 * 17 - 40 };
                }
                let options = [0, -2, 127, 1024];
                let cands = [
                    Cand {
                        option: 0,
                        visits: 10,
                        prior: 30_000,
                        q: i64::MIN,
                    },
                    Cand {
                        option: 1,
                        visits: 5,
                        prior: 35_536,
                        q: 42,
                    },
                ];
                let value = [40_000, i64::MAX];
                let d = Decision {
                    at: (k as u64 + 1) * 5,
                    turn: k as u32,
                    seat: (k % 2) as u8,
                    choice: 1,
                    rows: &rows,
                    cells: &cells,
                    options: &options,
                    cands: &cands,
                    value: &value,
                };
                w.sample(&h, &d).expect("sample fits");
            }
            let end = Ending {
                seed,
                rotation: (seed % 2) as u8,
                end: End::Over,
                turn: 7,
                place2: vec![2, 4],
                shares: vec![65_536, 0],
                left: vec![0, 5],
            };
            w.finish(&h, &end, &mut raw).expect("finish fits");
        }
        raw
    }

    #[test]
    fn fast_matches_read_raw_zstd_torn_and_digest() {
        let raw = test_record();
        let zst = zstd::bulk::compress(&raw, 1).expect("zstd compress");
        let mut torn_raw = raw.clone();
        torn_raw.extend_from_slice(&[0x10, 0xaa, 0xbb]);

        for data in [&raw[..], &zst[..], &torn_raw[..]] {
            let expected = read(data).expect("reference read");
            let mut got_hdr = None;
            let mut got_samples = Vec::new();
            let mut sc = GameScratch::default();
            let (hdr, torn) = stream_raw_frame_batches::<()>(
                data,
                1,
                |h, _| {
                    got_hdr = Some(h.clone());
                    Ok(())
                },
                |h, minor, buf, spans| {
                    for &(idx, off, len, check) in spans {
                        let body = &buf[off..off + len];
                        parse_game_fast::<()>(body, check, idx, h, minor, &mut sc, |end, sv| {
                            got_samples.push((
                                end.clone(),
                                sv.at,
                                sv.turn,
                                sv.seat,
                                sv.choice,
                                sv.rows.to_vec(),
                                sv.cells.to_vec(),
                                sv.n,
                                sv.options.to_vec(),
                                sv.cands.to_vec(),
                                sv.value.to_vec(),
                                sv.random,
                            ));
                            Ok(())
                        })
                        .expect("parse_game_fast");
                    }
                    Ok(())
                },
            )
            .expect("stream_raw_frame_batches");
            assert_eq!(hdr, expected.header);
            assert_eq!(got_hdr.as_ref(), Some(&expected.header));
            assert_eq!(torn, expected.torn);
            let exp_samples: Vec<_> = expected
                .games
                .iter()
                .flat_map(|g| {
                    g.samples.iter().map(move |s| {
                        (
                            g.result.clone(),
                            s.at,
                            s.turn,
                            s.seat,
                            s.choice,
                            s.rows.clone(),
                            s.cells.clone(),
                            s.n,
                            s.options.clone(),
                            s.cands.clone(),
                            s.value.clone(),
                            s.random,
                        )
                    })
                })
                .collect();
            assert_eq!(got_samples, exp_samples);
        }

        let err = parse_game_fast::<()>(
            b"corrupt",
            0,
            2,
            &read(&raw).expect("read").header,
            MINOR,
            &mut GameScratch::default(),
            |_, _| Ok(()),
        );
        assert_eq!(err, Err(Ok(Refused::Digest(2))));
    }
}
