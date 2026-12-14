//! The observe step's subject test for a triggered ability compiled from
//! card text (08 "Observe": `sig_test` and the residual; CR 603.2, 603.6a,
//! 603.10a, 109.5).
//!
//! The entry carries [`filter::PROGRAM`](gx_view::trig_index::filter::PROGRAM);
//! its `ability` is the trigger's effect routine, which names the program
//! row ([`Program::trigger_by_routine`]). A player event (draw, life, a
//! step) tests the event's seat against the row's [`seat`] relation; an
//! object event tests the row's [`this`] relation, then the object's
//! controller and the row's compiled filter on the object's `chars` (the
//! pre-batch entry for a look-back event, so a creature that died is seen
//! as it last existed, CR 603.10a; the entry on the battlefield for an
//! enters event, CR 603.6a). Then the row's trigger-time condition
//! (`Program::trigger_cond`: an intervening "if", CR 603.4, or the event's
//! own condition, 603.2) is tested through `super::cond::holds`, with the
//! state as the event saw it (the pre-batch store for a look-back event,
//! 603.10a).
//!
//! Cost: one program row lookup per candidate entry, and one condition
//! lookup and one kind compare per entry whose subject passed; a row with
//! no condition pays nothing more. A candidate is an entry already in the
//! event's bucket, so an event nothing listens to never reaches here (08
//! "Per-event cost").

pub(crate) mod chapter;
mod energy;

use super::{Seen, condition_holds, dmgtrig, event_seat, slot_of};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{On, cond, seat, this};
use gx_state::event::emit::{act_kind, face_change};
use gx_state::event::{EmitStore, EventKind as K, SEAT_NONE};
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, Cause, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::condition;

/// The `entered` flag of `DeclareAttacker` (flags bit 0; CR 508.4) and
/// `DeclareBlocker` (flags bit 1; CR 509.4): neither matches an "attacks"
/// or "blocks" trigger (03, 08 "Bucket keys").
const ENTERED_ATTACKER: u8 = 1;
const ENTERED_BLOCKER: u8 = 2;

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
        _ => false,
    }
}

/// Whether an `Act` of `cause` names an object a row's subject test reads.
fn declared_cause(cause: u8) -> bool {
    matches!(
        cause,
        act_kind::BLOCKERS_DECLARED | act_kind::BECOMES_TARGET
    )
}

/// The seat relation the object path tests the row's subject against: the
/// row's own, except a becomes-a-target row's, which is the targeting
/// player's ([`declared_ok`]).
fn object_seat(t: &gx_prog::spell::Trigger<'_>) -> u8 {
    if t.on == gx_prog::spell::On::BecomesTarget {
        seat::ANY
    } else {
        t.seat & seat::RELATION
    }
}

/// Engine point (CR 509.3a): only the first blocker of an attacker triggers.
fn later_blocker_dropped<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    gx_state::mutant::on("block-trigger-first-blocker-only") && already_blocked(g, obj)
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
    if ev.flags() & ENTERED_BLOCKER != 0
        && !hears
        && (!blocked_by(t) || gx_state::mutant::on("blocked-by-skips-entered"))
    {
        return false;
    }
    if later_blocker_dropped(g, ev.b) {
        return false;
    }
    // Engine point (CR 509.3d): "becomes blocked by" fires for the first
    // blocker only.
    !(blocked_by(t)
        && gx_state::mutant::on("blocked-by-first-blocker-only")
        && already_blocked(g, ev.b))
}

/// Whether a second block pair names attacker `obj`: the pair of the event
/// being observed is in the table already, so this blocker is not the first.
fn already_blocked<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    use crate::control::combat::{n_pairs, pair, row};
    let blocks = |g: &mut G, p: usize| {
        pair(g, p).is_some_and(|pr| row(g, usize::from(pr.attacker)).is_some_and(|c| c.obj == obj))
    };
    (0..n_pairs(g)).filter(|&p| blocks(g, p)).count() > 1
}

