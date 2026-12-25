//! `gx-core::control::question::given`: which permanent gives another one a mana ability, so that the
//! payment judge knows what ends when it leaves (CR 611.3b, 604.2, 113.10; #7257).
//!
//! Told is an activated ability that one static effect alone gives, that costs no mana, and that its
//! source gives to another object ([`Use::needs`](crate::judge::Use::needs)). Where two effects give
//! the same ability, or it costs mana, nothing is told, and the end of the effect stays in doubt.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;
use gx_view::act_sets;
use gx_view::ce::{self, flag, part::Op};
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::activate::{flex, plain};
use super::super::{Ctx, GameStore};

/// The activated ability that `e` gives, by its routine.
fn gives(prog: &dyn Program, e: &CeEntry) -> Option<u16> {
    let p = ce::part_of(prog, e.routine, e.part)?;
    (p.op == Op::GrantActivated).then_some(p.arg as u16)
}

/// The permanent whose static effect is the only one that gives ability `routine`, where the question
/// can hold that.
fn only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    routine: u16,
) -> Option<u16> {
    let (prog, v, r) = (cx.env.derive.prog, cx.d.view(), cx.g.regions_ref());
    // Engine point (wrong): nobody knows who gives an ability.
    if gx_state::mutant::on("judge-giver-unknown") {
        return None;
    }
    let ab = prog.ability_by_routine(routine)?;
    if ab.cost != [0; 8] || flex::any(&ab) {
        return None;
    }
    let mut all = ce::entries(&v).filter(|e| gives(prog, e) == Some(routine));
    let e = all.next().filter(|_| all.next().is_none())?;
    // One fixed as it resolved does not end with its source (CR 611.2c), and one that another effect
    // gives ends with that too.
    let own = e.flags & (flag::LOCKED | flag::GRANTED | flag::WALK_MADE | flag::FULL_WALK) == 0;
    // One that works from elsewhere does not end as a permanent leaves (CR 113.6b).
    let src = r.slots.get(usize::from(e.src as u16));
    let here = src.is_some_and(|s| s.zone == zone::battlefield(r.n));
    (own && here).then_some(e.src as u16)
}

/// Whether the judge is told all that ends with `e` when its source leaves: it gives an activated
/// ability, and nothing else. Asked where some effect does ([`ce::grants`]).
pub(super) fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    e: &CeEntry,
) -> bool {
    let prog = cx.env.derive.prog;
    gives(prog, e).is_some_and(|r| only(cx, r) == Some(e.src as u16))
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

/// Whether an effect of the permanent in `slot` gives an object an activated ability.
pub(in crate::control) fn from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    ce::grants(&v) && ce::entries(&v).any(|e| e.src as u16 == slot && gives(prog, &e).is_some())
}
