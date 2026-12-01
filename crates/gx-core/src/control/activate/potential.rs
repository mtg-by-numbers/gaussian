//! `gx-core::control::activate::potential`: the mana an ability adds when it
//! is a constant, and a seat's potential mana (CR 601.2g, 605.3a, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, MAX_ABILITIES, ability_of, each, mana_mask, ready};
use crate::mana::{self, Supply};
use gx_view::chars;
use gx_view::derive::Buffer;

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs).
pub(crate) fn yield_of(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana)?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// Whether `ab` is counted by the potential: no mana cost and no cost part
/// past `{T}` but sacrificing its own source (CR 605.3a, 601.2g: the window
/// activates it and the sacrifice is part of its cost, 602.2b). Any other
/// part (a mana cost, life, a chosen sacrifice or discard) makes a coupled
/// source or needs a choice inside payment, and is left out.
pub(super) fn free(ab: &Ability<'_>) -> bool {
    ab.cost == [0; 8]
        && ab
            .costs
            .iter()
            .all(|l| l.kind == gx_prog::spell::leg::SACRIFICE_SELF)
}

/// Adds every constant `ADD_MANA` of `ab` to `cells`.
pub(super) fn merge_all(cells: &mut [u32; unit::CELLS], ab: &Ability<'_>) {
    for &op in ab.effect.ops {
        if let Some(w) = yield_of(op, ab.effect.consts) {
            mana::merge(cells, w);
        }
    }
}

/// The one unit `ab` adds, when it adds exactly one unit of one type.
pub(crate) fn one_unit(ab: &Ability<'_>) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
        if let Some(w) = yield_of(op, ab.effect.consts) {
            let k = unit::key_of(w);
            if out.is_some() || (w >> 16) & 0xff != 1 || usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            out = Some(k);
        }
    }
    out
}

/// `seat`'s pool plus what its untapped mana sources could add now (CR
/// 601.2g, 605.3a). Each source's mana abilities with no cost but `{T}`
/// are read in index order. One such ability: its constant `ADD_MANA`
/// amounts are fixed units. Two or more, each adding one unit of the same
/// class and attributes: one flexible unit whose mask holds their types
/// (106.1, the choice of a colour is the choice of an ability). Anything
/// else, or a flexible source past [`mana::FLEX`]: the first ability only,
/// counted in `env.mana_approx` (its mana is truly there, so no listed cast
/// is unpayable). With `Program::has_flex_mana` false every source has at
/// most one such ability, and the scan stops at the first as it always
/// did: no mask, no extra ability read. A source whose first ready
/// ability has a self-sacrifice leg is read as with flexible sources even
/// then (the flag counts only cost-free abilities, so it can be false
/// while a sacrificing source has one ability per colour).
pub fn potential<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Supply {
    let mut s = Supply::of([0; unit::CELLS]);
    potential_into(cx, seat, &mut s);
    s
}

/// [`potential`] written into `s` in place (a listing keeps one, so the
/// supply is never copied).
pub fn potential_into<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
) {
    potential_into_except(cx, seat, None, s);
}

/// [`potential_into`] less the source in slot `skip`: what `seat` could pay
/// with when that permanent cannot tap for mana because its own `{T}` cost
/// is still to be paid (CR 601.2h, 602.5a).
pub fn potential_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: u16,
    s: &mut Supply,
) {
    potential_into_except(cx, seat, Some(skip), s);
}

/// [`potential_into`], leaving out the slot `skip` names.
pub fn potential_into_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    s: &mut Supply,
) {
    potential_into_without(cx, seat, ([skip, None], None), s);
}

/// [`potential_into`] leaving out what `bar` bars: the reserved `{T}`
/// source and the sacrifice abilities of sources a chosen cost leg needs
/// (CR 601.2h, 602.2b).
pub fn potential_into_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &super::Bar,
    s: &mut Supply,
) {
    potential_into_without(cx, seat, ([bar.reserved(), None], bar.lost.as_ref()), s);
}

