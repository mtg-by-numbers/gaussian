//! `gx-core::trigger::attack`: the defender test of an attack trigger row
//! (CR 508.3a).
//!
//! "Whenever a creature attacks you" and "whenever a creature attacks you or a
//! planeswalker you control" are one `On::Attacks` row whose `seat` byte
//! carries [`seat::DEFENDER`], plus [`seat::WALKERS`] for the second wording
//! (`gx-compile::layout::trigger_row`). A `DeclareAttacker` event names its
//! target in `b` (a seat index or the attacked permanent's `ObjRef`) and the
//! defending seat plus one in `c` (`03`, `02` "Observed events"): a seat target
//! answers only the row of its own seat, and a permanent only the row that
//! names planeswalkers too, when it is a planeswalker that seat controls (a
//! battle is not, CR 310.9d, 508.3a; the same split as
//! `control::combat::checks`' `AttackingYouOrYours`).
//!
//! A row without either bit is a plain "whenever a creature attacks" and
//! ignores the target, so it is never tested here.
//!
//! Cost: a seat target reads no `chars`; a permanent target reads the slot and
//! its characteristics once, and only for a row that carries a bit.

use super::{Seen, slot_of};
use crate::control::combat::{is, n_rows, row, ty};
use crate::exec::SEAT_LIMIT;
use gx_prog::spell::seat;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::event::{EmitStore, Event};
use gx_state::store::d10_combat::Combatant;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

/// What an attacker is attacking (CR 508.1b): a seat, or a planeswalker or
/// battle and the seat that defends it (CR 506.3b, 310.9d).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Defender {
    /// A player seat.
    Seat(u8),
    /// A planeswalker or battle: the seat that defends it, and whether it is a
    /// planeswalker, which "or a planeswalker you control" covers (CR 508.3a).
    Permanent {
        /// The defending seat (CR 506.3b).
        seat: u8,
        /// It is a planeswalker, not a battle.
        walker: bool,
    },
}

/// Whether a row whose `seat` byte is `fl` accepts defender `d` for a trigger
/// controlled by `ctl` (CR 508.3a).
pub(super) fn accepts(fl: u8, d: Defender, ctl: u8) -> bool {
    // A per-player row of opponents' seats (and their planeswalkers with
    // `WALKERS`), or of any seat or planeswalker (`WALKERS` alone).
    if fl & seat::DEFENDER == 0 && fl & (seat::OTHERS | seat::WALKERS) != 0 {
        let (who, counts) = match d {
            Defender::Seat(s) => (s, true),
            Defender::Permanent { seat: s, walker } => (s, walker && fl & seat::WALKERS != 0),
        };
        return counts
            && (fl & seat::OTHERS == 0
                || who != ctl
                || gx_state::mutant::on("attack-defender-opponents-include-you"));
    }
    match d {
        // "attacks you": the seat itself, for either wording.
        Defender::Seat(s) => fl & seat::DEFENDER != 0 && s == ctl,
        // "or a planeswalker you control": its own word; a battle that seat
        // defends is not one (CR 310.9d).
        Defender::Permanent { seat: s, walker } => {
            fl & (seat::DEFENDER | seat::WALKERS) == seat::DEFENDER | seat::WALKERS
                && s == ctl
                && walker
        }
    }
}

/// Whether an attack row's `seat` byte names a defender: you, a planeswalker, the
/// opponents, or the player its source Aura is attached to ([`seat::ENCHANTED_DEFENDER`]).
pub(super) fn names_defender(fl: u8) -> bool {
    fl & (seat::DEFENDER | seat::WALKERS | seat::OTHERS) != 0
        || fl & seat::RELATION == seat::ENCHANTED_DEFENDER
}

/// Whether the declaration at `at` attacks a defender the row `e` of `seat` byte
/// `fl`, controlled by `ctl`, hears (CR 508.3a, 508.3b).
pub(super) fn defender_ok<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    (e, at): (&gx_state::store::d08_triggers::TrigEntry, &Seen<'_>),
    (fl, ctl): (u8, u8),
) -> bool {
    if fl & seat::RELATION == seat::ENCHANTED_DEFENDER {
        return super::host::attacked_ok(g, d, e, at);
    }
    defender_of(g, d, at).is_some_and(|def| accepts(fl, def, ctl))
}

