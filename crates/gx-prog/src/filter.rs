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
//! 2026-11-29). An atom that reads the ability rather than the candidate
//! (the source itself, the object it is attached to, the creature type or
//! colour it chose, CR 607.2) reads [`FilterCx`] instead. Nothing here
//! allocates or panics; a [`Filter`] is `Copy` and holds no reference, so a
//! target specification carries it inline.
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
    /// A spell on the stack, not an ability (CR 112.1).
    pub const SPELL: u32 = 11;
    /// A card (CR 108.2): not a token, copy or ability.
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
    /// Controller is the context's controller and owner is too ("you own
    /// and control", CR 108.3, 109.4).
    pub const CTRL_EQ_OWNER_EQ: u8 = 5;
    /// Controller is the context's controller, owner another seat.
    pub const CTRL_EQ_OWNER_NE: u8 = 6;
    /// Controller another seat, owner the context's controller.
    pub const CTRL_NE_OWNER_EQ: u8 = 7;
    /// Controller another seat, owner another seat.
    pub const CTRL_NE_OWNER_NE: u8 = 8;

    /// Whether the patch constrains the controller.
    pub const fn has_ctrl(p: u8) -> bool {
        matches!(p, CTRL_EQ | CTRL_NE | CTRL_EQ_OWNER_EQ..=CTRL_NE_OWNER_NE)
    }
    /// Whether the patch constrains the owner.
    pub const fn has_owner(p: u8) -> bool {
        matches!(p, OWNER_EQ | OWNER_NE | CTRL_EQ_OWNER_EQ..=CTRL_NE_OWNER_NE)
    }
    /// Whether the controller half is "another seat".
    pub const fn ctrl_ne(p: u8) -> bool {
        matches!(p, CTRL_NE | CTRL_NE_OWNER_EQ | CTRL_NE_OWNER_NE)
    }
    /// Whether the owner half is "another seat".
    pub const fn owner_ne(p: u8) -> bool {
        matches!(p, OWNER_NE | CTRL_EQ_OWNER_NE | CTRL_NE_OWNER_NE)
    }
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

pub mod atom;
mod codes;
pub mod needs;
mod subs;
pub use codes::{prop, seats};
pub use subs::MAX_SUBS;

/// The "attacking a seat" codes and the flag that reads them (CR 508.1b).
pub mod defender;
mod x;
pub use x::X_UNANNOUNCED;

/// [`FilterCx::chosen_colour`] of a source with no chosen colour: a colour
/// index of its own, since 0 is white (CR 105.1).
pub const NO_CHOSEN_COLOUR: u8 = u8::MAX;

/// [`FilterCx::protector`] of a source with no protector, or with no
/// protector designation of its own (a seat is 0 to 7, CR 310.9).
pub const NO_PROTECTOR: u8 = u8::MAX;

/// Subtype id cells a face or a changed `chars` entry carries (CR 205.3):
/// no card of the pinned release prints more than four; 0 is an empty
/// cell (02 "Subtypes in faces and filters").
pub const SUBTYPE_CELLS: usize = 4;

/// A subtype part's `arg` that means every creature type (CR 205.3m,
/// 702.73a) in place of packed ids.
pub const ALL_CREATURE_TYPES: u64 = u64::MAX;