/// [`potential_into`], leaving out the two slots in `skip` (a source that is
/// about to be sacrificed and an activation's reserved `{T}` source) and
/// the sacrifice abilities of every slot of the set `lost`.
pub fn potential_into_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): ([Option<u16>; 2], Option<&[u32; super::SLOT_WORDS]>),
    s: &mut Supply,
) {
    s.cells = mana::pool(cx.g, seat);
    s.flex.len = 0;
    if !cx.env.derive.prog.has_flex_mana() {
        // `ready` refuses a slot `seat` does not control on the
        // battlefield, so only the mana sources are asked for their
        // abilities, in slot order.
        each(cx, seat, true, |cx, slot| {
            if skip.contains(&Some(slot)) {
                return true;
            }
            let prog = cx.env.derive.prog;
            let mut want = mana_mask(cx, slot);
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                    break;
                };
                if !free(&ab) || lost_ab(lost, slot, &ab) || !ready(cx, seat, slot, &ab, true) {
                    continue;
                }
                if ab.costs.is_empty() {
                    merge_all(&mut s.cells, &ab);
                } else {
                    // A sacrifice leg: the flag does not count such an
                    // ability, so a source with several (one per colour)
                    // is still read as alternatives, never by its first.
                    source(cx, seat, slot, lost, s);
                }
                break;
            }
            true
        });
        return;
    }
    each(cx, seat, true, |cx, slot| {
        if !skip.contains(&Some(slot)) {
            source(cx, seat, slot, lost, s);
        }
        true
    });
}

/// The card and face whose abilities the permanent in `slot` has (as
/// [`super::ability_of`] reads them), read once per source.
fn face_of<G: GameStore, D: Buffer + ?Sized>(g: &mut G, d: &D, slot: u16) -> Option<(u16, u8)> {
    let s = g.regions().slots.get(slot as usize).copied()?;
    let v = d.view();
    chars::ability_face(chars::copies(v.ce_orders), &s, v.chars, slot.into())
}

/// A source's alternatives so far: their type mask, the class and
/// attributes they all share, and whether each adds one unit of them.
struct Alts {
    mask: u8,
    rest: Option<u16>,
    units: bool,
}

impl Alts {
    fn note(&mut self, ab: &Ability<'_>) {
        match one_unit(ab) {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                self.mask |= 1 << unit::ty(k);
            }
            _ => self.units = false,
        }
    }
}

/// Whether ability `ab` of `slot` is one the set `lost` bars: a sacrifice of
/// a source a chosen cost leg needs (its other abilities still count).
fn lost_ab(lost: Option<&[u32; super::SLOT_WORDS]>, slot: u16, ab: &Ability<'_>) -> bool {
    lost.is_some_and(|l| {
        l.get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }) && super::costs::sacrifices_self(ab)
}

/// One source's share of [`potential`] when the program has flexible
/// sources. The face is read once; `ready` runs once per `{T}` shape for the
/// abilities with no target and instant timing (the answer then depends on
/// the `{T}` part alone). A sorcery-timed or targeted one is asked on its
/// own and leaves the cache as it was.
fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; super::SLOT_WORDS]>,
    s: &mut Supply,
) {
    let prog = cx.env.derive.prog;
    let Some((card, face)) = face_of(cx.g, &*cx.d, slot) else {
        return;
    };
    let (mut first, mut n) = (None, 0u8);
    let want = mana_mask(cx, slot);
    let mut alt = Alts {
        mask: 0,
        rest: None,
        units: true,
    };
    // `ready` by `{T}` part: untapped-only and not.
    let mut ok: [Option<bool>; 2] = [None; 2];
    for i in 0..MAX_ABILITIES {
        if want & (1 << i) == 0 {
            continue;
        }
        let Some(ab) = prog.ability(card, face, i) else {
            break;
        };
        if !free(&ab) || !ab.mana || lost_ab(lost, slot, &ab) {
            continue;
        }
        let k = usize::from(ab.tap);
        // The cache holds the answer for an instant-speed, targetless
        // ability only; any other ability neither reads nor writes it.
        // An identity ability's answer is its own (CR 903.4).
        let plain = ab.effect.targets.is_empty()
            && ab.effect.timing == gx_prog::spell::Timing::Instant
            && ab.identity == 0;
        let r = match ok.get(k).copied().flatten().filter(|_| plain) {
            Some(r) => r,
            None => {
                let r = ready(cx, seat, slot, &ab, true);
                if let (true, Some(o)) = (plain, ok.get_mut(k)) {
                    *o = Some(r);
                }
                r
            }
        };
        if !r {
            continue;
        }
        n += 1;
        // A source's units are read only once it has a second ability, so
        // a one-ability source costs what it did before (no decode).
        match (n, first) {
            (1, _) => first = Some(ab),
            (2, Some(f)) => {
                alt.note(&f);
                alt.note(&ab);
            }
            _ => alt.note(&ab),
        }
    }
    let Some(ab) = first else {
        return;
    };
    // Every alternative the same one unit: the first is exact.
    let same = alt.units && alt.mask.count_ones() == 1;
    if n >= 2 && !same {
        if alt.units && s.flex.push(alt.rest.unwrap_or(0), alt.mask) {
            return;
        }
        cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
    }
    merge_all(&mut s.cells, &ab);
}
