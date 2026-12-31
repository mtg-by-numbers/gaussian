//! `gx-core::control::activate::potential::each`: a mana ability that adds
//! several units, each of any colour its controller picks, as flexible units
//! (CR 106.1, 605.3a, 601.2g).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `gx-compile::routine::mana` compiles "add N mana in any combination of
//! colours" as N repetitions of one `CHOOSE_VALUE` followed by a chain of
//! tests and jumps with one `ADD_MANA` of one unit per colour. That is no
//! single constant word and no one `if / else` ([`super::branch`]), so the
//! potential read nothing from it. [`shape`] reads that layout back; the
//! source then adds N flexible units of one restriction key, each paying as any
//! of the five colours, which is what the ability can always deliver. "Two (or
//! three) mana of different colours" is picks lowest first in nested arms
//! ([`Distinct`]); [`read`] tells the two apart.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::mana::type_mask;

use super::alts::REST;
use super::{Ctx, GameStore, has_legged_free, yield_chosen};

/// The units an each-unit ability adds: `n` units of the restriction key
/// `key` (type nibble clear), each paying as any type in `mask`.
pub(in crate::control) struct Each {
    pub(in crate::control) key: u16,
    pub(in crate::control) mask: u8,
    pub(in crate::control) n: u8,
}

/// Reads `ab` as `n >= 1` independent choices of one unit among several types
/// under one restriction key, or `None` for any other layout (CR 106.1).
///
/// Every op is one of the layout's own (`CHOOSE_VALUE`, `EQ`, the two jumps,
/// `RET`, `ADD_MANA` of a constant one-unit word) and every choice has the same
/// number of `ADD_MANA` arms, one per type of the mask.
pub(in crate::control::activate) fn shape(ab: &Ability<'_>, snow: bool) -> Option<Each> {
    shape_of(ab.effect.ops, ab.effect.consts, snow)
}

/// [`shape`] of a routine's `ops` and `consts`: a "tapped for mana" row's
/// choice of the type of its mana reads the same way (CR 106.1b, 106.12a).
pub(in crate::control::activate) fn shape_of(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    consts: &[u32],
    snow: bool,
) -> Option<Each> {
    match read_of(ops, consts, snow)? {
        Read::Each(e) => Some(e),
        Read::Distinct(_) => None,
    }
}

/// What a mana ability that picks its types as it resolves adds: units each
/// of any type of a mask ([`Each`]), or units of different colours
/// ([`Distinct`]).
pub(super) enum Read {
    Each(Each),
    Distinct(Distinct),
}

/// `n` units of `n` different colours under one restriction key `key`, picked
/// lowest first (CR 106.1; `gx-compile` `routine::mana::different`).
pub(super) struct Distinct {
    pub(super) key: u16,
    pub(super) n: u8,
}

impl Distinct {
    /// The flexible units the potential credits: `n` units of disjoint
    /// colour masks, so no two can be one colour, and every way of paying
    /// with them is a set the source can add. Narrower than the source (two
    /// colours of one mask are never paid together), which the caller counts
    /// in `mana_approx`.
    pub(super) fn units(&self) -> &'static [u8] {
        // W U | B R G; W U | B R | G (WUBRG are bits 0 to 4).
        const TWO: [u8; 2] = [0b00011, 0b11100];
        const THREE: [u8; 3] = [0b00011, 0b01100, 0b10000];
        if self.n == 2 { &TWO } else { &THREE }
    }

    /// Adds [`units`](Self::units) to `flex`, or nothing and `false` when it
    /// has no room for them.
    pub(super) fn push(&self, flex: &mut crate::mana::Flex) -> bool {
        let masks = self.units();
        let mut units = [(self.key, 0u8); 3];
        for (u, &m) in units.iter_mut().zip(masks) {
            u.1 = m;
        }
        units
            .get(..masks.len())
            .is_some_and(|u| flex.push_buckets(u))
    }
}

/// [`shape`], or the [`Distinct`] layout, read by its counts: the five
/// colours, two colours in 4 picks and 14 one-unit words, three in 6 picks and
/// 19 (no each-unit layout adds other than five words a pick). One pass.
pub(super) fn read(ab: &Ability<'_>, snow: bool) -> Option<Read> {
    read_of(ab.effect.ops, ab.effect.consts, snow)
}

/// The restriction key and the number of the units of different colours that `ab` adds, if it adds
/// such ([`Distinct`]).
pub(in crate::control::activate) fn different(ab: &Ability<'_>, snow: bool) -> Option<(u16, u8)> {
    match read(ab, snow)? {
        Read::Distinct(d) => Some((d.key, d.n)),
        Read::Each(_) => None,
    }
}

/// The restriction key and the types of the units that `ab` adds, if it is one fixed unit of each of
/// some types and nothing else.
pub(in crate::control::activate) fn one_of_each(ab: &Ability<'_>, snow: bool) -> Option<(u16, u8)> {
    let (mut mask, mut key) = (0u8, None);
    for &op in ab.effect.ops.iter().filter(|op| !op.is(Opcode::Ret)) {
        let w = yield_chosen(op, ab.effect.consts, (u16::from(unit::NO_TYPE), snow))?;
        let (k, ty) = (unit::key_of(w), type_mask(unit::key_of(w)));
        let alike = *key.get_or_insert(k & REST) == k & REST;
        if unit::count(w) != 1 || ty == 0 || mask & ty != 0 || !alike {
            return None;
        }
        mask |= ty;
    }
    Some((key?, mask))
}

