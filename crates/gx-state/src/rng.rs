//! `gx-state::rng`: ChanceSource: Rng live, Tape scripted, Search; Chance events.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A random result is a `Chance` value (a coin, a die, a pick: CR 705, 706)
//! or a `Shuffle` order (CR 701.24a). A [`ChanceSource`] supplies them: [`Rng`]
//! draws them live from xoshiro256**, [`Tape`] reads recorded ones with no
//! seed, [`Search`] takes them from a caller's [`Picker`]. [`Recorder`] writes
//! the tape encoding below, which is what a `Full` journal keeps instead of a
//! seed, so a replay survives a generator change (03 "Randomness").
//!
//! Tape encoding, one stream of `u32` words, one record per random result:
//!
//! | Record | Words |
//! |---|---|
//! | `Chance` | `head`, `bound`, `value` (value in `0..bound`) |
//! | `Shuffle` | `head`, `n`, then `n` words of the order (`order[k]` = old position now at `k`) |
//!
//! `head` is `kind | purpose << 8`: the event kind ordinal (`Chance` 57 or
//! `Shuffle` 2) and, for `Chance`, the purpose code (0 for `Shuffle`).
//! No allocation, no ambient randomness: every seed is passed in.

use crate::event::{EventKind, Purpose, SourceFlag};

/// The longest library a shuffle orders: one store's slots at eight seats
/// (01, D8; S = 1,280 since ledger v2, D17).
pub const MAX_SHUFFLE: usize = crate::store::n8::S;

/// What a draw asked for; a tape record must match it (03 "Tape runs out").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ask {
    /// `Chance` or `Shuffle`, as its ordinal.
    pub kind: u8,
    /// The purpose code (`Chance` only; 0 for `Shuffle`).
    pub purpose: u8,
    /// The bound (`Chance`) or the library length (`Shuffle`).
    pub bound: u32,
}

impl Ask {
    /// A `Chance` ask.
    pub const fn chance(purpose: Purpose, bound: u32) -> Self {
        Self {
            kind: EventKind::Chance as u8,
            purpose: purpose as u8,
            bound,
        }
    }

    /// A `Shuffle` ask of `n` cards.
    pub const fn shuffle(n: usize) -> Self {
        Self {
            kind: EventKind::Shuffle as u8,
            purpose: 0,
            bound: n as u32,
        }
    }

    const fn head(&self) -> u32 {
        self.kind as u32 | (self.purpose as u32) << 8
    }
}

/// A random result could not be supplied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChanceError {
    /// A bound of zero, or a shuffle longer than [`MAX_SHUFFLE`].
    BadAsk(Ask),
    /// The tape has no record left for draw `draw`.
    Exhausted { draw: u32, expected: Ask },
    /// The record at draw `draw` is for another kind, purpose or bound.
    Divergence { draw: u32, expected: Ask, got: Ask },
    /// The record or pick at draw `draw` is out of range or not a permutation.
    BadResult { draw: u32 },
    /// A [`Recorder`]'s buffer is full.
    TapeFull,
}

/// The type parameter that supplies random results (glossary: ChanceSource).
pub trait ChanceSource {
    /// The `flags` nibble the `Chance` or `Shuffle` event carries.
    const FLAG: SourceFlag;

    /// A random result in `0..bound` for `purpose` (CR 705, 706).
    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError>;

    /// A shuffle of `order.len()` cards: writes the new order, `order[k]` the
    /// old position of the card now at `k` (CR 701.24a). This order is the
    /// random result; [`permute`] applies it.
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError>;

    /// [`ChanceSource::shuffle`] of `seat`'s library, for a source that checks whose
    /// library it is asked to shuffle (the scenario tape). A shuffle a replacement
    /// owes (`gx-core::act::shuffle`) comes through here.
    fn shuffle_for(&mut self, seat: u8, order: &mut [u16]) -> Result<(), ChanceError> {
        let _ = seat;
        self.shuffle(order)
    }

