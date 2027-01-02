//! The observe step's subject test for a triggered ability compiled from
//! card text (08 "Observe": `sig_test` and the residual; CR 603.2, 603.6a,
//! 603.10a, 109.5).
//!
//! `filter::PROGRAM` entries look up `Program::trigger_by_routine` and test
//! seat, `this`, filter on `chars` (pre-batch for look-back, post-batch for
//! enters), and `Program::trigger_cond` via `super::cond::holds`.

pub(crate) mod chapter;
pub(crate) mod control_change;
mod created;
mod energy;
mod given_cascade;
mod keyword;

use super::{Seen, condition_holds, dmgtrig, event_seat, slot_of};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{On, cond, seat, this};
use gx_state::event::emit::{act_kind, enter_face, face_change};
use gx_state::event::{EmitStore, EventKind as K, SEAT_NONE};
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, Cause, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::condition;

/// The `entered` flag of `DeclareAttacker` (flags bit 0; CR 508.4) and
/// `DeclareBlocker` (flags bit 1; CR 509.4): neither matches an "attacks"
/// or "blocks" trigger (03, 08 "Bucket keys").
pub(super) const ENTERED_ATTACKER: u8 = 1;
pub(super) const ENTERED_BLOCKER: u8 = 2;
/// `DeclareBlocker` flags bit 2: an attacker becomes blocked with no blocker.
const BECOMES_BLOCKED: u8 = 4;

/// The `BLOCKERS_DECLARED` `Act`'s flags bit 0: the attacker's combat row is
/// marked blocked (CR 509.1h), even when nothing blocks it any more.
const BLOCKED_MARK: u8 = 1;

/// Whether a `BLOCKERS_DECLARED` row accepts this attacker's row (CR 508.3f,
/// 509.3e, 509.3g). "Attacks and isn't blocked" wants a row nothing blocked
/// (`c` 0) and no blocked mark (509.1h: a blocked attacker whose blockers all
/// left is not unblocked); the count word takes every attacking row.
fn declared_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    use gx_prog::spell::On;
    match (t.on, at.ev.cause) {
        (On::Unblocked, act_kind::BLOCKERS_DECLARED) => {
            at.ev.c() == 0 && at.ev.flags() & BLOCKED_MARK == 0
        }
        (On::BlockersDeclared, act_kind::BLOCKERS_DECLARED) => true,
        // CR 603.2, 115.1: a becomes-a-target row's seat is the player who
        // controls the targeting spell or ability; the object path then tests
        // the targeted permanent alone ([`object_seat`]).
        (On::BecomesTarget, act_kind::BECOMES_TARGET) => {
            seat_ok(t.seat, event_seat(g, at.ev), ctl)
                || gx_state::mutant::on("becomes-target-seat-ignored")
        }
        (On::Connives, act_kind::CONNIVED) => true,
        (On::Explores, act_kind::EXPLORED) => true,
        (On::Exploits, act_kind::EXPLOITED) => true,
        (On::Fights, act_kind::FOUGHT) => true,
        (On::Exerts, act_kind::EXERTED) => seat_ok(t.seat, event_seat(g, at.ev), ctl),
        (On::Crewed, act_kind::CREWED) => true,
        (On::ObjectActs(k), cause) => k == cause,
        // CR 602.2, 606.1: who activates it, and whether it is an ability of that sort; the object path
        // then tests its source.
        (On::Activated(sort), act_kind::ACTIVATED) => {
            super::activated::fits(sort, at.ev) && seat_ok(t.seat, event_seat(g, at.ev), ctl)
        }
        // CR 709.5i: the Room's controller test is in the row's filter.
        (On::FullyUnlock, act_kind::FULLY_UNLOCKED) => true,
        _ => false,
    }
}

/// Whether the event's other object, the spell or ability a permanent became the target of or what an object
/// became attached to or did something to, passes the filter the row has over it (side table `TRIGGER_OTHER`; CR
/// 603.2, 112.1). A program with no such row pays one test of its table word.
fn other_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    use gx_prog::side::{TRIGGER_OTHER, flag, key};
    let asks = matches!(
        t.on,
        On::BecomesTarget | On::PlayerBecomesTarget | On::Attached | On::ObjectActs(_)
    );
    if !asks || prog.side_flags() & flag(TRIGGER_OTHER) == 0 {
        return true;
    }
    let Some(f) = prog.side_filter(TRIGGER_OTHER, key(e.ability, 0, 0)) else {
        return true;
    };
    // Engine point (CR 603.2): what targets the permanent, or the host it is attached to, is not asked.
    if gx_state::mutant::on("becomes-target-of-anything") {
        return true;
    }
    let Some(si) = slot_of(g, at.ev.b) else {
        return false;
    };
    let v = d.view();
    let Some(ch) = chars::get(&v, si) else {
        return false;
    };
    let c = chars::candidate(prog, &ch, at.ev.b, f, g.regions().slots.get(si));
    let cx = FilterCx {
        controller: ctl,
        source: e.source,
        ..FilterCx::default()
    };
    pf::test(f, &c, &cx)
}

/// Whether an `Act` of `cause` names an object a row's subject test reads.
pub(super) fn declared_cause(cause: u8) -> bool {
    matches!(
        cause,
        act_kind::BLOCKERS_DECLARED
            | act_kind::BECOMES_TARGET
            | act_kind::CONNIVED
            | act_kind::EXPLORED
            | act_kind::EXPLOITED
            | act_kind::EXERTED
            | act_kind::FOUGHT
            | act_kind::CREWED
            | act_kind::FULLY_UNLOCKED
            | act_kind::ACTIVATED
            | act_kind::EVOLVED
            | act_kind::CREWS
            | act_kind::SADDLES
            | act_kind::ENLISTS
            | act_kind::REVEALS_DRAWN
            | act_kind::VISITED
            | act_kind::PERMISSION_USED
            | act_kind::STICKERED
            | act_kind::NAME_STICKERED
            | act_kind::ART_STICKERED
            | act_kind::ABILITY_STICKERED
    )
}

/// The seat relation the object path tests the row's subject against: the
/// row's own, except rows that already checked seats (`BecomesTarget`, `ControlChange`).
fn object_seat(t: &gx_prog::spell::Trigger<'_>) -> u8 {
    if matches!(
        t.on,
        gx_prog::spell::On::BecomesTarget
            | gx_prog::spell::On::ControlChange
            | gx_prog::spell::On::Exerts
            | gx_prog::spell::On::Crewed
            | gx_prog::spell::On::Activated(_)
    ) {
        seat::ANY
    } else {
        t.seat & seat::RELATION
    }
}

/// Engine point (CR 509.3a): only the first blocker of an attacker triggers.
fn later_blocker_dropped<G: EmitStore + ?Sized>(g: &mut G, blocker: u32, attacker: u32) -> bool {
    gx_state::mutant::on("block-trigger-first-blocker-only")
        && not_first_blocker(g, blocker, attacker)
}

/// Whether row `t` is a "becomes blocked by a creature" row (CR 509.3d): a
/// `Blocks` row whose object is the attacker.
fn blocked_by(t: &gx_prog::spell::Trigger<'_>) -> bool {
    t.on == gx_prog::spell::On::Blocks && t.seat & seat::ATTACKER_SIDE != 0
}

/// The object row `t`'s relation and filter read: the event's subject, or the
/// attacker a block names for a "becomes blocked by" row (CR 509.3d).
fn row_object(t: &gx_prog::spell::Trigger<'_>, at: &Seen<'_>) -> u32 {
    if blocked_by(t) { at.ev.b } else { at.subject }
}