/// Whether the `ZoneMove` at `at` counters a spell (CR 701.6a): cause
/// `Counter`, and its subject was a spell on the stack before the batch, not
/// a copy (CR 707.10: a copy is never cast). A countered ability is a
/// `PopStack`, never a `ZoneMove`, so it triggers nothing.
fn countered<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> bool {
    let n = g.regions().n;
    at.ev.event_kind() == Some(K::ZoneMove)
        && at.ev.cause == Cause::Counter as u8
        && slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| {
                s.zone == zone::stack(n) && s.stack_source == 0 && s.status & status::COPY == 0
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
        gx_prog::spell::On::Countered => countered(g, at),
        // CR 701.21a: only a move whose cause is a sacrifice; a destroy or an
        // exile off the battlefield is none.
        gx_prog::spell::On::Sacrifice => {
            at.ev.event_kind() == Some(K::ZoneMove)
                && (at.ev.cause == Cause::Sacrifice as u8
                    || gx_state::mutant::on("sacrifice-hears-any-leave"))
        }
        // CR 603.10a: only a move out of a graveyard (a token that ceases to
        // exist there is no move out of it, CR 111.7), or a spell committed
        // as cast from one (CR 601.2a, 601.2i), whose `cause` is its zone.
        gx_prog::spell::On::LeaveGraveyard => {
            gx_state::mutant::on("leaves-graveyard-hears-any-move")
                || match at.ev.event_kind() {
                    Some(K::ZoneMove) => {
                        zone::kind(at.from, g.regions().n) == zone::ZoneKind::Graveyard
                    }
                    Some(K::CastCommitted) => at.ev.cause == crate::exec::zone_code::GRAVEYARD,
                    _ => false,
                }
        }
        gx_prog::spell::On::Enter => from_zone_ok(g, t, at),
        // CR 707.10, 112.2: the copy of a spell, never a copied ability.
        gx_prog::spell::On::CopiesSpell => copies_spell(g, at),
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
    ev.b != 0 && seat_ok(t.seat, who, ctl)
}

/// Whether the `ZoneMove` at `at` is a discard row `t` hears (CR 701.9a): its
/// cause is a discard, and a "cycle" row (CR 702.29c) also needs the cycled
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
    // Engine point (CR 701.9a): any move to a graveyard counts as a discard.
    if ev.cause != Cause::Discard as u8 && !gx_state::mutant::on("discard-hears-any-cause") {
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

/// CR 603.6a: an "enters from a graveyard" row hears only a move out of a
/// graveyard, the zone the batch's row left; any other row passes.
fn from_zone_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    at: &Seen<'_>,
) -> bool {
    t.on != gx_prog::spell::On::Enter
        || t.this & this::FROM_GRAVEYARD == 0
        || at.ev.event_kind() != Some(K::ZoneMove)
        || zone::kind(at.from, g.regions().n) == zone::ZoneKind::Graveyard
        // Engine point (CR 603.6a): an arrival from any zone counts.
        || gx_state::mutant::on("enter-from-any-zone")
}

/// Whether seat `s` stands in relation `rel` to controller `ctl`.
pub(super) fn seat_ok(rel: u8, s: u8, ctl: u8) -> bool {
    match rel {
        // Engine point (CR 113.8, 508.3d): another seat is the controller's.
        seat::YOU => s == ctl || gx_state::mutant::on("trigger-you-is-any-seat"),
        seat::OPPONENT => s != ctl,
        _ => true,
    }
}

/// The controller of the object `source` is attached to now (CR 303.4,
/// 301.5): its layer-2 controller from `chars` (CR 613.1b); `None` when
/// `source` is attached to nothing live.
#[cold]
#[inline(never)]
fn host_controller<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    source: u32,
) -> Option<u8> {
    let slots = &*g.regions().slots;
    let host = super::attached_of(slots, source);
    let si = (host != 0)
        .then(|| gx_state::store::resolve(slots, gx_state::store::ObjRef::from_u32(host)))
        .flatten()?;
    chars::get(&d.view(), usize::from(si)).map(|c| c.controller())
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
    // CR 701.9a, 702.29c-d: a discard, or a cycled card's discard.
    let heard = if t.on == gx_prog::spell::On::Discard && at.ev.event_kind() == Some(K::ZoneMove) {
        discard_ok(g, &t, e, at, ctl)
    } else {
        event_ok(g, d, prog, &t, e, at, ctl)
    };
    if !heard {
        return false;
    }
    // CR 603.4, 603.2: the trigger-time condition, when the row has one.
    let c = prog.trigger_cond(e.ability);
    if c.kind != cond::ANY_OF && c.kind != cond::ALL_OF {
        return c.kind == cond::NONE
            || super::cond::holds(g, d, prog, &c, ctl, e.source, Some((at.ev, at.later)));
    }
    // CR 603.4: a compound row holds when both members do ("and"), or when
    // either does ("or"); a missing member holds under "and" and fails under
    // "or". Engine point: "or" asks for both.
    let members = prog.trigger_cond_members(e.ability);
    let mut test = |x: &gx_prog::spell::Cond| {
        x.kind == cond::NONE
            || super::cond::holds(g, d, prog, x, ctl, e.source, Some((at.ev, at.later)))
    };
    let [a, b] = &members;
    if c.kind == cond::ALL_OF && gx_state::mutant::on("compound-and-needs-either") {
        test(a) || test(b)
    } else if c.kind == cond::ALL_OF || gx_state::mutant::on("compound-or-needs-both") {
        test(a) && test(b)
    } else {
        (a.kind != cond::NONE && test(a)) || (b.kind != cond::NONE && test(b))
    }
}

