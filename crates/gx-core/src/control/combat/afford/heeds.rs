//! `gx-core::control::combat::afford::heeds`: what of a creature a payment could ask for beside
//! its card types, its colours and whether it is tapped (CR 118.3, 602.5b, 613.1).
//!
//! An effect that gives tapped or untapped creatures something no payment asks for leaves the
//! payment as it is. What is not named here is [`ALL`].
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md), "Flow".

use gx_prog::filter::{Filter, atom, cmp, prop, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode, spec::chars_field as cf};
use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::CeEntry;
use gx_view::ce::NO_RECORD;
use gx_view::ce::part::{COUNT_KEYWORD_SHIFT, Op as PartOp, Part};
use gx_view::chars::kw;

/// A set of the parts below; [`ALL`] is every one.
pub(super) type What = u8;
const POWER: What = 1;
const TOUGHNESS: What = 1 << 1;
/// Power and toughness.
pub(super) const SIZE: What = POWER | TOUGHNESS;
/// Any keyword but haste, which says whether a creature can pay {T} (CR 302.6).
const KEYWORDS: What = 1 << 2;
/// The power that an ability reads of its own source, and the toughness.
const OWN_POWER: What = 1 << 3;
const OWN_TOUGHNESS: What = 1 << 4;
pub(super) const OWN_SIZE: What = OWN_POWER | OWN_TOUGHNESS;
/// Anything not named here: a payment always asks for it.
const REST: What = 1 << 5;
pub(super) const ALL: What = u8::MAX;

/// What is asked of a creature, and the least and the greatest number that a power or a toughness
/// is compared with.
#[derive(Clone, Copy)]
pub(super) struct Heeds {
    what: What,
    sizes: (i16, i16),
}

impl Heeds {
    /// What is asked whatever the board.
    pub(super) const REST: Self = Self {
        what: REST,
        sizes: (i16::MAX, i16::MIN),
    };

    /// `what`, a size compared with any number.
    pub(super) const fn of(what: What) -> Self {
        let sizes = if what & SIZE == 0 {
            Self::REST.sizes
        } else {
            (i16::MIN, i16::MAX)
        };
        Self { what, sizes }
    }

    pub(super) fn add(&mut self, other: Self) {
        let ((a, b), (c, d)) = (self.sizes, other.sizes);
        *self = Self {
            what: self.what | other.what,
            sizes: (a.min(c), b.max(d)),
        };
    }

    pub(super) const fn asks(self, what: What) -> bool {
        self.what & what != 0
    }

    /// The same, where the size that a source reads of its own is that of any object.
    pub(super) fn of_any(mut self) -> Self {
        self.add(Self::of((self.what & OWN_SIZE) / OWN_POWER));
        self
    }

    /// Whether each number compared with a size is on one side of `from` and all that is up to
    /// `by` away.
    pub(super) fn apart(self, from: i16, by: i32) -> bool {
        let ((least, most), from) = (self.sizes, i32::from(from));
        i32::from(most) < from - by || i32::from(least) > from + by
    }
}

/// What of a creature `p` changes.
pub(super) fn changed(p: &Part) -> What {
    let if_so = |is: bool, of| if is { of } else { 0 };
    match p.op {
        PartOp::AddKeywords if p.arg & kw::HASTE == 0 => KEYWORDS,
        PartOp::ModPt if !p.from_regs => if_so(p.p != 0, POWER) | if_so(p.t != 0, TOUGHNESS),
        op if op.is_pt_op() => SIZE,
        _ => ALL,
    }
}

/// Whether `p` is about its own source and no other object (CR 604.3, 611.3a).
pub(in crate::control) fn own(e: &CeEntry, p: &Part) -> bool {
    let own = p.cda || p.filter.self_only && !p.filter.attached;
    own && e.scope == ce_scope::NONE && e.record == NO_RECORD
}

/// Whether `p` changes no more than the size of its own source (CR 604.3, 611.3a).
pub(in crate::control) fn own_size(e: &CeEntry, p: &Part) -> bool {
    own(e, p) && p.op.is_pt_op()
}