/// The defender the `DeclareAttacker` event at `at` names, or `None` when the
/// target is not resolvable (a departed permanent, whose attack is still the
/// event's, CR 508.1k): `b` below [`SEAT_LIMIT`] is a seat, anything else an
/// object; `c` is the defending seat plus one, else the object's controller.
pub(super) fn defender_of<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    at: &Seen<'_>,
) -> Option<Defender> {
    let ev: &Event = at.ev;
    if ev.b < SEAT_LIMIT {
        return u8::try_from(ev.b).ok().map(Defender::Seat);
    }
    let si = slot_of(g, ev.b)?;
    let ch = chars::get(&d.view(), si)?;
    let seat = match u8::try_from(ev.c().checked_sub(1)?) {
        Ok(s) => s,
        Err(_) => ch.controller(),
    };
    Some(Defender::Permanent {
        seat,
        walker: chars::types(&ch) & ty::PLANESWALKER != 0,
    })
}

/// CR 508.3b-508.3e: whether the `DeclareAttacker` event at `at` is the first
/// declaration this combat that row `fl` counts, for a trigger `ctl`
/// controls. "Whenever you attack" ([`seat::FIRST`] with [`seat::YOU`], CR
/// 508.3d) and "whenever you're attacked" ([`seat::DEFENDER`], CR 508.3b)
/// count once a combat; "whenever you attack a player" ([`seat::EACH_PLAYER`],
/// CR 508.3e) once for each defending player. In the closing batch every
/// declared attacker is already in the combat table in declaration order, so
/// the scan stops at `ev.a` and checks only earlier rows.
///
/// Cost: one pass over the live combatant rows up to `ev.a`, none for a row
/// without [`seat::FIRST`] (the caller tests the bit first); each row that is
/// not a declared attacker pays two flag tests and a slot resolve, and a row
/// whose own target is an object reads its characteristics once.
pub(super) fn first<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    at: &Seen<'_>,
    fl: u8,
    ctl: u8,
) -> bool {
    let ev: &Event = at.ev;
    // "Whenever you attack": the declaration is the controller's own (CR
    // 508.3d); another seat's attack is not one to be the first of.
    if fl & seat::RELATION == seat::YOU
        && !super::program::seat_ok(seat::YOU, super::event_seat(g, ev), ctl)
    {
        return false;
    }
    // "Whenever you attack a player": an attack on a planeswalker or a battle
    // is not one on a player (CR 508.3e, 310.9d).
    if fl & seat::EACH_PLAYER != 0 && !matches!(defender_of(g, d, at), Some(Defender::Seat(_))) {
        return false;
    }
    for i in 0..n_rows(g) {
        let Some(c) = row(g, i) else { continue };
        if !is(g, &c, combat_role::ATTACKER) {
            continue;
        }
        if c.obj == ev.a {
            break;
        }
        let (seat, walker) = target_of(g, d, &c);
        let r = Earlier {
            obj: c.obj,
            target: c.declared_target,
            seat,
            walker,
            entered: c.flags & combat_flag::ENTERED != 0,
        };
        if earlier(fl, ctl, ev.a, ev.b, &r) {
            return false;
        }
    }
    true
}

/// What attacker `obj` was declared against: a seat or an object (CR 508.1b);
/// `None` when it is not in the combat table as an attacker.
pub(super) fn declared_target<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u32> {
    (0..n_rows(g)).find_map(|i| {
        let c = row(g, i)?;
        (c.obj == obj && is(g, &c, combat_role::ATTACKER)).then_some(c.declared_target)
    })
}