/// One object's subtype ids, empty cells 0.
pub type Subtypes = [u16; SUBTYPE_CELLS];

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
    /// Flag on a code: the right side is the announced X plus the value
    /// ([`FilterCx::x`], CR 107.3a).
    pub const X: u8 = 8;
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
    /// Precomputed [`needs`] bits: the facts a tester fills; sits in alignment padding.
    pub needs: u16,
    /// Chars fields of the candidate it reads (D12).
    pub chars_reads: FieldMask,
    /// Store facets of the candidate it reads.
    pub self_reads: FacetSet,
    /// Store facets of the context (the source's controller) it reads.
    pub ctx_reads: FacetSet,
    /// Subtype ids the [`atom::SUBTYPE_IN`] runs name; the first `subs_n` are used.
    pub subs: [u16; MAX_SUBS],
    /// Subtype ids used.
    pub subs_n: u8,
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
        needs: 0,
        chars_reads: 0,
        self_reads: 0,
        ctx_reads: 0,
        subs: [0; MAX_SUBS],
        subs_n: 0,
    };

    /// The filter that selects the resolving batch trigger's event group
    /// (CR 603.2c, 608.2c): every member of the group passes.
    pub const EVENT_GROUP: Filter = Filter {
        atoms: [
            Atom {
                kind: atom::EVENT_GROUP,
                cmp: cmp::EQ,
                value: 1,
                clauses: 0xff,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
        ],
        atoms_n: 1,
        needs: needs::EVENT_GROUP,
        ..Filter::ANY
    };

    /// Whether every object passes (the test costs one compare).
    pub const fn is_any(&self) -> bool {
        self.n == 0 && self.atoms_n == 0
    }

    /// Whether this filter selects the resolving trigger's event group
    /// rather than scanning slots (precomputed, one bit test).
    pub const fn is_event_group(&self) -> bool {
        self.needs & needs::EVENT_GROUP != 0
    }

    /// Whether an atom tests a subtype, so the candidate's subtype cells
    /// must be filled ([`Candidate::subtypes`]): one bit test, and a decoded
    /// filter answers too. The chosen-type atom reads them too (CR 607.2).
    pub const fn reads_subtypes(&self) -> bool {
        self.needs & needs::SUBTYPES != 0
    }

    /// Whether an atom tests the commander marker, so [`Candidate::commander`]
    /// must be filled (CR 903.3): one bit test, and a decoded filter answers too.
    pub const fn reads_commander(&self) -> bool {
        self.needs & needs::COMMANDER != 0
    }

    /// Whether an atom reads the choice the source's ability is linked to
    /// (CR 607.2), so [`FilterCx::chosen_type`] and
    /// [`FilterCx::chosen_colour`] must be filled: one bit test.
    pub const fn reads_chosen(&self) -> bool {
        self.needs & needs::CHOSEN != 0
    }

    /// Whether an atom tests the player who protects the source (CR 310.9e),
    /// so [`FilterCx::protector`] must be filled: one bit test.
    pub const fn reads_protector(&self) -> bool {
        self.needs & needs::PROTECTOR != 0
    }

    /// Whether an atom tests the object the source is attached to now, so
    /// [`FilterCx::attached`] must be filled (CR 301.5, 303.4): one bit test.
    pub const fn reads_attached(&self) -> bool {
        self.needs & needs::ATTACHED != 0
    }

    /// Whether an atom tests the new object the source became in its public
    /// destination zone, so [`FilterCx::source_card`] must be filled
    /// (CR 400.7e, 603.6): one bit test.
    pub const fn reads_source_card(&self) -> bool {
        self.needs & needs::SOURCE_CARD != 0
    }

    /// The [`needs`] word of the atoms.
    fn atom_needs(&self) -> u16 {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .fold(0, |n, a| n | needs::of_atom(a.kind, a.cmp))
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
            if field(m, sig::CTL, 8) || patch::has_ctrl(c.patch) {
                chars |= cf::CHARS_CONTROLLER;
            }
            if field(m, sig::OWNER, 8) || patch::has_owner(c.patch) {
                own |= f::OWNER;
            }
            if field(m, sig::ZONE, 8) || field(m, sig::STATUS + status::SPELL, 4) {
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
            match a.kind {
                atom::MANA_VALUE => chars |= cf::CHARS_COPY,
                // The face's cells are read through the copy value.
                atom::SUBTYPE | atom::SUBTYPE_IN | atom::CHOSEN_TYPE => {
                    chars |= cf::CHARS_SUBTYPES | cf::CHARS_COPY;
                }
                atom::CHOSEN_COLOUR => chars |= cf::CHARS_COLORS,
                atom::SOURCE => ctx |= f::ZONE,
                // The new object the source became in its public destination zone.
                atom::SOURCE_CARD => ctx |= f::ZONE,
                atom::ATTACHED => ctx |= f::ATTACH,
                atom::TYPE_ANY => chars |= cf::CHARS_TYPES,
                // The marker is store state the tester reads from the slot,
                // never a `chars` field here (CR 903.3a).
                atom::COMMANDER => {}
                // The combat defence is store state the tester reads from the
                // combat table, never a `chars` field here.
                atom::ATTACKING_SEAT => {}
                // CR 310.9e: the candidate's controller, and the protector
                // designation on the source's own slot.
                atom::PROTECTOR => {
                    chars |= cf::CHARS_CONTROLLER;
                    ctx |= f::DESIGNATION;
                }
                atom::EVENT_GROUP => ctx |= f::STACK,
                _ => chars |= cf::CHARS_PT,
            }
        }
        self.needs = self.atom_needs();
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
    /// Its subtype ids (CR 205.3), filled only for a filter that
    /// [reads them](Filter::reads_subtypes); empty cells 0.
    pub subtypes: Subtypes,
    /// The candidate as an object reference (`ObjRef::to_u32`), compared whole
    /// against [`FilterCx::source`] ([`atom::SOURCE`]),
    /// [`FilterCx::source_card`] ([`atom::SOURCE_CARD`]), and
    /// [`FilterCx::attached`] ([`atom::ATTACHED`]).
    pub obj: u32,
    /// Whether it is a commander (CR 903.3): its slot's commander marker is
    /// set and it is neither a token nor a copy (CR 903.3a, 707.2). Filled
    /// only for a filter that [reads it](Filter::reads_commander).
    pub commander: bool,
    /// The seat it attacks, as a [`defender`] code (CR 508.1b), filled only
    /// for a filter that [reads it](Filter::reads_defender).
    pub defender: u8,
}

/// The context a filter's patches, its source atoms and its chosen atoms
/// read: the seat that controls the ability (CR 109.5: "you"), its source and
/// the choice the source's ability is linked to (CR 607.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FilterCx {
    /// The ability's controller.
    pub controller: u8,
    /// The ability's source as an object reference (CR 113.7), 0 for none:
    /// a filter with no [`atom::SOURCE`] atom never reads it.
    pub source: u32,
    /// The object the ability's source is attached to now (CR 301.5, 303.4),
    /// 0 for none: a filter with no [`atom::ATTACHED`] atom never reads it.
    pub attached: u32,
    /// The new object the ability's source became in its public destination
    /// zone (CR 400.7e, 603.6), 0 for none: a filter with no
    /// [`atom::SOURCE_CARD`] atom never reads it.
    pub source_card: u32,
    /// The creature type the ability's source chose as it entered (a subtype
    /// id; CR 607.2, 614.1c), 0 for none: a subtype id is never 0, and a
    /// filter with no [`atom::CHOSEN_TYPE`] atom never reads it.
    pub chosen_type: u16,
    /// The colour index the ability's source chose as it entered (CR 607.2,
    /// 105.1), [`NO_CHOSEN_COLOUR`] for none: a filter with no
    /// [`atom::CHOSEN_COLOUR`] atom never reads it.
    pub chosen_colour: u8,
    /// The player who protects the ability's source (CR 310.9e), a seat, or
    /// [`NO_PROTECTOR`] for a source with no protector: a filter with no
    /// [`atom::PROTECTOR`] atom never reads it.
    pub protector: u8,
    /// The announced X (CR 107.3a; [`X_UNANNOUNCED`] before it), for [`cmp::X`].
    pub x: i16,
}