/// What of a creature the count of `p`, one of power or toughness, asks for beside whether it is
/// tapped (CR 107.1a, 613.4).
pub(super) fn of_count(p: &Part) -> Heeds {
    let keyword = p.arg >> COUNT_KEYWORD_SHIFT & 0x3f != 0;
    Heeds::of(if keyword { KEYWORDS } else { 0 })
}

/// What of a creature `f` asks for.
pub(super) fn of_filter(f: &Filter) -> Heeds {
    let clauses = f.clauses.iter().take(usize::from(f.n));
    let keywords = clauses.into_iter().any(|c| c.mask >> sig::KEYWORDS != 0);
    let mut all = Heeds::of(if keywords { KEYWORDS } else { 0 });
    if f.ops_n != 0 {
        all.add(Heeds::of(SIZE));
    }
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        let what = match a.kind {
            atom::POWER => POWER,
            atom::TOUGHNESS => TOUGHNESS,
            _ if f.chars_reads & cf::CHARS_PT != 0 => SIZE,
            _ => 0,
        };
        // A number that is not known here, or a total, is any.
        let number = what != SIZE && what != 0 && a.cmp & cmp::OPND_MASK == 0;
        all.add(match number {
            true => Heeds {
                what,
                sizes: (a.value, a.value),
            },
            false => Heeds::of(what),
        });
    }
    all
}

/// What of a creature the cost, the conditions and the mana of `ab` ask for.
pub(super) fn of_ability(ab: &Ability<'_>) -> Heeds {
    let mut all = Heeds::REST;
    for l in ab.costs {
        let plain = matches!(
            l.kind,
            leg::TAP_UNTAPPED
                | leg::SACRIFICE_SELF
                | leg::SACRIFICE
                | leg::SACRIFICE_OTHER
                | leg::DISCARD
                | leg::LIFE
                | leg::ONCE_PER_TURN
                | leg::INSTANT_ONLY
                | leg::REQUIRES_CONTROL
                | leg::REMOVE_COUNTERS_SELF
                | spell_legs::UNTAP_SELF
                | spell_legs::HELPED
                | spell_legs::EXILE_FROM_GRAVEYARD
                | spell_legs::EXILE_FROM_HAND
        );
        all.add(if plain {
            of_filter(&l.filter)
        } else {
            Heeds::of(ALL)
        });
    }
    for op in ab.effect.ops {
        all.add(of_op(*op, ab.effect.consts));
    }
    all
}

/// What of a creature `op` of a mana ability asks for.
fn of_op(op: Op, consts: &[u32]) -> Heeds {
    use Opcode as O;
    let Ok(i) = Instr::decode(op) else {
        return Heeds::of(ALL);
    };
    Heeds::of(match i.op {
        O::AddMana | O::ChooseValue | O::DealDamage | O::LoseLife | O::CountCounters => 0,
        O::Load | O::Add | O::Sub | O::Mul | O::Div | O::DivUp | O::Min | O::Max => 0,
        O::Eq | O::Ne | O::Lt | O::Le => 0,
        O::Jump | O::JumpIf | O::JumpIfNot | O::Next | O::Ret => 0,
        O::Get => {
            let own = i.args.get(1) == Some(&Arg::Ctx(OpCtx::Source));
            match i.args.get(2) {
                Some(&Arg::Imm(p)) if p == prop::POWER.into() && own => OWN_POWER,
                Some(&Arg::Imm(p)) if p == prop::TOUGHNESS.into() && own => OWN_TOUGHNESS,
                Some(&Arg::Imm(p)) if p == prop::POWER.into() => POWER,
                Some(&Arg::Imm(p)) if p == prop::TOUGHNESS.into() => TOUGHNESS,
                Some(&Arg::Imm(p)) if p == prop::MANA_VALUE.into() => 0,
                _ => ALL,
            }
        }
        O::Count | O::ForEachObj => {
            let f = match i.args.get(1) {
                Some(&Arg::Imm(k)) => consts.get(usize::from(k)..).and_then(Filter::decode),
                _ => None,
            };
            return f.map_or(Heeds::of(ALL), |f| of_filter(&f));
        }
        _ => ALL,
    })
}