/// How many creatures passing `f` were declared as attacking the player the
/// `DeclareAttacker` event `ev` attacks (CR 508.1b, 508.3b), 0 when it attacks
/// a planeswalker or a battle; an attacker that entered attacking was never
/// declared (CR 508.4). The combat table already holds the whole declaration.
///
/// Cost: one pass over the combat rows, and a `chars` read for each row of
/// that player; only a per-player attack row asks.
pub(super) fn count_on_player<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    f: &gx_prog::filter::Filter,
    cx: &gx_prog::filter::FilterCx,
    ev: &Event,
) -> i32 {
    if ev.b >= SEAT_LIMIT && !gx_state::mutant::on("attack-per-player-counts-walkers") {
        return 0;
    }
    let v = d.view();
    let mut n = 0;
    for i in 0..n_rows(g) {
        let Some(c) = row(g, i) else { continue };
        if !is(g, &c, combat_role::ATTACKER)
            || c.flags & combat_flag::ENTERED != 0
            || c.declared_target != ev.b
        {
            continue;
        }
        n += i32::from(super::cond::obj_matches(
            (g, &v, prog),
            (c.obj, f, cx),
            false,
        ));
    }
    n
}

/// Whether the attacker `ev` names is the only creature the declaration made
/// an attacker (CR 506.5): no other combat row is an attacker, and the
/// attacker is not one that entered attacking (CR 508.4). The combat table
/// holds the whole declaration when the closing batch is observed.
///
/// Cost: one pass over the combat rows; only an "attacks alone" row asks.
#[cold]
#[inline(never)]
pub(super) fn declared_alone<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // Engine point (CR 506.5): wrong, one of several attackers attacks alone.
    if gx_state::mutant::on("attacks-alone-unread") {
        return true;
    }
    let mut seen = 0;
    for i in 0..n_rows(g) {
        let Some(c) = row(g, i) else { continue };
        if !is(g, &c, combat_role::ATTACKER) || c.flags & combat_flag::ENTERED != 0 {
            continue;
        }
        if c.obj != ev.a {
            return false;
        }
        seen += 1;
    }
    seen == 1
}

/// Whether match `ev` of entry `e`, a "one or more attack a player" row
/// ([`this::PER_PLAYER`] on an `On::Attacks` row), opens a trigger for a
/// player no earlier match of the same ability already covers (CR 603.2c,
/// 508.3b): the earlier leaders each name the player their attacker attacks.
/// A row without the bit is `false`, so its later matches stay folded into the
/// first (one trigger a declaration).
#[cold]
#[inline(never)]
pub(super) fn opens_new_player<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    (idx, e): (
        &gx_view::trig_index::TrigIndex<'_>,
        &gx_state::store::d08_triggers::TrigEntry,
    ),
    (ev, m): (&Event, &super::Matches),
) -> bool {
    let Some(t) = per_player_row(prog, e) else {
        return false;
    };
    if gx_state::mutant::on("attack-per-player-once-a-declaration") {
        return false;
    }
    if gx_state::mutant::on("attack-per-player-once-a-creature") {
        return true;
    }
    // A row that hears planeswalkers groups by the seat that defends: a
    // planeswalker's controller is the player attacked (CR 508.3b).
    let by_seat =
        t.seat & seat::WALKERS != 0 && !gx_state::mutant::on("attack-defender-walker-own-leader");
    !m.as_slice().iter().any(|x| {
        super::group::same_ability(&idx.entry(usize::from(x.entry)), e)
            && x.ctl & super::group::BATCH_CONT == 0
            && if by_seat {
                defending_of(g, d, x.subject).is_some_and(|s| Some(s) == event_key(ev))
            } else {
                declared_target(g, x.subject) == Some(ev.b)
            }
    })
}

/// The trigger of `e` when it is an `On::Attacks` row of a "one or more attack
/// a player" batch ([`this::PER_PLAYER`]), else `None`.
fn per_player_row<'p>(
    prog: &'p dyn gx_view::derive::Program,
    e: &gx_state::store::d08_triggers::TrigEntry,
) -> Option<gx_prog::spell::Trigger<'p>> {
    if e.subject_filter & gx_view::trig_index::filter::PROGRAM == 0 {
        return None;
    }
    let t = prog.trigger_by_routine(e.ability & !gx_view::trig_index::ABILITY_RECORD)?;
    (t.on == gx_prog::spell::On::Attacks && t.this & gx_prog::spell::this::PER_PLAYER != 0)
        .then_some(t)
}