    /// The live generator this source draws from, if it has one: `Rng`'s
    /// state, or the inner source's for a wrapper. `gx-core::exec` sets it
    /// to the store header's generator before a draw and reads it back
    /// after, so a live run and its fold agree and a [`Recording`] still
    /// sees every result (03 "Randomness").
    fn generator(&mut self) -> Option<&mut Xoshiro256> {
        None
    }
}

/// Flips a coin: `true` is heads (value 0), `false` tails (value 1) (CR 705.1).
pub fn flip_coin<S: ChanceSource>(src: &mut S) -> Result<bool, ChanceError> {
    Ok(src.chance(Purpose::Coin, 2)? == 0)
}

/// Rolls a `sides`-sided die; the natural result is in `1..=sides` (CR 706.1, 706.2).
pub fn roll_die<S: ChanceSource>(src: &mut S, sides: u32) -> Result<u32, ChanceError> {
    Ok(src.chance(Purpose::Die, sides)? + 1)
}

// ---------------------------------------------------------------- xoshiro256**

/// The xoshiro256** generator: 256 bits of state, 64-bit outputs.
///
/// Written from the algorithm's published description: the output is the
/// second state word times 5, rotated left by 7, times 9; the step xors the
/// words into each other, shifts in the second word by 17 and rotates the
/// fourth by 45. The all-zero state is a fixed point and is never valid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Xoshiro256 {
    s: [u64; 4],
}

impl Xoshiro256 {
    /// The state bytes size, the store header's `rng` field (01-header, 32 bytes).
    pub const BYTES: usize = 32;

    /// A generator from four state words; `None` for the all-zero state.
    pub const fn from_words(s: [u64; 4]) -> Option<Self> {
        let [a, b, c, d] = s;
        if a | b | c | d == 0 {
            None
        } else {
            Some(Self { s })
        }
    }

    const fn splitmix(x: &mut u64) -> u64 {
        *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A generator seeded from one `u64` through splitmix64, the seeding the
    /// algorithm's authors recommend; never all-zero.
    pub const fn from_seed(seed: u64) -> Self {
        let mut x = seed;
        let s = [
            Self::splitmix(&mut x),
            Self::splitmix(&mut x),
            Self::splitmix(&mut x),
            Self::splitmix(&mut x),
        ];
        // splitmix64 is a bijection over distinct inputs, so four outputs are never all zero.
        Self { s }
    }

    /// The state as the header's 32 bytes, four little-endian words.
    pub const fn to_bytes(&self) -> [u8; 32] {
        let [s0, s1, s2, s3] = self.s;
        let [b0, b1, b2, b3, b4, b5, b6, b7] = s0.to_le_bytes();
        let [b8, b9, b10, b11, b12, b13, b14, b15] = s1.to_le_bytes();
        let [b16, b17, b18, b19, b20, b21, b22, b23] = s2.to_le_bytes();
        let [b24, b25, b26, b27, b28, b29, b30, b31] = s3.to_le_bytes();
        [
            b0, b1, b2, b3, b4, b5, b6, b7, b8, b9, b10, b11, b12, b13, b14, b15, b16, b17, b18,
            b19, b20, b21, b22, b23, b24, b25, b26, b27, b28, b29, b30, b31,
        ]
    }

    /// The state from the header's 32 bytes; `None` when all zero.
    pub const fn from_bytes(b: &[u8; 32]) -> Option<Self> {
        let &[
            b0,
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            b7,
            b8,
            b9,
            b10,
            b11,
            b12,
            b13,
            b14,
            b15,
            b16,
            b17,
            b18,
            b19,
            b20,
            b21,
            b22,
            b23,
            b24,
            b25,
            b26,
            b27,
            b28,
            b29,
            b30,
            b31,
        ] = b;
        Self::from_words([
            u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7]),
            u64::from_le_bytes([b8, b9, b10, b11, b12, b13, b14, b15]),
            u64::from_le_bytes([b16, b17, b18, b19, b20, b21, b22, b23]),
            u64::from_le_bytes([b24, b25, b26, b27, b28, b29, b30, b31]),
        ])
    }

    /// The next 64-bit output.
    pub const fn next_u64(&mut self) -> u64 {
        let s = &mut self.s;
        let out = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// A uniform value in `0..bound` with no modulo bias, `bound > 0`: the
    /// high 32 bits of an output times `bound`, redrawing when the low half
    /// falls in the short zone below `2^32 mod bound`.
    pub const fn below(&mut self, bound: u32) -> u32 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let x = (self.next_u64() >> 32) as u32;
            let m = x as u64 * bound as u64;
            if (m as u32) >= threshold {
                return (m >> 32) as u32;
            }
        }
    }
}

