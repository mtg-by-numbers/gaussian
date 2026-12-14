//! `gx-front::inflate`: gzip (RFC 1952) and DEFLATE (RFC 1951) decoding.
//!
//! The release ships its faces as `faces.jsonl.gz`, and the workspace has no
//! decompression crate, so this is a small hand-written decoder: stored,
//! fixed and dynamic Huffman blocks, several gzip members, the CRC-32 and
//! length of each member checked.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Why a stream did not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The input ended early.
    Truncated,
    /// Not a gzip member (magic, method or flags).
    Header,
    /// A malformed DEFLATE block.
    Block(&'static str),
    /// A member's CRC-32 or length disagrees with its trailer.
    Check,
}

struct Bits<'a> {
    b: &'a [u8],
    i: usize,
    acc: u64,
    n: u32,
}

impl<'a> Bits<'a> {
    fn new(b: &'a [u8], i: usize) -> Self {
        Self { b, i, acc: 0, n: 0 }
    }
    fn refill(&mut self) {
        while self.n <= 56 {
            let Some(&x) = self.b.get(self.i) else { return };
            self.acc |= u64::from(x) << self.n;
            self.i += 1;
            self.n += 8;
        }
    }
    fn need(&mut self, k: u32) -> Result<(), Error> {
        if self.n < k {
            self.refill();
            if self.n < k {
                return Err(Error::Truncated);
            }
        }
        Ok(())
    }
    fn get(&mut self, k: u32) -> Result<u32, Error> {
        if k == 0 {
            return Ok(0);
        }
        self.need(k)?;
        let v = (self.acc & ((1u64 << k) - 1)) as u32;
        self.acc >>= k;
        self.n -= k;
        Ok(v)
    }
    /// Drops to a byte boundary and returns the byte position.
    fn align(&mut self) -> usize {
        let drop = self.n % 8;
        self.acc >>= drop;
        self.n -= drop;
        let pos = self.i - (self.n / 8) as usize;
        self.acc = 0;
        self.n = 0;
        self.i = pos;
        pos
    }
}

/// A canonical Huffman table: a direct lookup of `FAST` bits, then a walk.
struct Huff {
    counts: [u16; 16],
    symbols: Vec<u16>,
    fast: Vec<u32>,
}

const FAST: u32 = 10;