/// The defending seat the `DeclareAttacker` event `ev` names, as `seat + 1`
/// (`c`, or the seat itself when it is the target, CR 508.5).
fn event_key(ev: &Event) -> Option<u8> {
    match ev.c().checked_sub(1) {
        Some(s) => u8::try_from(s).ok(),
        None if ev.b < SEAT_LIMIT => u8::try_from(ev.b).ok(),
        None => None,
    }
}

/// The seat that defends the attacker `obj` (a seat target, or the controller
/// of the planeswalker it attacks), or `None` when it is no declared attacker.
fn defending_of<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    obj: u32,
) -> Option<u8> {
    let c = (0..n_rows(g)).find_map(|i| {
        let c = row(g, i)?;
        (c.obj == obj && is(g, &c, combat_role::ATTACKER)).then_some(c)
    })?;
    Some(target_of(g, d, &c).0)
}

/// For the match `ev` of a per-player row that joins a leader's group (CR
/// 603.2c): the defending seat plus one its attacker is counted under, or 0
/// for any other row, whose members all join the one leader.
pub(super) fn member_key(
    prog: &dyn gx_view::derive::Program,
    e: &gx_state::store::d08_triggers::TrigEntry,
    ev: &Event,
) -> u16 {
    if ev.event_kind() != Some(gx_state::event::EventKind::DeclareAttacker)
        || per_player_row(prog, e).is_none()
        || gx_state::mutant::on("attack-group-of-every-player")
    {
        return 0;
    }
    event_key(ev).map_or(0, |s| u16::from(s) + 1)
}

/// The amount of the leader `e` of `ev`: of an attack row about the player attacked, one
/// creature's or a batch's, it names that player, its "that player" (CR 508.3a, 508.3b, 603.2);
/// any other keeps `amount`.
#[inline]
pub(super) fn leader_amount(
    prog: &dyn gx_view::derive::Program,
    e: &gx_state::store::d08_triggers::TrigEntry,
    ev: &Event,
    amount: u16,
) -> u16 {
    let attack = ev.kind == gx_state::event::EventKind::DeclareAttacker as u8;
    // Engine point `attack-names-the-attacker` (CR 508.3a; wrong): "that player" of one
    // creature's attack on a player is its controller.
    if attack
        && (e.flags & gx_view::trig_index::flags::BATCH != 0
            || !gx_state::mutant::on("attack-names-the-attacker"))
    {
        member_key(prog, e, ev)
    } else {
        amount
    }
}

/// The player attacked, of a declaration row `t` hears that names that player (CR 508.3a).
pub(super) fn named_player(t: &gx_prog::spell::Trigger<'_>, ev: &Event) -> Option<u8> {
    (t.on == gx_prog::spell::On::Attacks && t.this & gx_prog::spell::this::PER_PLAYER != 0)
        .then(|| event_key(ev))
        .flatten()
}

/// The key a group member must share with its leader's event (see
/// [`member_key`]); the leader's own, from its event row.
pub(super) fn leader_key(ev: &Event) -> u16 {
    event_key(ev).map_or(0, |s| u16::from(s) + 1)
}

/// How many creatures passing `f` were declared against the player who defends
/// the event's attacker, a seat or a planeswalker's controller (CR 508.1b,
/// 508.3b); a battle's attackers and those that entered attacking do not count.
///
/// Cost: one pass over the combat rows, and a `chars` read for each row that
/// attacks a permanent.
pub(super) fn count_on_defender<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    f: &gx_prog::filter::Filter,
    cx: &gx_prog::filter::FilterCx,
    ev: &Event,
) -> i32 {
    let Some(key) = event_key(ev) else { return 0 };
    let v = d.view();
    let mut n = 0;
    for i in 0..n_rows(g) {
        let Some(c) = row(g, i) else { continue };
        if !is(g, &c, combat_role::ATTACKER) || c.flags & combat_flag::ENTERED != 0 {
            continue;
        }
        let (def, walker) = target_of(g, d, &c);
        let player_or_walker = c.declared_target < SEAT_LIMIT || walker;
        if def != key || !player_or_walker {
            continue;
        }
        n += i32::from(super::cond::obj_matches(
            (g, &v, prog),
            (c.obj, f, cx),
            false,
        ));
    }
    n
}

