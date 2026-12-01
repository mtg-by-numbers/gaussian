//! `gx-encode::schema`: what an encoder writes, and its hash.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Schema and
//! hash"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A [`Schema`] names an encoder, versions it and describes its output as a
//! list of [`Block`]s: each a name, a list of [`Col`]s (name and [`Elem`]
//! kind; `cols.len()` is the row width) and a row bound ([`Rows`]). The state
//! output is the blocks laid end to end in one `i32` buffer, each block at its
//! maximum row count; the option output is one row of the `options` block per
//! legal action. [`Schema::hash`] is the 64-bit digest a net header carries,
//! defined byte for byte below so any platform, or another engine, computes
//! the same value.

/// What one element of a block means to a reader (a net's front end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Elem {
    /// A count or an amount: life, power, a zone's size.
    Num = 0,
    /// A bit set: types, status bits.
    Bits = 1,
    /// A categorical id: a card id, a zone kind, an action class.
    Id = 2,
    /// A row index into another block of the same output, or -1 for none.
    Row = 3,
}

/// How many rows a block holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rows {
    /// Exactly this many, always.
    Fixed(u16),
    /// Up to this many; an encode reports how many it wrote.
    Max(u16),
}

impl Rows {
    /// The most rows the block can hold.
    pub const fn max(self) -> usize {
        match self {
            Rows::Fixed(n) | Rows::Max(n) => n as usize,
        }
    }
}

/// One column of a [`Block`]: its name and element kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Col {
    /// The column's name, unique within its block.
    pub name: &'static str,
    /// What cells in this column mean.
    pub elem: Elem,
}

impl Col {
    /// Constructs a column of name `name` and element kind `elem`.
    pub const fn new(name: &'static str, elem: Elem) -> Self {
        Self { name, elem }
    }
}

/// One block of an encoder's output: `rows` rows of `cols.len()` `i32` cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    /// The block's name, unique in its schema.
    pub name: &'static str,
    /// Columns in output order; `cols.len()` is the row width.
    pub cols: &'static [Col],
    /// Its row bound.
    pub rows: Rows,
}

impl Block {
    /// Cells per row (`cols.len()`).
    pub const fn width(&self) -> usize {
        self.cols.len()
    }

    /// Cells the block takes at its maximum row count.
    pub const fn cells(&self) -> usize {
        self.width() * self.rows.max()
    }
}

/// An encoder's description: name, version, output shape and whether it
/// reads hidden information.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Schema {
    /// The registry key, for example `"rows/1"`.
    pub name: &'static str,
    /// Bumped on any change to what is written.
    pub version: u32,
    /// The state blocks, in output order.
    pub blocks: &'static [Block],
    /// The option block: one row per legal action of a decision.
    pub options: Block,
    /// Reads the whole store, hidden zones included: never resolved for a
    /// seat (analysis and training labels only).
    pub hidden: bool,
}

/// FNV-1a 64 offset basis and prime.
const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

struct Fnv(u64);

impl Fnv {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ u64::from(x)).wrapping_mul(PRIME);
        }
    }
    fn u8(&mut self, v: u8) {
        self.bytes(&[v]);
    }
    fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.bytes(s.as_bytes());
    }
    fn block(&mut self, b: &Block) {
        self.str(b.name);
        self.u16(b.cols.len() as u16);
        for c in b.cols {
            self.str(c.name);
            self.u8(c.elem as u8);
        }
        let (mode, n) = match b.rows {
            Rows::Fixed(n) => (0, n),
            Rows::Max(n) => (1, n),
        };
        self.u8(mode);
        self.u16(n);
    }
}

/// The hash's format tag, hashed first: bump it if the byte order below
/// ever changes, so no old digest can match a new layout.
pub const HASH_FORMAT: &[u8; 8] = b"gxenc/2\0";

impl Schema {
    /// The schema digest a net header carries: FNV-1a 64 (offset basis
    /// `0xcbf29ce484222325`, prime `0x100000001b3`) over these bytes in
    /// this order, integers little-endian, strings as a `u32` byte length
    /// then their UTF-8 bytes:
    ///
    /// 1. [`HASH_FORMAT`], 8 bytes;
    /// 2. `name` (string), `version` (u32), `hidden` (u8, 0 or 1);
    /// 3. the state block count (u32), then each block in order;
    /// 4. the option block.
    ///
    /// A block is: `name` (string), `cols.len()` (u16), each column's `name`
    /// (string) and `elem` (u8: [`Elem`]'s value) in order, the row mode (u8:
    /// 0 fixed, 1 max), the row count (u16).
    pub fn hash(&self) -> u64 {
        let mut h = Fnv(BASIS);
        h.bytes(HASH_FORMAT);
        h.str(self.name);
        h.u32(self.version);
        h.u8(u8::from(self.hidden));
        h.u32(self.blocks.len() as u32);
        for b in self.blocks {
            h.block(b);
        }
        h.block(&self.options);
        h.0
    }

    /// Cells of state output at every block's maximum row count: the
    /// smallest buffer [`crate::SeatEncoder::encode`] accepts.
    pub fn cells(&self) -> usize {
        self.blocks.iter().map(Block::cells).sum()
    }

    /// The first cell of block `i` in the state output.
    pub fn offset(&self, i: usize) -> usize {
        self.blocks.iter().take(i).map(Block::cells).sum()
    }

    /// The index of the state block called `name`.
    pub fn block(&self, name: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.name == name)
    }

    /// Cells of option output for `n` legal actions.
    pub fn option_cells(&self, n: usize) -> usize {
        self.options.width() * n
    }

    /// Whether the schema is well formed: a non-empty name, block names
    /// unique and non-empty, every block has 1 to `u16::MAX` columns with
    /// non-empty unique column names, and every fixed block has at least one
    /// row.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.name.is_empty() {
            return Err("empty encoder name");
        }
        let all = || self.blocks.iter().chain(core::iter::once(&self.options));
        for (i, b) in all().enumerate() {
            if b.name.is_empty() {
                return Err("empty block name");
            }
            if b.cols.is_empty() {
                return Err("a block of width 0");
            }
            if b.cols.len() > usize::from(u16::MAX) {
                return Err("a block wider than u16::MAX");
            }
            for (j, c) in b.cols.iter().enumerate() {
                if c.name.is_empty() {
                    return Err("empty column name");
                }
                if b.cols[j + 1..].iter().any(|d| d.name == c.name) {
                    return Err("two columns of one name");
                }
            }
            if b.rows == Rows::Fixed(0) {
                return Err("a fixed block of no rows");
            }
            if all().skip(i + 1).any(|c| c.name == b.name) {
                return Err("two blocks of one name");
            }
        }
        Ok(())
    }
}