/// Fisher-Yates over the identity order, each swap index from `pick(i + 1)`.
fn fisher_yates<E>(
    order: &mut [u16],
    mut pick: impl FnMut(u32) -> Result<u32, E>,
) -> Result<(), E> {
    for (k, slot) in order.iter_mut().enumerate() {
        *slot = k as u16;
    }
    let mut i = order.len();
    while i > 1 {
        i -= 1;
        let j = pick(i as u32 + 1)? as usize;
        if j < i {
            order.swap(i, j);
        }
    }
    Ok(())
}

/// A bitset over [`MAX_SHUFFLE`] positions, on the stack.
struct Seen([u64; MAX_SHUFFLE / 64]);

impl Seen {
    const fn new() -> Self {
        Self([0; MAX_SHUFFLE / 64])
    }
    /// Sets bit `i`; false when it was already set.
    fn insert(&mut self, i: usize) -> bool {
        let Some(word) = self.0.get_mut(i / 64) else {
            return false;
        };
        let b = 1u64 << (i % 64);
        let fresh = *word & b == 0;
        *word |= b;
        fresh
    }
    fn contains(&self, i: usize) -> bool {
        self.0
            .get(i / 64)
            .is_some_and(|&w| w & (1u64 << (i % 64)) != 0)
    }
}

/// True when `order` is a permutation of `0..order.len()` (and fits [`MAX_SHUFFLE`]).
pub fn is_permutation(order: &[u16]) -> bool {
    if order.len() > MAX_SHUFFLE {
        return false;
    }
    let mut seen = Seen::new();
    order
        .iter()
        .all(|&p| (p as usize) < order.len() && seen.insert(p as usize))
}

fn follow_cycle<T: Copy>(items: &mut [T], order: &[u16], done: &mut Seen, start: usize) {
    let Some(&first) = items.get(start) else {
        return;
    };
    let mut k = start;
    while let Some(&from) = order.get(k) {
        done.insert(k);
        let from = from as usize;
        let next = if from == start {
            Some(first)
        } else {
            items.get(from).copied()
        };
        match (items.get_mut(k), next) {
            (Some(dst), Some(v)) => *dst = v,
            _ => return,
        }
        if from == start {
            return;
        }
        k = from;
    }
}

/// Applies a shuffle's order in place: afterwards `items[k]` is the item that
/// was at `order[k]` (CR 701.24a; D20 permutes a slot's physical fields as one
/// unit). Returns false, changing nothing, when `order` is not a permutation of
/// `items`' positions.
pub fn permute<T: Copy>(items: &mut [T], order: &[u16]) -> bool {
    if order.len() != items.len() || !is_permutation(order) {
        return false;
    }
    let mut done = Seen::new();
    for start in 0..items.len() {
        if !done.contains(start) {
            follow_cycle(items, order, &mut done, start);
        }
    }
    true
}

// ---------------------------------------------------------------- sources

/// Live random results from xoshiro256** (a game's own play).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rng {
    /// The generator; its bytes are the store header's `rng` field.
    pub state: Xoshiro256,
}

impl Rng {
    /// A live source over `state`.
    pub const fn new(state: Xoshiro256) -> Self {
        Self { state }
    }
}