/// Observes `rows` (already folded into the store) as one closing after-write
/// batch (CR 508.1k, 508.1m, 508.2a): refreshes `trig_index` (and `chars`),
/// collects all phase-4 matches over `rows`, and emits their `TriggerPend`
/// records and any inherent combat triggers under one batch id and undo guard.
/// Takes no batch id when nothing triggers.
pub fn observe_batch<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut gx_view::derive::PullCx<'_>,
    rows: &[Event],
) -> Result<(), super::TrigError>
where
    G::Derived: Buffer,
{
    if rows.is_empty() {
        return Ok(());
    }
    // Engine point (CR 508.2a): wrong, a declaration's closing batch is observed
    // for its first attacker only.
    let rows = if gx_state::mutant::on("attack-batch-observes-first-only")
        && rows.first().map(|e| e.kind) == Some(gx_state::event::EventKind::DeclareAttacker as u8)
    {
        rows.get(..1).unwrap_or(rows)
    } else {
        rows
    };
    let inherent = super::inherent::ring_active(g) && super::inherent::has_combat_damage(g, rows);
    let batch = g.regions().header.batch_next;
    if pcx.prog.has_ascend() {
        crate::control::ascend::grant_before_triggers::<J, L, G>(g, d, log, pcx, batch)?;
    }
    // A batch whose matches outgrew the in-place list starts again over the larger one, as
    // `act::commit` does: `collect` emits nothing and `pend_batch` rolls its guard back, so
    // the second run sees the store and log the first one did.
    let mut body = |matches: &mut super::Matches<'_>| {
        pend_batch::<J, L, G>(
            (&mut *g, &mut *d, &mut *log, &mut *pcx),
            rows,
            (batch, inherent),
            matches,
        )
    };
    match super::with_matches(rows.len(), &mut body) {
        Err(super::TrigError::Matches(cap)) if (cap as usize) < super::MAX_MATCHES => {
            // Engine point (CR 603.2): wrong, such a batch triggers nothing.
            if gx_state::mutant::on("attack-overflow-triggers-nothing") {
                return Ok(());
            }
            super::with_spill(body)
        }
        r => r,
    }
}

/// One run of [`observe_batch`] over the list `matches`: collects, then pends under a guard.
fn pend_batch<
    J: gx_state::journal::Journal,
    L: gx_state::journal::FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
>(
    (g, d, log, pcx): (
        &mut G,
        &mut G::Derived,
        &mut L,
        &mut gx_view::derive::PullCx<'_>,
    ),
    rows: &[Event],
    (batch, inherent): (u16, bool),
    matches: &mut super::Matches<'_>,
) -> Result<(), super::TrigError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, &mut *d, gx_view::derive::ViewId::TrigIndex)
        .map_err(super::TrigError::Derive)?;
    super::observe::collect_new(g, &*d, pcx.prog, rows, batch, matches)?;
    if matches.as_slice().is_empty() && !inherent {
        return Ok(());
    }
    let m =
        gx_state::event::guard::<J, L, G>(g, log).map_err(|e| super::TrigError::Emit(e.into()))?;
    let res = (|| -> Result<(), super::TrigError> {
        if g.regions().header.batch_next == batch {
            gx_state::event::next_batch(g)?;
        }
        if !matches.as_slice().is_empty() {
            super::pend::<J, L, G>(
                g,
                d,
                log,
                (rows, crate::act::lki::LeftRows::default()),
                batch,
                matches,
            )?;
        }
        if inherent {
            super::inherent::combat_damage::<J, L, G>(g, d, log, pcx.prog, rows, batch)?;
        }
        Ok(())
    })();
    if let Err(err) = res {
        gx_state::event::undo_guard::<J, L, G>(g, d, log, m)?;
        return Err(err);
    }
    gx_state::event::commit_guard::<J, L, G>(g, log, m)
        .map_err(|e| super::TrigError::Emit(gx_state::event::EmitError::Mark(e)))
}

