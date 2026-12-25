//! `gx-core::control::question::steady`: whether a condition stays what it is while a cost is paid
//! (CR 601.2g, 602.5b, 611.3a).
//!
//! Each condition, of a static ability or of a mana ability that is off, is told by what could change
//! it ([`by`]): [`of_static`], [`of_leg`], [`of_filter`]. A question is told by what the ways to pay
//! it could do ([`does`]). A condition is in doubt when the two meet, and one of a kind that is not
//! named here always is.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::{Filter, atom};
use gx_prog::op::spec::{chars_field as cf, facet};
use gx_prog::spell::{Leg, leg, tally};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::ce;
use gx_view::ce::part::{Op, Part, Static, static_cond as cond};
use gx_view::chars;
use gx_view::chars::ch_flag::{RULE_SPARE_SHIFT, spare};
use gx_view::derive::{Buffer, Program};
use gx_view::repl_index;

use super::super::activate::SLOT_WORDS;
use super::super::activate::question::{gives_up, lasting, life_replaced};
use super::super::{Ctx, GameStore};
use super::Asked;
use super::hand::mark;

mod apart;
pub(in crate::control) mod off;
pub(super) mod on;
#[cfg(test)]
mod tests;
pub(in crate::control) use apart::{alone, marks, of_own_leg};
pub(in crate::control) use off::stays_off;

/// What could change a condition, a bit each.
pub(in crate::control) mod by {
    /// An object that leaves its zone or comes.
    pub const MOVE: u8 = 1;
    /// A permanent of the payer that is tapped.
    pub const TAP: u8 = 2;
    /// A counter put on something or removed.
    pub const COUNTER: u8 = 4;
    /// Life that is paid, lost or gained, and damage.
    pub const LIFE: u8 = 8;
    /// A card in the payer's hand, which the card being cast leaves (CR 601.2a).
    pub const HAND: u8 = 16;
    /// Anything else.
    pub const OTHER: u8 = 32;
    /// A counter that a player gets (CR 122.1).
    pub const SEAT: u8 = 64;
    /// What a land could produce ([`super::apart::lands`]).
    pub const LAND: u8 = 128;
}

/// What the ways to pay `a` could do ([`pays_alone`]).
fn does(a: &Asked) -> u8 {
    let uses = || a.uses.iter().take(a.n);
    let life = a.due != 0 || uses().any(|u| u.life != 0 || u.hurts != 0 || u.gives != 0);
    // Damage to a player can be dealt in the form of counters (CR 120.3b).
    let hurts = uses().any(|u| u.hurts != 0);
    let goes = leaves(a);
    // Engine point (wrong): a card that left the hand for the stack is taken to be there still.
    let hand = a.in_hand || gx_state::mutant::on("judge-hand-in-doubt");
    by::TAP
        | by::OTHER
        | if hand { by::HAND } else { 0 }
        | if life { by::LIFE } else { 0 }
        | if a.counters { by::COUNTER } else { 0 }
        | if hurts || a.counters { by::SEAT } else { 0 }
        | if goes { by::MOVE } else { 0 }
        | if goes || a.counters { by::LAND } else { 0 }
}