impl FilterCx {
    /// The context with no controller, no source and no choice: what a filter
    /// with only signature tests needs.
    pub const EMPTY: Self = Self {
        controller: 0,
        source: 0,
        attached: 0,
        source_card: 0,
        chosen_type: 0,
        chosen_colour: NO_CHOSEN_COLOUR,
        protector: NO_PROTECTOR,
        x: 0,
    };
}

impl Default for FilterCx {
    fn default() -> Self {
        Self::EMPTY
    }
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
    if patch::has_ctrl(c.patch) {
        m |= one_hot(cx.controller, sig::CTL);
        if !patch::ctrl_ne(c.patch) {
            w |= one_hot(cx.controller, sig::CTL);
        }
    }
    if patch::has_owner(c.patch) {
        m |= one_hot(cx.controller, sig::OWNER);
        if !patch::owner_ne(c.patch) {
            w |= one_hot(cx.controller, sig::OWNER);
        }
    }
    (m, w)
}

fn holds(f: &Filter, a: &Atom, c: &Candidate, cx: &FilterCx) -> bool {
    // A membership atom compares "is a member" (1) with 1.
    let (v, k) = match a.kind {
        atom::POWER => (c.power, a.value),
        atom::TOUGHNESS => (c.toughness, a.value),
        atom::MANA_VALUE => (c.mana_value as i16, a.value),
        // An id is never 0, the empty cell.
        atom::SUBTYPE => (
            i16::from(a.value != 0 && c.subtypes.contains(&(a.value as u16))),
            1,
        ),
        // CR 205.3: any id of the run.
        atom::SUBTYPE_IN => (i16::from(f.subs_hit(a.value, &c.subtypes)), 1),
        atom::SOURCE => (i16::from(cx.source != 0 && c.obj == cx.source), 1),
        // CR 400.7, 400.7e, 704.5d: the new object the source became in its
        // public destination zone, compared by full ObjRef (incarnation
        // included), never by slot alone.
        atom::SOURCE_CARD => (i16::from(cx.source_card != 0 && c.obj == cx.source_card), 1),
        atom::ATTACHED => (i16::from(cx.attached != 0 && c.obj == cx.attached), 1),
        atom::TYPE_ANY => (
            i16::from(((c.sig >> sig::TYPES) as u16 & (a.value as u16)) != 0),
            1,
        ),
        atom::COMMANDER => (i16::from(c.commander), 1),
        // CR 607.2: the source's choice, read through `cx`; no choice matches
        // nothing (`EQ` false, `NE` true).
        atom::CHOSEN_TYPE => (
            i16::from(cx.chosen_type != 0 && c.subtypes.contains(&cx.chosen_type)),
            1,
        ),
        // A colour index is 0 to 4, W U B R G (CR 105.1), the signature's own
        // order; `NO_CHOSEN_COLOUR` is past all five.
        atom::CHOSEN_COLOUR => (
            i16::from(
                cx.chosen_colour < 5
                    && (c.sig >> sig::COLOURS) as u8 & (1u8 << cx.chosen_colour) != 0,
            ),
            1,
        ),
        // Event-group membership is checked by iterating the group run itself;
        // once a member is yielded, this atom trivially passes.
        atom::EVENT_GROUP => (1, 1),
        // CR 310.9e: "the player who protects it" is the battle's protector,
        // never its controller; a candidate with no controller matches no
        // protector.
        atom::PROTECTOR => (
            i16::from(
                cx.protector != NO_PROTECTOR
                    && ((c.sig >> sig::CTL) as u8).trailing_zeros() == u32::from(cx.protector)
                    && (c.sig >> sig::CTL) as u8 != 0,
            ),
            1,
        ),
        // CR 508.1b: the seat the candidate's attacker attacks, 0 when it is
        // not attacking.
        atom::ATTACKING_SEAT => (i16::from(c.defender), a.value),
        _ => return false,
    };
    let Some((c, k)) = x::side(a.cmp, k, cx) else {
        return true;
    };
    match c {
        cmp::EQ => v == k,
        cmp::NE => v != k,
        cmp::LT => v < k,
        cmp::LE => v <= k,
        cmp::GT => v > k,
        cmp::GE => v >= k,
        _ => false,
    }
}