/// The object a trigger filter reads: [`row_object`]. Engine point (CR
/// 509.3f): a block trigger's filter reads the attacker instead.
fn filter_subject(t: &gx_prog::spell::Trigger<'_>, at: &Seen<'_>) -> u32 {
    if at.ev.event_kind() == Some(K::DeclareBlocker)
        && gx_state::mutant::on("block-filter-reads-the-attacker")
    {
        at.ev.b
    } else {
        row_object(t, at)
    }
}

/// The block tests of row `t` for the `DeclareBlocker` `ev` (CR 509.3a,
/// 509.3d, 509.4): a creature put onto the battlefield blocking, or made to
/// block, triggers only a "becomes blocked by" row.
fn block_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    ev: &gx_state::event::Event,
) -> bool {
    // Engine point (CR 509.3b): "blocks" also hears a block an effect made.
    let hears = !blocked_by(t) && gx_state::mutant::on("blocks-hears-entered");
    // CR 509.3a, 509.3d: an attacker made blocked by an effect is no block pair.
    if ev.flags() & BECOMES_BLOCKED != 0 {
        return false;
    }
    if ev.flags() & ENTERED_BLOCKER != 0
        && !hears
        && (!blocked_by(t) || gx_state::mutant::on("blocked-by-skips-entered"))
    {
        return false;
    }
    if later_blocker_dropped(g, ev.a, ev.b) {
        return false;
    }
    // CR 509.3a: "blocks" is heard once, however many creatures the blocker blocks.
    if t.seat & seat::FIRST != 0 && later_attacker(g, ev.a, ev.b) {
        return false;
    }
    // Engine point (CR 509.3d): "becomes blocked by" fires for the first
    // blocker only.
    !(blocked_by(t)
        && gx_state::mutant::on("blocked-by-first-blocker-only")
        && not_first_blocker(g, ev.a, ev.b))
}

/// Whether an earlier block pair names `blocker` with another attacker (CR 509.3a). Engine point:
/// never, so "blocks" is heard for each creature the blocker blocks.
fn later_attacker<G: EmitStore + ?Sized>(g: &mut G, blocker: u32, attacker: u32) -> bool {
    use crate::control::combat::{n_pairs, pair, row};
    !gx_state::mutant::on("blocks-heard-per-attacker")
        && (0..n_pairs(g))
            .find_map(|p| {
                let pr = pair(g, p)?;
                let b = row(g, usize::from(pr.blocker))?;
                (b.obj == blocker).then(|| row(g, usize::from(pr.attacker)).map(|a| a.obj))?
            })
            .is_some_and(|first| first != attacker)
}

/// Whether an earlier live block pair names `attacker` with another blocker.
fn not_first_blocker<G: EmitStore + ?Sized>(g: &mut G, blocker: u32, attacker: u32) -> bool {
    use crate::control::combat::{n_pairs, pair, row};
    (0..n_pairs(g))
        .find_map(|p| {
            let pr = pair(g, p)?;
            let a = row(g, usize::from(pr.attacker))?;
            (a.obj == attacker).then(|| row(g, usize::from(pr.blocker)).map(|b| b.obj))?
        })
        .is_some_and(|first| first != blocker)
}

/// Whether the `ZoneMove` at `at` counters a spell (CR 701.6a): cause
/// `Counter`, and its subject was a spell on the stack before the batch, and no copy for a row of
/// what a player `cast` (CR 707.10: a copy is never cast). A countered ability is a
/// `PopStack`, never a `ZoneMove`, so it triggers nothing.
fn countered<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>, cast: bool) -> bool {
    let n = g.regions().n;
    at.ev.event_kind() == Some(K::ZoneMove)
        && at.ev.cause == Cause::Counter as u8
        && slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| {
                s.zone == zone::stack(n)
                    && s.stack_source == 0
                    && !(cast && s.status & status::COPY != 0)
            })
}

/// Whether the `CopyStack` at `at` made a copy of a spell (CR 707.10): the new
/// object is on the stack with no ability source.
#[cold]
#[inline(never)]
fn copies_spell<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> bool {
    // Engine point (CR 603.2, 707.10): the row hears no copy.
    if gx_state::mutant::on("copy-trigger-hears-no-copy") {
        return false;
    }
    at.ev.event_kind() == Some(K::CopyStack)
        && slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| s.stack_source == 0)
}

/// Whether a row of kind `on` hears the attacker of `ev`: one that entered attacking never "attacks", and
/// a declared one did not enter attacking (CR 508.3a, 508.4).
fn entered_ok(on: On, ev: &gx_state::event::Event) -> bool {
    let entered = ev.flags() & ENTERED_ATTACKER != 0;
    if on == On::EntersAttacking {
        // Engine points (CR 508.4, 508.3a): none is heard, or a declared one is too.
        return !gx_state::mutant::on("entered-attacker-unheard")
            // A marker names no attacker (`act::joins`): the rows it stands for are heard.
            && !crate::act::joins::is(ev)
            && (entered || gx_state::mutant::on("declared-attacker-enters"));
    }
    !entered && !crate::act::joins::is(ev)
}

/// The event tests that run after the per-kind arms and before the object
/// path (subject, `this` relation, filter).
fn pre_object_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    t: &gx_prog::spell::Trigger<'_>,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    // CR 508.3b-508.3e: a "whenever you attack" row (or "you're attacked",
    // "you attack a player") fires on the first declaration it counts this
    // combat, so the combat table is asked for an earlier one before the
    // attacker's own relation and filter tests run. Each declared attacker is
    // its own event batch, so the "one or more" batch bit cannot say it.
    if at.ev.event_kind() == Some(K::DeclareAttacker)
        && t.seat & seat::FIRST != 0
        && !super::attack::first(g, d, at, t.seat, ctl)
    {
        return false;
    }
    // Engine point (CR 508.3c): "whenever you attack with a creature" counts
    // only the first declaration of the combat, as "whenever you attack" does.
    if at.ev.event_kind() == Some(K::DeclareAttacker)
        && t.seat & seat::FIRST == 0
        && t.seat & seat::RELATION == seat::YOU
        && gx_state::mutant::on("attacks-with-a-creature-once-a-combat")
        && !super::attack::first(g, d, at, t.seat | seat::FIRST, ctl)
    {
        return false;
    }
    // CR 603.10e, 701.6a: a spell cast by a player is countered, whatever zone
    // the counter sends it to.
    match t.on {
        gx_prog::spell::On::Countered => countered(g, at, t.seat != seat::ANY),
        // CR 701.21a: only a move whose cause is a sacrifice; a destroy or an
        // exile off the battlefield is none.
        gx_prog::spell::On::Sacrifice => {
            at.ev.event_kind() == Some(K::ZoneMove)
                && (at.ev.cause == Cause::Sacrifice as u8
                    || gx_state::mutant::on("sacrifice-hears-any-leave"))
        }
        // CR 603.10a: only a move out of a graveyard (a token that ceases to
        // exist there is no move out of it, CR 111.7), or a card put on the stack
        // from one to be cast (CR 601.2a).
        gx_prog::spell::On::LeaveGraveyard => {
            gx_state::mutant::on("leaves-graveyard-hears-any-move")
                || match at.ev.event_kind() {
                    Some(K::ZoneMove | K::PushSpell) => {
                        zone::kind(at.from, g.regions().n) == zone::ZoneKind::Graveyard
                    }
                    // Only the engine point of `trig_index::rebuild::twins` hears it here.
                    Some(K::CastCommitted) if gx_state::mutant::LIVE => {
                        at.ev.cause == crate::exec::zone_code::GRAVEYARD
                    }
                    _ => false,
                }
        }
        // CR 603.6c, 603.10a, 400.1: a move into exile, a hand, or a library out of a zone the
        // row names; reordering cards within a library does not match.
        gx_prog::spell::On::ToExile(from)
        | gx_prog::spell::On::ToHand(from)
        | gx_prog::spell::On::ToLibrary(from) => {
            let fb = gx_view::ce::zone_bit_of(at.from, g.regions().n);
            let same_lib = matches!(t.on, On::ToLibrary(_))
                && fb == gx_prog::static_cond::zone_bit::LIBRARY
                && !gx_state::mutant::on("to-library-hears-same-zone");
            !same_lib && (fb & from != 0 || gx_state::mutant::on("exile-trigger-from-any-zone"))
        }
        // CR 903.9b, 603.10a: `ZoneClass::LeaveOther` also covers leaving the game or moving to the
        // stack; only a move whose destination is the command zone matches.
        gx_prog::spell::On::LeaveToCommand => {
            at.ev.event_kind() == Some(K::ZoneMove)
                && (zone::unpack_dest(at.ev.c()).0 == zone::command(g.regions().n)
                    || gx_state::mutant::on("leave-to-command-hears-any-leave-other"))
        }
        // CR 702.170a: no other mark on a card in exile.
        gx_prog::spell::On::Plotted => super::subject::plotted(at.ev),
        gx_prog::spell::On::CopiesSpell => copies_spell(g, at),
        gx_prog::spell::On::ControlChange => control_change::seats_ok(g, t, at, ctl),
        gx_prog::spell::On::CreatesToken => created::ok(g, at),
        // CR 305.1, 305.4: only the special action; a land an effect puts there is not played.
        gx_prog::spell::On::PlaysLand | gx_prog::spell::On::PlaysLandFrom(_) => {
            at.ev.event_kind() == Some(K::ZoneMove)
                && (at.ev.cause == Cause::Play as u8
                    || gx_state::mutant::on("land-play-hears-any-entry"))
                && played_from(g, t.on, at)
        }
        _ => true,
    }
}

