//! `gx-prog::filter::x`: atoms that compare against an operand value
//! ([`cmp::OPND0`], [`cmp::OPND1`], CR 107.3a, 601.2b), read through
//! [`FilterCx::x`] and [`FilterCx::x1`].

use super::{Candidate, Filter, FilterCx, cmp};

/// [`FilterCx::x`] of a spell not yet announced (a castability check before
/// CR 601.2b): every operand atom holds, since some X may make it.
pub const X_UNANNOUNCED: i16 = i16::MIN;

impl Filter {
    /// Whether an atom compares against the announced X, so [`FilterCx::x`]
    /// must be filled (CR 107.3a): a filter with no atom pays one compare.
    pub const fn reads_x(&self) -> bool {
        self.needs & super::needs::X != 0
    }
}

/// [`FilterCx::x`] or [`FilterCx::x1`] of an operand whose value does not
/// exist (a routine register that is dead, CR 608.2b): its atom fails, where
/// [`X_UNANNOUNCED`] makes it hold. A live value never takes this one.
pub const X_DEAD: i16 = i16::MIN + 1;

/// An announced X (a `u16` on the wire, CR 107.3a) as a [`FilterCx::x`]
/// value, saturating at `i16::MAX`: past it a bare cast would wrap negative.
#[inline]
pub const fn x_i16(v: u32) -> i16 {
    if v > i16::MAX as u32 {
        i16::MAX
    } else {
        v as i16
    }
}

/// `v` saturated to the `i16` range (power and toughness keep `i16`, #3015).
#[inline]
pub const fn sat_i16(v: i32) -> i16 {
    if v > i16::MAX as i32 {
        i16::MAX
    } else if v < i16::MIN as i32 {
        i16::MIN
    } else {
        v as i16
    }
}

/// The comparison code and right side of an atom with code `code` and
/// constant `k`: an operand atom's right side is the operand's value plus `k`
/// (CR 107.3a); `None` when the value is not known yet, where the atom holds.
#[inline]
pub(super) fn side(code: u8, k: i16, cx: &FilterCx) -> Option<(u8, i16)> {
    if code & cmp::OPND_MASK == 0 {
        return Some((code, k));
    }
    let v = if code & cmp::OPND1 != 0 { cx.x1 } else { cx.x };
    if v == X_UNANNOUNCED {
        return None;
    }
    if v == X_DEAD {
        // No such comparison: the atom fails (CR 608.2b).
        return Some((u8::MAX, 0));
    }
    Some((code & !cmp::OPND_MASK, k.saturating_add(v)))
}

/// Bits `j` of a 64-wide window with `j >= t`.
const fn from(t: i32) -> u64 {
    match t {
        ..=0 => !0,
        1..=63 => !0 << t,
        _ => 0,
    }
}

/// Bits `j` of a 64-wide window with `j <= t`.
const fn upto(t: i32) -> u64 {
    match t {
        ..0 => 0,
        0..63 => (1u64 << (t + 1)) - 1,
        _ => !0,
    }
}

/// The window bits of X for which `v code X + k` holds (CR 107.3a): with
/// `t = v - k` the compare reads `X code' t`, and bit `j` is X = `base + j`.
fn atom_bits(code: u8, (v, k): (i16, i16), base: u16) -> u64 {
    let t = i32::from(v) - i32::from(k) - i32::from(base);
    match code {
        cmp::EQ if (0..64).contains(&t) => 1u64 << t,
        cmp::EQ => 0,
        cmp::NE => !atom_bits(cmp::EQ, (v, k), base),
        // v < X + k  is  X > t.
        cmp::LT => from(t + 1),
        cmp::LE => from(t),
        // v > X + k  is  X < t.
        cmp::GT => upto(t - 1),
        cmp::GE => upto(t),
        _ => 0,
    }
}

/// Whether atom code `code` of `f` reads the announced X (an operand 0 that is
/// not a computed value, CR 107.3a).
fn reads_announced(f: &Filter, code: u8) -> bool {
    code & cmp::OPND0 != 0 && (f.ops_n == 0 || !f.ops[0].is_computed())
}

/// The X values 0 to 63 for which candidate `c` passes `f`: bit k is set when
/// X = k makes it pass, every atom that does not read X tested as
/// [`test`](super::test) does and the clause masks OR-ed (CR 107.3a, 601.2b;
/// castability judges a target before X is announced).
pub fn x_mask(f: &Filter, c: &Candidate, cx: &FilterCx) -> u64 {
    x_mask_from(f, c, cx, 0)
}

/// [`x_mask`] for the 64 values of X from `base`: bit j is X = `base + j`.
pub fn x_mask_from(f: &Filter, c: &Candidate, cx: &FilterCx, base: u16) -> u64 {
    if f.n == 0 {
        return clause_bits(f, c, cx, (0xff, true), base);
    }
    let mut out = 0;
    for (k, cl) in f.clauses.iter().take(usize::from(f.n)).enumerate() {
        let (m, w) = super::patched(cl, cx);
        let other = (!super::patch::ctrl_ne(cl.patch)
            || c.sig & (0xffu128 << super::sig::CTL) & !m != 0)
            && (!super::patch::owner_ne(cl.patch)
                || c.sig & (0xffu128 << super::sig::OWNER) & !m != 0);
        if c.sig & m == w && other {
            out |= clause_bits(f, c, cx, (1u8 << (k & 7), false), base);
        }
    }
    out
}

/// The window bits at which every atom that applies to a clause (`bit`, or
/// every atom with `every`) holds.
fn clause_bits(
    f: &Filter,
    c: &Candidate,
    cx: &FilterCx,
    (bit, every): (u8, bool),
    base: u16,
) -> u64 {
    let mut m = !0u64;
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        if !every && a.clauses & bit == 0 {
            continue;
        }
        let Some(side) = super::eval::lhs(f, a, c, cx) else {
            return 0;
        };
        if reads_announced(f, a.cmp) {
            m &= atom_bits(a.cmp & !cmp::OPND_MASK, side, base);
        } else if !super::eval::holds(f, a, c, cx) {
            return 0;
        }
    }
    m
}
