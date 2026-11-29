//! `gx-web::out`: the JSON writer of the reference client's protocol.
//!
//! The same shape as `gx-server::json::Out` (members in the order written,
//! escaping through `gx_server::json::string`), plus the `null` and nested
//! raw values the reference protocol's types need.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use core::fmt::Write as _;

use gx_server::json::string;

/// A JSON text under construction.
#[derive(Default, Debug, Clone)]
pub struct W {
    s: String,
    first: Vec<bool>,
}

impl W {
    /// An empty text.
    pub fn new() -> Self {
        Self::default()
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

    /// Opens an object as an element (or the top value).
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

    /// Opens an array as the top value.
    pub fn arr(&mut self) -> &mut Self {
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

    /// Member `k`: an integer, or `null`.
    pub fn opt(&mut self, k: &str, v: Option<i64>) -> &mut Self {
        match v {
            Some(v) => self.int(k, v),
            None => self.raw(k, "null"),
        }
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

    /// Member `k`: a JSON text written elsewhere.
    pub fn raw(&mut self, k: &str, v: &str) -> &mut Self {
        self.key(k);
        self.s.push_str(v);
        self
    }

    /// An integer element.
    pub fn item(&mut self, v: i64) -> &mut Self {
        self.comma();
        let _ = write!(self.s, "{v}");
        self
    }

    /// A string element.
    pub fn item_str(&mut self, v: &str) -> &mut Self {
        self.comma();
        string(&mut self.s, v);
        self
    }

    /// A JSON text element written elsewhere.
    pub fn item_raw(&mut self, v: &str) -> &mut Self {
        self.comma();
        self.s.push_str(v);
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