/// Whether a `SeatLeaves` row names a seat that row `t` hears (CR 603.9), the
/// source's own owner leaving included: its objects leave with the player, and
/// the ability looks back at them (CR 603.10f). The row names one seat in
/// `b`'s mask; a mask with several is folded to its lowest.
#[cold]
#[inline(never)]
fn seat_left_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    (e, ev): (&TrigEntry, &gx_state::event::Event),
    ctl: u8,
) -> bool {
    // Engine point (CR 603.9): a loss (not a concession) triggers nothing.
    if ev.cause == 0 && gx_state::mutant::on("loss-does-not-trigger") {
        return false;
    }
    let who = ev.b.trailing_zeros() as u8;
    // Engine point (CR 603.10f): a source owned by the leaving seat hears nothing.
    if gx_state::mutant::on("loses-ignores-leaving-objects")
        && slot_of(g, e.source)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| s.owner() == who)
    {
        return false;
    }
    // Engine point (CR 603.9): the row's seat relation is not tested.
    if gx_state::mutant::on("left-seat-relation-ignored") {
        return ev.b != 0;
    }
    // CR 303.4: "when enchanted player loses the game".
    if t.seat == seat::HOST_PLAYER {
        return ev.b != 0 && super::host::enchanted(g, e.source, (who, ctl));
    }
    // CR 607.2d: "when the chosen player loses the game", a player who has left by now.
    if t.seat == seat::CHOSEN_PLAYER {
        let chosen = crate::chosen::kept(g, 0, e.source, gx_prog::chosen::kind::PLAYER);
        return ev.b != 0 && chosen == Some(u16::from(who));
    }
    ev.b != 0 && seat_ok(t.seat, who, ctl)
}

/// Whether the `ZoneMove` at `at` is a discard or a mill row `t` hears (CR 701.9a, 701.17a): its
/// cause is one, and a "cycle" row (CR 702.29c) also needs the cycled
/// mark the cycling cost sets. A "cycles or discards" row (CR 702.29d) is the
/// same row without the mark, so a cycled card, being one event, triggers it
/// once. The discarded card is read where it lies now, in its owner's
/// graveyard (or, when a replacement redirected it, the zone it went to,
/// CR 701.9c), whose seat is the discarder (such a zone has no `chars` row).
#[cold]
#[inline(never)]
fn discard_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let ev = at.ev;
    // CR 701.17a: only a card that is milled, not every one put somewhere from a library.
    // Engine points (CR 701.9a, 701.17a): any move to a graveyard counts as a discard, or as a mill.
    let heard = if t.on == On::Mills {
        ev.cause == Cause::Mill as u8 || gx_state::mutant::on("mill-hears-any-cause")
    } else {
        ev.cause == Cause::Discard as u8 || gx_state::mutant::on("discard-hears-any-cause")
    };
    if !heard {
        return false;
    }
    // Engine point (CR 702.29c): a plain discard counts as a cycle.
    if t.this & this::CYCLE != 0
        && ev.flags() & gx_state::event::emit::CYCLED == 0
        && !gx_state::mutant::on("cycle-hears-plain-discard")
    {
        return false;
    }
    let same = at.subject == e.source;
    let rel = t.this & this::RELATION_MASK;
    if (rel == this::SOURCE && !same) || (rel == this::OTHER && same) {
        return false;
    }
    let who = slot_of(g, at.subject)
        .and_then(|si| g.regions().slots.get(si))
        .map(|s| s.owner());
    who.is_some_and(|w| seat_ok(t.seat & seat::RELATION, w, ctl))
}

/// Whether the card discarded or milled at `at` passes the filter of row `t` (CR 603.2):
/// it is read where it lies now, as every card put into a graveyard is. Of one a
/// replacement sent to a library or a hand the characteristics are not defined,
/// so it passes no test, unless the replacement revealed it first (CR 701.9c, 701.17c).
#[cold]
#[inline(never)]
fn discarded_passes<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    // Engine point (CR 603.2): the row hears a discard of any card.
    if gx_state::mutant::on("discard-card-filter-ignored") {
        return true;
    }
    use zone::ZoneKind::{Hand, Library};
    let si = slot_of(g, at.subject);
    let r = g.regions();
    let Some(zone) = si.and_then(|si| r.slots.get(si)).map(|s| s.zone) else {
        return false;
    };
    if !matches!(zone::kind(zone, r.n), Library | Hand) {
        return event_ok(g, d, prog, t, e, at, ctl);
    }
    let shown = |r: &gx_state::event::Event| r.event_kind() == Some(K::Reveal) && r.a == at.ev.a;
    // Engine point (CR 701.9c): a card that was revealed is not read either.
    if !at.earlier().iter().any(shown)
        || gx_state::mutant::on("discard-filter-forgets-revealed-card")
    {
        return false;
    }
    // The card's own front face (CR 712.6a): its slot may hold another card after the shuffle.
    printed_passes(prog, (t, e), (at, 0, 0), ctl)
}

/// Whether the event at `at` is a land play whose land was put into another zone instead of onto
/// the battlefield (CR 305.1, 614.6).
fn played_elsewhere<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> bool {
    let to = zone::unpack_dest(at.ev.c()).0;
    at.ev.event_kind() == Some(K::ZoneMove)
        && at.ev.cause == Cause::Play as u8
        && to != zone::battlefield(g.regions().n)
}