/// Whether candidate `c` passes filter `f` in context `cx` (02 "filter
/// test"): some clause matches the signature (and its "other" test) and
/// every atom that applies to that clause holds. A union of clauses with
/// one signature and different atoms passes a candidate that fits any one.
pub fn test(f: &Filter, c: &Candidate, cx: &FilterCx) -> bool {
    if f.n == 0 {
        return atoms_hold(f, c, cx, 0xff, true);
    }
    for (k, cl) in f.clauses.iter().take(usize::from(f.n)).enumerate() {
        let (m, w) = patched(cl, cx);
        // CTRL_NE and OWNER_NE need some other seat's bit: an object
        // with no controller is controlled by no opponent.
        let other = (!patch::ctrl_ne(cl.patch) || c.sig & (0xffu128 << sig::CTL) & !m != 0)
            && (!patch::owner_ne(cl.patch) || c.sig & (0xffu128 << sig::OWNER) & !m != 0);
        if c.sig & m == w && other && atoms_hold(f, c, cx, 1u8 << (k & 7), false) {
            return true;
        }
    }
    false
}

/// Whether every atom that applies to the clause with `bit` holds; with
/// `every` (a filter with no clause) every atom applies.
fn atoms_hold(f: &Filter, c: &Candidate, cx: &FilterCx, bit: u8, every: bool) -> bool {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .all(|a| (!every && a.clauses & bit == 0) || holds(f, a, c, cx))
}

