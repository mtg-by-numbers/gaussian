//! `gx-prog::filter::codec`: a [`Filter`] in a routine's constant pool
//! (02 "Filters in routines"). The words carry the clauses, atoms, subtype
//! runs and operands; read-sets are not carried; `decode` derives them again.

use super::{Filter, MAX_ATOMS, MAX_CLAUSES, MAX_OPERANDS, MAX_SUBS, Operand};

/// Words of the longest encoded filter: a count word, nine per clause, two
/// per atom, one per two subtype ids and four per operand ([`Filter::encode`]).
pub const MAX_WORDS: usize = 1 + 9 * MAX_CLAUSES + 2 * MAX_ATOMS + MAX_SUBS / 2 + 4 * MAX_OPERANDS;

impl Filter {
    /// Words [`Filter::encode`] writes for this filter.
    pub const fn words(&self) -> usize {
        1 + 9 * self.n as usize
            + 2 * self.atoms_n as usize
            + (self.subs_n as usize).div_ceil(2)
            + 4 * self.ops_n as usize
    }

    /// Writes the filter into a routine's constant pool (D14: constants in
    /// the program), so an op's `filter` operand names its first word
    /// (02 "Filters in routines"): a count word (`n`, `atoms_n << 8`,
    /// `subs_n << 16`, `ops_n << 24`), then per clause its mask and want as
    /// four little-endian words each and its patch, then per atom (kind,
    /// cmp << 8, clauses << 16) and its value, then the subtype ids two per
    /// word, then per operand (kind, prop << 8, reg << 16) and `arg` as two
    /// words. Returns the words written, 0 when `out` is too short.
    pub fn encode(&self, out: &mut [u32]) -> usize {
        let len = self.words();
        let Some(out) = out.get_mut(..len) else {
            return 0;
        };
        let mut it = out.iter_mut();
        let mut put = |v: u32| {
            if let Some(w) = it.next() {
                *w = v;
            }
        };
        put(u32::from(self.n)
            | u32::from(self.atoms_n) << 8
            | u32::from(self.subs_n) << 16
            | u32::from(self.ops_n) << 24);
        for c in self.clauses.iter().take(usize::from(self.n)) {
            for x in [c.mask, c.want] {
                for k in 0..4 {
                    put((x >> (32 * k)) as u32);
                }
            }
            put(u32::from(c.patch));
        }
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            put(u32::from(a.kind) | u32::from(a.cmp) << 8 | u32::from(a.clauses) << 16);
            put(a.value as u16 as u32);
        }
        for pair in self
            .subs
            .get(..usize::from(self.subs_n))
            .unwrap_or(&[])
            .chunks(2)
        {
            let (lo, hi) = match *pair {
                [lo, hi] => (lo, hi),
                [lo] => (lo, 0),
                _ => (0, 0),
            };
            put(u32::from(lo) | u32::from(hi) << 16);
        }
        for o in self.ops.iter().take(usize::from(self.ops_n)) {
            put(u32::from(o.kind) | u32::from(o.prop) << 8 | u32::from(o.reg) << 16);
            put(o.arg as u32);
            put((o.arg >> 32) as u32);
            put(u32::from(o.ext));
        }
        len
    }

    /// Reads a filter [`Filter::encode`] wrote at the start of `words`;
    /// `None` when the words are short or name too many clauses, atoms or
    /// operands. Its read-sets are filled from the clauses and atoms
    /// ([`Filter::with_reads`]), so every question about what it reads
    /// answers as it does for the compiled filter that was encoded.
    pub fn decode(words: &[u32]) -> Option<Filter> {
        let head = *words.first()?;
        let (n, an) = ((head & 0xff) as usize, (head >> 8 & 0xff) as usize);
        let (sn, on) = ((head >> 16 & 0xff) as usize, (head >> 24) as usize);
        if n > MAX_CLAUSES || an > MAX_ATOMS || sn > MAX_SUBS || on > MAX_OPERANDS {
            return None;
        }
        let mut f = Filter::ANY;
        let mut it = words.get(1..)?.iter().copied();
        let wide = |it: &mut dyn Iterator<Item = u32>| -> Option<u128> {
            let mut x = 0u128;
            for k in 0..4 {
                x |= u128::from(it.next()?) << (32 * k);
            }
            Some(x)
        };
        for c in f.clauses.iter_mut().take(n) {
            c.mask = wide(&mut it)?;
            c.want = wide(&mut it)?;
            c.patch = it.next()? as u8;
        }
        for a in f.atoms.iter_mut().take(an) {
            let w = it.next()?;
            (a.kind, a.cmp, a.clauses) = (w as u8, (w >> 8) as u8, (w >> 16) as u8);
            // Fits: the i16 the encoder wrote as a u16 word, read back bit for bit.
            a.value = it.next()? as u16 as i16;
        }
        for (k, pair) in f.subs.chunks_mut(2).take(sn.div_ceil(2)).enumerate() {
            let w = it.next()?;
            for (j, cell) in pair.iter_mut().enumerate() {
                if 2 * k + j < sn {
                    *cell = (w >> (16 * j)) as u16;
                }
            }
        }
        for o in f.ops.iter_mut().take(on) {
            let w = it.next()?;
            let (lo, hi, ext) = (it.next()?, it.next()?, it.next()?);
            *o = Operand {
                kind: w as u8,
                prop: (w >> 8) as u8,
                reg: (w >> 16) as u8,
                arg: u64::from(lo) | u64::from(hi) << 32,
                ext: ext as u16,
            };
        }
        f.subs_n = sn as u8;
        f.ops_n = on as u8;
        f.n = n as u8;
        f.atoms_n = an as u8;
        Some(f.with_reads())
    }
}
