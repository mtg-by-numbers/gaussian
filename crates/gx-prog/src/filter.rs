//! `gx-prog::filter`: filter records, clauses and read-sets, and the test
//! that runs them (02 "Filter form", "Algorithms: filter test").
//!
//! A [`Filter`] is at most [`MAX_CLAUSES`] signature [`Clause`]s, each
//! `(sig & mask) == want` after its context patch, then at most
//! [`MAX_ATOMS`] residual [`Atom`]s that read the candidate's `chars`
//! fields the signature does not hold (power, toughness, mana value). A
//! filter with no clause has no signature test; one with no atom has no
//! residual. Context-relative atoms ("you control", "an opponent
//! controls", "you own") are patches: the clause ORs one-hot(seat) into its
//! mask, and into its want for `EQ` patches (02 "Context-relative atoms").
//!
//! The residual is a short list of predicate atoms, not a routine: the
//! filter is tested where no `Resolve` frame runs (target legality, 115.1,
//! 608.2b), and each atom is what a two-op residual routine (`GET`, a
//! compare, `RETURN`) would compute (02 "Filter form", decision of
//! 2026-11-29). Nothing here allocates or panics; a [`Filter`] is `Copy`
//! and holds no reference, so a target specification carries it inline.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::op::spec::chars_field::{self as cf, FieldMask};
use crate::op::spec::facet::{self as f, FacetSet};

/// Clauses a filter holds, at most (02-filter `clause_count`).
pub const MAX_CLAUSES: usize = 4;
/// Residual atoms a filter holds, at most.
pub const MAX_ATOMS: usize = 4;

/// Bit positions of the 02-signature fields in the 128-bit signature.
pub mod sig {
    /// Card types: 16 bits.
    pub const TYPES: u32 = 0;
    /// Supertypes: 8 bits.
    pub const SUPER: u32 = 16;
    /// Colours: 8 bits (W U B R G colourless multicoloured).
    pub const COLOURS: u32 = 24;
    /// Controller, one-hot.
    pub const CTL: u32 = 32;
    /// Owner, one-hot.
    pub const OWNER: u32 = 40;
    /// Zone, one-hot (library 0 to command 6).
    pub const ZONE: u32 = 48;
    /// Status: 16 bits.
    pub const STATUS: u32 = 64;
    /// Keywords: 48 bits.
    pub const KEYWORDS: u32 = 80;
}

/// Status bits of the signature's `status` field (02-signature order).
pub mod status {
    /// Tapped.
    pub const TAPPED: u32 = 0;
    /// A token (CR 111.1).
    pub const TOKEN: u32 = 4;
    /// Attacking (CR 506.4).
    pub const ATTACKING: u32 = 7;
    /// Blocking (CR 506.4).
    pub const BLOCKING: u32 = 8;
    /// A card (CR 108.1): not a token, copy or ability.
    pub const CARD: u32 = 13;
    /// A permanent (CR 110.1): on the battlefield.
    pub const PERMANENT: u32 = 14;
}

/// Context patch kinds (02-filter `patch`).
pub mod patch {
    /// No patch.
    pub const NONE: u8 = 0;
    /// The candidate's controller is the context's controller (CR 109.5).
    pub const CTRL_EQ: u8 = 1;
    /// The candidate's controller is another seat (an opponent, 102.3).
    pub const CTRL_NE: u8 = 2;
    /// The candidate's owner is the context's controller (CR 108.3).
    pub const OWNER_EQ: u8 = 3;
    /// The candidate's owner is another seat.
    pub const OWNER_NE: u8 = 4;
}

/// One signature test with its context patch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Clause {
    /// Signature bits the clause looks at.
    pub mask: u128,
    /// Their required values.
    pub want: u128,
    /// A [`patch`] kind.
    pub patch: u8,
}

/// Residual atom kinds.
pub mod atom {
    /// Power (CR 208.1).
    pub const POWER: u8 = 1;
    /// Toughness (CR 208.1).
    pub const TOUGHNESS: u8 = 2;
    /// Mana value (CR 202.3).
    pub const MANA_VALUE: u8 = 3;
}

/// Comparisons of a residual atom (CR 107.1 numbers).
pub mod cmp {
    /// Equal.
    pub const EQ: u8 = 0;
    /// Not equal.
    pub const NE: u8 = 1;
    /// Less than.
    pub const LT: u8 = 2;
    /// Less than or equal.
    pub const LE: u8 = 3;
    /// Greater than.
    pub const GT: u8 = 4;
    /// Greater than or equal.
    pub const GE: u8 = 5;
}

/// One residual predicate: `property cmp value`, for the clauses in
/// `clauses` (bit k for clause k; a filter with no clause runs every atom).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Atom {
    /// An [`atom`] kind.
    pub kind: u8,
    /// A [`cmp`] code.
    pub cmp: u8,
    /// The constant compared against.
    pub value: i16,
    /// Clauses it applies to.
    pub clauses: u8,
}

/// One compiled filter (02 `FilterRec`), held inline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Filter {
    /// The clauses; the first `n` are used.
    pub clauses: [Clause; MAX_CLAUSES],
    /// Clauses used.
    pub n: u8,
    /// The residual atoms; the first `atoms_n` are used.
    pub atoms: [Atom; MAX_ATOMS],
    /// Atoms used.
    pub atoms_n: u8,
    /// Chars fields of the candidate it reads (D12).
    pub chars_reads: FieldMask,
    /// Store facets of the candidate it reads.
    pub self_reads: FacetSet,
    /// Store facets of the context (the source's controller) it reads.
    pub ctx_reads: FacetSet,
}