/// [`event_ok`] of the "plays a land" row `t` for such a play: who played it, and the land as it was
/// played, its face `ev.b` (CR 712.9). Where it lies now says nothing: it may be hidden there, and
/// has its front face up (CR 400.7, 712.6a).
#[cold]
#[inline(never)]
fn land_put_elsewhere_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let si = slot_of(g, at.subject);
    if !played_from(g, t.on, at) || !seat_ok(object_seat(t), land_player(g, at.ev, si), ctl) {
        return false;
    }
    // Engine point (CR 712.9): wrong, the land's front face is asked.
    let front = gx_state::mutant::on("land-put-elsewhere-reads-its-front");
    let face = if front {
        0
    } else {
        (at.ev.b & enter_face::FACE) as u8
    };
    // It was played as a permanent (CR 305.1), which its filter names.
    let n = g.regions().n;
    let onto = gx_view::ce::zone_bit_of(zone::battlefield(n), n);
    printed_passes(prog, (t, e), (at, face, onto), ctl)
}

/// Whether the face `face` of the card [`Seen::card`] passes the filter of row `t` by what is
/// printed on it, in the zone of the filter's bit `zone` (0 for none).
fn printed_passes(
    prog: &dyn Program,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    (at, face, zone): (&Seen<'_>, u8, u8),
    ctl: u8,
) -> bool {
    let entry = chars::face_entry(prog, at.card, face);
    let cx = FilterCx {
        controller: ctl,
        source: e.source,
        ..FilterCx::EMPTY
    };
    let mut c = chars::candidate(prog, &entry, at.subject, &t.filter, None);
    c.sig |= u128::from(zone) << pf::sig::ZONE;
    pf::test(&t.filter, &c, &cx)
}

/// Whether seat `s` stands in relation `rel` to controller `ctl`.
pub(super) fn seat_ok(rel: u8, s: u8, ctl: u8) -> bool {
    // A player named by the source is `host::ok`'s to test: here such a row would hear everybody.
    debug_assert!(rel <= seat::RELATION, "trigger seat byte");
    match rel {
        // Engine point (CR 113.8, 508.3d): another seat is the controller's.
        seat::YOU => s == ctl || gx_state::mutant::on("trigger-you-is-any-seat"),
        seat::OPPONENT => s != ctl,
        _ => true,
    }
}

/// The subject test of a program entry `e` for the event at `at`, whose
/// trigger is controlled by `ctl`.
pub(super) fn subject_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let Some(t) = prog.trigger_by_routine(e.ability) else {
        return false;
    };
    // CR 106.12a, 605.4a: a "tapped for mana" row is a triggered mana ability,
    // run at once by `control::activate::mana_trigger`; the `Tap` event a
    // plain trigger hears carries no for-mana fact, so this path never pends
    // it. The bit is shared with the damage row's, so the `Tap` event is part
    // of the test.
    if t.on == gx_prog::spell::On::Tapped && t.this & this::FOR_MANA != 0 {
        return false;
    }
    // CR 701.9a, 702.29c-d, 701.17a: a discard, or a cycled card's discard; a milled card.
    let heard =
        if matches!(t.on, On::Discard | On::Mills) && at.ev.event_kind() == Some(K::ZoneMove) {
            discard_ok(g, &t, e, at, ctl)
                && (t.filter.is_any() || discarded_passes(g, d, prog, (&t, e), at, ctl))
        } else if matches!(t.on, On::PlaysLand | On::PlaysLandFrom(_)) && played_elsewhere(g, at) {
            land_put_elsewhere_ok(g, prog, (&t, e), at, ctl)
        } else {
            event_ok(g, d, prog, &t, e, at, ctl)
        };
    if !heard {
        return false;
    }
    // CR 603.4, 603.2: the trigger-time condition, when the row has one.
    let c = prog.trigger_cond(e.ability);
    c.kind == cond::NONE || row_condition_holds((g, d, prog), &t, &c, (e, at), ctl)
}

/// Whether the condition `c` of row `t` holds as its event occurs (CR 603.4). Outlined: most rows
/// have no condition, and the test of a row's subject is inlined into the walk over every row.
#[inline(never)]
fn row_condition_holds<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    t: &gx_prog::spell::Trigger<'_>,
    c: &gx_prog::spell::Cond,
    (e, at): (&TrigEntry, &Seen<'_>),
    ctl: u8,
) -> bool {
    let mut test = |x: &gx_prog::spell::Cond| match x.kind {
        cond::NONE => true,
        // CR 603.4: asked of the whole group (`super::group::if_holds`).
        _ if x.filter.is_event_group() => true,
        // CR 603.4, 603.7c: what the record itself holds.
        cond::HOLDS => super::held::still(g, e),
        // CR 603.7a: which turn the record waits for.
        cond::ITS_TURN => super::its_turn::holds(g, e, x),
        // CR 120.3, 603.2: against the toughness from before the damage did anything.
        cond::DAMAGE_VS_TOUGHNESS => super::dmgtrig::vs_toughness((g, d), x, at),
        cond::TESTED => {
            let ev = (Some(at.ev), super::attack::named_player(t, at.ev));
            super::cond::tested::holds((g, d, prog), &t.effect, x, (ctl, e.source), ev)
        }
        _ => super::cond::holds(g, d, prog, x, ctl, e.source, Some((at.ev, at.later()))),
    };
    if c.kind != cond::ANY_OF && c.kind != cond::ALL_OF {
        return test(c);
    }
    // CR 603.4: a compound row holds when both members do ("and"), or when
    // either does ("or"); a missing member holds under "and" and fails under
    // "or". Engine point: "or" asks for both.
    let members = prog.trigger_cond_members(e.ability);
    let [a, b] = &members;
    if c.kind == cond::ALL_OF && gx_state::mutant::on("compound-and-needs-either") {
        test(a) || test(b)
    } else if c.kind == cond::ALL_OF || gx_state::mutant::on("compound-or-needs-both") {
        test(a) && test(b)
    } else {
        (a.kind != cond::NONE && test(a)) || (b.kind != cond::NONE && test(b))
    }
}

/// Whether a counters row `on` asks something else than the object path of `ev`: a chapter row
/// fires on the lore counters put on its Saga (CR 715.2b), an energy row on those put on a seat
/// (CR 107.14), and a player's counters are put on no object (CR 122.1).
fn counters_of_their_own(on: On, ev: &gx_state::event::Event) -> bool {
    match on {
        On::Chapter | On::GetsEnergy => true,
        On::Counter(_) => ev.a == 0,
        _ => false,
    }
}

/// Whether a row that asks something of its own ([`counters_of_their_own`]) fires.
fn counters_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    (e, at): (&TrigEntry, &Seen<'_>),
    ctl: u8,
) -> bool {
    match t.on {
        On::Chapter => chapter::fires(g, d, prog, t, e, at),
        On::GetsEnergy => energy::gets(g, t.seat, at.ev, ctl),
        _ => false,
    }
}

/// Whether `at` is a shuffle, a coin flip or a die roll of a player that the row's `seat` names
/// (CR 701.24a, 705.2, 706.1); what of a flip or roll the row hears is its qualifier's.
fn shuffled(seat: u8, at: &Seen<'_>, ctl: u8) -> bool {
    let one =
        at.ev.event_kind() == Some(K::Chance) || crate::act::shuffle::is_one(at.earlier(), at.ev);
    one && seat_ok(seat, at.ev.seat(), ctl)
}

/// Whether the event moves its subject off the object it was attached to (CR 603.10c).
fn comes_off<G: EmitStore + Source + ?Sized>(g: &mut G, at: &Seen<'_>) -> bool {
    let prev = slot_of(g, at.subject)
        .and_then(|si| g.regions().slots.get(si))
        .map_or(0, |s| s.attached);
    prev != 0 && !(at.ev.event_kind() == Some(K::Attach) && at.ev.b == prev)
}