fn check_shuffle_len(n: usize) -> Result<(), ChanceError> {
    if n > MAX_SHUFFLE {
        Err(ChanceError::BadAsk(Ask::shuffle(n)))
    } else {
        Ok(())
    }
}

impl ChanceSource for Rng {
    const FLAG: SourceFlag = SourceFlag::Rng;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        if bound == 0 {
            return Err(ChanceError::BadAsk(Ask::chance(purpose, bound)));
        }
        Ok(self.state.below(bound))
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        check_shuffle_len(order.len())?;
        let state = &mut self.state;
        fisher_yates(order, |b| Ok(state.below(b)))
    }

    fn generator(&mut self) -> Option<&mut Xoshiro256> {
        Some(&mut self.state)
    }
}

/// Recorded random results read from a word slice, with no seed (replay and
/// import, 12 "Random results"). A record that differs from the ask in kind,
/// purpose or bound is a divergence; a tape that runs out is exhausted.
#[derive(Clone, Copy, Debug)]
pub struct Tape<'a> {
    words: &'a [u32],
    at: usize,
    draw: u32,
}

impl<'a> Tape<'a> {
    /// A tape over the encoded `words`, at its start.
    pub const fn new(words: &'a [u32]) -> Self {
        Self {
            words,
            at: 0,
            draw: 0,
        }
    }

    /// Draws read so far.
    pub const fn draws(&self) -> u32 {
        self.draw
    }

    /// True when every record has been read.
    pub const fn is_done(&self) -> bool {
        self.at >= self.words.len()
    }

    /// Reads the next record's head and bound against `ask`; on success the cursor is past them.
    fn open(&mut self, ask: Ask) -> Result<usize, ChanceError> {
        let draw = self.draw;
        let (Some(&head), Some(&bound)) = (self.words.get(self.at), self.words.get(self.at + 1))
        else {
            return Err(ChanceError::Exhausted {
                draw,
                expected: ask,
            });
        };
        let got = Ask {
            kind: head as u8,
            purpose: (head >> 8) as u8,
            bound,
        };
        if head >> 16 != 0 || got != ask {
            return Err(ChanceError::Divergence {
                draw,
                expected: ask,
                got,
            });
        }
        Ok(self.at + 2)
    }
}

impl ChanceSource for Tape<'_> {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let ask = Ask::chance(purpose, bound);
        if bound == 0 {
            return Err(ChanceError::BadAsk(ask));
        }
        let at = self.open(ask)?;
        let draw = self.draw;
        let Some(&v) = self.words.get(at) else {
            return Err(ChanceError::Exhausted {
                draw,
                expected: ask,
            });
        };
        if v >= bound {
            return Err(ChanceError::BadResult { draw });
        }
        self.at = at + 1;
        self.draw += 1;
        Ok(v)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        check_shuffle_len(order.len())?;
        let ask = Ask::shuffle(order.len());
        let at = self.open(ask)?;
        let draw = self.draw;
        let Some(rec) = self.words.get(at..at + order.len()) else {
            return Err(ChanceError::Exhausted {
                draw,
                expected: ask,
            });
        };
        let n = order.len() as u32;
        for (o, &w) in order.iter_mut().zip(rec) {
            if w >= n {
                return Err(ChanceError::BadResult { draw });
            }
            *o = w as u16;
        }
        if !is_permutation(order) {
            return Err(ChanceError::BadResult { draw });
        }
        self.at = at + order.len();
        self.draw += 1;
        Ok(())
    }
}

/// What `gx-search` supplies when determinising: a chosen result per draw.
pub trait Picker {
    /// The chosen value in `0..bound` for `purpose`.
    fn pick(&mut self, purpose: Purpose, bound: u32) -> u32;