/// Whether the event at `at` is the cause an extra-trigger row names (CR 603.2d):
/// a zone change of the class `c.on` names, then the row's seat, relation and
/// filter tests as for a trigger row, read for `you`, the extra-trigger
/// permanent's controller, and for the ability entry `e` triggers.
pub(super) fn cause_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    c: &gx_prog::again::Cause,
    e: &TrigEntry,
    at: &Seen<'_>,
    you: u8,
) -> bool {
    let ev = at.ev;
    if ev.event_kind() != Some(K::ZoneMove) {
        return false;
    }
    let class = zone::zone_class(
        ev.cause,
        at.from,
        zone::unpack_dest(ev.c()).0,
        g.regions().n,
    );
    if gx_view::trig_index::zone_classes(c.on) & (1 << class as u16) == 0 {
        return false;
    }
    let t = gx_prog::spell::Trigger {
        on: c.on,
        seat: c.seat,
        this: c.this,
        filter: c.filter,
        effect: gx_prog::spell::Spell::default(),
    };
    event_ok(g, d, prog, &t, e, at, you)
}

/// The event and subject tests of row `t` (everything before its
/// condition).
fn event_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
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
        // CR 303.4, 603.2: "the upkeep of enchanted creature's controller".
        Some(K::StepBegin) if t.seat == seat::HOST_CONTROLLER => {
            return host_controller(g, d, e.source) == Some(event_seat(g, ev));
        }
        // Engine point (CR 720.3a): a "your" step row fires on any seat's step.
        Some(K::StepBegin) if gx_state::mutant::on("step-trigger-any-seat") => return true,
        Some(K::Draw | K::GainLife | K::LoseLife | K::StepBegin) => {
            return seat_ok(t.seat, event_seat(g, ev), ctl);
        }
        // CR 603.9: a seat leaves the game, by loss or concession (one seat
        // per row); its relation to the source's controller is the row's seat test.
        Some(K::SeatLeaves) => return seat_left_ok(g, t, (e, ev), ctl),
        Some(K::DeclareAttacker) if ev.flags() & ENTERED_ATTACKER != 0 => return false,
        // CR 508.3a: an attack row that names a defender rejects an attack
        // on anyone else, then falls through to the attacker's own test; a
        // plain "whenever a creature attacks" carries no such bit.
        Some(K::DeclareAttacker) if t.seat & (seat::DEFENDER | seat::WALKERS) != 0 => {
            let ok = super::attack::defender_of(g, d, at)
                .is_some_and(|def| super::attack::accepts(t.seat, def, ctl));
            if !ok {
                return false;
            }
        }
        Some(K::DeclareBlocker) if !block_ok(g, t, ev) => return false,
        // CR 717.2a, 603.2: a Class level change fires only the row of the
        // level just reached, on the Class itself.
        Some(K::SetFace) if ev.cause == face_change::CLASS_LEVEL => {
            return class_level_ok(g, d, prog, t, e, at);
        }
        // CR 715.2b: a chapter row fires on the lore counters put on its Saga;
        // CR 107.14: an energy row, on those put on a seat.
        Some(K::AddCounters) if t.on == On::Chapter => return chapter::fires(g, d, prog, t, e, at),
        Some(K::AddCounters) if t.on == On::GetsEnergy => return energy::gets(g, t.seat, ev, ctl),
        // CR 732.1: a looking-back row, so the store still holds the old one.
        Some(K::SetFace) if t.on.hears_day_night() => return super::daynight::changed(g, ev),
        // CR 701.27f, 701.28a: only a transform or convert; a flip or a Class
        // level change is not one.
        Some(K::SetFace) if ev.cause > face_change::CONVERT => return false,
        Some(K::SetFace) if t.on == gx_prog::spell::On::ClassLevel => return false,
        // CR 508.3f, 509.3e, 509.3g: the declaration of blockers names each
        // attacker it counts, so these rows fall through to the object path
        // (subject, `this` relation, filter).
        // CR 603.2, 115.1: a permanent becomes a target, the same way.
        Some(K::Act) if declared_cause(ev.cause) => {
            if !declared_ok(g, t, at, ctl) {
                return false;
            }
        }
        // CR 701.62b ("whenever a player manifests dread"), CR 701.54d
        // ("whenever the Ring tempts you") and CR 700.13 (a crime).
        Some(K::Act) => {
            let want = match t.on {
                gx_prog::spell::On::ManifestDread => act_kind::MANIFEST_DREAD,
                gx_prog::spell::On::RingTempts => act_kind::RING_TEMPTS,
                gx_prog::spell::On::CommitsCrime => act_kind::CRIME,
                _ => return false,
            };
            return ev.cause == want && seat_ok(t.seat, event_seat(g, ev), ctl);
        }
        // CR 603.2, 120.1, 615.13: damage dealt, or prevented, is the dmgtrig family's.
        Some(K::DamageDealt | K::ShieldUse) => return dmgtrig::matches(g, d, prog, t, e, at, ctl),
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
    // CR 603.10c: "whenever this becomes unattached" fires on leaving,
    // unattaching, or re-attaching to a different host only if the permanent
    // was attached before the batch (store is pre-batch in phase 2). Reading
    // `s.attached` directly ensures SBA 704.5n/p unattaching after the host
    // already left (stale `attached`) still triggers.
    if t.on == gx_prog::spell::On::Unattached {
        let prev = slot_of(g, at.subject)
            .and_then(|si| g.regions().slots.get(si))
            .map_or(0, |s| s.attached);
        if prev == 0 || (ev.event_kind() == Some(K::Attach) && ev.b == prev) {
            return false;
        }
    }
    if t.seat == seat::ANY && t.filter.is_any() {
        return true;
    }
    let v = d.view();
    let si = slot_of(g, filter_subject(t, at));
    let Some(ch) = si.and_then(|si| chars::get(&v, si)) else {
        return false;
    };
    // CR 122.6, 122.6a: the seat bits of a counters row the entry staged name
    // the player who put the counters, which that row carries; every other
    // row's seat is its subject's controller. The relation alone: an attack
    // row's higher bits ([`seat::FIRST`], [`seat::EACH_PLAYER`],
    // [`seat::DEFENDER`], [`seat::WALKERS`]) say which defence the row waits
    // for, never which relation the object stands in.
    let who = subject_seat(g, t, at, si, ch.controller());
    if !seat_ok(object_seat(t), who, ctl) {
        return false;
    }
    t.filter.is_any() || {
        let r = g.regions();
        let slot = si.and_then(|si| r.slots.get(si));
        let mut c = chars::candidate(prog, &ch, row_object(t, at), &t.filter, slot);
        fill_subject(&mut c, &t.filter, (&v, prog), &r, (si, &ch));
        came_from(&mut c, (t, e), at, r.n);
        let attached = if t.filter.reads_attached() {
            super::attached_of(r.slots, e.source)
        } else {
            0
        };
        let mut cx = FilterCx {
            controller: ctl,
            source: e.source,
            attached,
            source_card: 0,
            protector: crate::chosen::protector_cx(g, &t.filter, e.source),
            ..FilterCx::default()
        };
        // CR 607.2: the ability's source's own choice, read only for an atom
        // that asks for it.
        if t.filter.reads_chosen() {
            crate::chosen::fill_cx(g, &mut cx);
        }
        super::operand::fill(g, d, &t.filter, &mut cx);
        pf::test(&t.filter, &c, &cx)
    }
}

