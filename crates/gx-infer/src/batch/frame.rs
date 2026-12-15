//! Model-agnostic binary-framed RPC codec (`u32le header_len` + JSON header + LE payloads).

use std::fmt::Write as _;
use std::io::{self, ErrorKind, Read, Write};

/// Maximum accepted JSON header length (4 MiB).
pub const MAX_HEADER_BYTES: usize = 4 * 1024 * 1024;
/// Maximum accepted combined array payload length per frame (256 MiB).
pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024 * 1024;

macro_rules! define_types {
    ($($v:ident : $t:ty = $tag:literal, $sz:literal);+) => {
        /// Wire element dtype tags (`"u1"`, `"<u2"`, `"<u4"`, `"<i4"`, `"<i8"`, `"<f4"`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Dtype { $($v),+ }
        impl Dtype {
            pub const fn tag(self) -> &'static str { match self { $(Self::$v => $tag),+ } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($tag => Some(Self::$v)),+, _ => None } }
            pub const fn item_size(self) -> usize { match self { $(Self::$v => $sz),+ } }
        }
        /// Borrowed typed array payload for zero-copy frame writing.
        #[derive(Clone, Copy, Debug, PartialEq)] pub enum ArraySlice<'a> { $($v(&'a [$t])),+ }
        impl ArraySlice<'_> {
            pub const fn dtype(&self) -> Dtype { match self { $(Self::$v(_) => Dtype::$v),+ } }
            pub const fn len(&self) -> usize { match self { $(Self::$v(s) => s.len()),+ } }
            pub const fn is_empty(&self) -> bool { self.len() == 0 }
            pub const fn byte_len(&self) -> usize { self.len() * self.dtype().item_size() }
            fn write_le(&self, dst: &mut Vec<u8>) { match self { $(Self::$v(s) => s.iter().for_each(|v| dst.extend_from_slice(&v.to_le_bytes()))),+ } }
        }
        /// Owned typed array decoded from a frame or held in a batch request/reply.
        #[derive(Clone, Debug, PartialEq)] pub enum ArrayBuf { $($v(Vec<$t>)),+ }
        impl ArrayBuf {
            pub fn dtype(&self) -> Dtype { self.as_slice().dtype() }
            pub fn len(&self) -> usize { self.as_slice().len() }
            pub fn is_empty(&self) -> bool { self.len() == 0 }
            pub fn as_slice(&self) -> ArraySlice<'_> { match self { $(Self::$v(v) => ArraySlice::$v(v)),+ } }
            pub fn extend_from(&mut self, other: &Self) -> io::Result<()> { match (self, other) { $((Self::$v(a), Self::$v(b)) => a.extend_from_slice(b)),+, _ => return Err(bad("dtype")) } Ok(()) }
            pub fn slice(&self, start: usize, len: usize) -> io::Result<Self> { let end = start.checked_add(len).filter(|&e| e <= self.len()).ok_or_else(|| bad("OOB"))?; Ok(match self { $(Self::$v(v) => Self::$v(v[start..end].to_vec())),+ }) }
        }
        fn decode_array(dt: Dtype, raw: &[u8]) -> ArrayBuf { match dt { $(Dtype::$v => ArrayBuf::$v(raw.as_chunks::<$sz>().0.iter().copied().map(<$t>::from_le_bytes).collect())),+ } }
    };
}
define_types!(U8: u8 = "u1", 1; U16: u16 = "<u2", 2; U32: u32 = "<u4", 4; I32: i32 = "<i4", 4; I64: i64 = "<i8", 8; F32: f32 = "<f4", 4);

/// Flat header metadata carried by every binary frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameMeta {
    pub op: String,
    pub model: String,
    pub tag: u64,
    pub batch_size: usize,
}

