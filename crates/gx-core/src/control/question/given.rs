//! `gx-core::control::question::given`: which permanent gives another one a mana ability, so that the
//! payment judge knows what ends when it leaves (CR 611.3b, 604.2, 113.10; #7257).
//!
//! Told is an activated ability that one static effect alone gives, that costs no mana, and that its
//! source gives to another object ([`Use::needs`](crate::judge::Use::needs)). Where two effects give
//! the same ability, or it costs mana, nothing is told, and the end of the effect stays in doubt.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::op::spec::chars_field as cf;
use gx_prog::player_rule::{PlayerRule, kind};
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
use super::super::{Ctx, GameStore, player_rules};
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

/// What the judge is told of a payment, so that the end of an effect that does no more than this is not
/// in doubt ([`told`]).
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control) struct Told {
    /// Which abilities need which giver ([`Asked::is_given`](super::Asked)).
    pub gifts: bool,
    /// That no cost picks by keywords, so that the ones in [`APART`] change nothing.
    pub words: bool,
    /// That no cost and no amount reads a size.
    pub sizes: bool,
}

/// The keywords that nothing about a payment asks for, but a cost that picks by them.
const APART: u64 = kw::FLYING
    | kw::FIRST_STRIKE
    | kw::DOUBLE_STRIKE
    | kw::DEATHTOUCH
    | kw::MENACE
    | kw::REACH
    | kw::TRAMPLE
    | kw::VIGILANCE;

/// The permanent whose static effect is the only one that gives any object haste.
fn hastener<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> Option<u16> {
    let prog = cx.env.derive.prog;
    sole(cx, |e| hastens(prog, e))
}

/// The other permanent without which the summoning-sick creature in `slot` has no haste, nor uses its abilities as
/// though it had, so that it can't pay a cost with `{T}` once that one leaves (CR 302.6, 609.4, 611.3b); `None`
/// where that is not sure.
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
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let sig = chars::sig_at(&v, slot.into())?;
    let has = |at: u32, bit: u64| (sig >> at) as u64 & bit != 0;
    let creature = u64::from(crate::control::combat::ty::CREATURE);
    if !has(chars::sig::TYPES, creature) {
        return None;
    }
    if !has(chars::sig::KEYWORDS, kw::HASTE) {
        return player_rules::hasty_by(prog, &*cx.g, &v, slot.into()).filter(|&by| by != slot);
    }
    // CR 609.4: with both, the loss of one of them changes nothing.
    if player_rules::activates_hasty(prog, &*cx.g, &v, slot.into()) {
        return None;
    }
    let by = hastener(cx).filter(|&by| by != slot)?;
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
    sole(cx, |e| gives(prog, e) == Some(routine))
}

/// The permanent with the only effect that is one of `of`.
fn sole<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    of: impl Fn(&CeEntry) -> bool,
) -> Option<u16> {
    let (v, r) = (cx.d.view(), cx.g.regions_ref());
    let mut all = ce::entries(&v).filter(of);
    let e = all.next().filter(|_| all.next().is_none())?;
    // One fixed as it resolved does not end with its source (CR 611.2c), and one that another effect
    // gives ends with that too.
    let own = e.flags & (flag::LOCKED | flag::GRANTED | flag::WALK_MADE | flag::FULL_WALK) == 0;
    // One that works from elsewhere does not end as a permanent leaves (CR 113.6b).
    let src = r.slots.get(usize::from(e.src as u16));
    let here = src.is_some_and(|s| s.zone == zone::battlefield(r.n));
    (own && here).then_some(e.src as u16)
}

/// Whether the judge is told all that a payment loses with `e` when its source leaves: it gives one
/// activated ability, which adds no mana or which [`only`] this one gives, it gives keywords, of
/// which none but haste ([`hastener`]) matters, or it changes sizes alone.
pub(super) fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    e: &CeEntry,
    told: Told,
) -> bool {
    if !told.gifts {
        return false;
    }
    let prog = cx.env.derive.prog;
    let by = Some(e.src as u16);
    // Engine point (wrong): only a mana ability and haste alone are told.
    let bare = gx_state::mutant::on("judge-more-than-haste-in-doubt");
    if let Some(r) = gives(prog, e) {
        let other = !bare && prog.ability_by_routine(r).is_some_and(|ab| !ab.mana);
        return other || only(cx, r) == by;
    }
    let Some(p) = ce::part_of(prog, e.routine, e.part) else {
        return false;
    };
    if p.arg != kw::HASTE && bare {
        return false;
    }
    match p.op {
        Op::AddKeywords => {
            let (haste, more) = (p.arg & kw::HASTE != 0, p.arg & !kw::HASTE);
            (!haste || hastener(cx) == by)
                && (more == 0
                    || more & !APART == 0 && told.words && !picked(cx, cf::CHARS_ABILITIES))
        }
        Op::ModPt => told.sizes && !picked(cx, cf::CHARS_PT),
        _ => false,
    }
}

/// Whether what some effect applies to is picked by one of the characteristics `of`.
fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    of: u16,
) -> bool {
    let prog = cx.env.derive.prog;
    ce::entries(&cx.d.view()).any(|e| {
        let f = prog.part_filter(e.routine, e.part);
        f.is_some_and(|f| f.chars_reads & of != 0)
    })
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

/// Whether an effect of the permanent in `slot` gives an object an activated ability or haste, or lets one use its
/// abilities as though it had haste.
pub(in crate::control) fn from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (prog, v, f, si) = (
        cx.env.derive.prog,
        cx.d.view(),
        cx.g.facts(),
        usize::from(slot),
    );
    let with = (chars::copies(v.ce_orders), f.patches);
    let gives = |e: &CeEntry| gives(prog, e).is_some() || hastens(prog, e);
    ce::entries(&v).any(|e| e.src as u16 == slot && gives(&e))
        || prog.rare() & gx_prog::rare::WIDE_RULE != 0
            && f.slots.get(si).is_some_and(|s| {
                let mut faces = chars::ability_faces(prog, with, s, v.chars, si);
                let hasty = |r: &PlayerRule| r.what() == kind::ACTIVATES_HASTY;
                faces.any(|(card, face)| prog.player_rules(card, face).iter().any(hasty))
            })
}
