//! `gx-core::control::cast::origin::rider`: dash's and blitz's riders on a
//! permanent spell cast for its alternative cost (CR 702.109a, 702.152a).
//!
//! CR 702.109a: "If this spell's dash cost was paid, return the permanent
//! this spell becomes to its owner's hand at the beginning of the next end
//! step" and "As long as this permanent's dash cost was paid, it has haste."
//! CR 702.152a: blitz is the same with "sacrifice the permanent this spell
//! becomes" in place of the return.
//!
//! Neither half uses the stack as the permanent enters: [`entering`] runs as
//! the spell resolves into a permanent (`control::resolve::finish`), for a
//! face whose alternative cost carries a rider (`Program::alt_rider`) and a
//! stack object whose facts word says that cost was paid (`facts::ALT`,
//! `origin::designate_alt`). It writes the delayed record (a once-only
//! `StepBegin` trigger at the next end step of any player, the unearth
//! shape, naming the object the move makes, CR 400.7, 603.7) and returns the
//! `LinkSet` of [`ALT_HASTE`](crate::marks::link::ALT_HASTE) on that object,
//! staged in the entering batch: `gx_view::ce::riot` reads it as haste for
//! as long as the permanent exists. The record's built-in routine
//! (`trigger::inherent`, [`DASH_RETURN`](crate::marks::routine::DASH_RETURN)
//! or [`BLITZ_SAC`](crate::marks::routine::BLITZ_SAC)) does nothing to an
//! object that has left the battlefield (a new object, CR 400.7).
//!
//! Suspend's haste row (`cast::suspend::haste_row`) is asked first: a spell
//! cast by its suspend trigger was cast without paying its mana cost, never
//! for a dash or blitz cost.
//!
//! Buyback (CR 702.27a) is the other rider, on the face's one kicker
//! record rather than its alternative cost ([`rider::BUYBACK`]): [`leave`]
//! is the resolution's destination, the owner's hand instead of their
//! graveyard for a spell that resolved (not one countered or removed, CR
//! 608.2b) with kick bit 0 paid. Like flashback's exile and rebound's, the
//! spell's way of being cast picks its destination, so no replacement choice
//! is posed (hold brief RS-702-27-buyback-followups). A copy (CR 707.10) or a
//! token is never put into a hand this way.
//!
//! Sneak (CR 702.190b) enters tapped and attacking: [`returned`] keeps what the returned
//! creature attacks in the spell's choice word (a permanent spell has no modes), [`sneaks`]
//! reads it as the spell resolves, and [`attacks`] puts the permanent into the attack.
//!
//! Cost: one program flag test per resolved spell when no card has a rider
//! ([`Program::has_alt_riders`] false).

use gx_prog::casting::rider;
use gx_state::event::emit::NO_LKI;
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::Delayed;
use gx_state::zone;
use gx_view::derive::Program;

use crate::control::cast::mode_of;
use crate::control::{Ctx, GameStore, StepError};
use crate::marks::routine::{BLITZ_SAC, DASH_RETURN, WARP_EXILE};

/// The row staged with the entering move of the permanent spell in slot
/// `si`, object `o`, moving to `dest`: suspend's haste, or the dash or blitz
/// mark (with its delayed record written first); `None` for any other spell.
pub(crate) fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<Option<Event>, StepError> {
    if let Some(ev) = super::super::suspend::haste_row(cx, (si, o), dest) {
        return Ok(Some(ev));
    }
    // CR 611.2c: a creature spell cast from the top by a granting permission.
    super::top_permit::entering(cx, (si, o), dest)?;
    // CR 106.6, 611.2c: a spell paid with rider mana.
    crate::mana::rider::entering(cx, (si, o), dest)?;
    let prog: &dyn Program = cx.env.derive.prog;
    if !prog.has_alt_riders() {
        return Ok(None);
    }
    let Some(s) = si.and_then(|i| cx.g.regions().slots.get(i).copied()) else {
        return Ok(None);
    };
    let kind = paid(cx.g, prog, &s, o.to_u32());
    if kind == 0 || dest != zone::battlefield(cx.layout_seats()) {
        return Ok(None);
    }
    // CR 400.7: the permanent the move makes.
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    let rec = Delayed {
        source: me,
        named: me,
        routine: match kind {
            rider::DASH => DASH_RETURN,
            rider::BLITZ => BLITZ_SAC,
            _ => WARP_EXILE,
        },
        subject_filter: 0,
        named_lki: NO_LKI,
        expires: u16::MAX,
        kind: K::StepBegin as u8,
        qualifier: crate::control::step::id::END + 1,
        // CR 603.7g: the delayed trigger is controlled by the controller of
        // the object with the static ability when the action was taken.
        // Engine point: gives it to the active player instead.
        controller: if gx_state::mutant::on("rider-delayed-controller-active") {
            cx.g.regions().turn_plan.active
        } else {
            s.controller()
        },
        flags: 1,
        player: 0,
        reserve: [0; 3],
    };
    let batch = cx.batch()?;
    crate::trigger::delay::<J, L, G>(cx.g, cx.d, cx.log, &rec, batch)
        .map_err(crate::trigger::step_error)?;
    // CR 702.185a: warp grants no haste (unlike dash and blitz).
    if kind == rider::WARP {
        return Ok(None);
    }
    let link = u32::from(crate::marks::link::ALT_HASTE);
    Ok(Some(
        Event::new(K::LinkSet, 0).with_a(me).with_b(link | 1 << 16),
    ))
}

