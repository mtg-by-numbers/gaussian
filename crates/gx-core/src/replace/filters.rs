//! `gx-core::replace::filters`: who an event affects, who decides its
//! replacements, and the affected and source filters of an entry (CR 614 to 616).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md) ("Decider", "Algorithms").
//! Moved out of `replace.rs` unchanged.

use gx_state::event::emit::NOT_BY_EFFECT;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, ZoneClass, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{NIL, filter, program, routine};

use super::source as source_mod;
use super::{damage_amount, entering, program_filter, qual, rider};

/// What an event affects (07 "Decider"): a player, an object, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Affected {
    /// A player.
    Seat(u8),
    /// An object, by ObjRef.
    Obj(u32),
    /// An object a `ZoneMove` with cause `Create` brings into the game: it
    /// has no ObjRef yet; its owner, from the row's `b` (03 catalogue).
    Created(u8),
    /// Nothing a filter can name.
    Nothing,
}

/// The affected player or object of `ev`.
pub fn affected(ev: &Event) -> Affected {
    match ev.event_kind() {
        Some(
            K::Draw
            | K::GainLife
            | K::LoseLife
            | K::TurnBegin
            | K::StepBegin
            | K::Shuffle
            | K::Chance,
        ) => {
            if ev.seat() == SEAT_NONE {
                Affected::Nothing
            } else {
                Affected::Seat(ev.seat())
            }
        }
        Some(K::SeatLeaves) if ev.b.count_ones() == 1 => {
            Affected::Seat(ev.b.trailing_zeros() as u8)
        }
        Some(K::AddCounters | K::RemoveCounters) if ev.a == 0 => Affected::Seat(ev.seat()),
        // A keyword action that is about to be done, of a permanent or of a player.
        Some(K::Act) if super::drawn::is_about_to(ev) => match ev.a {
            0 => Affected::Seat(ev.seat()),
            o => Affected::Obj(o),
        },
        // The one designation of an object that an entry asks for (`qual::SUSPECTED`, CR 701.60a).
        Some(K::Designate) if super::qual::suspects(ev) => Affected::Obj(ev.a),
        Some(K::ZoneMove) if ev.cause == Cause::Create as u8 => {
            Affected::Created(crate::act::entering::create_owner(ev))
        }
        Some(K::DamageDealt) => match u8::try_from(ev.b) {
            Ok(seat) if ev.b < crate::exec::SEAT_LIMIT => Affected::Seat(seat),
            _ => Affected::Obj(ev.b),
        },
        Some(
            K::ZoneMove
            | K::MarkDamage
            | K::TurnFaceUp
            | K::TurnFaceDown
            | K::SetFace
            | K::PhaseOut
            | K::PhaseIn
            | K::Attach
            | K::Unattach
            | K::ControlChange
            | K::Tap
            | K::Untap
            | K::AddCounters
            | K::RemoveCounters
            | K::ClearDamage,
        ) => Affected::Obj(ev.a),
        _ => Affected::Nothing,
    }
}

pub(super) fn slot_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    store::resolve(g.regions().slots, ObjRef::from_u32(v)).map(|s| s as usize)
}

/// The controller of a live object: on the battlefield its layer-2
/// controller from `chars` (D12, CR 613.1b), on the stack its controller
/// (CR 108.4, 109.4), else its owner (CR 108.4a, 616.1). A spell entering
/// the battlefield as it resolves keeps its controller, the entering
/// controller (07 "Decider"). `ch` is a current `chars` view.
// Inlined, with `source_ok` and `zone_redirect::affected_ok`: their calls cost `replace_choice` 2.4%.
#[inline(always)]
pub(super) fn controller_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, v: u32) -> Option<u8> {
    if v < crate::exec::SEAT_LIMIT {
        return u8::try_from(v).ok();
    }
    let si = slot_of(g, v)?;
    let r = g.regions();
    let (bf, stack) = (zone::battlefield(r.n), zone::stack(r.n));
    let s = r.slots.get(si)?;
    Some(if s.zone == bf {
        chars::controller_at(ch, si).unwrap_or(s.controller())
    } else if s.zone == stack {
        s.controller()
    } else {
        s.owner()
    })
}