/// Units of any type of a mask, as many as a register holds when their loop starts (`gx-compile`
/// `routine::mana::each`; CR 106.1).
pub(in crate::control) struct Counted {
    /// One unit.
    pub(in crate::control) unit: Each,
    /// The first op of the loop, which leaves it once [`Self::left`] is 0.
    pub(in crate::control) head: usize,
    /// The register with the units still to add.
    pub(in crate::control) left: u8,
}

/// Whether `ab` adds units as [`Counted`] says.
#[inline]
pub(super) fn counts(ab: &Ability<'_>) -> bool {
    counted(ab, false).is_some()
}

/// The loop that ends `ab`, if it is one of [`Counted`].
#[inline]
pub(in crate::control) fn counted(ab: &Ability<'_>, snow: bool) -> Option<Counted> {
    // The shortest such loop, with two types to pick from.
    let long = ab.effect.ops.len() >= 9;
    long.then(|| read_loop(ab, snow)).flatten()
}

#[cold]
#[inline(never)]
fn read_loop(ab: &Ability<'_>, snow: bool) -> Option<Counted> {
    let ops = ab.effect.ops;
    let ins = |pc: usize| Instr::decode(*ops.get(pc)?).ok();
    let end = ops.iter().rposition(|o| !o.is(Opcode::Ret))?;
    let (Opcode::Jump, [Arg::Imm(head), ..]) = ins(end).map(|i| (i.op, i.args))? else {
        return None;
    };
    let head = usize::from(head);
    let (Opcode::JumpIfNot, [Arg::Reg(left), Arg::Imm(out), _]) =
        ins(head).map(|i| (i.op, i.args))?
    else {
        return None;
    };
    let one = ins(end.checked_sub(1)?)?;
    let less = [Arg::Reg(left), Arg::Reg(left), Arg::Imm(1)];
    if usize::from(out) != end + 1 || one.op != Opcode::Sub || one.args != less {
        return None;
    }
    let unit = shape_of(ops.get(head + 1..end - 1)?, ab.effect.consts, snow)?;
    (unit.n == 1).then_some(Counted { unit, head, left })
}

fn read_of(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    consts: &[u32],
    snow: bool,
) -> Option<Read> {
    if !ops.iter().any(|o| o.is(Opcode::ChooseValue)) {
        return None;
    }
    let (mut choices, mut adds, mut mask, mut key) = (0usize, 0usize, 0u8, None);
    for &op in ops {
        if op.is(Opcode::ChooseValue) {
            choices += 1;
        } else if op.is(Opcode::AddMana) {
            let w = yield_chosen(op, consts, (u16::from(unit::NO_TYPE), snow))?;
            let k = unit::key_of(w);
            let ty = unit::ty(k);
            let rest = k & REST;
            if (w >> 16) & 0xff != 1
                || usize::from(ty) >= unit::TYPES
                || *key.get_or_insert(rest) != rest
            {
                return None;
            }
            mask |= 1 << ty;
            adds += 1;
        } else if !(op.is(Opcode::Eq)
            || op.is(Opcode::JumpIfNot)
            || op.is(Opcode::Jump)
            || op.is(Opcode::Ret))
        {
            return None;
        }
    }
    let n = match (choices, adds) {
        _ if mask != 0b11111 => 0,
        (4, 14) => 2,
        (6, 19) => 3,
        _ => 0,
    };
    if n != 0 {
        return Some(Read::Distinct(Distinct { key: key?, n }));
    }
    let arms = usize::try_from(mask.count_ones()).ok()?;
    if choices == 0 || arms < 2 || adds != choices * arms {
        return None;
    }
    let n = u8::try_from(choices).ok()?;
    let n = if gx_state::mutant::on("potential-each-unit-counts-one") {
        1
    } else {
        n
    };
    Some(Read::Each(Each { key: key?, mask, n }))
}

/// Whether `ab`, the ability of `slot` read among the abilities `want` still
/// names, is one the potential merges as constant words: it has no cost leg,
/// no later ability carries one, and it picks no type as it resolves ([`read`]).
pub(super) fn fixed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    want: u64,
    ab: &Ability<'_>,
) -> bool {
    ab.costs.is_empty()
        && (want == 0 || !has_legged_free(cx, slot, want))
        && read(ab, false).is_none()
}

/// Adds to `s` the flexible units of `ab`, the one mana ability of `slot`, when
/// it picks their types as it resolves (CR 106.1, 605.3a): each unit any
/// colour of its mask, or units of different colours as disjoint masks
/// ([`Distinct`], narrower than the source, so counted in `mana_approx`).
/// `true` when it added them.
pub(super) fn picked_units<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    slot: u16,
    s: &mut crate::mana::Supply,
) -> bool {
    match read(ab, crate::mana::slot_is_snow(&*cx.d, slot)) {
        Some(Read::Each(e)) => {
            let units = [(e.key, e.mask); 8];
            let ok = units
                .get(..usize::from(e.n))
                .is_some_and(|u| s.flex.push_buckets(u));
            if !ok {
                cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
            }
            ok
        }
        Some(Read::Distinct(d)) => {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
            d.push(&mut s.flex)
        }
        None => false,
    }
}