    /// The chosen order of `order.len()` cards (`order[k]` = old position now at `k`).
    /// False when the picker could not give one. The default runs Fisher-Yates
    /// with each swap from [`Picker::pick`] (purpose `Pick`), failing on an
    /// out-of-range pick.
    fn order(&mut self, order: &mut [u16]) -> bool {
        fisher_yates(order, |b| {
            let v = self.pick(Purpose::Pick, b);
            if v < b { Ok(v) } else { Err(()) }
        })
        .is_ok()
    }
}

/// Random results chosen by search when determinising (03, 12); a pick out
/// of range or an order that is not a permutation is an error, never clamped.
#[derive(Debug)]
pub struct Search<P: Picker> {
    /// The picker.
    pub picker: P,
    draw: u32,
}

impl<P: Picker> Search<P> {
    /// A search source over `picker`.
    pub const fn new(picker: P) -> Self {
        Self { picker, draw: 0 }
    }
}

impl<P: Picker> ChanceSource for Search<P> {
    const FLAG: SourceFlag = SourceFlag::Search;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        if bound == 0 {
            return Err(ChanceError::BadAsk(Ask::chance(purpose, bound)));
        }
        let v = self.picker.pick(purpose, bound);
        if v >= bound {
            return Err(ChanceError::BadResult { draw: self.draw });
        }
        self.draw += 1;
        Ok(v)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        check_shuffle_len(order.len())?;
        if !self.picker.order(order) || !is_permutation(order) {
            return Err(ChanceError::BadResult { draw: self.draw });
        }
        self.draw += 1;
        Ok(())
    }
}

// ---------------------------------------------------------------- recording

/// Writes random results in the tape encoding into a caller's word buffer.
#[derive(Debug)]
pub struct Recorder<'a> {
    buf: &'a mut [u32],
    len: usize,
}

impl<'a> Recorder<'a> {
    /// An empty recorder over `buf`.
    pub fn new(buf: &'a mut [u32]) -> Self {
        Self { buf, len: 0 }
    }

    /// The words written so far.
    pub fn words(&self) -> &[u32] {
        self.buf.get(..self.len).unwrap_or(self.buf)
    }

    fn put(&mut self, ws: &[u32]) -> Result<(), ChanceError> {
        let end = self.len + ws.len();
        let dst = self
            .buf
            .get_mut(self.len..end)
            .ok_or(ChanceError::TapeFull)?;
        dst.copy_from_slice(ws);
        self.len = end;
        Ok(())
    }

    /// Records a `Chance` result.
    pub fn chance(&mut self, purpose: Purpose, bound: u32, value: u32) -> Result<(), ChanceError> {
        self.put(&[Ask::chance(purpose, bound).head(), bound, value])
    }

    /// Records a `Shuffle` order; nothing is written when it does not fit.
    pub fn shuffle(&mut self, order: &[u16]) -> Result<(), ChanceError> {
        if self.len + 2 + order.len() > self.buf.len() {
            return Err(ChanceError::TapeFull);
        }
        let ask = Ask::shuffle(order.len());
        self.put(&[ask.head(), ask.bound])?;
        for &o in order {
            self.put(&[o as u32])?;
        }
        Ok(())
    }
}

/// A source that records every result it passes on: the live half of a
/// `Full` journal's random results (the journal keeps results, not draws).
#[derive(Debug)]
pub struct Recording<'a, S: ChanceSource> {
    /// The source results come from.
    pub inner: S,
    /// Where they are written.
    pub rec: Recorder<'a>,
}

impl<S: ChanceSource> ChanceSource for Recording<'_, S> {
    const FLAG: SourceFlag = S::FLAG;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let v = self.inner.chance(purpose, bound)?;
        self.rec.chance(purpose, bound, v)?;
        Ok(v)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        self.inner.shuffle(order)?;
        self.rec.shuffle(order)
    }

    fn shuffle_for(&mut self, seat: u8, order: &mut [u16]) -> Result<(), ChanceError> {
        self.inner.shuffle_for(seat, order)?;
        self.rec.shuffle(order)
    }

    fn generator(&mut self) -> Option<&mut Xoshiro256> {
        self.inner.generator()
    }
}