/// [`controller_of`] a source, or its last-known controller when it is gone (CR 113.7a, 608.2h).
pub(crate) fn source_controller<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    src: u32,
) -> Option<u8> {
    controller_of(g, ch, src).or_else(|| source_mod::lki_controller(g, src))
}

/// The owner of live object `v`, if it is one (CR 108.3).
pub(super) fn owner_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<u8> {
    let r = g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(v))?;
    r.slots.get(usize::from(si)).map(|s| s.owner())
}

/// The seat that orders the replacements of `ev` (CR 616.1; 07 "Decider"):
/// the affected player, an object's controller (its owner off the
/// battlefield), or the active player for an event that affects nothing.
/// `ch` is a current `chars` view (the layer-2 controller, D12).
pub fn decider<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, ev: &Event) -> u8 {
    decider_in(g, ch, ev, &[])
}

/// [`decider`] for a row of the batch `staged`: an object the batch's own move
/// makes (an entering permanent's counters) is decided by the controller it
/// will have (CR 614.1c, 616.1).
pub fn decider_in<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    ev: &Event,
    staged: &[Event],
) -> u8 {
    match affected(ev) {
        Affected::Seat(s) | Affected::Created(s) => s,
        Affected::Obj(v) => {
            match controller_of(g, ch, v).or_else(|| entering::made_seat(g, staged, v)) {
                Some(c) => c,
                None => g.regions().turn_plan.active,
            }
        }
        Affected::Nothing => g.regions().turn_plan.active,
    }
}

/// The seat a filter's "you" names for entry `e`: its source's controller,
/// or for a rules-sourced entry on a seat, that seat.
pub(super) fn you_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry) -> Option<u8> {
    if e.source < crate::exec::SEAT_LIMIT {
        return u8::try_from(e.source).ok();
    }
    controller_of(g, ch, e.source)
}

/// The player who carries out what entry `e` does (CR 109.5, 611.2): the controller an
/// effect's shield row keeps, else [`you_of`].
pub(super) fn doer_of<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
) -> Option<u8> {
    match g.regions().shields.get(usize::from(e.shield)) {
        Some(sh) if e.shield != NIL => Some(sh.controller()),
        _ => you_of(g, ch, e),
    }
}

/// Whether a thing whose seat is `seat` (its own seat, or its controller)
/// and which is `itself` the entry's source passes filter `f` (stub
/// relations until `gx-prog::filter` reads `chars`).
pub(super) fn relation_ok(f: u16, itself: bool, seat: Option<u8>, you: Option<u8>) -> bool {
    match f {
        filter::ANY => true,
        filter::SELF => itself,
        filter::YOU | filter::YOUR_OBJECT => seat.is_some() && seat == you,
        filter::OPPONENT => seat.is_some() && you.is_some() && seat != you,
        _ => false,
    }
}

/// [`affected_ok_hot`] as one shared body: the token riders call it off the
/// walk's path, so the walk keeps its own inlined copy (a third call site
/// would stop the compiler inlining it there).
#[inline(never)]
pub(super) fn affected_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    at: (&Event, &[Event]),
) -> bool {
    affected_ok_hot(g, prog, ch, e, at)
}