/// What the permanent the spell `o` becomes enters attacking (CR 702.190b), when its sneak cost
/// was paid: one more than the target of the creature returned for it (a seat or an object), or
/// 0 for a creature that attacked nothing.
pub(in crate::control) fn sneaks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<u32> {
    let prog: &dyn Program = cx.env.derive.prog;
    if !prog.has_alt_riders() {
        return None;
    }
    let s = cx.g.regions().slots.get(usize::from(o.slot)).copied()?;
    // CR 702.190b: only a permanent spell enters; an instant or sorcery may have modes there.
    let permanent = prog.face(s.card, s.face).types & gx_view::sba_cand::ty::PERMANENT != 0;
    if prog.alt_rider(s.card, s.face) != rider::SNEAK || !permanent || s.cast_as == super::MADNESS {
        return None;
    }
    let facts = crate::facts::of(cx.g, None, o.to_u32());
    (gx_state::facts::get(facts, gx_state::facts::ALT) != 0).then(|| mode_of(cx.g, o))
}

/// The permanent the resolved spell `o` became joins the attack [`sneaks`] gave as `word` (CR
/// 702.190b, 506.3a, 508.4), if it is on the battlefield and can attack that.
pub(in crate::control) fn attacks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    o: ObjRef,
    word: u32,
) -> Result<(), StepError> {
    let Some(target) = word.checked_sub(1) else {
        return Ok(());
    };
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    cx.pull(gx_view::derive::ViewId::Chars)?;
    if let Some(ev) = crate::exec::entered_attacker(cx.g, cx.d, me.to_u32(), target) {
        crate::control::step::propose_one(cx, at, ev)?;
    }
    Ok(())
}

/// Writes what the creature in `si`, returned for the sneak cost of the spell `o`, attacks as
/// that spell's choice word, before it leaves (CR 702.190b, 400.7j).
pub(in crate::control::cast) fn returned<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    si: usize,
) -> Result<(), StepError> {
    if sneaks(cx, o).is_none() {
        return Ok(());
    }
    let Some(target) = crate::exec::each::attacked_by::target(&cx.g.regions(), si) else {
        return Ok(());
    };
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(target.saturating_add(1))
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The dash, blitz or warp rider of the alternative cost that spell `o`, in slot `s`, was cast for
/// (CR 702.109a, 702.152a, 702.185a), 0 for none: a madness cost is another one.
pub(crate) fn paid<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    o: u32,
) -> u8 {
    if !prog.has_alt_riders() {
        return 0;
    }
    let kind = prog.alt_rider(s.card, s.face);
    if !matches!(kind, rider::DASH | rider::BLITZ | rider::WARP) || s.cast_as == super::MADNESS {
        return 0;
    }
    // The wrong engine (scoped point `AltRiderIgnoresPayment`) applies the
    // rider to a spell cast for its mana cost.
    if gx_state::facts::get(crate::facts::of(g, None, o), gx_state::facts::ALT) == 0
        && !gx_state::mutant::on("alt-rider-ignores-payment")
    {
        return 0;
    }
    kind
}

/// CR 702.27a: where spell `o`, leaving the stack for its owner's graveyard
/// `dest`, goes instead: its owner's hand when it `resolved` and its buyback
/// cost (kick bit 0 of a [`rider::BUYBACK`] face) was paid; `dest` otherwise.
pub(in crate::control) fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    resolved: bool,
    dest: u8,
) -> u8 {
    let prog: &dyn Program = cx.env.derive.prog;
    // The wrong engine (scoped point `BuybackIgnoresResolution`) returns a
    // bought-back spell that did not resolve (CR 608.2b).
    if (!resolved && !gx_state::mutant::on("buyback-ignores-resolution")) || !prog.has_alt_riders()
    {
        return dest;
    }
    let Some(s) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .filter(|s| s.incarnation == o.incarnation)
            .copied()
    else {
        return dest;
    };
    if dest != zone::graveyard(usize::from(s.owner()))
        || s.status & (zone::status::TOKEN | zone::status::COPY) != 0
        || prog.alt_rider(s.card, s.face) != rider::BUYBACK
    {
        return dest;
    }
    // The wrong engine (scoped point `BuybackIgnoresPayment`) returns a
    // spell whose buyback cost was not paid.
    let paid = crate::act::lki::slot_kicks(&s) & gx_prog::casting::kick::bit(0) != 0;
    if !paid && !gx_state::mutant::on("buyback-ignores-payment") {
        return dest;
    }
    zone::hand(usize::from(s.owner()))
}
