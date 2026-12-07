//! `judge::doc`: the regret document (`gx-regret/1`), what the `regret` tool
//! writes and `regret reduce` reads (regret R1b).
//!
//! Design: module map row `gx-run` in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! One JSON document per run, as the census's (`pair::census_doc`): the run's
//! identity once at the top, then one row a line. A row is an array, not an
//! object: its columns are named once in `cols` (and a candidate's in
//! `cand`), so a point costs its numbers and not its keys again. Shares are
//! written to six places (as `leaf_screen` writes its truths), signals as
//! integers; a value with nothing to average is `null`.

/// A JSON value.
#[derive(Debug, PartialEq)]
pub enum J {
    Null,
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct P<'a>(&'a [u8], usize);

impl P<'_> {
    fn ws(&mut self) {
        while self.0.get(self.1).is_some_and(u8::is_ascii_whitespace) {
            self.1 += 1;
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.ws();
        if self.0.get(self.1) != Some(&b'"') {
            return Err(format!("byte {}: expected a string", self.1));
        }
        self.1 += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.0.get(self.1).ok_or("an unclosed string")?;
            self.1 += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.0.get(self.1).ok_or("an unclosed string")?;
                    self.1 += 1;
                    if e == b'u' {
                        let hex = self.0.get(self.1..self.1 + 4).ok_or("a short \\u")?;
                        let hex = std::str::from_utf8(hex).unwrap_or("");
                        let v = u32::from_str_radix(hex, 16).map_err(|_| "a bad \\u")?;
                        let mut b = [0; 4];
                        out.extend(char::from_u32(v).unwrap_or('?').encode_utf8(&mut b).bytes());
                        self.1 += 4;
                    } else {
                        out.push(e);
                    }
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }
    /// Items up to `end`, each read by `item`.
    fn items(
        &mut self,
        end: u8,
        mut item: impl FnMut(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        self.1 += 1;
        loop {
            self.ws();
            match self.0.get(self.1) {
                Some(&c) if c == end => {
                    self.1 += 1;
                    return Ok(());
                }
                Some(b',') => self.1 += 1,
                None => return Err("an unclosed list".to_owned()),
                _ => item(self)?,
            }
        }
    }
    fn value(&mut self) -> Result<J, String> {
        self.ws();
        match self.0.get(self.1) {
            Some(b'"') => self.string().map(J::Str),
            Some(b'[') => {
                let mut v = Vec::new();
                self.items(b']', |p| {
                    v.push(p.value()?);
                    Ok(())
                })?;
                Ok(J::Arr(v))
            }
            Some(b'{') => {
                let mut v = Vec::new();
                self.items(b'}', |p| {
                    let k = p.string()?;
                    p.ws();
                    if p.0.get(p.1) != Some(&b':') {
                        return Err(format!("byte {}: expected ':'", p.1));
                    }
                    p.1 += 1;
                    v.push((k, p.value()?));
                    Ok(())
                })?;
                Ok(J::Obj(v))
            }
            _ if self.0[self.1..].starts_with(b"null") => {
                self.1 += 4;
                Ok(J::Null)
            }
            _ => {
                let start = self.1;
                let numeric = |c: &u8| c.is_ascii_digit() || b"+-.eE".contains(c);
                while self.0.get(self.1).is_some_and(numeric) {
                    self.1 += 1;
                }
                let s = std::str::from_utf8(&self.0[start..self.1]).unwrap_or("");
                s.parse()
                    .map(J::Num)
                    .map_err(|_| format!("byte {start}: expected a value"))
            }
        }
    }
}

/// Reads one JSON value.
pub fn parse(src: &str) -> Result<J, String> {
    P(src.as_bytes(), 0).value()
}

/// The field `k` of an object.
pub fn field<'j>(o: &'j J, k: &str) -> Result<&'j J, String> {
    match o {
        J::Obj(v) => v
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v)
            .ok_or_else(|| format!("no {k:?}")),
        _ => Err(format!("{k:?}: not in an object")),
    }
}

/// A list's items.
pub fn arr(j: &J) -> Result<&[J], String> {
    match j {
        J::Arr(v) => Ok(v),
        _ => Err(format!("{j:?}: not a list")),
    }
}

/// A number, or `None` for `null`.
pub fn opt(j: &J) -> Result<Option<f64>, String> {
    match j {
        J::Num(x) => Ok(Some(*x)),
        J::Null => Ok(None),
        _ => Err(format!("{j:?}: not a number")),
    }
}

/// A count.
pub fn count(j: &J) -> Result<u64, String> {
    match opt(j)? {
        Some(x) if x >= 0.0 && x.fract() == 0.0 => Ok(x as u64),
        _ => Err(format!("{j:?}: not a count")),
    }
}

/// A string.
pub fn text(j: &J) -> Result<String, String> {
    match j {
        J::Str(s) => Ok(s.clone()),
        _ => Err(format!("{j:?}: not a string")),
    }
}

/// Column `i` of an array row.
pub fn col(v: &[J], i: usize) -> Result<&J, String> {
    v.get(i).ok_or_else(|| format!("a row without column {i}"))
}