/// Whether `ev` passes entry `e`'s affected filter. `SELF` names the
/// source object, or for a shield row its recipient, an object or a seat
/// (CR 615.7). A "would win" entry ([`qual::WON`]) names seats too: the
/// event's winner mask must intersect them (CR 104.2b, 101.2).
#[inline(always)]
pub(super) fn affected_ok_hot<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    (ev, staged): (&Event, &[Event]),
) -> bool {
    if e.qualifier == gx_view::repl_index::qual::WON {
        return qual::win_ok(g, ch, e, ev);
    }
    if let Some(r) = damage_amount::affected_obj(g, ch, e, ev) {
        return r;
    }
    let you = if e.shield != NIL && e.source == u32::from(gx_state::event::SEAT_NONE) {
        doer_of(g, ch, e)
    } else {
        you_of(g, ch, e)
    };
    if e.affected_filter == filter::OPPONENT_NONTOKEN_CREATURE {
        return matches!(affected(ev), Affected::Obj(v) if rider::nontoken_opponent_creature(g, ch, v, you));
    }
    if e.affected_filter == filter::CREATURE {
        return matches!(affected(ev), Affected::Obj(v) if creature_on_battlefield(g, ch, v));
    }
    let (itself, seat) = match affected(ev) {
        Affected::Seat(s) => (
            e.source == u32::from(s),
            (e.affected_filter != filter::YOUR_OBJECT).then_some(s),
        ),
        // An entering permanent's own counters name the object its move
        // makes: it is "a permanent you control" as it enters (CR 614.1c).
        Affected::Obj(v) => (
            v == e.source,
            entering::obj_seat(g, ch, staged, ev, (v, e.affected_filter)),
        ),
        // Engine point (CR 111.2, 614.1a, wrong): a token made by any player
        // is the creator's of the entry.
        Affected::Created(s) => (
            false,
            Some(if gx_state::mutant::on("token-created-any-creator") {
                you.unwrap_or(s)
            } else {
                s
            }),
        ),
        Affected::Nothing => (false, None),
    };
    // A program code fails every fixed relation: its cold arm comes last.
    relation_ok(e.affected_filter, itself, seat, you)
        || (program::is_program(e.affected_filter)
            && (token_kind_ignored(ev)
                || program_filter::affected_ok(g, prog, ch, e, (ev, staged))))
}

/// Engine point (CR 111.1, 614.1a, wrong): a creation meets a kind-limited
/// token replacement whatever token it makes.
#[cold]
#[inline(never)]
fn token_kind_ignored(ev: &Event) -> bool {
    ev.event_kind() == Some(K::ZoneMove)
        && ev.cause == Cause::Create as u8
        && gx_state::mutant::on("token-kind-ignored")
}

/// Whether `obj` is a creature on the battlefield (`filter::CREATURE` as an
/// affected filter, CR 614.1a, 615.1a).
#[cold]
#[inline(never)]
fn creature_on_battlefield<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, obj: u32) -> bool {
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n))
        && chars::get(ch, si)
            .is_some_and(|c| chars::types(&c) & crate::control::combat::ty::CREATURE != 0)
}

/// The source of `ev`: the object or seat dealing the damage or causing the
/// life change (03 catalogue), if the kind names one.
pub fn source(ev: &Event) -> Option<u32> {
    match ev.event_kind()? {
        K::MarkDamage => Some(ev.b),
        K::DamageDealt | K::GainLife | K::LoseLife => Some(ev.a),
        _ => None,
    }
}

/// Whether the player who puts counters on an object or a player passes entry `e`'s source
/// filter (CR 122.6, 122.6a): "you put" and "an opponent puts" read the seat
/// the row names.
#[cold]
#[inline(never)]
fn putter_ok<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry, ev: &Event) -> bool {
    let you = doer_of(g, ch, e);
    // Engine point (CR 109.5, 122.6; wrong): the row of an effect hears every player.
    if e.shield != NIL && gx_state::mutant::on("made-row-hears-every-putter") {
        return true;
    }
    // Engine point (CR 122.6a; wrong): the player is the permanent's controller.
    let putter = if gx_state::mutant::on("counter-putter-is-recipient-controller") {
        controller_of(g, ch, ev.a)
    } else if ev.a == 0 {
        giver_of(g, ch, ev)
    } else {
        match (ev.seat(), ev.b) {
            // A cost, a turn-based action or damage names no seat: the counters
            // go on one's own permanent (CR 118.3, 715.3c), or its source's
            // controller puts them (CR 120.3d).
            (gx_state::event::SEAT_NONE, 0) => controller_of(g, ch, ev.a),
            (gx_state::event::SEAT_NONE, src) => source_controller(g, ch, src),
            (s, _) => Some(s),
        }
    };
    matches!(e.source_filter, filter::YOU | filter::OPPONENT)
        && relation_ok(e.source_filter, false, putter, you)
}

/// The player who gives a player the counters of row `ev`, whose seat field names who gets them: the
/// controller of the source of the damage (CR 120.3b), else of the spell or ability that does it.
fn giver_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, ev: &Event) -> Option<u8> {
    // Engine point (CR 122.6a; wrong): the player who gets them.
    if gx_state::mutant::on("player-counters-by-their-holder") {
        return Some(ev.seat());
    }
    if ev.cause == NOT_BY_EFFECT {
        return source_controller(g, ch, ev.b);
    }
    crate::control::cause::now(g, ch).map(|c| c.seat)
}

