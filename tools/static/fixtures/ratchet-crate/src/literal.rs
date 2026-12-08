//! A full literal of a guarded struct (`Body`) without `..Default::default()`.

/// Stand-in for gx-ir's `Body`, which the literal check matches by name.
#[derive(Default)]
pub struct Body {
    /// Targets.
    pub targets: u8,
    /// Effects.
    pub effects: u8,
}

/// A new full literal: the ratchet must fail it.
pub fn full() -> Body {
    Body { targets: 0, effects: 0 }
}

/// A literal that ends in a base is fine.
pub fn based() -> Body {
    Body { targets: 1, ..Default::default() }
}