/// One combat row as [`earlier`] reads it: the attacker it names, what that
/// attacker was declared against (`declared_target`: a seat index or an
/// object), the defending seat that target names, whether that target is a
/// planeswalker, and whether the attacker entered attacking (CR 508.4).
struct Earlier {
    /// The attacking creature (CR 508.1k).
    obj: u32,
    /// What it was declared against (CR 508.7a).
    target: u32,
    /// The defending seat that target names (CR 506.3b, 310.9d), 0 when the
    /// target left the battlefield.
    seat: u8,
    /// The target is a planeswalker, not a battle (CR 310.9d).
    walker: bool,
    /// It entered attacking, so it was never declared (CR 508.4).
    entered: bool,
}

/// The defending seat a combat row's `declared_target` names, and whether it
/// is a planeswalker, read as [`defender_of`] reads an event's target (a seat
/// below [`SEAT_LIMIT`] is one; anything else an object and its controller).
/// A target that left the battlefield names no seat.
fn target_of<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    c: &Combatant,
) -> (u8, bool) {
    if c.declared_target < SEAT_LIMIT {
        return (u8::try_from(c.declared_target).unwrap_or(0), false);
    }
    let Some(si) = slot_of(g, c.declared_target) else {
        return (0, false);
    };
    let Some(ch) = chars::get(&d.view(), si) else {
        return (0, false);
    };
    (ch.controller(), chars::types(&ch) & ty::PLANESWALKER != 0)
}

/// Whether combat row `r` is an earlier declaration that row `fl`, controlled
/// by `ctl`, counts, for the event naming attacker `ev_a` and target `ev_b`
/// (CR 508.3b-508.3e).
///
/// Excluding `ev_a` makes the test the same whether the probe reads the store
/// before or after the event's fold; every other declared attacker is an
/// earlier one, since each declaration is its own batch.
fn earlier(fl: u8, ctl: u8, ev_a: u32, ev_b: u32, r: &Earlier) -> bool {
    // An entered attacker was never declared (CR 508.4); the event's own
    // attacker is not earlier than itself.
    if r.entered || r.obj == ev_a {
        return false;
    }
    if fl & seat::EACH_PLAYER != 0 {
        // "Whenever you attack a player": the player the event attacks.
        // Engine point (CR 508.3e): wrong, it counts attackers, not players.
        return !gx_state::mutant::on("attack-a-player-once-per-attacker") && r.target == ev_b;
    }
    if fl & seat::DEFENDER != 0 {
        // "Whenever you're attacked": the row attacks the controller's seat,
        // or a planeswalker they control when the row names one (CR 508.3a).
        if r.target < SEAT_LIMIT {
            return r.target == u32::from(ctl);
        }
        return fl & seat::WALKERS != 0 && r.walker && r.seat == ctl;
    }
    // "Whenever you attack": any declared attacker before this one.
    true
}

#[cfg(test)]
mod tests {
    use super::{Defender, Earlier, accepts, earlier};
    use crate::exec::SEAT_LIMIT;
    use gx_prog::spell::seat;

    /// "attacks you": the controller's own seat only.
    #[test]
    fn a_seat_defender_is_the_controller() {
        let you = seat::DEFENDER;
        let walkers = seat::DEFENDER | seat::WALKERS;
        assert!(accepts(you, Defender::Seat(2), 2));
        assert!(!accepts(you, Defender::Seat(1), 2));
        assert!(accepts(walkers, Defender::Seat(2), 2));
        // A plain "whenever a creature attacks" row carries no bit.
        assert!(!accepts(seat::ANY, Defender::Seat(2), 2));
    }

    /// A per-player row of opponents hears their seats, and their planeswalkers
    /// only with its walkers bit; one of any defender hears every seat.
    #[test]
    fn a_per_player_row_names_defenders_other_than_you() {
        let others = seat::OTHERS;
        let walkers = seat::OTHERS | seat::WALKERS;
        let walker = |s| Defender::Permanent {
            seat: s,
            walker: true,
        };
        let battle = |s| Defender::Permanent {
            seat: s,
            walker: false,
        };
        assert!(accepts(others, Defender::Seat(1), 2));
        assert!(!accepts(others, Defender::Seat(2), 2));
        assert!(!accepts(others, walker(1), 2));
        assert!(accepts(walkers, walker(1), 2));
        assert!(!accepts(walkers, walker(2), 2));
        assert!(!accepts(walkers, battle(1), 2));
        assert!(accepts(seat::WALKERS, Defender::Seat(2), 2));
        assert!(accepts(seat::WALKERS, walker(2), 2));
    }