/// The targets the row `t` asks of the spell in slot `si` as it becomes cast or deals damage, by the player `ctl` and
/// for the ability of `source` (CR 603.2, 115.9b, 601.2i); no bit for a row that asks for none.
pub(super) fn cast_aims<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    at: (&gx_view::derive::View<'_>, &dyn Program),
    t: &gx_prog::spell::Trigger<'_>,
    (source, ctl): (u32, u8),
    si: Option<usize>,
) -> u8 {
    // Engine point (CR 115.1, wrong): the spell is tested as one without targets.
    let read =
        t.filter.reads_targets_of_stack() && !gx_state::mutant::on("cast-trigger-targets-unread");
    let Some(si) = si.filter(|_| read) else {
        return 0;
    };
    let cx = FilterCx {
        controller: ctl,
        source,
        ..FilterCx::default()
    };
    crate::target::ability_source::aims(g, at, (&t.filter, &cx), si)
}

/// The event and subject tests of row `t` (everything before its
/// condition).
pub(super) fn event_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let ev = at.ev;
    match ev.event_kind() {
        // CR 303.4, 701.3a, 603.2: "the upkeep of enchanted creature's controller",
        // "of enchanted player", "whenever enchanted player draws" (or gains or
        // loses life).
        Some(K::StepBegin | K::Draw | K::GainLife | K::LoseLife) if super::host::hosted(t.seat) => {
            return super::host::ok(g, d, e, ev, (t.seat, ctl));
        }
        // Engine point (CR 720.3a): a "your" step row fires on any seat's step.
        Some(K::StepBegin) if gx_state::mutant::on("step-trigger-any-seat") => return true,
        Some(K::Draw | K::GainLife | K::LoseLife | K::StepBegin) => {
            return seat_ok(t.seat, event_seat(g, ev), ctl);
        }
        // CR 603.9: a seat leaves the game, by loss or concession (one seat
        // per row); its relation to the source's controller is the row's seat test.
        Some(K::SeatLeaves) => return seat_left_ok(g, t, (e, ev), ctl),
        Some(K::DeclareAttacker) if !entered_ok(t.on, ev) => return false,
        // CR 508.3a, 508.3b: an attack row that names a defender (you, a planeswalker
        // you control, opponents, or the player its Aura enchants) rejects an attack
        // on anyone else, then falls through to the attacker's own test.
        Some(K::DeclareAttacker) if super::attack::names_defender(t.seat) => {
            if !super::attack::defender_ok(g, d, (e, at), (t.seat, ctl)) {
                return false;
            }
        }
        Some(K::DeclareBlocker) if !block_ok(g, t, ev) => return false,
        // CR 717.2a, 603.2: a Class level change fires only the row of the
        // level just reached, on the Class itself.
        Some(K::SetFace) if ev.cause == face_change::CLASS_LEVEL => {
            return class_level_ok(g, d, prog, t, e, at);
        }
        Some(K::AddCounters) if counters_of_their_own(t.on, ev) => {
            return counters_ok(g, d, prog, t, (e, at), ctl);
        }
        // CR 732.1: a looking-back row, so the store still holds the old one.
        Some(K::SetFace) if t.on.hears_day_night() => return super::daynight::changed(g, ev),
        Some(K::SetFace) if !turned_so(t.on, ev.cause) => return false,
        // CR 708.7, 708.9: a face-down card revealed as it is cast is no permanent turned face up.
        Some(K::TurnFaceUp) if ev.seat() == SEAT_NONE => return false,
        // CR 309.7, 726.1, 701.37a: a completed dungeon and the monarch name the player alone.
        Some(K::Designate) if let Some(ok) = keyword::designated(t, ev, ctl) => return ok,
        // CR 701.24a, 701.24e: the player whose library is shuffled, once for each time it is.
        Some(K::Shuffle | K::Chance) => return shuffled(t.seat, at, ctl),
        // CR 508.3f, 509.3e, 509.3g, 115.1, 701.50f: object-naming `Act` rows
        // fall through to the object path (subject, `this` relation, filter).
        Some(K::Act) if declared_cause(ev.cause) => {
            if !declared_ok(g, t, at, ctl) || !other_ok(g, d, prog, (t, e), at, ctl) {
                return false;
            }
        }
        // CR 701.3a: what it becomes attached to is asked too.
        Some(K::Attach) if t.on == On::Attached && !other_ok(g, d, prog, (t, e), at, ctl) => {
            return false;
        }
        // CR 701.62b, 701.54d, 700.13, 701.22d, 701.25d, 701.47b, 615.13: `Act` rows of no object.
        Some(K::Act) => return act_ok(g, d, prog, (t, e), at, ctl),
        // CR 603.2, 120.1: damage dealt is the dmgtrig family's.
        Some(K::DamageDealt) => return dmgtrig::matches(g, d, prog, t, e, at, ctl),
        _ => {}
    }
    if !pre_object_ok(g, d, t, at, ctl) {
        return false;
    }
    let same = row_object(t, at) == e.source;
    let rel = t.this & this::RELATION_MASK;
    // Engine point (CR 509.3a): "whenever this creature blocks" hears every
    // blocker's declaration, not its own.
    let any_blocker = ev.event_kind() == Some(K::DeclareBlocker)
        && gx_state::mutant::on("blocks-this-hears-any-blocker");
    if (rel == this::SOURCE && !same && !any_blocker) || (rel == this::OTHER && same) {
        return false;
    }
    // CR 603.10c: "whenever this becomes unattached" requires prior attachment.
    if t.on == gx_prog::spell::On::Unattached && !comes_off(g, at) {
        return false;
    }
    if (t.seat == seat::ANY || matches!(t.on, On::ControlChange | On::Activated(_)))
        && t.filter.is_any()
    {
        return true;
    }
    let (v, si) = (d.view(), slot_of(g, filter_subject(t, at)));
    let Some(ch) = subject_chars_of(g, &v, prog, (t, at), si) else {
        return false;
    };
    // CR 122.6: counters seat is the placer; every other row's seat is the subject's controller.
    let who = subject_seat(g, t, at, si, (ch.controller(), ctl));
    if !permanent_ok(t, &ch) || !seat_ok(object_seat(t), who, ctl) {
        return false;
    }
    t.filter.is_any() || created::ignores_filter(t.on) || {
        let aims = cast_aims(g, (&v, prog), t, (e.source, ctl), si);
        let given = given_cascade::bits(g, d, prog, t, at);
        let by = crate::filter_cx::asked_by(g, &t.filter, (0, e.source));
        let r = g.regions();
        let slot = si.and_then(|si| r.slots.get(si));
        let facts = si.and_then(|si| r.facts.get(si)).copied().unwrap_or(0);
        let mut c = chars::candidate(prog, &ch, row_object(t, at), &t.filter, slot);
        fill_subject(&mut c, &t.filter, (&v, prog), &r, (si, ctl), (e.source, by));
        add_cast_from(&mut c, &t.filter, at, facts);
        fill_prepared_spell(&mut c, t, prog, slot);
        (c.worn, c.sig) = (c.worn | aims, c.sig | given);
        came_from(&mut c, (t, e), at, r.n);
        control_change::prior_controller(&mut c, slot, t, at);
        let attached = attached_to(t, e, &r);
        if t.filter.reads_printed() || t.filter.reads_combat_defender() {
            fill_from_abilities(g, (&v, prog), (&mut c, &t.filter), (si, &ch, ctl));
        }
        let mut cx = FilterCx {
            controller: ctl,
            source: e.source,
            origin: by,
            attached,
            mark: crate::target::mark_of(g, &t.filter, e.source),
            protector: crate::chosen::protector_cx(g, &t.filter, e.source),
            source_name: crate::filter_cx::source_name(g, &v, prog, &t.filter, e.source, 0),
            ..FilterCx::default()
        };
        fill_own(g, &v, &t.filter, &mut cx);
        if t.filter.reads_attached() {
            fill_shared(g, (&v, prog), &t.filter, (&mut c, &mut cx), (si, &ch));
        }
        pf::test(&t.filter, &c, &cx)
    }
}