/// CR 603.6c, 603.10a: a "put into a graveyard from" row is matched against the
/// state after the move (it does not look back), but the zone its filter names
/// is the one the card came from, which the batch's row recorded.
fn came_from(
    c: &mut pf::Candidate,
    (t, e): (&gx_prog::spell::Trigger<'_>, &TrigEntry),
    at: &Seen<'_>,
    n: usize,
) {
    if t.on == gx_prog::spell::On::ToGraveyard
        && e.flags & gx_view::trig_index::flags::LOOK_BACK == 0
        && at.ev.event_kind() == Some(K::ZoneMove)
    {
        let zb = gx_view::ce::zone_bit_of(at.from, n);
        c.sig = c.sig & !(0xFF << pf::sig::ZONE) | u128::from(zb) << pf::sig::ZONE;
    }
}

/// The seat row `t` relates its subject to: the subject's controller `ctl_of`,
/// except for the seat a counters row staged (CR 122.6, 122.6a) and the owner of
/// a graveyard a card leaves (CR 404.1, 108.3), whoever moved it. Engine point:
/// the mover's seat is read instead.
fn subject_seat<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    t: &gx_prog::spell::Trigger<'_>,
    at: &Seen<'_>,
    si: Option<usize>,
    ctl_of: u8,
) -> u8 {
    let ev = at.ev;
    match ev.event_kind() {
        Some(K::AddCounters) if ev.a != 0 && ev.seat() != SEAT_NONE => event_seat(g, ev),
        Some(K::ZoneMove | K::CastCommitted) if t.on == gx_prog::spell::On::LeaveGraveyard => {
            if gx_state::mutant::on("leaves-graveyard-reads-mover") {
                event_seat(g, ev)
            } else {
                si.and_then(|si| g.regions().slots.get(si))
                    .map_or(ctl_of, |s| s.owner())
            }
        }
        Some(K::CopyStack) if gx_state::mutant::on("copy-trigger-for-the-originals-controller") => {
            // Engine point (CR 707.10): the original's controller, not the copy's.
            slot_of(g, ev.b)
                .and_then(|si| g.regions().slots.get(si))
                .map_or(ctl_of, |s| s.controller())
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
    if t.on != gx_prog::spell::On::ClassLevel || at.subject != e.source {
        return false;
    }
    let Some(si) = slot_of(g, e.source) else {
        return false;
    };
    let Some(slot) = g.regions().slots.get(si) else {
        return false;
    };
    let v = d.view();
    let Some((card, face)) =
        chars::ability_face(prog, chars::copies(v.ce_orders), slot, v.chars, si)
    else {
        return false;
    };

    (0..gx_prog::spell::MAX_TRIGGERS).any(|k| {
        prog.trigger(card, face, k)
            .is_some_and(|r| r.effect.routine == t.effect.routine)
            && u32::from(prog.trigger_min_level(card, face, k)) == at.ev.c()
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
    c.kind != cond::NONE && super::cond::holds(g, d, prog, &c, ctl, e.source, None)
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

/// Fills a trigger subject's turn history, counters and attachment state from
/// its live slot (CR 122.1, 700.9); a look-back event is matched before the
/// batch is written (CR 603.10a), so a leaver still has its slot.
fn fill_subject<B: ?Sized>(
    c: &mut pf::Candidate,
    f: &pf::Filter,
    view: (&gx_view::derive::View<'_>, &dyn Program),
    r: &gx_state::event::emit::Regions<'_, B>,
    (si, ch): (Option<usize>, &gx_state::store::d06_layers::ChEntry),
) {
    crate::facts::fill_turn_history_opt(c, f, r, si);
    // CR 702.51a: the face the subject has, live or held (a cast event's is a spell
    // on the stack).
    chars::fill_family(c, f, view.1, ch);
    // A wrong read: the family asked as "was paid by tapping creatures".
    if gx_state::mutant::on("family-filter-asks-if-convoked")
        && !r.slots.iter().any(|s| s.status & status::TAPPED != 0)
    {
        c.family = 0;
    }
    if let Some(si) = si {
        // A wrong read: the subject's counters are never counted.
        if !gx_state::mutant::on("trigger-subject-counters-unread") {
            chars::fill_counters(c, f, r.counter_spill, r.slots.get(si));
        }
        chars::fill_worn(c, f, view, (r.slots, r.counter_spill), si);
    }
}
