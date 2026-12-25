//! `gx-prog::filter`: filter records, clauses and read-sets, and the test
//! that runs them (02 "Filter form", "Algorithms: filter test").
//!
//! A [`Filter`] is at most [`MAX_CLAUSES`] signature [`Clause`]s, each
//! `(sig & mask) == want` after its context patch, then at most [`MAX_ATOMS`]
//! residual [`Atom`]s reading candidate `chars` fields (power, toughness, mana
//! value) or ability context ([`FilterCx`]). Context-relative patches OR
//! one-hot(seat) into mask (and want for `EQ`). Nothing allocates or panics.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::op::spec::chars_field::{self as cf, FieldMask};
use crate::op::spec::facet::{self as f, FacetSet};

use eval::holds;

/// Clauses a filter holds, at most (02-filter `clause_count`).
pub const MAX_CLAUSES: usize = 4;
/// Residual atoms a filter holds, at most.
pub const MAX_ATOMS: usize = 4;
/// Value operands a filter holds, at most ([`cmp::OPND0`], [`cmp::OPND1`]).
pub const MAX_OPERANDS: usize = 2;
/// Earlier targets a filter's context names ([`atom::TARGET_REF`]).
pub const MAX_TARGET_REFS: usize = 4;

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
    /// The zone a spell is being cast from, one-hot (library 0 to command 6), in the
    /// zone field's upper byte (CR 601.2a): set only where a cost modifier's spell
    /// filter reads it (`Active::collect`), so every other candidate holds none.
    pub const CAST_FROM: u32 = ZONE + 8;
    /// Status: 16 bits.
    pub const STATUS: u32 = 64;
    /// Keywords: 48 bits.
    pub const KEYWORDS: u32 = 80;
}

/// Status bits of the signature's `status` field (02-signature order).
pub mod status {
    /// Tapped.
    pub const TAPPED: u32 = 0;
    /// Face down (CR 708.2, 406.3): the slot's FACE_DOWN bit, signature status bit 2.
    pub const FACE_DOWN: u32 = 2;
    /// A token (CR 111.1).
    pub const TOKEN: u32 = 4;
    /// Transformed (CR 712.6, 701.27): the slot's TRANSFORMED bit, signature status bit 6.
    pub const TRANSFORMED: u32 = 6;
    /// Attacking (CR 506.4).
    pub const ATTACKING: u32 = 7;
    /// Blocking (CR 506.4).
    pub const BLOCKING: u32 = 8;
    /// An activated ability on the stack (CR 113.3b, 602.2a): set with [`ABILITY`] only,
    /// in the bit a creature's "blocked" would take, which nothing on the stack is.
    pub const ACTIVATED: u32 = 9;
    /// A spell on the stack, not an ability (CR 112.1).
    pub const SPELL: u32 = 11;
    /// An ability on the stack, not a spell (CR 113.1c, 405.1).
    pub const ABILITY: u32 = 12;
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
pub use atom::{blocked_by, turn_history};
mod codec;
mod codes;
mod cx;
mod eval;
mod family;
pub mod host_ref;
pub mod needs;
pub mod operand;
pub mod parts;
mod subs;
mod worn;
mod zone;
pub use codec::MAX_WORDS;
pub use codes::{mana_spent, prop, seats};
pub use operand::Operand;
pub use subs::{MAX_SUBS, OBJECT_SUBTYPE_CELLS, ObjectSubtypes, object_subtypes};

/// The "attacking a seat" codes and the flag that reads them (CR 508.1b).
pub mod defender;
mod x;
pub use x::{X_DEAD, X_UNANNOUNCED, sat_i16, x_i16, x_mask, x_mask_from};

/// [`FilterCx::chosen_colour`] of a source with no chosen colour: a colour
/// index of its own, since 0 is white (CR 105.1).
pub const NO_CHOSEN_COLOUR: u8 = u8::MAX;

/// [`FilterCx::protector`] of a source with no protector, or with no
/// protector designation of its own (a seat is 0 to 7, CR 310.9).
pub const NO_PROTECTOR: u8 = u8::MAX;

/// [`FilterCx::defending`] of a source that is not attacking a player's side
/// (a seat is 0 to 7, CR 102.1).
pub const NO_DEFENDING: u8 = u8::MAX;

/// [`FilterCx::event_player`] of an ability whose event names no player (a
/// seat is 0 to 7, CR 102.1).
pub const NO_EVENT_PLAYER: u8 = u8::MAX;
/// [`FilterCx::target_seats`] of an earlier target that is no chosen player.
pub const NO_TARGET_SEAT: u8 = u8::MAX;

/// Subtype id cells a face carries (CR 205.3): no card of the pinned release
/// prints more than four; 0 is an empty cell (02 "Subtypes in faces and
/// filters"). An object's cells are [`OBJECT_SUBTYPE_CELLS`].
pub const SUBTYPE_CELLS: usize = 4;

/// A subtype part's `arg` that means every creature type (CR 205.3m,
/// 702.73a) in place of packed ids.
pub const ALL_CREATURE_TYPES: u64 = u64::MAX;

/// A sentinel subtype cell in [`Candidate::subtypes`] meaning the candidate
/// carries every creature type (CR 205.3m, 702.73a), so [`atom::CHOSEN_TYPE`]
/// matches any chosen creature type (`FilterCx::chosen_type != 0`). Past every
/// real subtype id (`MARK_NONE` is `0xFFFE`).
pub const ALL_CREATURE_SUBTYPE: u16 = u16::MAX;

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
    /// Flag on a code: the right side is operand 0 plus the value
    /// ([`FilterCx::x`]; the announced X, CR 107.3a, unless the filter's
    /// operand names another value).
    pub const OPND0: u8 = 8;
    /// Flag on a code: the right side is operand 1 plus the value ([`FilterCx::x1`]).
    pub const OPND1: u8 = 16;
    /// [`OPND0`] under its first name: the announced X.
    pub const X: u8 = OPND0;
    /// Both operand flags.
    pub const OPND_MASK: u8 = OPND0 | OPND1;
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
    /// The value operands atoms compare against ([`cmp::OPND0`], [`cmp::OPND1`]);
    /// the first `ops_n` are used. An operand 0 that is not stored is the announced X.
    pub ops: [Operand; MAX_OPERANDS],
    /// Operands used.
    pub ops_n: u8,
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
        ops: [Operand::NONE; MAX_OPERANDS],
        ops_n: 0,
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