impl Filter {
    /// The filter every object passes: no clause, no atom, no reads.
    pub const ANY: Filter = Filter {
        clauses: [Clause {
            mask: 0,
            want: 0,
            patch: patch::NONE,
        }; MAX_CLAUSES],
        n: 0,
        atoms: [Atom {
            kind: 0,
            cmp: 0,
            value: 0,
            clauses: 0,
        }; MAX_ATOMS],
        atoms_n: 0,
        chars_reads: 0,
        self_reads: 0,
        ctx_reads: 0,
    };

    /// Whether every object passes (the test costs one compare).
    pub const fn is_any(&self) -> bool {
        self.n == 0 && self.atoms_n == 0
    }

    /// The read-sets of the bits in `mask` and of the atoms, as 02
    /// "Read-sets and write-sets" lists them: the compiler calls it once.
    pub fn with_reads(mut self) -> Self {
        let mut chars: FieldMask = 0;
        let mut own: FacetSet = 0;
        let mut ctx: FacetSet = 0;
        let field = |m: u128, at: u32, bits: u32| (m >> at) & ((1u128 << bits) - 1) != 0;
        for c in self.clauses.iter().take(usize::from(self.n)) {
            let m = c.mask;
            if field(m, sig::TYPES, 24) {
                chars |= cf::CHARS_TYPES;
            }
            if field(m, sig::COLOURS, 8) {
                chars |= cf::CHARS_COLORS;
            }
            if field(m, sig::CTL, 8) || matches!(c.patch, patch::CTRL_EQ | patch::CTRL_NE) {
                chars |= cf::CHARS_CONTROLLER;
            }
            if field(m, sig::OWNER, 8) || matches!(c.patch, patch::OWNER_EQ | patch::OWNER_NE) {
                own |= f::OWNER;
            }
            if field(m, sig::ZONE, 8) || field(m, sig::STATUS + status::CARD, 2) {
                own |= f::ZONE;
            }
            if field(m, sig::STATUS + status::TAPPED, 1) {
                own |= f::TAPPED;
            }
            if field(m, sig::STATUS + status::ATTACKING, 2) {
                own |= f::COMBAT;
            }
            if field(m, sig::KEYWORDS, 48) {
                chars |= cf::CHARS_ABILITIES;
            }
            if c.patch != patch::NONE {
                ctx |= f::CONTROLLER;
            }
        }
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            chars |= match a.kind {
                atom::MANA_VALUE => cf::CHARS_COPY,
                _ => cf::CHARS_PT,
            };
        }
        self.chars_reads = chars;
        self.self_reads = own;
        self.ctx_reads = ctx;
        self
    }
}

impl Default for Filter {
    fn default() -> Self {
        Self::ANY
    }
}

/// What a filter reads of one candidate: its signature and the residual
/// `chars` fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Candidate {
    /// The candidate's 128-bit signature.
    pub sig: u128,
    /// Power.
    pub power: i16,
    /// Toughness.
    pub toughness: i16,
    /// Mana value.
    pub mana_value: u8,
}

/// The context a filter's patches read: the seat that controls the
/// ability (CR 109.5: "you").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FilterCx {
    /// The ability's controller.
    pub controller: u8,
}

const fn one_hot(seat: u8, at: u32) -> u128 {
    if seat < 8 {
        1u128 << (at + seat as u32)
    } else {
        0
    }
}

/// The clause's (mask, want) after its patch for context `cx`.
pub const fn patched(c: &Clause, cx: &FilterCx) -> (u128, u128) {
    let (mut m, mut w) = (c.mask, c.want);
    match c.patch {
        patch::CTRL_EQ => {
            m |= one_hot(cx.controller, sig::CTL);
            w |= one_hot(cx.controller, sig::CTL);
        }
        patch::CTRL_NE => m |= one_hot(cx.controller, sig::CTL),
        patch::OWNER_EQ => {
            m |= one_hot(cx.controller, sig::OWNER);
            w |= one_hot(cx.controller, sig::OWNER);
        }
        patch::OWNER_NE => m |= one_hot(cx.controller, sig::OWNER),
        _ => {}
    }
    (m, w)
}

const fn holds(a: &Atom, c: &Candidate) -> bool {
    let v = match a.kind {
        atom::POWER => c.power,
        atom::TOUGHNESS => c.toughness,
        atom::MANA_VALUE => c.mana_value as i16,
        _ => return false,
    };
    match a.cmp {
        cmp::EQ => v == a.value,
        cmp::NE => v != a.value,
        cmp::LT => v < a.value,
        cmp::LE => v <= a.value,
        cmp::GT => v > a.value,
        cmp::GE => v >= a.value,
        _ => false,
    }
}

/// Whether candidate `c` passes filter `f` in context `cx` (02 "filter
/// test"): the first clause that matches picks the atoms that apply.
pub fn test(f: &Filter, c: &Candidate, cx: &FilterCx) -> bool {
    let mut hit: u8 = 0xff;
    if f.n == 0 {
        hit = 0;
    } else {
        for (k, cl) in f.clauses.iter().take(usize::from(f.n)).enumerate() {
            let (m, w) = patched(cl, cx);
            // CTRL_NE and OWNER_NE need some other seat's bit: an object
            // with no controller is controlled by no opponent.
            let other = match cl.patch {
                patch::CTRL_NE => c.sig & (0xffu128 << sig::CTL) & !m != 0,
                patch::OWNER_NE => c.sig & (0xffu128 << sig::OWNER) & !m != 0,
                _ => true,
            };
            if c.sig & m == w && other {
                hit = k as u8;
                break;
            }
        }
    }
    if hit == 0xff {
        return false;
    }
    let every = f.n == 0;
    let bit = 1u8 << (hit & 7);
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .all(|a| (!every && a.clauses & bit == 0) || holds(a, c))
}