/// Whether the controller of the spell or ability causing a discard passes
/// entry `e`'s source filter (CR 614.1a, 701.9a): for the discard-instead
/// replacement, an opponent of the card's owner. The causer is
/// `control::cause`'s; the cleanup discard has none, so only `ANY` passes it.
#[cold]
#[inline(never)]
fn discarder_ok<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry) -> bool {
    // Engine point (CR 614.1a; wrong): any causer, or none, passes.
    if gx_state::mutant::on("discard-instead-any-causer") {
        return true;
    }
    // Engine point (CR 614.1a; wrong): the redirect is never served.
    if gx_state::mutant::on("discard-instead-to-graveyard") {
        return false;
    }
    let you = if e.shield != NIL && e.source == u32::from(gx_state::event::SEAT_NONE) {
        doer_of(g, ch, e)
    } else {
        you_of(g, ch, e)
    };
    let causer = crate::control::cause::now(g, ch).map(|c| c.seat);
    relation_ok(e.source_filter, false, causer, you)
}

/// Whether `ev`'s source passes entry `e`'s source filter (CR 614.2, 615.2;
/// 07 "Algorithms"). A kind with no source passes only `ANY`.
#[inline(always)]
pub(super) fn source_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    e.source_filter == filter::ANY || filtered_source_ok(g, prog, ch, e, ev)
}

/// [`source_ok`] of an entry with a source filter.
fn filtered_source_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    if ev.event_kind() == Some(K::AddCounters) {
        return putter_ok(g, ch, e, ev);
    }
    if ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Discard as u8 {
        return discarder_ok(g, ch, e);
    }
    let Some(src) = source(ev) else {
        return false;
    };
    // CR 615.6, 400.7, 609.7a: a chosen-source plain shield matches only the
    // source its shield row records, or the departed object it stands for.
    if e.source_filter == filter::SHIELD_SOURCE {
        // Engine point (CR 615.6, 614.9; wrong): a redirect shield takes any source.
        if gx_view::repl_index::permanent::is_damage_to(e.routine)
            && gx_state::mutant::on("redirect-source-any")
        {
            return true;
        }
        return source_mod::chosen(g, ch, e.shield, src);
    }
    // The source clause of a created prevention (CR 615.2): every creature
    // but the one subtype its routine names.
    if e.source_filter == filter::NON_SUBTYPE_CREATURE {
        return source_mod::non_subtype_creature(g, prog, ch, src, routine::arg(e.routine));
    }
    if source_mod::recorded_ignored(e) {
        return true;
    }
    if let Some(r) = damage_amount::source(g, e, src) {
        return r;
    }
    if gx_state::mutant::on("source-filter-battlefield-only") && !source_mod::on_battlefield(g, src)
    {
        return false;
    }
    if e.source_filter == filter::CREATURE {
        return source_mod::creature(g, ch, src);
    }
    if let Some(r) = source_mod::quality(g, ch, e.source_filter, src) {
        return r;
    }
    let you = if e.shield != NIL && e.source == u32::from(gx_state::event::SEAT_NONE) {
        doer_of(g, ch, e)
    } else {
        you_of(g, ch, e)
    };
    let mut seat = source_controller(g, ch, src);
    // Engine point (CR 614.2): a replacement of damage "from a source" judges
    // the one the damage hits, not the source that deals it.
    if gx_state::mutant::on("damage-source-filter-reads-the-recipient") {
        seat = match affected(ev) {
            Affected::Obj(v) => controller_of(g, ch, v),
            Affected::Seat(s) => Some(s),
            _ => seat,
        };
    }
    relation_ok(e.source_filter, src == e.source, seat, you)
        || (program::is_program(e.source_filter) && program_filter::source_ok(g, prog, ch, e, src))
}

/// The zone-move class of a `ZoneMove` row (03 "Bucket keys").
/// The zone-move class of `ev` (03 "Bucket keys"), from the moving slot's zone now.
pub(crate) fn zone_class_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> ZoneClass {
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let to = unpack_dest(ev.c()).0;
    let n = g.regions().n;
    zone::zone_class(ev.cause, from, to, n)
}