/// What could change whether an object passes `f`.
pub(in crate::control) fn of_filter(f: &Filter) -> u8 {
    if lasting(f) {
        return by::MOVE;
    }
    let kept = cf::CHARS_TYPES
        | cf::CHARS_SUBTYPES
        | cf::CHARS_COLORS
        | cf::CHARS_CONTROLLER
        | cf::CHARS_ABILITIES
        | cf::CHARS_COPY;
    // Whose it is, what it is attached to and whether it fights stay while nothing moves.
    let stays = facet::ZONE
        | facet::OWNER
        | facet::CONTROLLER
        | facet::CHARS_BASE
        | facet::ATTACH
        | facet::PHASING
        | facet::COMBAT;
    let known = stays | facet::TAPPED | facet::COUNTERS | facet::DESIGNATION;
    let ctx = facet::CONTROLLER | facet::ZONE | facet::ATTACH;
    let atoms = || f.atoms.iter().take(usize::from(f.atoms_n));
    // What an object did this turn: an attack is over, a use of an ability is not.
    let past = [
        atom::COMMANDER,
        atom::ENTERED_THIS_TURN,
        atom::ARRIVED_THIS_TURN,
        atom::ATTACKED_THIS_TURN,
        atom::SADDLED,
    ];
    let plain = [
        atom::SOURCE,
        atom::SUBTYPE,
        atom::SUBTYPE_IN,
        atom::TYPE_ANY,
        atom::WORN,
        atom::HOST,
        atom::COUNTERS,
        atom::ATTACHED,
        atom::ATTACHED_ANY,
    ];
    let named = |k| past.contains(&k) || plain.contains(&k);
    let marks = f.self_reads & facet::DESIGNATION != 0;
    if f.chars_reads & !kept != 0
        || f.self_reads & !known != 0
        || f.ctx_reads & !ctx != 0
        || !atoms().all(|a| named(a.kind))
        || marks && !atoms().any(|a| past.contains(&a.kind))
    {
        return by::OTHER;
    }
    // Engine point (wrong): a tap could attach something.
    if (f.self_reads | f.ctx_reads) & facet::ATTACH != 0
        && gx_state::mutant::on("judge-attachment-in-doubt")
    {
        return by::OTHER;
    }
    let on = |m, bit| if f.self_reads & m != 0 { bit } else { 0 };
    by::MOVE | on(facet::TAPPED, by::TAP) | on(facet::COUNTERS, by::COUNTER)
}

/// What could change this turn's count `id` of a player.
pub(in crate::control) fn of_tally(id: u16) -> u8 {
    match id {
        tally::LIFE_GAINED | tally::LIFE_LOST | tally::DAMAGE_TAKEN => by::LIFE,
        tally::DRAWS
        | tally::CREATURES_DIED
        | tally::NONLAND_ENTERED
        | tally::LEFT_BATTLEFIELD
        | tally::CREATURE_LEFT_BATTLEFIELD
        | tally::CREATURE_DIED_CONTROLLED
        | tally::CREATURE_ENTERED
        | tally::SACRIFICES
        | tally::DESCENDED
        | tally::TOKENS_CREATED
        | tally::LANDS_PLAYED
        | tally::OPPONENTS_ATTACKED => by::MOVE,
        _ => by::OTHER,
    }
}

/// What could change condition `l` of a mana ability (CR 602.5b).
pub(in crate::control) fn of_leg(l: &Leg) -> u8 {
    let counts = by::MOVE | of_filter(&l.filter);
    match l.kind {
        leg::REQUIRES_CONTROL => control(l),
        leg::REQUIRES_SAME_NAME => counts,
        // CR 106.7: what a land could produce hangs on its abilities, whatever they cost, and on an
        // amount they count.
        spell_legs::COULD_PRODUCE => counts & !by::MOVE | by::LAND,
        spell_legs::REQUIRES_POWERS
            if l.n & (spell_legs::DIFF_NAMES | spell_legs::DIFF_COLOURS) != 0 =>
        {
            counts
        }
        spell_legs::REQUIRES_YARD => counts,
        // CR 208.1, 613.4: a total of power. An effect that sizes something by what is tapped is asked
        // about apart ([`changes`]). Engine point (wrong): a tap could change any size.
        spell_legs::REQUIRES_POWER_SUM if !gx_state::mutant::on("judge-power-total-in-doubt") => {
            !(by::TAP | by::OTHER) | of_filter(&l.filter)
        }
        spell_legs::REQUIRES_OPPONENT if l.n & spell_legs::OPP_POISON != 0 => by::SEAT,
        spell_legs::REQUIRES_OPPONENT if l.n & spell_legs::OPP_MORE != 0 => counts,
        spell_legs::REQUIRES_OPPONENT => control(l),
        _ => by::OTHER,
    }
}

/// [`of_leg`] for a `leg::REQUIRES_CONTROL`, whose mode bits are read in the order of the test itself.
fn control(l: &Leg) -> u8 {
    let has = |m| l.n & m != 0;
    if has(leg::LIFE_ABOVE_START) {
        by::LIFE
    } else if has(leg::YOUR_TURN) {
        0
    } else if has(leg::CARDS_IN) {
        match () {
            () if has(spell_legs::IN_EXILE) => by::OTHER,
            () if has(leg::IN_HAND) => by::HAND | by::MOVE,
            () => by::MOVE,
        }
    } else if !has(spell_legs::FEWER) && has(tally::ACT_HISTORY) {
        by::OTHER
    } else if !has(spell_legs::FEWER) && has(leg::MAX_SPEED) {
        by::LIFE
    } else if !has(spell_legs::FEWER) && has(leg::SOURCE_MATCHES) && has(leg::HOST_UNTAPPED) {
        by::TAP | by::MOVE
    } else {
        by::MOVE | of_filter(&l.filter)
    }
}