impl Huff {
    fn new(lens: &[u8]) -> Result<Self, Error> {
        let mut counts = [0u16; 16];
        for &l in lens {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for l in 1..16 {
            offs[l] = offs[l - 1] + counts[l - 1];
        }
        let mut symbols = vec![0u16; lens.len()];
        for (s, &l) in lens.iter().enumerate() {
            if l != 0 {
                symbols[usize::from(offs[usize::from(l)])] = s as u16;
                offs[usize::from(l)] += 1;
            }
        }
        // Fast table: entry = symbol << 8 | length, or 0 for "walk".
        let mut fast = vec![0u32; 1 << FAST];
        let mut code = 0u32;
        let mut first = 0usize;
        for (l, &count) in counts.iter().enumerate().take(FAST as usize + 1).skip(1) {
            for k in 0..usize::from(count) {
                let sym = u32::from(symbols[first + k]);
                // Codes are MSB-first; the stream is LSB-first, so reverse.
                let rev = reverse(code, l as u32);
                let mut j = rev as usize;
                while j < fast.len() {
                    fast[j] = sym << 8 | l as u32;
                    j += 1 << l;
                }
                code += 1;
            }
            first += usize::from(count);
            code <<= 1;
        }
        Ok(Self {
            counts,
            symbols,
            fast,
        })
    }
    fn decode(&self, br: &mut Bits) -> Result<u16, Error> {
        br.refill();
        let peek = (br.acc & ((1 << FAST) - 1)) as usize;
        let e = self.fast[peek];
        if e != 0 && (e & 0xff) <= br.n {
            br.get(e & 0xff)?;
            return Ok((e >> 8) as u16);
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= br.get(1)? as i32;
            let count = i32::from(self.counts[l]);
            if code - count < first {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .copied()
                    .ok_or(Error::Block("code"));
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(Error::Block("code"))
    }
}

fn reverse(mut c: u32, l: u32) -> u32 {
    let mut r = 0;
    for _ in 0..l {
        r = r << 1 | (c & 1);
        c >>= 1;
    }
    r
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn fixed() -> Result<(Huff, Huff), Error> {
    let mut l = [0u8; 288];
    for (i, x) in l.iter_mut().enumerate() {
        *x = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    Ok((Huff::new(&l)?, Huff::new(&[5u8; 30])?))
}

fn dynamic(br: &mut Bits) -> Result<(Huff, Huff), Error> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = br.get(5)? as usize + 257;
    let hdist = br.get(5)? as usize + 1;
    let hclen = br.get(4)? as usize + 4;
    let mut cl = [0u8; 19];
    for &o in ORDER.iter().take(hclen) {
        cl[o] = br.get(3)? as u8;
    }
    let ch = Huff::new(&cl)?;
    let mut lens = vec![0u8; hlit + hdist];
    let mut i = 0;
    while i < lens.len() {
        let s = ch.decode(br)?;
        let (v, n) = match s {
            0..=15 => (s as u8, 1),
            16 => {
                let prev = *lens.get(i.wrapping_sub(1)).ok_or(Error::Block("repeat"))?;
                (prev, 3 + br.get(2)? as usize)
            }
            17 => (0, 3 + br.get(3)? as usize),
            18 => (0, 11 + br.get(7)? as usize),
            _ => return Err(Error::Block("length code")),
        };
        if i + n > lens.len() {
            return Err(Error::Block("lengths"));
        }
        lens[i..i + n].fill(v);
        i += n;
    }
    Ok((Huff::new(&lens[..hlit])?, Huff::new(&lens[hlit..])?))
}

/// The longest back-reference DEFLATE allows (RFC 1951): the window a flush keeps.
const WINDOW: usize = 32768;
/// The decoded bytes held before a flush hands them out.
const CHUNK: usize = 256 * 1024;

/// Where decoded bytes go: `f` gets each finished piece in order, and the
/// member's CRC-32 and length run over the pieces.
struct Sink<'f, E> {
    f: &'f mut dyn FnMut(&[u8]) -> Result<(), E>,
    table: [u32; 256],
    crc: u32,
    len: u32,
}

impl<E> Sink<'_, E> {
    fn take(&mut self, piece: &[u8]) -> Result<(), E> {
        for &x in piece {
            self.crc = self.table[((self.crc ^ u32::from(x)) & 0xff) as usize] ^ (self.crc >> 8);
        }
        self.len = self.len.wrapping_add(piece.len() as u32);
        (self.f)(piece)
    }
    /// Hands out all of `out` but the window.
    fn flush(&mut self, out: &mut Vec<u8>) -> Result<(), E> {
        let n = out.len().saturating_sub(WINDOW);
        self.take(&out[..n])?;
        out.drain(..n);
        Ok(())
    }
}

/// Inflates one raw DEFLATE stream from `b[at..]` into `sink` (with `out` as
/// the window); returns the byte position after it, all of it handed out.
fn deflate<E: From<Error>>(
    b: &[u8],
    at: usize,
    out: &mut Vec<u8>,
    sink: &mut Sink<E>,
) -> Result<usize, E> {
    let mut br = Bits::new(b, at);
    loop {
        let last = br.get(1)? == 1;
        match br.get(2)? {
            0 => {
                let p = br.align();
                let h = b.get(p..p + 4).ok_or(Error::Truncated)?;
                let len = usize::from(u16::from_le_bytes([h[0], h[1]]));
                let nlen = u16::from_le_bytes([h[2], h[3]]);
                if nlen != !(len as u16) {
                    return Err(Error::Block("stored length").into());
                }
                let data = b.get(p + 4..p + 4 + len).ok_or(Error::Truncated)?;
                out.extend_from_slice(data);
                br = Bits::new(b, p + 4 + len);
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 { fixed()? } else { dynamic(&mut br)? };
                loop {
                    if out.len() >= WINDOW + CHUNK {
                        sink.flush(out)?;
                    }
                    let s = lit.decode(&mut br)?;
                    match s {
                        0..=255 => out.push(s as u8),
                        256 => break,
                        _ => {
                            let k = usize::from(s - 257);
                            let len = usize::from(*LEN_BASE.get(k).ok_or(Error::Block("len"))?)
                                + br.get(u32::from(LEN_EXTRA[k]))? as usize;
                            let d = usize::from(dist.decode(&mut br)?);
                            let dd = usize::from(*DIST_BASE.get(d).ok_or(Error::Block("dist"))?)
                                + br.get(u32::from(DIST_EXTRA[d]))? as usize;
                            if dd > out.len() {
                                return Err(Error::Block("distance").into());
                            }
                            let from = out.len() - dd;
                            if dd >= len {
                                out.extend_from_within(from..from + len);
                            } else {
                                for j in 0..len {
                                    let x = out[from + j];
                                    out.push(x);
                                }
                            }
                        }
                    }
                }
            }
            _ => return Err(Error::Block("type").into()),
        }
        if out.len() >= WINDOW + CHUNK {
            sink.flush(out)?;
        }
        if last {
            let end = br.align();
            sink.take(out)?;
            out.clear();
            return Ok(end);
        }
    }
}

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *e = c;
    }
    t
}