    /// "or a planeswalker you control" is its own wording: a planeswalker
    /// answers only the row that names one, and a battle answers neither.
    #[test]
    fn a_planeswalker_defender_needs_its_own_word() {
        let you = seat::DEFENDER;
        let walkers = seat::DEFENDER | seat::WALKERS;
        let walker = Defender::Permanent {
            seat: 2,
            walker: true,
        };
        let battle = Defender::Permanent {
            seat: 2,
            walker: false,
        };
        assert!(accepts(walkers, walker, 2));
        assert!(!accepts(you, walker, 2));
        assert!(!accepts(walkers, battle, 2));
        // Another seat's planeswalker is not the controller's.
        assert!(!accepts(walkers, walker, 1));
    }

    /// The seats and a walker's `ObjRef` a combat row an `earlier` call reads
    /// names.
    const P2: u32 = 2;
    const P3: u32 = 3;
    const WALKER: u32 = SEAT_LIMIT + 7;

    /// A declared attacker on `target`, defended by `seat`, in `obj`.
    fn row(obj: u32, target: u32, seat: u8, walker: bool) -> Earlier {
        Earlier {
            obj,
            target,
            seat,
            walker,
            entered: false,
        }
    }

    /// "Whenever you attack" (CR 508.3d): any declared attacker before this
    /// one is one, whether it attacked a seat or a permanent, and the event's
    /// own attacker and an entered one are not.
    #[test]
    fn you_attack_counts_any_earlier_attacker() {
        let you = seat::YOU | seat::FIRST;
        // An earlier attacker at any target.
        assert!(earlier(you, 1, 0x40, P2, &row(0x41, P2, 2, false)));
        assert!(earlier(you, 1, 0x40, P2, &row(0x41, WALKER, 2, true)));
        // The event's own attacker.
        assert!(!earlier(you, 1, 0x40, P2, &row(0x40, P2, 2, false)));
        // Entered attacking, not declared (CR 508.4).
        let entered = Earlier {
            entered: true,
            ..row(0x41, P2, 2, false)
        };
        assert!(!earlier(you, 1, 0x40, P2, &entered));
    }

    /// "Whenever you're attacked" (CR 508.3b): only an earlier attacker on
    /// the controller's seat, or on a planeswalker it controls when the row
    /// names one; a battle, a walker of another seat and a seat attack while
    /// the row names walkers count nothing.
    #[test]
    fn you_are_attacked_counts_only_the_controllers_defences() {
        let you = seat::DEFENDER | seat::FIRST;
        let walkers = you | seat::WALKERS;
        assert!(earlier(you, 1, 0x40, P2, &row(0x41, 1, 0, false)));
        assert!(!earlier(you, 1, 0x40, P2, &row(0x41, P3, 0, false)));
        // The controller's planeswalker needs the walkers bit.
        assert!(earlier(
            walkers,
            1,
            0x40,
            WALKER,
            &row(0x41, WALKER, 1, true)
        ));
        assert!(!earlier(you, 1, 0x40, WALKER, &row(0x41, WALKER, 1, true)));
        // A battle that seat defends is not a planeswalker (CR 310.9d).
        assert!(!earlier(
            walkers,
            1,
            0x40,
            WALKER,
            &row(0x41, WALKER, 1, false)
        ));
        // Another seat's planeswalker is not the controller's.
        assert!(!earlier(
            walkers,
            1,
            0x40,
            WALKER,
            &row(0x41, WALKER, 3, true)
        ));
    }

    /// "Whenever you attack a player" (CR 508.3e): only an earlier attacker on
    /// the player the event attacks; the same player's second attacker is not
    /// a new one, another player's is.
    #[test]
    fn you_attack_a_player_counts_one_per_player() {
        let each = seat::YOU | seat::FIRST | seat::EACH_PLAYER;
        assert!(earlier(each, 1, 0x40, P2, &row(0x41, P2, 2, false)));
        assert!(!earlier(each, 1, 0x40, P2, &row(0x41, P3, 3, false)));
        assert!(!earlier(each, 1, 0x40, P2, &row(0x41, WALKER, 2, true)));
    }
}