/// What could change the condition of static ability `i` of `(card, face)`; `theirs`: another player
/// than the payer controls it.
fn of_static(prog: &dyn Program, (card, face): (u16, u8), i: u8, theirs: bool) -> u8 {
    match prog.static_cond(card, face, i) {
        c if c < cond::DYNAMIC => 0,
        cond::UNLESS_OTHER_POWER | cond::DURING_YOUR_TURN | cond::START_YOUR_ENGINES => 0,
        // A cost taps permanents of who pays it.
        cond::SOURCE_UNTAPPED if theirs => by::MOVE,
        cond::SOURCE_UNTAPPED => by::TAP | by::MOVE,
        cond::HAND_AT_LEAST if theirs => by::MOVE,
        cond::HAND_AT_LEAST => by::HAND | by::MOVE,
        cond::LIFE_AT_LEAST | cond::LIFE_OVER_START | cond::MAX_SPEED => by::LIFE,
        cond::OPPONENT_SEAT_COUNTERS => by::SEAT,
        cond::TURN_HISTORY => of_tally(prog.static_cond_arg(card, face, i).0),
        // CR 506.4, 726.2: no payment ends an attack, or makes a player the monarch.
        cond::SOURCE_ATTACKING
        | cond::HOST_CONTROLLER_MONARCH
        | cond::HOST_CONTROLLER_NOT_MONARCH
        | cond::LINKED_CREATURE_CARD
        | cond::CONTROLS_COMMANDER
        | cond::YARD_AT_LEAST
        | cond::YARD_TYPES_AT_LEAST
        | cond::YARD_SUBTYPE_AT_LEAST => by::MOVE,
        c @ (cond::CONTROLS_AT_LEAST | cond::HOST_MATCHES | cond::SOURCE_MATCHES) => {
            // A count without a filter is one of card types.
            let none = if c == cond::CONTROLS_AT_LEAST {
                by::MOVE
            } else {
                by::OTHER
            };
            let gate = prog.static_cond_filter(card, face, i);
            by::MOVE | gate.map_or(none, of_filter)
        }
        _ => by::OTHER,
    }
}

/// Whether what the ways to pay do is known ([`does`]): they tap permanents, take or give life, add
/// mana, move counters and give up what `a` names. An ability with any other effect (a card milled,
/// drawn or put somewhere, a token, an untap) is in no question, which says so ([`super::left`]). What
/// is on the stack waits (CR 603.3), and a trigger that is a mana ability adds mana alone.
fn settled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
) -> bool {
    // Engine point (wrong): any condition could change.
    !gx_state::mutant::on("judge-any-condition-in-doubt") && pays_alone(cx, a)
}

/// Whether some way to pay gives up a card or a permanent.
fn leaves(a: &Asked) -> bool {
    gives_up(a) && !taken_to_stay()
}

/// Whether no card is exiled to pay and no life paid or lost is replaced by something else.
fn pays_alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
) -> bool {
    !a.q.delves && a.q.delve == 0 && !life_replaced(cx, a)
}

/// Engine point (wrong): what is given up is taken to stay.
pub(super) fn taken_to_stay() -> bool {
    gx_state::mutant::on("judge-given-up-taken-to-stay")
}

/// Whether every condition stays what it is until `seat` has paid what `a` asks: those of the
/// permanents, and those of its mana abilities that are off ([`Asked::waits`]).
pub(in crate::control) fn stays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let mut does = does(a);
    if a.waits & does & by::LAND != 0 && !apart::lands(cx, seat, a) {
        does &= !by::LAND;
    }
    // Engine point (wrong): any mana ability that is off could be on after a tap.
    let off = a.conditions.1 && gx_state::mutant::on("judge-off-ability-in-doubt");
    let waits = off || a.waits & does != 0;
    a.fresh && settled(cx, a) && !waits && !changes(cx, seat, does, Some(a))
}