/// Words of the longest encoded filter: a count word, nine per clause and
/// two per atom and one per two subtype ids ([`Filter::encode`]).
pub const MAX_WORDS: usize = 1 + 9 * MAX_CLAUSES + 2 * MAX_ATOMS + MAX_SUBS / 2;

impl Filter {
    /// Words [`Filter::encode`] writes for this filter.
    pub const fn words(&self) -> usize {
        1 + 9 * self.n as usize + 2 * self.atoms_n as usize + (self.subs_n as usize).div_ceil(2)
    }

    /// Writes the filter into a routine's constant pool (D14: constants in
    /// the program), so an op's `filter` operand names its first word
    /// (02 "Filters in routines"): a count word (`n`, `atoms_n << 8`), then
    /// per clause its mask and want as four little-endian words each and its
    /// patch, then per atom (kind, cmp << 8, clauses << 16) and its value, then
    /// the subtype ids two per word (`subs_n` is in bits 16 to 24 of the count word).
    /// Returns the words written, 0 when `out` is too short.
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
        put(u32::from(self.n) | u32::from(self.atoms_n) << 8 | u32::from(self.subs_n) << 16);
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
        for pair in self.subs[..usize::from(self.subs_n)].chunks(2) {
            put(u32::from(pair[0]) | u32::from(pair.get(1).copied().unwrap_or(0)) << 16);
        }
        len
    }

    /// Reads a filter [`Filter::encode`] wrote at the start of `words`;
    /// `None` when the words are short or name too many clauses or atoms.
    /// Its read-sets are left empty: a routine's test reads no index.
    pub fn decode(words: &[u32]) -> Option<Filter> {
        let head = *words.first()?;
        let (n, an) = ((head & 0xff) as usize, (head >> 8 & 0xff) as usize);
        let sn = (head >> 16 & 0xff) as usize;
        if n > MAX_CLAUSES || an > MAX_ATOMS || sn > MAX_SUBS {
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
            a.value = it.next()? as u16 as i16;
        }
        for k in 0..sn.div_ceil(2) {
            let w = it.next()?;
            f.subs[2 * k] = w as u16;
            if let Some(hi) = f.subs.get_mut(2 * k + 1).filter(|_| 2 * k + 1 < sn) {
                *hi = (w >> 16) as u16;
            }
        }
        f.subs_n = sn as u8;
        f.n = n as u8;
        f.atoms_n = an as u8;
        f.needs = f.atom_needs();
        Some(f)
    }
}