    /// Whether an atom tests a subtype, so [`Candidate::subtypes`] must be filled
    /// (one bit test; the chosen-type atom reads them too, CR 607.2).
    pub const fn reads_subtypes(&self) -> bool {
        self.needs & needs::SUBTYPES != 0
    }

    /// Whether a clause tests the zone the spell is cast from ([`sig::CAST_FROM`]), so
    /// the candidate must be given it (CR 601.2a): a scan of at most [`MAX_CLAUSES`] masks.
    pub fn reads_cast_from(&self) -> bool {
        const MASK: u128 = 0x7f << sig::CAST_FROM;
        self.clauses
            .iter()
            .take(usize::from(self.n))
            .any(|c| c.mask & MASK != 0)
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

    /// Whether an atom tests the source's defending player (CR 506.2), so
    /// [`FilterCx::defending`] must be filled: one bit test.
    pub const fn reads_defending(&self) -> bool {
        self.needs & needs::DEFENDING != 0
    }

    /// Whether an atom tests the triggering event's player (CR 603.2), so
    /// [`FilterCx::event_player`] must be filled: one bit test.
    pub const fn reads_event_player(&self) -> bool {
        self.needs & needs::EVENT_PLAYER != 0
    }

    /// Whether an atom tests a count of counters, so [`Candidate::counters`]
    /// must be filled (CR 122.1): one bit test.
    pub const fn reads_counters(&self) -> bool {
        self.needs & needs::COUNTERS != 0
    }

    /// The counter kind the filter's [`atom::COUNTERS`] atom counts (CR 122.1):
    /// a counter-pool id, [`atom::ANY_COUNTER`] for every kind, 0 when it has
    /// no such atom. A filter has one such kind: two atoms of different kinds
    /// never compile ([`Self::counter_kinds`]).
    pub fn counter_kind(&self) -> u8 {
        self.counter_atoms().next().map_or(0, |a| a.value as u8)
    }

    /// Whether every counters atom of the filter counts the same kind, so one
    /// [`Candidate::counters`] serves them all.
    pub fn counter_kinds(&self) -> bool {
        let mut kinds = self.counter_atoms().map(|a| a.value as u8);
        let first = kinds.next();
        kinds.all(|k| Some(k) == first)
    }

    fn counter_atoms(&self) -> impl Iterator<Item = &Atom> {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .filter(|a| a.kind == atom::COUNTERS)
    }

    /// Whether an atom tests printed ability kinds, so [`Candidate::printed`]
    /// must be filled (CR 702.29b): one bit test.
    pub const fn reads_printed(&self) -> bool {
        self.needs & needs::PRINTED != 0
    }

    /// The [`needs`] word of the atoms.
    const fn atom_needs(&self) -> u16 {
        let (mut n, mut left) = (0, self.atoms_n);
        let mut rest: &[Atom] = &self.atoms;
        while let [a, tail @ ..] = rest
            && left > 0
        {
            n |= needs::of_atom(a.kind) | self.operand_needs(a.cmp);
            (rest, left) = (tail, left - 1);
        }
        n
    }

    /// This filter with its [`needs`] word computed from its atoms, for a
    /// filter built by hand rather than compiled ([`Filter::with_reads`]
    /// sets it too, with the read-sets): `const`, so a hand-built constant
    /// can call it.
    #[must_use]
    pub const fn with_needs(mut self) -> Self {
        self.needs = self.atom_needs();
        self
    }

    /// The [`needs`] of the operands a comparison code selects: the announced
    /// X (an unstored operand 0, or one of kind X) or a computed value.
    const fn operand_needs(&self, code: u8) -> u16 {
        let mut n = 0;
        let mut rest: &[Operand] = &self.ops;
        let mut i = 0u8;
        while let [o, tail @ ..] = rest {
            let flag = if i == 0 { cmp::OPND0 } else { cmp::OPND1 };
            if code & flag != 0 {
                let computed = i < self.ops_n && o.is_computed();
                n |= if computed { needs::OPERANDS } else { needs::X };
            }
            (rest, i) = (tail, i + 1);
        }
        n
    }

    /// Whether an atom tests the source's per-turn damage seats (CR 510.2),
    /// so [`FilterCx::mark`] must be filled: one bit test.
    pub const fn reads_mark(&self) -> bool {
        self.needs & needs::MARK != 0
    }

    /// The read-sets of the signature clauses alone.
    fn clause_reads(&self) -> (FieldMask, FacetSet, FacetSet) {
        let (mut chars, mut own, mut ctx) = (0, 0, 0);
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
            if field(m, sig::STATUS + status::FACE_DOWN, 1) {
                own |= f::FACE_DOWN;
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
        (chars, own, ctx)
    }

    /// The read-sets of the bits in `mask` and of the atoms, as 02
    /// "Read-sets and write-sets" lists them: the compiler calls it once.
    pub fn with_reads(mut self) -> Self {
        let (mut chars, mut own, mut ctx) = self.clause_reads();
        for a in self.atoms.iter().take(usize::from(self.atoms_n)) {
            match a.kind {
                atom::MANA_VALUE | atom::PRINTED | atom::FAMILY => chars |= cf::CHARS_COPY,
                // The face's cells are read through the copy value.
                atom::SUBTYPE | atom::SUBTYPE_IN | atom::CHOSEN_TYPE => {
                    chars |= cf::CHARS_SUBTYPES | cf::CHARS_COPY;
                }
                atom::CHOSEN_COLOUR => chars |= cf::CHARS_COLORS,
                atom::SOURCE => ctx |= f::ZONE,
                // CR 603.2: the candidate's reference against the event group's object.
                atom::EVENT_OBJECT => ctx |= f::STACK,
                // The new object the source became in its public destination zone.
                atom::SOURCE_CARD => ctx |= f::ZONE,
                atom::ATTACHED => ctx |= f::ATTACH,
                atom::TYPE_ANY => chars |= cf::CHARS_TYPES,
                // CR 903.3, 903.3a: the slot's commander marker (`cmdr`, a
                // `DESIGNATION` write) and its token and copy status bits
                // (`CHARS_BASE`), never a `chars` field.
                atom::COMMANDER => own |= f::DESIGNATION | f::CHARS_BASE,
                // CR 508.1b: the seat the combat table's attacker row names,
                // which declarations and removals write (`COMBAT`).
                // CR 509.1h, 702.49c: unblocked status reads combat rows too.
                atom::ATTACKING_SEAT | atom::UNBLOCKED | atom::HAD_TO_ATTACK => own |= f::COMBAT,
                // CR 508.7a: the declared defender is the facts word's field.
                atom::ATTACKED_CONTROLLER_THIS_COMBAT => ctx |= f::DESIGNATION,
                // CR 310.9e: the candidate's controller, and the protector
                // designation on the source's own slot.
                atom::PROTECTOR => {
                    chars |= cf::CHARS_CONTROLLER;
                    ctx |= f::DESIGNATION;
                }
                // CR 510.2: the candidate's controller against the source's
                // link-pool damage record.
                atom::DEALT_TO_CONTROLLER => {
                    chars |= cf::CHARS_CONTROLLER;
                    ctx |= f::LINK;
                }
                // CR 506.2: the candidate's controller against the seat the
                // source's combat-table row attacks.
                atom::DEFENDING_PLAYER => {
                    chars |= cf::CHARS_CONTROLLER;
                    ctx |= f::COMBAT;
                }
                // CR 603.2: the candidate's controller against the subject
                // seat the trigger's stack object holds.
                atom::EVENT_PLAYER => {
                    chars |= cf::CHARS_CONTROLLER;
                    ctx |= f::STACK;
                }
                // CR 115.1c: the candidate's controller against a relative
                // seat offset (`FilterCx::controller`, `FilterCx::seats`).
                atom::SEAT_OFFSET => chars |= cf::CHARS_CONTROLLER,
                // CR 122.1: the slot's counter cells.
                atom::COUNTERS => own |= f::COUNTERS,
                atom::EVENT_GROUP => ctx |= f::STACK,
                // CR 115.3: compares the candidate's reference with the context's.
                atom::TARGET_REF => {}
                k => {
                    let (ch, o, c) = needs::extra_reads(k);
                    (chars, own, ctx) = (chars | ch, own | o, ctx | c);
                }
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
    pub subtypes: ObjectSubtypes,
    /// The candidate as an object reference (`ObjRef::to_u32`), compared whole
    /// against [`FilterCx::source`] ([`atom::SOURCE`]),
    /// [`FilterCx::source_card`] ([`atom::SOURCE_CARD`]), and
    /// [`FilterCx::attached`] ([`atom::ATTACHED`]).
    pub obj: u32,
    /// Whether it is a commander (CR 903.3): its slot's commander marker is
    /// set and it is neither a token nor a copy (CR 903.3a, 707.2). Filled
    /// only for a filter that [reads it](Filter::reads_commander).
    pub commander: bool,
    /// The seat it attacks, as a [`defender`] code (CR 508.1b) in the low
    /// nibble, and the seat it was declared against plus 1 (CR 508.7a) in the
    /// high one ([`defender::declared`]), and the [`defender::HAD_TO`] bit (CR
    /// 506.7); filled only for a filter that
    /// [reads it](Filter::reads_defender).
    pub defender: u16,
    /// Count of the filter's [`atom::COUNTERS`] kind (CR 122.1), clamped to `i16::MAX` when `reads_counters`.
    pub counters: i16,
    /// Printed ability kinds ([`atom::printed`], CR 702.29b), filled when `reads_printed`.
    pub printed: u8,
    /// Its per-object this-turn history flags (`turn_history` bits, facts 53..=56).
    pub turn_history: u8,
    /// Object this candidate is attached to (`ObjRef::to_u32`, CR 301.5, 303.4), when `reads_attached`.
    pub attached_to: u32,
    /// Its [`atom::worn`] bits, filled when `reads_worn`, else 0.
    pub worn: u8,
    /// Its [`atom::family`] bits, filled when `reads_family`, else 0.
    pub family: u8,
    /// Its name id (CR 201.2a), 0 for none ([`atom::SHARES_NAME`]).
    pub name: u32,
    /// Blocked-by bits ([`blocked_by`], CR 509.1h, 509.2), filled when `reads_blocked_by`.
    pub blocked_by: u8,
    /// Seats it dealt any damage to this turn (CR 120.3a), when `reads_damage_seats`.
    pub dealt_seats: u16,
    /// Seats it dealt combat damage to this turn (CR 510.2), when `reads_damage_seats`.
    pub dealt_combat_seats: u16,
    /// Host [`atom::host`] bits (CR 301.5, 303.4, 613), filled when `reads_host`, else 0.
    pub host: u8,
}

/// The context a filter's patches, its source atoms and its chosen atoms
/// read: the seat that controls the ability (CR 109.5: "you"), its source and
/// the choice the source's ability is linked to (CR 607.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FilterCx {
    /// The ability's controller.
    pub controller: u8,
    /// The ability's source as an object reference (CR 113.7), 0 for none, read by [`atom::SOURCE`].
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
    /// Operand 0's value ([`cmp::OPND0`]): the announced X (CR 107.3a;
    /// [`X_UNANNOUNCED`] before it) unless the filter's operand names another value.
    pub x: i16,
    /// Operand 1's value ([`cmp::OPND1`]), [`X_UNANNOUNCED`] when not yet known.
    pub x1: i16,
    /// The object references of the earlier targets (`ObjRef::to_u32`, CR 115.3),
    /// 0 for none, for [`atom::TARGET_REF`]; a filter with no such atom never reads them.
    pub targets: [u32; MAX_TARGET_REFS],
    /// The earlier targets' name ids, 0 for none ([`atom::SHARES_NAME`]).
    pub names: [u32; MAX_TARGET_REFS],
    /// The earlier targets' low signature words, 0 for none ([`atom::SHARES_COLOUR`], [`atom::SHARES_TYPE`]).
    pub sigs: [u32; MAX_TARGET_REFS],
    /// The earlier targets' seats, [`NO_TARGET_SEAT`] for none ([`atom::OWNER_TARGET_PLAYER`], [`atom::CONTROLLER_TARGET_PLAYER`]).
    pub target_seats: [u8; MAX_TARGET_REFS],
    /// The objects the earlier targets are attached to (CR 301.5, 608.2h), 0 for none: [`atom::TARGET_HOST`].
    pub target_hosts: [u32; MAX_TARGET_REFS],
    /// Seats the source dealt combat damage this turn (CR 510.2), for [`Filter::reads_mark`].
    pub mark: u16,
    /// The ability source's defending player (CR 506.2), a seat or [`NO_DEFENDING`]: for [`Filter::reads_defending`].
    pub defending: u8,
    /// The player the triggering event names (CR 603.2), a seat or [`NO_EVENT_PLAYER`]: for [`Filter::reads_event_player`].
    pub event_player: u8,
    /// The object the triggering event names (`ObjRef::to_u32`, CR 603.2), 0 for
    /// none: filled only for a filter that [reads it](Filter::reads_event_player).
    pub event_object: u32,
    /// Number of seats in the game (`0` when unset), read by [`atom::SEAT_OFFSET`] (CR 115.1c).
    pub seats: u8,
    /// The name id of the source card's meld partner (CR 701.42b, 201.2a), 0 for
    /// none: read through `Program::meld_pair`, and only for a filter that
    /// [reads it](Filter::reads_meld_partner).
    pub meld_name: u32,
    /// The name id of the ability's source (CR 201.2a, 201.5), 0 for none: read
    /// only for a filter that [reads it](Filter::reads_source_name).
    pub source_name: u32,
    /// The source's current or last-known host ([`atom::HOST_REF`]; CR 608.2h).
    pub host: host_ref::HostRef,
    /// The triggering event's object and its creature types (HOST_REF value 2; CR 603.2).
    pub event_ref: host_ref::HostRef,
    /// The ability's source and its creature types (HOST_REF value 4; CR 205.3m, 608.2h).
    pub source_ref: host_ref::HostRef,
    /// Colour bits of the [`atom::COMMON_COLOUR`] set (CR 105.1), filled for a filter that reads it.
    pub common_colours: u8,
    /// The targeting object is a card judged as the spell it will be (CR
    /// 601.2c), so a protection quality that names spells reads it as one.
    pub proposed_spell: bool,
}

#[inline(always)]
const fn one_hot(seat: u8, at: u32) -> u128 {
    if seat < 8 {
        ((1u64 << seat) as u128) << at
    } else {
        0
    }
}

/// The clause's (mask, want) after its patch for context `cx`.
#[inline(always)]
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

/// Whether candidate `c` passes filter `f` in context `cx` (02 "filter
/// test"): some clause matches the signature (and its "other" test) and
/// every atom that applies to that clause holds. A union of clauses with
/// one signature and different atoms passes a candidate that fits any one.
pub fn test(f: &Filter, c: &Candidate, cx: &FilterCx) -> bool {
    if f.n == 0 {
        return f.atoms_n == 0 || atoms_hold(f, c, cx, 0xff, true);
    }
    let sig = c.sig;
    let has_atoms = f.atoms_n != 0;
    for (k, cl) in f.clauses.iter().take(usize::from(f.n)).enumerate() {
        let matched = if cl.patch == patch::NONE {
            sig & cl.mask == cl.want
        } else {
            let (m, w) = patched(cl, cx);
            sig & m == w
                && (!patch::ctrl_ne(cl.patch) || sig & (0xffu128 << sig::CTL) & !m != 0)
                && (!patch::owner_ne(cl.patch) || sig & (0xffu128 << sig::OWNER) & !m != 0)
        };
        if matched && (!has_atoms || atoms_hold(f, c, cx, 1u8 << (k & 7), false)) {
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
