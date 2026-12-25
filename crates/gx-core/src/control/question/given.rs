//! `gx-core::control::question::given`: which permanent gives another one a mana ability, so that the
//! payment judge knows what ends when it leaves (CR 611.3b, 604.2, 113.10; #7257).
//!
//! Told is an activated ability that one static effect alone gives, that costs no mana, and that its
//! source gives to another object ([`Use::needs`](crate::judge::Use::needs)). Where two effects give
//! the same ability, or it costs mana, nothing is told, and the end of the effect stays in doubt.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_state::event::counter::KEYWORD_FROM;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;
use gx_view::act_sets;
use gx_view::ce::{self, flag, part::Op};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Program};

use super::super::activate::{flex, plain};
use super::super::{Ctx, GameStore};
use crate::exec::counters::counters_on;

/// The activated ability that `e` gives, by its routine.
fn gives(prog: &dyn Program, e: &CeEntry) -> Option<u16> {
    let p = ce::part_of(prog, e.routine, e.part)?;
    (p.op == Op::GrantActivated).then_some(p.arg as u16)
}

/// Whether `e` gives objects haste, whatever else it does.
fn hastens(prog: &dyn Program, e: &CeEntry) -> bool {
    let p = ce::part_of(prog, e.routine, e.part);
    p.is_some_and(|p| p.op == Op::AddKeywords && p.arg & kw::HASTE != 0)
}

/// The permanent whose static effect is the only one that gives any object haste, and gives no other
/// keyword with it.
fn hastener<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> Option<u16> {
    let prog = cx.env.derive.prog;
    sole(cx, |e| hastens(prog, e))
        .filter(|&(_, e)| ce::part_of(prog, e.routine, e.part).is_some_and(|p| p.arg == kw::HASTE))
        .map(|(by, _)| by)
}

/// The other permanent without which the summoning-sick creature in `slot` has no haste, so that it
/// can't pay a cost with `{T}` once that one leaves (CR 302.6, 611.3b); `None` where that is not sure.
#[cold]
#[inline(never)]
pub(in crate::control) fn quick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<u16> {
    // Engine point (wrong): a creature keeps haste without what gives it.
    if gx_state::mutant::on("judge-haste-outlasts-its-giver") {
        return None;
    }
    let by = hastener(cx).filter(|&by| by != slot)?;
    let prog = cx.env.derive.prog;
    let sig = chars::sig_at(&cx.d.view(), slot.into())?;
    let has = |at: u32, bit: u64| (sig >> at) as u64 & bit != 0;
    let creature = u64::from(crate::control::combat::ty::CREATURE);
    if !has(chars::sig::TYPES, creature) || !has(chars::sig::KEYWORDS, kw::HASTE) {
        return None;
    }
    let (card, face) = plain::face_of(cx.g, &*cx.d, prog, slot)?;
    let counter = KEYWORD_FROM + kw::HASTE.trailing_zeros() as u8;
    let own = prog.face(card, face).keywords & kw::HASTE != 0
        || counters_on(cx.g, slot.into(), counter) != 0;
    (!own).then_some(by)
}

/// The permanent whose static effect is the only one that gives ability `routine`, where the question
/// can hold that.
fn only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    routine: u16,
) -> Option<u16> {
    let prog = cx.env.derive.prog;
    // Engine point (wrong): nobody knows who gives an ability.
    if gx_state::mutant::on("judge-giver-unknown") {
        return None;
    }
    let ab = prog.ability_by_routine(routine)?;
    if ab.cost != [0; 8] || flex::any(&ab) {
        return None;
    }
    sole(cx, |e| gives(prog, e) == Some(routine)).map(|(by, _)| by)
}

/// The only effect that is one of `of`, and the permanent it is there with.
fn sole<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    of: impl Fn(&CeEntry) -> bool,
) -> Option<(u16, CeEntry)> {
    let (v, r) = (cx.d.view(), cx.g.regions_ref());
    let mut all = ce::entries(&v).filter(of);
    let e = all.next().filter(|_| all.next().is_none())?;
    // One fixed as it resolved does not end with its source (CR 611.2c), and one that another effect
    // gives ends with that too.
    let own = e.flags & (flag::LOCKED | flag::GRANTED | flag::WALK_MADE | flag::FULL_WALK) == 0;
    // One that works from elsewhere does not end as a permanent leaves (CR 113.6b).
    let src = r.slots.get(usize::from(e.src as u16));
    let here = src.is_some_and(|s| s.zone == zone::battlefield(r.n));
    (own && here).then_some((e.src as u16, e))
}

/// Whether the judge is told all that ends with `e` when its source leaves: it gives an activated
/// ability, or haste ([`hastener`]), and nothing else. Asked where some ability here needs one.
pub(super) fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    e: &CeEntry,
) -> bool {
    let prog = cx.env.derive.prog;
    let by = Some(e.src as u16);
    gives(prog, e).is_some_and(|r| only(cx, r) == by) || hastens(prog, e) && hastener(cx) == by
}

/// The other permanent whose effect alone gives the one in `slot` its ability `i`; asked as [`told`].
#[cold]
#[inline(never)]
pub(in crate::control) fn giver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, i): (u16, u8),
) -> Option<u16> {
    let prog = cx.env.derive.prog;
    let (head, count) = chars::grants_at(cx.d.view().chars, slot.into());
    if count == 0 {
        return None;
    }
    let face = plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| act_sets::own_count(prog, card, f));
    let (v, j) = (cx.d.view(), usize::from(i.checked_sub(own)?));
    let mut given = chars::granted_routines(v.chars_spill, head, count)
        .filter(|&r| prog.ability_by_routine(r).is_some());
    let routine = given.nth(j)?;
    only(cx, routine).filter(|&by| by != slot)
}

/// Whether an effect of the permanent in `slot` gives an object an activated ability or haste.
pub(in crate::control) fn from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let gives = |e: &CeEntry| gives(prog, e).is_some() || hastens(prog, e);
    ce::entries(&v).any(|e| e.src as u16 == slot && gives(&e))
}