/// Characteristics of `at`'s subject: the component's layer-0 entry for a leaving pile observed
/// in phase 2 (`at.pile_comp != 0`), else the normal subject entry.
fn subject_chars_of<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    (t, at): (&gx_prog::spell::Trigger<'_>, &Seen<'_>),
    si: Option<usize>,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    if at.pile_comp != 0 {
        let si_u = si?;
        let ctl_of = chars::controller_at(v, si_u).unwrap_or(0);
        return chars::pile_component(&g.facts(), prog, si_u, at.pile_comp, ctl_of);
    }
    keyword::subject_chars(g, v, t.on, si, (filter_subject(t, at), at.ev))
}

/// What the filter `f` of a row reads of its ability's source: the choice of its own (CR 607.2), only for an atom that
/// asks for it, and its computed operands.
fn fill_own<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    f: &pf::Filter,
    cx: &mut FilterCx,
) {
    if f.reads_chosen() {
        crate::chosen::fill_cx(g, cx);
    }
    super::operand::fill(g, v, f, cx);
}

/// What the event's object, in slot `si` or gone, has in common with the source of the row or with the
/// objects of a set, when the row's filter `f` asks (CR 201.2a, 205.3m, 603.2).
#[cold]
#[inline(never)]
fn fill_shared<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    view: (&gx_view::derive::View<'_>, &dyn Program),
    f: &pf::Filter,
    (c, cx): (&mut pf::Candidate, &mut FilterCx),
    (si, ch): (Option<usize>, &gx_state::store::d06_layers::ChEntry),
) {
    use crate::filter_cx::{shared, source_ref};
    cx.source_ref = source_ref::fill(g, view.0, view.1, f, cx.source, 0);
    match si {
        Some(si) => shared::fill(c, f, g, view, (si, cx)),
        None => shared::fill_departed(c, f, g, view, (ch, cx)),
    }
}

/// What the source of row `t` is attached to, when its filter asks (CR 301.5, 303.4).
fn attached_to<B: ?Sized>(
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    r: &gx_state::event::emit::Regions<'_, B>,
) -> u32 {
    match t.on {
        _ if !t.filter.reads_attached() => 0,
        On::Activated(_) => super::activated::host(r, e.source),
        _ => super::attached_of(r.slots, e.source),
    }
}

/// Whether an `Act` row of no object is the event of row `t`: its action and player, and the spell or
/// ability that targets a player (CR 115.1, 603.2).
fn act_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    keyword::seat_act_ok(t, at.ev, event_seat(g, at.ev), ctl)
        && other_ok(g, d, prog, (t, e), at, ctl)
}

/// CR 603.6a, 603.6c, 603.10a: a "put into a graveyard from" row and an "enters from" row are matched
/// against the state after the move (they do not look back), but the zone their filter names is the one the
/// object came from, which the batch's row recorded.
fn came_from(
    c: &mut pf::Candidate,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    n: usize,
) {
    use gx_prog::spell::On;
    let named = match t.on {
        On::ToGraveyard | On::ToExile(_) => e.flags & gx_view::trig_index::flags::LOOK_BACK == 0,
        On::ToHand(_) | On::ToLibrary(_) => {
            e.flags & gx_view::trig_index::flags::LOOK_BACK == 0
                || (at.from != zone::NONE && !zone::kind(at.from, n).is_public())
        }
        On::Enter => t.this & this::FROM_ZONE != 0,
        _ => false,
    };
    // Engine point (CR 603.6c): wrong, the zone the object is in now is asked about.
    let named = named && !gx_state::mutant::on("elsewhere-reads-where-it-is");
    if named && at.ev.event_kind() == Some(K::ZoneMove) {
        // Engine point (CR 603.6a): an arrival from any zone counts.
        let any = t.on == On::Enter && gx_state::mutant::on("enter-from-any-zone");
        // CR 702.55a: a haunt spell triggers only when put into a graveyard during its resolution
        // (Cause::Resolve with removed == 0), never when countered or fizzled.
        let zb = if any {
            0xFF
        } else if t.on == On::ToGraveyard
            && t.this & this::HAUNT_RESOLVE != 0
            && !(at.ev.cause == gx_state::zone::Cause::Resolve as u8 && at.ev.b == 0)
        {
            0
        } else {
            gx_view::ce::zone_bit_of(at.from, n)
        };
        c.sig = c.sig & !(0xFF << pf::sig::ZONE) | u128::from(zb) << pf::sig::ZONE;
    }
}

/// Whether the object of `at`, one of those that entered together, passes the filter `f` of a test of
/// how it came to enter (CR 603.4): the zone it came from (603.6a), the zone its spell was cast from
/// (601.2a) and whether mana was spent on that (601.2h).
pub(super) fn entered_passes<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    f: &pf::Filter,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let v = d.view();
    let si = slot_of(g, at.subject);
    let Some(ch) = si.and_then(|si| chars::get(&v, si)) else {
        return false;
    };
    let facts = crate::facts::of(g, None, at.subject);
    let from = gx_state::facts::get(facts, gx_state::facts::ZONE);
    // Engine points (CR 601.2h, 601.2a): wrong, no mana was spent, or nothing says where it was cast from.
    let spent = f.asks_mana_spent()
        && !gx_state::mutant::on("group-mana-unread")
        && crate::mana::spent::read(g, None, at.subject, 0x3F) != 0;
    let cast_read = cast_from_read();
    let r = g.regions();
    let mut c = chars::candidate(prog, &ch, at.subject, f, si.and_then(|si| r.slots.get(si)));
    c.was_cast = gx_state::facts::was_cast_code(facts);
    if let Some(z) = from.checked_sub(1).filter(|_| cast_read) {
        c.sig |= 1u128 << (pf::sig::CAST_FROM + z as u32);
    }
    if spent {
        c.turn_history |= 1 << (pf::atom::fact::MANA_SPENT - 16);
    }
    let t = gx_prog::spell::Trigger {
        this: t.this | this::FROM_ZONE,
        ..*t
    };
    came_from(&mut c, (&t, e), at, r.n);
    let cx = FilterCx {
        controller: ctl,
        source: e.source,
        ..FilterCx::default()
    };
    pf::test(f, &c, &cx)
}

/// Whether the land play at `at` is out of a zone that the row's event names (CR 305.1): any for "plays a
/// land", and a hand is no zone but the player's own where it names one.
fn played_from<G: EmitStore + ?Sized>(g: &mut G, on: On, at: &Seen<'_>) -> bool {
    use gx_prog::static_cond::zone_bit;
    let On::PlaysLandFrom(zones) = on else {
        return true;
    };
    // Engine point (CR 305.1): wrong, a land played from any zone is heard.
    if gx_state::mutant::on("land-play-from-any-zone") {
        return true;
    }
    let n = g.regions().n;
    let bit = gx_view::ce::zone_bit_of(at.from, n);
    let own = bit == zone_bit::HAND && at.from == zone::hand(usize::from(at.ev.seat()));
    bit & zones != 0 && !own
}

/// Who plays the land of `ev`: on the row, whoever owns the card (CR 305.1).
fn land_player<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ev: &gx_state::event::Event,
    si: Option<usize>,
) -> u8 {
    let player = event_seat(g, ev);
    // Engine point: the card's owner.
    if gx_state::mutant::on("land-play-reads-owner") {
        return owner_or(g, si, player);
    }
    player
}

