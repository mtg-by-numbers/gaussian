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
//! Suspend's haste (`cast::suspend::entering`) is asked first: a spell
//! cast by its suspend trigger was cast without paying its mana cost, never
//! for a dash or blitz cost.
//!
//! Buyback (CR 702.27a) is the other rider, on the face's one kicker record rather than its
//! alternative cost ([`rider::BUYBACK`]). It replaces the resolved spell's move to the graveyard,
//! so it is an entry of the replacement index (`gx_view::repl_index::rebound`), which its
//! controller orders with every other replacement of that move (CR 616.1).
//!
//! A card's own permission to be cast as though it had flash may have a rider too ([`rider::OWN_FLASH`]): the spell's facts
//! word says that nothing else allowed the cast (`cast::flash_for::note`), and the record waits for the next cleanup step (CR
//! 514.3a) and has whoever controls the permanent then sacrifice it.
//!
//! Sneak (CR 702.190b) enters tapped and attacking: [`returned`] keeps what the returned
//! creature attacks in the spell's choice word (a permanent spell has no modes), [`sneaks`]
//! reads it as the spell resolves, and [`attacks`] puts the permanent into the attack.
//!
//! Cost: one program flag test per resolved spell when no card has a rider
//! ([`Program::has_alt_riders`] false).

use gx_prog::casting::{alt, rider};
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
use crate::marks::routine::{BLITZ_SAC, DASH_RETURN, OWN_FLASH_SAC, WARP_EXILE};

/// What the rules beside a play permission (`enters`, the bits of `gx_prog::player_rule::enters`) have the
/// permanent of a spell it casts enter with: the counter that tests the spell's kind only for a creature spell
/// (CR 614.1c). `creature` is whether the spell is a creature spell.
pub(in crate::control::cast) fn permit_enters(enters: u8, creature: bool) -> u8 {
    use gx_prog::player_rule::enters as bits;
    // Engine point (CR 614.1c): wrong, a noncreature spell gets the counter too.
    let mask = if creature || gx_state::mutant::on("permit-counter-ignores-kind") {
        0
    } else {
        bits::CREATURE_PLUS
    };
    (enters & !(bits::FLASH | bits::COST)) & !mask
}

/// The row staged with the entering move of the permanent spell in slot
/// `si`, object `o`, moving to `dest`: the dash or blitz mark (with its delayed
/// record written first); `None` for any other spell. The haste of a creature cast by suspend is an
/// effect, written here first.
pub(crate) fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<Option<Event>, StepError> {
    if super::super::suspend::entering(cx, (si, o), dest)? {
        return Ok(None);
    }
    // CR 106.6, 611.2c: a spell paid with rider mana, or cast by a permission that gives it haste.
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
            rider::OWN_FLASH => OWN_FLASH_SAC,
            _ => WARP_EXILE,
        },
        subject_filter: 0,
        named_lki: NO_LKI,
        expires: u16::MAX,
        kind: K::StepBegin as u8,
        qualifier: step_of(kind) + 1,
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
        reserve: 0,
        number: 0,
    };
    let batch = cx.batch()?;
    crate::trigger::delay::<J, L, G>(cx.g, cx.d, cx.log, &rec, batch)
        .map_err(crate::trigger::step_error)?;
    // CR 702.185a: warp grants no haste (unlike dash and blitz), nor does a card's own flash.
    if matches!(kind, rider::WARP | rider::OWN_FLASH) {
        return Ok(None);
    }
    let link = u32::from(crate::marks::link::ALT_HASTE);
    Ok(Some(
        Event::new(K::LinkSet, 0).with_a(me).with_b(link | 1 << 16),
    ))
}

/// The step at whose beginning the rider `kind` acts.
fn step_of(kind: u8) -> u8 {
    use crate::control::step::id::{CLEANUP, END};
    // Engine point (CR 514.3a): wrong, at the next end step.
    if kind == rider::OWN_FLASH && !gx_state::mutant::on("own-flash-sac-at-the-end-step") {
        CLEANUP
    } else {
        END
    }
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
    if prog.alt_rider(s.card, s.face) != rider::SNEAK || !permanent {
        return None;
    }
    let facts = crate::facts::of(cx.g, None, o.to_u32());
    gx_state::facts::cast_for(facts, u64::from(alt::SNEAK)).then(|| mode_of(cx.g, o))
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

/// The dash, blitz or warp rider of the alternative cost that spell `o`, in slot `s`, was cast for, or that of its own flash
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
    // CR 601.3, 603.7: a spell cast when only its own permission to be cast as though it had flash allowed it.
    if kind == rider::OWN_FLASH {
        let own = gx_state::facts::get(crate::facts::of(g, None, o), gx_state::facts::OWN_FLASH);
        return if own != 0 { kind } else { 0 };
    }
    let facts = crate::facts::of(g, None, o);
    let cast_for = |r: u8| gx_state::facts::cast_for(facts, u64::from(alt::of_rider(r)));
    let printed = matches!(kind, rider::DASH | rider::BLITZ | rider::WARP);
    // The wrong engine (scoped point `AltRiderIgnoresPayment`) applies the
    // rider to a spell cast for its mana cost.
    if printed && (cast_for(kind) || gx_state::mutant::on("alt-rider-ignores-payment")) {
        return kind;
    }
    // CR 702.185a: a warp cost that a rule gave has warp's rider on a card that prints none.
    // Engine point: wrong, only a printed rider acts.
    let given = cast_for(rider::WARP) && !gx_state::mutant::on("given-warp-rider-unread");
    if given { rider::WARP } else { 0 }
}