/// Writes one binary frame (`u32le header_len` + JSON header + LE array payloads).
pub fn write_frame<W: Write>(
    w: &mut W,
    m: &FrameMeta,
    arrs: &[(&str, ArraySlice<'_>)],
) -> io::Result<()> {
    let (mut h, mut payload) = (String::from("{\"op\":"), 0usize);
    push_str(&mut h, &m.op);
    h.push_str(",\"model\":");
    push_str(&mut h, &m.model);
    let (tg, bs) = (m.tag, m.batch_size);
    let _ = write!(h, ",\"tag\":{tg},\"batch_size\":{bs},\"arrays\":[");
    for (i, (n, a)) in arrs.iter().enumerate() {
        payload = add_cap(payload, a.byte_len())?;
        h.push_str(if i > 0 { ",[" } else { "[" });
        push_str(&mut h, n);
        let _ = write!(h, ",\"{}\",{}]", a.dtype().tag(), a.len());
    }
    h.push_str("]}");
    let hb = h.as_bytes();
    if hb.len() > MAX_HEADER_BYTES {
        return Err(bad("header cap"));
    }
    let mut out = Vec::with_capacity(4 + hb.len() + payload);
    out.extend_from_slice(&(hb.len() as u32).to_le_bytes());
    out.extend_from_slice(hb);
    arrs.iter().for_each(|(_, a)| a.write_le(&mut out));
    w.write_all(&out)?;
    w.flush()
}

/// Reads and decodes one binary frame, rejecting oversized or malformed frames.
pub fn read_frame<R: Read>(r: &mut R) -> io::Result<(FrameMeta, Vec<(String, ArrayBuf)>)> {
    let mut lb = [0u8; 4];
    r.read_exact(&mut lb)?;
    let hlen = u32::from_le_bytes(lb) as usize;
    if hlen == 0 || hlen > MAX_HEADER_BYTES {
        return Err(bad("header len"));
    }
    let mut hbuf = vec![0u8; hlen];
    r.read_exact(&mut hbuf)?;
    let (meta, specs) = parse_header(std::str::from_utf8(&hbuf).map_err(|_| bad("utf8"))?)?;
    let (mut total, mut arrays, mut raw) = (0usize, Vec::with_capacity(specs.len()), Vec::new());
    for (name, dt, count) in specs {
        let nb = count
            .checked_mul(dt.item_size())
            .ok_or_else(|| bad("ovf"))?;
        total = add_cap(total, nb)?;
        raw.resize(nb, 0);
        if nb > 0 {
            r.read_exact(&mut raw)?;
        }
        arrays.push((name, decode_array(dt, &raw)));
    }
    Ok((meta, arrays))
}

fn bad(m: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, m)
}
fn add_cap(a: usize, b: usize) -> io::Result<usize> {
    a.checked_add(b)
        .filter(|&n| n <= MAX_PAYLOAD_BYTES)
        .ok_or_else(|| bad("cap"))
}
fn push_str(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
}

type ArraySpec = (String, Dtype, usize);

fn parse_header(input: &str) -> io::Result<(FrameMeta, Vec<ArraySpec>)> {
    let (mut p, mut m, mut specs, mut any) = (Json(input), FrameMeta::default(), Vec::new(), false);
    p.req('{')?;
    while !p.eat('}') {
        if any {
            p.req(',')?;
        }
        any = true;
        let k = p.str()?;
        p.req(':')?;
        match k.as_str() {
            "op" => m.op = p.str()?,
            "model" => m.model = p.str()?,
            "tag" => m.tag = p.num()?,
            "batch_size" => m.batch_size = p.num()?.try_into().map_err(|_| bad("usize"))?,
            "arrays" => specs = p.arrays()?,
            _ => return Err(bad("key")),
        }
    }
    if !p.0.trim_start().is_empty() {
        return Err(bad("trailing"));
    }
    Ok((m, specs))
}

struct Json<'a>(&'a str);
impl Json<'_> {
    fn eat(&mut self, c: char) -> bool {
        let r = self.0.trim_start().strip_prefix(c);
        r.inspect(|s| self.0 = s).is_some()
    }
    fn req(&mut self, c: char) -> io::Result<()> {
        self.eat(c).then_some(()).ok_or_else(|| bad("tok"))
    }
    fn num(&mut self) -> io::Result<u64> {
        let s = self.0.trim_start();
        let (h, t) = s.split_at(s.bytes().take_while(u8::is_ascii_digit).count());
        self.0 = t;
        h.parse().map_err(|_| bad("int"))
    }
    fn arrays(&mut self) -> io::Result<Vec<ArraySpec>> {
        self.req('[')?;
        let mut out = Vec::new();
        while !self.eat(']') {
            if !out.is_empty() {
                self.req(',')?;
            }
            self.req('[')?;
            let (n, dt) = (self.str()?, {
                self.req(',')?;
                Dtype::parse(&self.str()?).ok_or_else(|| bad("dt"))?
            });
            self.req(',')?;
            let c = self.num()?.try_into().map_err(|_| bad("cnt"))?;
            self.req(']')?;
            out.push((n, dt, c));
        }
        Ok(out)
    }
    fn str(&mut self) -> io::Result<String> {
        self.req('"')?;
        let (mut out, mut it) = (String::new(), self.0.chars());
        while let Some(ch) = it.next() {
            if ch == '"' {
                self.0 = it.as_str();
                return Ok(out);
            }
            out.push(match ch {
                '\\' => match it.next().ok_or_else(|| bad("esc"))? {
                    c @ ('"' | '\\' | '/') => c,
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    _ => return Err(bad("esc")),
                },
                c if c < ' ' => return Err(bad("ctrl")),
                c => c,
            });
        }
        Err(bad("unterminated"))
    }
}