/// Whether a permanent has a static ability or a prohibition with a condition paying could
/// change, met or not (CR 611.3a), or an effect reads what is tapped or fights.
pub(in crate::control) fn conditional<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    changes(cx, u8::MAX, u8::MAX, None)
}

/// Whether static ability `s` says only that something does not untap in an untap step: no payment
/// is made then (CR 502.3, 502.4).
fn untap_step(prog: &dyn Program, s: &Static) -> bool {
    let is = |k| prog.part(s.routine, k).is_some_and(stays_tapped);
    s.parts != 0 && (0..s.parts).all(is)
}

fn stays_tapped(p: Part) -> bool {
    p.op == Op::Rule && p.arg == u64::from(spare::CANT_UNTAP) << RULE_SPARE_SHIFT
}

/// Whether a condition, or an effect on some objects only, could read a counter that a mana ability of
/// `seat` puts on its source while it pays `a` (CR 122.1, 611.3a).
pub(in crate::control) fn reads_counters<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let reads = |f: &Filter| (f.self_reads | f.ctx_reads) & facet::COUNTERS != 0;
    let anew = ce::entries(&v).any(|e| {
        let untaps = || prog.part(e.routine, e.part).is_some_and(stays_tapped);
        let mut own = || {
            let row = e.flags & ce::flag::GRANTED == 0 && e.record == ce::NO_RECORD;
            row && alone(
                (&mut *cx.g, &*cx.d, prog),
                e.src as u16,
                e.reserve,
                (e.routine, e.part),
            )
        };
        let anew = e.flags & ce::flag::FULL_WALK != 0 && !own()
            || prog.part_filter(e.routine, e.part).is_some_and(reads);
        anew && !untaps()
    });
    anew || changes(cx, seat, by::COUNTER, Some(a))
}

/// [`conditional`] for `seat`, where paying does no more than `does` ([`by`]), and with `a` only to the
/// objects that this question names.
fn changes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    does: u8,
    a: Option<&Asked>,
) -> bool {
    let (mut there, mut marked) = ([0; SLOT_WORDS], [0; SLOT_WORDS]);
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    let copies = chars::copies(v.ce_orders);
    // Engine point (wrong): no condition changes.
    let none = gx_state::mutant::on("judge-no-condition-changes");
    let r = cx.g.regions();
    let mut has = |&si: &u16| {
        let at = usize::from(si);
        let s = r.slots.get(at)?;
        let id = chars::ability_face(prog, copies, s, v.chars, at)?;
        let theirs = does != u8::MAX && s.controller() != seat;
        let mut statics = 0..prog.statics(id.0, id.1).len() as u8;
        let mut defs = prog.repl_defs(id.0, id.1).iter();
        let cant = repl_index::class::CANT;
        let row = |f| repl_index::program::cond_row(f).is_some();
        let rows = prog.statics(id.0, id.1);
        let untaps = |i: u8| {
            rows.get(usize::from(i))
                .is_some_and(|s| untap_step(prog, s))
        };
        let is = statics.any(|i| {
            let could = of_static(prog, id, i, theirs) & does;
            if could == 0 || none || untaps(i) {
                return false;
            }
            let own = could & !(by::MOVE | by::COUNTER) == 0
                && prog.static_cond(id.0, id.1, i) == cond::SOURCE_MATCHES
                && prog
                    .static_cond_filter(id.0, id.1, i)
                    .is_some_and(apart::itself);
            if !own || a.is_none() {
                return true;
            }
            if could & by::MOVE != 0 {
                mark(&mut there, si);
            }
            if could & by::COUNTER != 0 {
                mark(&mut marked, si);
            }
            false
        }) || defs.any(|d| d.class == cant && row(d.affected));
        is.then_some(())
    };
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    // CR 506.4: a creature attacks or blocks on while it is only tapped.
    // Engine point (wrong): a tap could start or end an attack.
    let fights = does == u8::MAX || gx_state::mutant::on("judge-attack-in-doubt");
    let scoped = ce::status_scoped(&v) && (fights || ce::tap_scoped(&v, prog));
    if scoped || field.iter().any(|si| has(si).is_some()) {
        return true;
    }
    a.is_some_and(|a| apart::feels(cx, (seat, does), (&there, &marked), a))
}
