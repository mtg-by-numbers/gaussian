//! `gx-front::lower::index::scan`: one structural pass over a JSON object line
//! of the lowered-faces cache, pulling out `(identity.provider_id, name)`
//! without building a [`Value`](crate::json::Value) tree, so a cold index over
//! the ~60 MB cache stays a scan and not a parse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use std::borrow::Cow;

/// Maximum nesting depth accepted while skipping a JSON value.
const MAX_SKIP_DEPTH: usize = 512;

/// Scans one JSON object line and extracts `(identity.provider_id, name)`
/// without constructing a [`Value`] tree. Stops as soon as both fields are
/// found.
pub(super) fn scan_line(line: &[u8]) -> Option<(String, String)> {
    let mut s = Scan { b: line, i: 0 };
    s.ws();
    s.expect(b'{')?;
    s.ws();
    if s.peek() == Some(b'}') {
        return Some((String::new(), String::new()));
    }
    let (mut oracle_id, mut name) = (None, None);
    loop {
        let key = s.next_member_key()?;
        if key == "name" && name.is_none() {
            let val = s.read_string_or_skip()?;
            if let Some(id) = oracle_id {
                return Some((id, val));
            }
            name = Some(val);
        } else if key == "identity" && oracle_id.is_none() {
            let val = s.read_identity_or_skip(name.is_some())?;
            if let Some(n) = name {
                return Some((val, n));
            }
            oracle_id = Some(val);
        } else {
            s.skip_value()?;
        }
        if !s.next_member_sep()? {
            return Some((oracle_id.unwrap_or_default(), name.unwrap_or_default()));
        }
    }
}

struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scan<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.i += 1)
    }

    fn next_member_key(&mut self) -> Option<Cow<'a, str>> {
        self.ws();
        let key = self.next_str()?;
        self.ws();
        self.expect(b':')?;
        self.ws();
        Some(key)
    }

    fn next_member_sep(&mut self) -> Option<bool> {
        self.ws();
        match self.peek()? {
            b',' => {
                self.i += 1;
                Some(true)
            }
            b'}' => {
                self.i += 1;
                Some(false)
            }
            _ => None,
        }
    }

    fn read_string_or_skip(&mut self) -> Option<String> {
        if self.peek() == Some(b'"') {
            self.next_str().map(Cow::into_owned)
        } else {
            self.skip_value()?;
            Some(String::new())
        }
    }

    fn read_identity_or_skip(&mut self, stop_on_found: bool) -> Option<String> {
        if self.peek() != Some(b'{') {
            self.skip_value()?;
            return Some(String::new());
        }
        self.i += 1;
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Some(String::new());
        }
        let mut found = None;
        loop {
            let key = self.next_member_key()?;
            if key == "provider_id" && found.is_none() {
                let val = self.read_string_or_skip()?;
                if stop_on_found {
                    return Some(val);
                }
                found = Some(val);
            } else {
                self.skip_value()?;
            }
            if !self.next_member_sep()? {
                return Some(found.unwrap_or_default());
            }
        }
    }

    /// Scans one JSON string literal, returning `(quote_start, end, escaped)`.
    fn scan_string_span(&mut self) -> Option<(usize, usize, bool)> {
        let quote_start = self.i;
        self.expect(b'"')?;
        let mut escaped = false;
        while let Some(&c) = self.b.get(self.i) {
            if c == b'"' {
                self.i += 1;
                return Some((quote_start, self.i, escaped));
            }
            if c == b'\\' {
                escaped = true;
                self.i += 1;
                self.peek()?;
                self.i += 1;
                continue;
            }
            if c < 0x20 {
                return None;
            }
            self.i += 1;
        }
        None
    }

    fn next_str(&mut self) -> Option<Cow<'a, str>> {
        let (start, end, escaped) = self.scan_string_span()?;
        if !escaped {
            return std::str::from_utf8(&self.b[start + 1..end - 1])
                .ok()
                .map(Cow::Borrowed);
        }
        match crate::json::parse(&self.b[start..end]).ok()? {
            Value::Str(s) => Some(Cow::Owned(s)),
            _ => None,
        }
    }

    fn skip_value(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => self.scan_string_span().map(|_| ()),
            b'{' | b'[' => self.skip_compound(),
            b't' | b'f' | b'n' | b'-' | b'0'..=b'9' => {
                while let Some(&c) = self.b.get(self.i) {
                    if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b',' | b'}' | b']') {
                        break;
                    }
                    self.i += 1;
                }
                Some(())
            }
            _ => None,
        }
    }

    fn skip_compound(&mut self) -> Option<()> {
        let mut stack = [0u8; MAX_SKIP_DEPTH];
        let mut depth = 0usize;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b'"' => {
                    self.scan_string_span()?;
                }
                b'{' | b'[' => {
                    if depth >= MAX_SKIP_DEPTH {
                        return None;
                    }
                    stack[depth] = if c == b'{' { b'}' } else { b']' };
                    depth += 1;
                    self.i += 1;
                }
                b'}' | b']' => {
                    if depth == 0 || stack[depth - 1] != c {
                        return None;
                    }
                    depth -= 1;
                    self.i += 1;
                    if depth == 0 {
                        return Some(());
                    }
                }
                _ => self.i += 1,
            }
        }
        None
    }
}