/// The owner of the object in slot `si`, or `other` for none.
fn owner_or<G: EmitStore + ?Sized>(g: &mut G, si: Option<usize>, other: u8) -> u8 {
    si.and_then(|si| g.regions().slots.get(si))
        .map_or(other, |s| s.owner())
}

/// Who did what the row `ev` says to a permanent `ctl_of` controls (CR 603.2). Who tapped it (CR 701.26a):
/// the player whose effect did; a cost, an attack or an effect that has another player tap names no seat,
/// as a player taps what they control. Who turned it face up (CR 116.2b, 708.7): the player whose special
/// action or effect it was.
fn doer(ev: &gx_state::event::Event, ctl_of: u8) -> u8 {
    match ev.seat() {
        SEAT_NONE => ctl_of,
        _ if gx_state::mutant::on("tapped-by-its-controller") => ctl_of,
        by => by,
    }
}

/// The seat row `t` relates its subject to: the subject's controller `ctl_of`,
/// except for the seat a counters row staged (CR 122.6, 122.6a; a removal no
/// player made is none) and the owner of
/// a graveyard a card leaves (CR 404.1, 108.3), whoever moved it. Engine point:
/// the mover's seat is read instead.
fn subject_seat<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    at: &Seen<'_>,
    si: Option<usize>,
    (ctl_of, ctl): (u8, u8),
) -> u8 {
    let ev = at.ev;
    match ev.event_kind() {
        Some(K::AddCounters) if ev.a != 0 && ev.seat() != SEAT_NONE => event_seat(g, ev),
        Some(K::Tap | K::TurnFaceUp) => doer(ev, ctl_of),
        // CR 122.6, 602.2b: the player who removed them, or none.
        Some(K::RemoveCounters) if ev.a != 0 => {
            // Engine point: the subject's controller removed them.
            if gx_state::mutant::LIVE && gx_state::mutant::on("removal-by-the-holder") {
                ctl_of
            } else {
                super::last_removed::remover(g, ev)
            }
        }
        Some(K::ZoneMove) if t.on == On::CreatesToken => created::creator(ev, ctl_of, ctl),
        Some(K::ZoneMove) if matches!(t.on, On::PlaysLand | On::PlaysLandFrom(_)) => {
            land_player(g, ev, si)
        }
        Some(K::ZoneMove | K::PushSpell | K::CastCommitted)
            if t.on == gx_prog::spell::On::LeaveGraveyard =>
        {
            if gx_state::mutant::on("leaves-graveyard-reads-mover") {
                event_seat(g, ev)
            } else {
                owner_or(g, si, ctl_of)
            }
        }
        Some(K::CopyStack) if gx_state::mutant::on("copy-trigger-for-the-originals-controller") => {
            // Engine point (CR 707.10): the original's controller, not the copy's.
            slot_of(g, ev.b)
                .and_then(|si| g.regions().slots.get(si))
                .map_or(ctl_of, |s| s.controller())
        }
        // Engine point (CR 508.3): wrong, the seat attacked, not the attacker's controller.
        Some(K::DeclareAttacker) if gx_state::mutant::on("attack-watch-reads-defending-seat") => {
            u8::try_from(ev.c().wrapping_sub(1)).unwrap_or(ctl_of)
        }
        _ => ctl_of,
    }
}

/// CR 717.2a, 603.2: whether the `CLASS_LEVEL` `SetFace` at `at` fires class
/// row `t`: the row is a [`On::ClassLevel`](gx_prog::spell::On::ClassLevel)
/// row of the Class that changed level, and its minimum level (the level it
/// sits in, `Program::trigger_min_level`) is the level just reached
/// (`ev.c`). Runs only on a Class level change, so no other event pays.
fn class_level_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> bool {
    t.on == gx_prog::spell::On::ClassLevel
        && at.subject == e.source
        && class_level_of(g, d, prog, t, e, at)
}

/// [`class_level_ok`] of a row that hears the Class's own level. Out of line, as every event asks the test above.
#[cold]
#[inline(never)]
fn class_level_of<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> bool {
    let Some(si) = slot_of(g, e.source) else {
        return false;
    };
    let r = g.regions();
    let Some(slot) = r.slots.get(si) else {
        return false;
    };
    let v = d.view();
    let copies = chars::copies(v.ce_orders);
    chars::ability_faces(prog, (copies, r.patches), slot, v.chars, si).any(|(card, face)| {
        (0..gx_prog::spell::MAX_TRIGGERS).any(|k| {
            prog.trigger(card, face, k)
                .is_some_and(|r| r.effect.routine == t.effect.routine)
                && u32::from(prog.trigger_min_level(card, face, k)) == at.ev.c()
        })
    })
}

/// Whether state entry `e` holds for controller `ctl` (CR 603.8): a program
/// row's own condition (no event, so none of its read), else the built-in
/// code's.
pub(super) fn state_holds<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    ctl: u8,
) -> bool {
    if e.condition != condition::PROGRAM {
        return condition_holds(g, d, e.condition, ctl);
    }
    let c = prog.trigger_cond(e.ability);
    match c.kind {
        cond::NONE => false,
        // CR 603.8, 603.4: the ops the routine holds for its state, then those of its "if".
        cond::TESTED => prog.trigger_by_routine(e.ability).is_some_and(|t| {
            super::cond::tested::holds((g, d, prog), &t.effect, &c, (ctl, e.source), (None, None))
        }),
        _ => super::cond::holds(g, d, prog, &c, ctl, e.source, None),
    }
}

/// Whether the wrong hold test of `StateRepends` is on (its one site).
pub(crate) fn repends() -> bool {
    gx_state::mutant::on("state-trigger-repends")
}

/// Whether state entry `e` waits for its ability to leave the stack (CR 603.8).
/// Engine point: a second copy may join one already on the stack.
pub(super) fn state_held<G: EmitStore + Source + ?Sized>(g: &mut G, e: &TrigEntry) -> bool {
    if !super::on_stack(g, e.source, e.ability) {
        return false;
    }
    if !repends() {
        return true;
    }
    let f = g.facts();
    zone::segment(f.order, f.zones, f.index, zone::stack(f.n)).len() >= 2
}

/// Whether a face change with the cause `cause` is one that `on` hears: "mutates" a spell merged with a creature
/// alone (CR 702.140d), any other a transform or convert, for a flip or a Class level change is not one
/// (CR 701.27f, 701.28a).
fn turned_so(on: On, cause: u8) -> bool {
    match on {
        On::Mutates => cause == face_change::MERGE,
        On::ClassLevel => false,
        _ => cause <= face_change::CONVERT,
    }
}

/// What the abilities of a permanent are read from: the view, the program and the patch pool.
type Read<'a> = (
    &'a gx_view::derive::View<'a>,
    &'a dyn Program,
    crate::control::cast::convoke::PatchPool<'a>,
);

/// Fills the keyword families and the abilities of a trigger subject for a filter that tests one
/// (CR 702.51a, 113.10): those the subject has, live or held (a cast event's is a spell on the
/// stack), and convoke that a static ability gives it ([`given_convoke`]).
fn fill_subject_family<B: ?Sized>(
    c: &mut pf::Candidate,
    f: &pf::Filter,
    view: Read<'_>,
    r: &gx_state::event::emit::Regions<'_, B>,
    (si, ch): (Option<usize>, &gx_state::store::d06_layers::ChEntry),
) {
    let spill = si.map_or(&[][..], |_| view.0.chars_spill);
    chars::fill_family(c, f, (spill, &*r.patches), view.1, ch);
    if f.reads_family() && view.1.has_cost_mods() {
        given_convoke((c, f), view, r, si);
    }
    // A wrong read: the family asked as "was paid by tapping creatures".
    if gx_state::mutant::on("family-filter-asks-if-convoked")
        && !r.slots.iter().any(|s| s.status & status::TAPPED != 0)
    {
        c.family = 0;
    }
}

