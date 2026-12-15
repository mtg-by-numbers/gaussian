//! `gx-server::json`: the hand-written JSON writer of the wire protocol.
//!
//! The reader is `gx-front::json` (shared, no dependency cycle); this is its
//! writing half. One message is one line: the writer never emits a raw
//! newline, so a line is a message ([17](../../../docs/hld/17-wire-protocol.md)).
//! Members keep the order they are written in, so the bytes of a message are
//! a pure function of its content (D-rule "no nondeterminism").
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use core::fmt::Write as _;

/// A JSON text under construction: one object or array per `open`/`close`.
#[derive(Default, Debug, Clone)]
pub struct Out {
    s: String,
    /// One flag per open container: whether it holds a member yet.
    first: Vec<bool>,
}

impl Out {
    /// An empty text.
    pub fn new() -> Self {
        Self::default()
    }

    /// The text so far.
    pub fn as_str(&self) -> &str {
        &self.s
    }

    /// The finished text.
    pub fn finish(self) -> String {
        self.s
    }

    fn comma(&mut self) {
        if let Some(f) = self.first.last_mut() {
            if *f {
                *f = false;
            } else {
                self.s.push(',');
            }
        }
    }

    fn key(&mut self, k: &str) {
        self.comma();
        string(&mut self.s, k);
        self.s.push(':');
    }

    /// Opens an object as an array element (or the top value).
    pub fn obj(&mut self) -> &mut Self {
        self.comma();
        self.s.push('{');
        self.first.push(true);
        self
    }

    /// Opens an object as member `k`.
    pub fn obj_at(&mut self, k: &str) -> &mut Self {
        self.key(k);
        self.s.push('{');
        self.first.push(true);
        self
    }

    /// Opens an array as member `k`.
    pub fn arr_at(&mut self, k: &str) -> &mut Self {
        self.key(k);
        self.s.push('[');
        self.first.push(true);
        self
    }

    /// Opens an array as an array element.
    pub fn arr_at_item(&mut self) -> &mut Self {
        self.comma();
        self.s.push('[');
        self.first.push(true);
        self
    }

    /// Closes the newest object.
    pub fn end_obj(&mut self) -> &mut Self {
        self.first.pop();
        self.s.push('}');
        self
    }

    /// Closes the newest array.
    pub fn end_arr(&mut self) -> &mut Self {
        self.first.pop();
        self.s.push(']');
        self
    }

    /// Member `k`: an integer.
    pub fn int(&mut self, k: &str, v: i64) -> &mut Self {
        self.key(k);
        let _ = write!(self.s, "{v}");
        self
    }

    /// Member `k`: an unsigned integer.
    pub fn uint(&mut self, k: &str, v: u64) -> &mut Self {
        self.key(k);
        let _ = write!(self.s, "{v}");
        self
    }

    /// Member `k`: a string.
    pub fn str(&mut self, k: &str, v: &str) -> &mut Self {
        self.key(k);
        string(&mut self.s, v);
        self
    }

    /// Member `k`: a boolean.
    pub fn bool(&mut self, k: &str, v: bool) -> &mut Self {
        self.key(k);
        self.s.push_str(if v { "true" } else { "false" });
        self
    }

    /// Member `k` written as it is: `v` is JSON text already (the record's
    /// `source`, kept as the caller gave it). It must hold no raw newline:
    /// one message is one line.
    pub fn raw(&mut self, k: &str, v: &str) -> &mut Self {
        self.key(k);
        self.s.push_str(v);
        self
    }

    /// Pre-formatted JSON text `v` as a standalone value or array element.
    pub fn raw_value(&mut self, v: &str) -> &mut Self {
        self.comma();
        self.s.push_str(v);
        self
    }

    /// An integer as an array element.
    pub fn item(&mut self, v: i64) -> &mut Self {
        self.comma();
        let _ = write!(self.s, "{v}");
        self
    }

    /// A string as an array element.
    pub fn item_str(&mut self, v: &str) -> &mut Self {
        self.comma();
        string(&mut self.s, v);
        self
    }

    /// Member `k`: an array of integers.
    pub fn ints(&mut self, k: &str, v: impl IntoIterator<Item = i64>) -> &mut Self {
        self.arr_at(k);
        for x in v {
            self.item(x);
        }
        self.end_arr()
    }
}

/// Appends `v` as a JSON string: quotes, backslash and every control
/// character escaped, so no raw newline reaches the line.
pub fn string(s: &mut String, v: &str) {
    s.push('"');
    for c in v.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
}