/// CRC-32 (ISO-HDLC) of `b`.
pub fn crc32(b: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = !0u32;
    for &x in b {
        c = t[((c ^ u32::from(x)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// Decodes every member of a gzip file.
pub fn gunzip(b: &[u8]) -> Result<Vec<u8>, Error> {
    let mut all = Vec::with_capacity(b.len() * 8);
    gunzip_with(b, |piece| {
        all.extend_from_slice(piece);
        Ok::<(), Error>(())
    })?;
    Ok(all)
}

/// Decodes every member of a gzip file, handing the bytes to `f` in order as
/// pieces of about a quarter megabyte, so a caller holds a window, never the
/// whole text. A member's CRC-32 and length are checked after its last piece
/// is out, so a piece of a damaged member can arrive before the error; a
/// caller that must not use such a piece checks the packed bytes' hash first.
pub fn gunzip_with<E: From<Error>>(
    b: &[u8],
    mut f: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    let mut sink = Sink {
        f: &mut f,
        table: crc_table(),
        crc: !0,
        len: 0,
    };
    let mut out = Vec::with_capacity(WINDOW + CHUNK + 1024);
    let mut p = 0;
    while p < b.len() {
        let h = b.get(p..p + 10).ok_or(Error::Truncated)?;
        if h[0] != 0x1f || h[1] != 0x8b || h[2] != 8 || h[3] & 0xe0 != 0 {
            return Err(Error::Header.into());
        }
        let flg = h[3];
        p += 10;
        if flg & 4 != 0 {
            let x = b.get(p..p + 2).ok_or(Error::Truncated)?;
            p += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
        }
        for bit in [8u8, 16] {
            if flg & bit != 0 {
                let z = b.get(p..).ok_or(Error::Truncated)?;
                p += z.iter().position(|&c| c == 0).ok_or(Error::Truncated)? + 1;
            }
        }
        if flg & 2 != 0 {
            p += 2;
        }
        sink.crc = !0;
        sink.len = 0;
        p = deflate(b, p, &mut out, &mut sink)?;
        let t = b.get(p..p + 8).ok_or(Error::Truncated)?;
        let crc = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
        let isize = u32::from_le_bytes([t[4], t[5], t[6], t[7]]);
        if !sink.crc != crc || sink.len != isize {
            return Err(Error::Check.into());
        }
        p += 8;
    }
    Ok(())
}