/// Marks the subject in slot `si` as having convoke when it is a spell that a static ability gives
/// it (CR 702.51a, 611.3a): the face says nothing of it.
fn given_convoke<B: ?Sized>(
    (c, f): (&mut pf::Candidate, &pf::Filter),
    (v, prog, patches): Read<'_>,
    r: &gx_state::event::emit::Regions<'_, B>,
    si: Option<usize>,
) {
    use gx_prog::filter::atom::family;
    let Some(s) = si.and_then(|si| r.slots.get(si)) else {
        return;
    };
    // Engine point (CR 611.3a): only a spell whose face has convoke has it.
    if s.zone != zone::stack(r.n)
        || s.stack_source != 0
        || f.family_byte(u16::from(family::CONVOKE)) & !c.family == 0
        || gx_state::mutant::on("given-convoke-unheard")
    {
        return;
    }
    let o = gx_state::store::ObjRef {
        slot: si.unwrap_or(0) as u16,
        incarnation: s.incarnation,
    };
    let w = si.and_then(|si| r.facts.get(si)).copied().unwrap_or(0);
    // CR 601.2a: the zone it was cast from + 1.
    let from = (gx_state::facts::get(w, gx_state::facts::ZONE) as u8).checked_sub(1);
    if crate::control::cast::convoke::has_granted_convoke(r, (v, patches), prog, (o, from)) {
        c.family |= f.family_byte(u16::from(family::CONVOKE));
    }
}

/// CR 601.2a, 603.2: a subject filter that asks the zone the event's spell was
/// cast from reads the zone the `CastCommitted` event carries, and a moving
/// permanent that was cast keeps the zone its spell was cast from (CR 400.7).
fn add_cast_from(c: &mut pf::Candidate, f: &pf::Filter, at: &Seen<'_>, facts: u64) {
    if !f.reads_cast_from() || !cast_from_read() {
        return;
    }
    match at.ev.event_kind() {
        Some(K::CastCommitted) => {
            c.sig |= 1u128 << (pf::sig::CAST_FROM + u32::from(at.ev.cause));
        }
        Some(K::ZoneMove) => {
            if let Some(code) = gx_state::facts::get(facts, gx_state::facts::ZONE).checked_sub(1) {
                c.sig |= 1u128 << (pf::sig::CAST_FROM + code as u32);
            }
        }
        _ => {}
    }
}

/// A wrong engine: nothing says where a spell was cast from
/// (CR 601.2a, 603.2).
fn cast_from_read() -> bool {
    !gx_state::mutant::on("group-cast-from-unread")
}

/// Fills a trigger subject's turn history, counters and attachment state from
/// its live slot (CR 122.1, 700.9); a look-back event is matched before the
/// batch is written (CR 603.10a), so a leaver still has its slot.
fn fill_subject<B: ?Sized>(
    c: &mut pf::Candidate,
    f: &pf::Filter,
    view: (&gx_view::derive::View<'_>, &dyn Program),
    r: &gx_state::event::emit::Regions<'_, B>,
    (si, you): (Option<usize>, u8),
    (source, origin): (u32, u32),
) {
    crate::facts::fill_turn_history_opt(c, f, r, si);
    let obj = c.obj;
    // A trigger's subject filter reads the pair of its own source only (`fills::TRIGGER`).
    let cx = pf::FilterCx {
        controller: you,
        source,
        origin,
        ..pf::FilterCx::default()
    };
    crate::facts::fill_damage_pair(c, f, r, &cx, obj);
    if let Some(si) = si {
        // A wrong read: the subject's counters are never counted.
        if !gx_state::mutant::on("trigger-subject-counters-unread") {
            chars::fill_counters(c, f, r.counter_spill, r.slots.get(si));
        }
        chars::fill_worn(c, f, view, (r.slots, r.counter_spill), (si, you));
    }
}

/// CR 723.3d: a cast copy of a preparation card's prepare spell (face 1) is a prepared spell.
fn fill_prepared_spell(
    c: &mut pf::Candidate,
    t: &gx_prog::spell::Trigger<'_>,
    prog: &dyn Program,
    slot: Option<&gx_state::store::d01_store_identity_zones::Slot>,
) {
    if t.on == On::Cast
        && t.filter.reads_defender()
        && let Some(s) = slot
        && s.stack_source == 0
        && s.face == 1
        && prog.layout(s.card) == gx_view::ce::part::layout::PREPARE
        && !gx_state::mutant::on("prepared-spell-unheard")
    {
        c.desig |= 1 << gx_prog::filter::atom::fact::PREPARED;
    }
}

/// Fills of a trigger subject what the abilities of permanents say, a merged one's components' too: its keyword
/// families and whom it attacks (CR 506.7, 508.1b, 702.51a). Apart from [`fill_subject`], which every row runs: handing
/// it the piles costs 0.3% of `trigger_wipe`.
#[cold]
#[inline(never)]
fn fill_from_abilities<G: EmitStore + ?Sized>(
    g: &mut G,
    (v, prog): (&gx_view::derive::View<'_>, &dyn Program),
    (c, f): (&mut pf::Candidate, &pf::Filter),
    (si, ch, you): (Option<usize>, &gx_state::store::d06_layers::ChEntry, u8),
) {
    if f.reads_printed() {
        let r = g.regions();
        let patches = (&*r.patches, &*r.patches_free);
        fill_subject_family(c, f, (v, prog, patches), &r, (si, ch));
    }
    if let Some(si) = si.filter(|_| f.reads_combat_defender()) {
        fill_defender(g, (v, prog), (c, f), (si, you));
    }
}

/// Fills whom the creature in slot `si` attacks, from the combatant table (CR 506.7, 508.1b). Out of line: few ask.
#[cold]
#[inline(never)]
pub(super) fn fill_defender<G: EmitStore + ?Sized>(
    g: &mut G,
    (v, prog): (&gx_view::derive::View<'_>, &dyn Program),
    (c, f): (&mut pf::Candidate, &pf::Filter),
    (si, you): (usize, u8),
) {
    let r = g.regions();
    c.defender = crate::control::combat::defender_code(&r, v, si, you, f);
    crate::control::combat::fill_goaded(c, f, &r, (v, prog, &*r.patches), si);
}

/// CR 109.2, 603.2: the subject of a "becomes the target" row and of a "counters are put on" row
/// is a permanent, so a card in another zone (one suspended in exile gets time counters, CR
/// 702.62a) never matches it. A row that asks for a spell hears one (CR 112.1). Engine points: the zone is
/// not tested.
fn permanent_ok(
    t: &gx_prog::spell::Trigger<'_>,
    ch: &gx_state::store::d06_layers::ChEntry,
) -> bool {
    let any_zone = match t.on {
        On::BecomesTarget => {
            // Engine point (CR 112.1, 603.2): wrong, a spell that becomes a target is never heard.
            let deaf = gx_state::mutant::on("becomes-target-spell-unheard");
            gx_state::mutant::on("becomes-target-any-zone") || !deaf && t.filter.only_spells()
        }
        On::Counter(_) => gx_state::mutant::on("counter-put-any-zone"),
        _ => true,
    };
    let sig = u128::from_le_bytes(ch.signature);
    any_zone || ((sig >> chars::sig::ZONE) & 0xFF) as u8 == gx_view::ce::part::zone_bit::BATTLEFIELD
}
