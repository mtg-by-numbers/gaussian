//! `gx-core::control::activate::costs::requires`: "activate only if you
//! control ..." (`leg::REQUIRES_CONTROL`, CR 602.1b, 602.5): an activation
//! instruction, never paid, that keeps the ability from being begun while
//! its activator controls fewer than `n` phased-in permanents passing the
//! leg's filter.
//!
//! The count walks the battlefield's segment as a sacrifice leg's
//! candidates do ([`super::each`]): a permanent the activator controls
//! (layer 2), phased in (CR 702.26b), that passes the filter. The source
//! counts when it passes, unless the filter says "another" (the `SOURCE`
//! atom reads `FilterCx::source`). Only an ability that carries the leg
//! reaches this module.
//!
//! A leg whose `n` has [`leg::LIFE_ABOVE_START`] set tests life instead
//! (CR 602.5b, 903.7, 119.1): "activate only if your life total is at least
//! N greater than your starting life total" holds while the activator's life
//! total is `n & 0x7FFF` or more over the starting total their seat facts
//! record. A negative difference never holds.
//!
//! [`leg::YOUR_TURN`] holds while the activator is the active player (CR
//! 602.5b, 102.1): "activate only during your turn"; with [`leg::YOUR_UPKEEP`]
//! the step must be the upkeep too (CR 503.1). [`leg::CARDS_IN`] counts
//! every card in the activator's graveyard (or hand, [`leg::IN_HAND`]): at
//! least `n & 0xFF`, or exactly that many with [`leg::EXACT`] (CR 602.5b).
//! [`leg::SOURCE_MATCHES`] holds while the ability's own source passes the
//! leg's filter (CR 602.5b): "activate only if this is a creature".
//! With [`leg::HOST_UNTAPPED`] too it tests the permanent the source is
//! attached to, untapped, instead ([`super::taphost`]).
//! [`tally::ACT_HISTORY`] compares a this-turn tally of the activator with a
//! constant (CR 602.5b, 500.4): "activate only if a creature died this turn".
//! [`spell_legs::FEWER`] turns the permanent count, and
//! [`spell_legs::CARDS_FEWER`] the card count, into "fewer than `n`"; with
//! [`spell_legs::LIFE_ABSOLUTE`] the life test reads the total itself.
//! [`spell_legs::IN_EXILE`] counts the exiled cards the activator owns,
//! [`spell_legs::HOST_MATCHES`] tests the source's host against the filter,
//! and an opponent leg with [`spell_legs::OPP_MORE`] compares two counts.
//! [`max_uses`] is a per-turn maximum, a count with
//! [`spell_legs::MAX_PER_COUNT`].

use gx_prog::filter::{atom, cmp, sig};
use gx_prog::spell::{Leg, leg, tally};
use gx_prog::spell_legs;
use gx_prog::table::name::{shares, stays};
use gx_state::event::chars_field::FieldMask;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::counter::{LOYALTY, counters_in};

use super::super::super::{Ctx, GameStore};
use super::super::SLOT_WORDS;

/// Whether `seat`, activating the ability of the permanent in `slot`,
/// controls at least `l.n` (at least one when `n` is 0) permanents that
/// pass `l.filter`, stopping the walk at the count.
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    // A condition is read: a walk that meets one is walked again with a
    // graveyard card being cast on the stack (`Env::cond_read`, CR 601.2a).
    cx.env.cond_read = true;
    if l.n & MODES != 0 {
        return mode(cx, seat, slot, l);
    }
    // Engine point: the leg's filter is not read, so any permanent counts.
    if gx_state::mutant::on("act-control-filter-unread") && l.filter != gx_prog::filter::Filter::ANY
    {
        return holds(
            cx,
            seat,
            slot,
            &Leg {
                filter: gx_prog::filter::Filter::ANY,
                ..*l
            },
        );
    }
    note_fields(cx, l);
    let need = l.n.max(1);
    let mut have = 0u16;
    // Engine point: the source is never counted, as if the filter said
    // "another", so a test of the source itself never holds.
    let no_me = gx_state::mutant::on("act-control-skips-source");
    super::each_unordered(cx, l, (seat, slot, no_me, None, None), |_| {
        have += 1;
        have < need
    });
    have >= need
}

/// The `n` bits that make a leg a test other than the permanent count.
const MODES: u16 = leg::LIFE_ABOVE_START
    | leg::YOUR_TURN
    | leg::CARDS_IN
    | leg::SOURCE_MATCHES
    | leg::MAX_SPEED
    | spell_legs::FEWER
    | tally::ACT_HISTORY;

/// Whether condition `l`, which does not hold, cannot start to while a payment is open (CR 602.5b,
/// 601.2g): a count of permanents by what they are (types, subtypes, colours, whose they are). To
/// pay taps permanents and gives them up, and brings none. What a permanent *is* can still change
/// with an effect that ends: that is asked about apart.
pub(in crate::control::activate) fn stays_off(l: &Leg) -> bool {
    let f = &l.filter;
    let what = f
        .clauses
        .iter()
        .take(f.n.into())
        .all(|c| c.mask >> sig::STATUS == 0);
    let kinds = [
        atom::SOURCE,
        atom::SUBTYPE,
        atom::SUBTYPE_IN,
        atom::TYPE_ANY,
    ];
    let mut atoms = f.atoms.iter().take(f.atoms_n.into());
    // Engine point (wrong): any condition could start to hold.
    l.kind == leg::REQUIRES_CONTROL
        && l.n & MODES == 0
        && what
        && atoms.all(|a| kinds.contains(&a.kind))
        && !gx_state::mutant::on("judge-lost-condition-could-return")
}

/// Whether condition `l` of an ability of the permanent in `slot`, a count of permanents by what they
/// are, holds for `seat` without the objects `gone` too (CR 602.5b, 601.2g).
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn outlasts<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    l: &Leg,
    gone: &[u32; SLOT_WORDS],
) -> bool {
    if !stays_off(l) {
        return false;
    }
    let (need, mut have) = (l.n.max(1), 0u16);
    super::each_unordered(cx, l, (seat, slot, false, None, None), |s| {
        let w = gone.get(usize::from(s / 32)).copied().unwrap_or(0);
        have += u16::from(w >> (s % 32) & 1 == 0);
        have < need
    });
    have >= need
}

/// CR 602.2, 102.3: "only your opponents may activate this ability", read for who now controls the
/// source; the offers and the admission of an answer both reach it.
fn not_controller<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    // Engine point: the controller is offered too.
    if gx_state::mutant::on("opponents-only-controller-too") {
        return true;
    }
    cx.env.cond_fields |= gx_state::event::chars_field::CHARS_CONTROLLER;
    cx.pull(ViewId::Chars).is_ok()
        && gx_view::chars::get(&cx.d.view(), usize::from(slot))
            .is_some_and(|e| e.controller() != seat)
}

/// CR 602.5b, 102.1: "activate only during your turn", its upkeep, a turn that is not yours, or
/// a combat timing window (CR 506.8g).
fn turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u16,
) -> bool {
    if n & leg::COMBAT_WINDOW != 0 {
        return gx_state::mutant::on("activate-combat-window-ignored")
            || crate::control::cast::turn_bound::combat_window_ok(
                cx.g,
                seat,
                (n as u8) & gx_prog::casting::combat_window::MASK,
            );
    }
    // CR 602.5b, 800.4j: a turn whose player left goes on without an active player, and is not
    // the activator's.
    let theirs = n & leg::NOT_YOURS != 0;
    // CR 503.1: the upkeep is the activator's own, so the active seat is
    // tested with the step.
    // Engine point: the turn is not read.
    ((crate::control::step::active(cx.g) == seat) != theirs
        || gx_state::mutant::on("act-your-turn-ignored"))
        && (theirs
            || n & leg::YOUR_UPKEEP == 0
            || gx_state::mutant::on("upkeep-step-ignored")
            || cx.g.regions().turn_plan.cursor == crate::control::step::id::UPKEEP)
}

/// [`holds`] for a leg with a mode bit: kept out of line, so the common count
/// stays as short as it was.
#[inline(never)]
fn mode<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if l.n & leg::LIFE_ABOVE_START != 0 {
        return life(cx, seat, l.n);
    }
    if l.n & leg::YOUR_TURN != 0 {
        // The whole `n`: a combat window's code uses the low bits too.
        if l.n == leg::YOUR_TURN | spell_legs::NOT_CONTROLLER {
            return not_controller(cx, seat, slot);
        }
        return turn(cx, seat, l.n);
    }
    if l.n & leg::CARDS_IN != 0 {
        return cards_in(cx, seat, l.n);
    }
    // CR 602.5b: "only if you control no creatures".
    if l.n & spell_legs::FEWER != 0 {
        note_fields(cx, l);
        return fewer(
            usize::from(count(cx, seat, slot, l)),
            usize::from(l.n & 0xFF),
        );
    }
    if l.n & tally::ACT_HISTORY != 0 {
        return history(cx, seat, slot, l);
    }
    // CR 702.178a, 702.179e, 602.5b: "Max speed — ..." activation gate.
    if l.n & leg::MAX_SPEED != 0 {
        // CR 702.131c, 602.5b: "activate only if you have the city's blessing".
        if l.n & leg::BLESSING != 0 {
            return crate::trigger::cond::blessed_row(cx.g, seat);
        }
        // CR 309.7, 602.5: "activate only if you've completed a dungeon".
        if l.n & leg::DUNGEON != 0 {
            let done = cx.g.regions().seat_facts.get(usize::from(seat));
            return done.is_some_and(|f| f.dungeons_done > 0)
                || gx_state::mutant::on("act-dungeon-ignored");
        }
        // Engine point (CR 702.178b): a max speed ability functions only from
        // the battlefield, not from the zone its own text names.
        if gx_state::mutant::on("max-speed-battlefield-only") {
            let r = cx.g.regions();
            let n = r.n;
            if r.slots.get(usize::from(slot)).map(|s| s.zone) != Some(zone::battlefield(n)) {
                return false;
            }
        }
        return cx
            .g
            .regions()
            .seats
            .get(usize::from(seat))
            .is_some_and(|s| s.speed >= 4);
    }
    // The host's or the source's own characteristics are read from here on.
    note_fields(cx, l);
    // CR 602.5b, 303.4: the host must pass the filter (a colour, say).
    if l.n & spell_legs::HOST_MATCHES != 0 {
        return host_matches(cx, slot, l);
    }
    // CR 602.5b, 303.4: "activate only if enchanted creature is untapped".
    if l.n & leg::HOST_UNTAPPED != 0 {
        return super::taphost::untapped(cx, slot);
    }
    // CR 602.5b: "activate only if this is a creature": the source alone is
    // tested, as the walk tests a permanent (it is the one the seat controls,
    // phased in, passing the filter). A wrong engine skips the test.
    cx.pull(ViewId::Chars).is_ok()
        && (gx_state::mutant::on("source-matches-ignored")
            || super::fits(cx, l, (seat, slot, false, None, None), usize::from(slot)))
}

/// Whether the this-turn tally the leg names (`gx_prog::spell::tally::
/// history_filter`), read for `seat` or summed over every seat, compares with
/// `l.n & 0xFF` as the leg says (CR 602.5, 500.4), or the second one that it names does. An id the row does not
/// hold never holds. The read is the one a trigger's condition makes.
fn history<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    // Engine point: the tally is never read.
    if gx_state::mutant::on("act-history-ignored") {
        return true;
    }
    let prog = cx.env.derive.prog;
    let mut one = |(id, op, want): tally::Asked| {
        tally::assert_read(prog.tally_reads(), id);
        let have = crate::exec::tally::read_own(cx.g, prog, (usize::from(seat), id), slot);
        have.is_some_and(|n| {
            let (n, want) = (i64::from(n), i64::from(want));
            match op {
                cmp::EQ => n == want,
                cmp::NE => n != want,
                cmp::LT => n < want,
                cmp::LE => n <= want,
                cmp::GT => n > want,
                cmp::GE => n >= want,
                _ => false,
            }
        })
    };
    // Engine point (CR 602.5): of two tallies both must pass.
    if gx_state::mutant::on("act-either-needs-both") {
        return tally::asked(l).all(one);
    }
    tally::asked(l).any(&mut one)
}

/// Notes the characteristics a count or a match of the leg's filter reads
/// (`Env::cond_fields`, D12; [`filter_reads`]) and the layer-2 controller. The
/// tests of life, the turn, a tally, speed and a zone's card count read none.
#[inline(always)]
fn note_fields<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) {
    use gx_state::event::chars_field::CHARS_CONTROLLER;
    cx.env.cond_fields |= filter_reads(&l.filter) | CHARS_CONTROLLER;
}

/// The characteristics of a candidate `f` reads (D12 `chars_reads`), or every
/// field for a filter that reads X, a target or an operand, which its fields
/// do not tell, and for one whose reads were never computed (no field noted on
/// a filter that tests something: `Filter::with_reads` not run).
#[inline(always)]
pub(super) fn filter_reads(f: &gx_prog::filter::Filter) -> FieldMask {
    use gx_prog::filter::needs;
    // Engine point: the filter is taken to read no characteristic.
    if gx_state::mutant::on("condition-fields-unread") {
        return 0;
    }
    if f.needs & (needs::X | needs::TARGETS | needs::OPERANDS) != 0
        || (f.chars_reads == 0 && !f.is_any())
    {
        FieldMask::MAX
    } else {
        f.chars_reads
    }
}

/// The characteristics the ready test of cost leg `l` reads (`Env::cond_fields`,
/// CR 601.2a): what its filter reads ([`filter_reads`]), and power for a leg
/// that taps a total power (crew, saddle).
#[inline(always)]
pub(super) fn leg_reads(l: &Leg) -> FieldMask {
    use gx_state::event::chars_field::CHARS_PT;
    let power = if spell_legs::taps_power(l.kind) {
        CHARS_PT
    } else {
        0
    };
    filter_reads(&l.filter) | power
}

/// Whether `seat` has at least `n & 0xFF` cards (exactly that many with
/// [`leg::EXACT`]) in their graveyard, or their hand with [`leg::IN_HAND`]
/// (CR 602.5b, 404.1, 402.1).
fn cards_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u16,
) -> bool {
    use gx_state::zone;
    if n & spell_legs::IN_EXILE != 0 {
        // A card cast from exile (an adventure) leaves it (`Env::cond_always`).
        // Engine point: the exile count's read is not noted.
        cx.env.cond_always |= !gx_state::mutant::on("exile-count-unnoted");
        return exiled(cx, seat) >= usize::from(n & 0xFF);
    }
    let r = cx.g.regions();
    let z = if n & leg::IN_HAND != 0 {
        // The move of a card cast from this hand changes the count
        // (`Env::cond_always`, CR 601.2a).
        cx.env.cond_always = true;
        zone::hand(usize::from(seat))
    } else {
        zone::graveyard(usize::from(seat))
    };
    let want = usize::from(n & 0xFF);
    let have = zone::cards_from(r.order, r.zones, r.index, r.slots, (z, r.n), want);
    if n & leg::EXACT != 0 {
        have == want
    } else if n & spell_legs::CARDS_FEWER != 0 {
        fewer(have, want)
    } else {
        have >= want
    }
}

/// "Fewer than `want`" (CR 602.5b): `have < want`. Engine point: the count is
/// read as "at least `want`".
fn fewer(have: usize, want: usize) -> bool {
    if gx_state::mutant::on("act-fewer-reads-at-least") {
        have >= want.max(1)
    } else {
        have < want
    }
}

/// A `leg::LIFE_ABOVE_START` leg (CR 119.1): with `spell_legs::LIFE_ABSOLUTE`,
/// "only if you have N or more life", the total itself; else N or more over
/// the starting total. Engine point: the total is read as its rise.
fn life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    n: u16,
) -> bool {
    if n & spell_legs::LIFE_ABSOLUTE != 0 && !gx_state::mutant::on("act-life-reads-rise") {
        let want = i32::from(n & 0x3FFF);
        return cx
            .g
            .regions()
            .seats
            .get(usize::from(seat))
            .is_some_and(|s| s.life >= want);
    }
    life_over_start(cx, seat, n & 0x3FFF)
}

/// Whether `seat`'s life total is at least `by` over their starting life total.
fn life_over_start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    by: u16,
) -> bool {
    let r = cx.g.regions();
    let (life, start) = (
        r.seats.get(usize::from(seat)).map(|s| s.life),
        gx_view::derive::start_life(r.seat_facts, usize::from(seat)),
    );
    life.zip(start)
        .is_some_and(|(life, start)| life - start >= i32::from(by))
}

/// How many permanents `seat`, activating the ability of the permanent in
/// `slot`, controls that pass `l.filter` (CR 601.2f): the same walk as
/// [`holds`], without stopping at a count. The total is locked before any
/// cost is paid (CR 601.2f), so no slot is gone or tapped yet.
#[inline(never)]
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> u16 {
    let mut have = 0u16;
    super::each_unordered(cx, l, (seat, slot, false, None, None), |_| {
        have = have.saturating_add(1);
        true
    });
    have
}

/// Whether `seat`, activating the ability of the permanent in `slot`,
/// controls at least `l.n` permanents (at least one when `n` is 0) that pass
/// `l.filter` and share one name (`leg::REQUIRES_SAME_NAME`, CR 602.5b,
/// 201.2).
///
/// The name is the layered characteristic, so a copy shows the name it copies
/// and a token the name of its token row; a face-down permanent has no name
/// (id 0, CR 708.2a) and neither starts a group nor joins one. The passing
/// slots are collected into a fixed set first, then the walk runs inside the
/// walk, each stopping at the count: no buffer and no allocation.
#[inline(never)]
pub(super) fn same_name<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let need = usize::from(l.n.max(1));
    let set = super::fit_set(cx, l, (seat, slot, false, None, None));
    let v = cx.d.view();
    let all = gx_state::mutant::on("same-name-counts-all");
    let named = |si: usize| gx_view::chars::get(&v, si).map_or(0, |e| e.name);
    super::members(&set, 0).any(|a| {
        let name = named(a);
        name != 0
            && super::members(&set, 0)
                .filter(|&b| all || shares(named(b), name))
                .take(need)
                .count()
                >= need
    })
}

/// Whether the test `l` of an ability holds for `seat` and the permanent in `slot` (CR 602.1b, 602.5).
pub(super) fn met<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if l.kind == leg::REQUIRES_CONTROL {
        holds(cx, seat, slot, l)
    } else {
        other(cx, seat, slot, l)
    }
}

/// Whether leg kind `k` tests a total over the activator's board or graveyard
/// ([`total`]).
const fn is_total(k: u8) -> bool {
    matches!(
        k,
        spell_legs::REQUIRES_POWER_SUM | spell_legs::REQUIRES_POWERS | spell_legs::REQUIRES_YARD
    )
}

/// [`same_name`] for `leg::REQUIRES_SAME_NAME`, [`super::could::holds`] for
/// `spell_legs::COULD_PRODUCE` (CR 602.5b, 106.7).
fn other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    cx.env.cond_read = true;
    if l.kind == gx_prog::spell_legs::COULD_PRODUCE {
        let yes = super::could::holds(cx, seat, slot, l);
        cx.env.cond_fields |= super::could::reads(cx, l);
        return yes;
    }
    // A name, an opponent's board or a total may read any characteristic; a
    // graveyard total reads cards that are not on the board, so it is walked
    // again with the card moved whatever the board reads (`Env::cond_always`,
    // CR 601.2a).
    cx.env.cond_fields = FieldMask::MAX;
    cx.env.cond_always |= l.kind == spell_legs::REQUIRES_YARD;
    if l.kind == spell_legs::REQUIRES_OPPONENT {
        opponent(cx, seat, slot, l)
    } else if is_total(l.kind) {
        total(cx, seat, slot, l)
    } else {
        same_name(cx, seat, slot, l)
    }
}

/// Whether some opponent of `seat` still in the game, or for a tally of the turn any there was
/// ([`crate::exec::tally::forgets`], CR 800.4i), passes the leg read for
/// them (`spell_legs::REQUIRES_OPPONENT`, CR 602.5b, 102.2, 800.4a): at least
/// `n & 0xFF` poison counters with [`spell_legs::OPP_POISON`] (CR 122.1f), else
/// [`holds`] with that opponent in the activator's place. The leg's kind
/// keeps the walk on the battlefield's permanents its seat controls, so a
/// count is of the opponent's permanents.
#[cold]
#[inline(never)]
fn opponent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if l.n & spell_legs::OPP_MORE != 0 {
        return more(cx, seat, slot, l);
    }
    let one = |cx: &mut Ctx<'_, '_, J, L, G, C>, o: u8| {
        if l.n & spell_legs::OPP_POISON == 0 {
            return holds(cx, o, slot, l);
        }
        let r = cx.g.regions();
        r.seats
            .get(usize::from(o))
            .is_some_and(|s| s.poison >= l.n & 0xFF)
    };
    // Engine point: the activator is read in place of the opponents.
    if gx_state::mutant::on("act-opponent-reads-activator") {
        return one(cx, seat);
    }
    let n = crate::exec::seats(cx.g).min(8) as u8;
    // CR 102.1: "a player" is the activator too. Engine point: their own cards are not asked about.
    let anyone = l.n & leg::CARDS_IN != 0
        && l.n & spell_legs::ANYONE != 0
        && !gx_state::mutant::on("act-some-player-skips-activator");
    let asked = tally::asked(l).next();
    (0..n).any(|o| {
        let gone = match asked {
            Some((id, ..)) => crate::exec::tally::forgets(cx.g, cx.env.derive.prog, o, id),
            None => crate::exec::each::left(cx.g, o),
        };
        (o != seat || anyone) && !gone && one(cx, o)
    })
}

/// How many loyalty counters are on the permanents of `set` together (CR 122.1, 306.5b).
fn loyalty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &[u32; SLOT_WORDS],
) -> u32 {
    let r = cx.g.regions();
    // Engine point: each of them counts once, whatever it has.
    let most = if gx_state::mutant::on("loyalty-among-counts-objects") {
        1
    } else {
        u32::MAX
    };
    super::members(set, 0)
        .filter_map(|si| r.slots.get(si))
        .map(|s| counters_in(r.counter_spill, s, LOYALTY).min(most))
        .sum()
}

/// Whether the activator `seat`, activating the ability of the permanent in
/// `slot`, passes a total test (CR 602.5b): the leg's candidates are the
/// activator's phased-in permanents that pass the filter, or for
/// [`spell_legs::REQUIRES_YARD`] the cards of their graveyard that do.
///
/// - `REQUIRES_POWER_SUM`: their powers, each as it is (a negative power
///   lowers the total, CR 107.1b), add up to `l.n` or more (CR 208.1).
/// - `REQUIRES_POWERS`: they show `l.n` or more different powers.
/// - `REQUIRES_YARD`: there are `l.n` or more of them; with
///   [`spell_legs::YARD_TYPES`], they show `l.n & 0xFF` or more different card
///   types (delirium, CR 205.2a), or with [`spell_legs::YARD_PERMANENT_TYPES`]
///   permanent types only (CR 110.4); with [`spell_legs::YARD_AND_BOARD`], the
///   activator's permanents that pass count with the graveyard's cards,
///   `l.n & 0xFF` or more together (CR 404.1).
/// - or the loyalty counters on them: [`loyalty`].
/// - `REQUIRES_POWERS` with [`spell_legs::DIFF_NAMES`] or
///   [`spell_legs::DIFF_COLOURS`]: [`different`].
/// - `REQUIRES_POWERS` or `REQUIRES_YARD` with [`spell_legs::AMONG`]: [`among`], also of the
///   cards exiled with the source ([`with_source`]).
///
/// The passing slots are collected into a fixed set first; nothing allocates.
#[cold]
#[inline(never)]
fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let set = match l.filter.exiled_with() {
        Some(link) => with_source(cx, slot, link),
        None => super::fit_set(cx, l, (seat, slot, false, None, None)),
    };
    let v = cx.d.view();
    if spell_legs::among(l) {
        return among(&v, &set, l.n);
    }
    if spell_legs::adds_loyalty(l) {
        return loyalty(cx, &set) >= u32::from(l.n & 0xFF);
    }
    let power = |si: usize| i64::from(gx_view::chars::power(&v, si).unwrap_or(0));
    match l.kind {
        spell_legs::REQUIRES_POWER_SUM => {
            // Engine point: a negative power is taken as 0.
            let clamp = gx_state::mutant::on("power-sum-clamps-negative");
            let sum: i64 = super::members(&set, 0)
                .map(|si| if clamp { power(si).max(0) } else { power(si) })
                .sum();
            sum >= i64::from(l.n)
        }
        spell_legs::REQUIRES_POWERS
            if l.n & (spell_legs::DIFF_NAMES | spell_legs::DIFF_COLOURS) != 0 =>
        {
            different(&v, &set, l.n)
        }
        spell_legs::REQUIRES_POWERS => {
            // Engine point: every passing permanent counts as a power of its own.
            let all = gx_state::mutant::on("powers-count-every-object");
            let first = |a: usize| {
                all || !super::members(&set, 0)
                    .take_while(|&b| b != a)
                    .any(|b| power(b) == power(a))
            };
            super::members(&set, 0).filter(|&a| first(a)).count() >= usize::from(l.n)
        }
        _ if l.n & spell_legs::YARD_TYPES != 0 => {
            yard_types(cx, l, &set) >= usize::from(l.n & 0xFF)
        }
        _ if l.n & spell_legs::YARD_AND_BOARD != 0 => {
            // CR 404.1: the graveyard's cards, then the permanents. Engine
            // point: the permanents are not counted.
            let board = if gx_state::mutant::on("act-yard-and-board-skips-board") {
                0
            } else {
                count(
                    cx,
                    seat,
                    slot,
                    &Leg {
                        kind: leg::REQUIRES_CONTROL,
                        n: 0,
                        ..*l
                    },
                )
            };
            super::members(&set, 0).count() + usize::from(board) >= usize::from(l.n & 0xFF)
        }
        _ => {
            // Engine point: every card of the graveyard counts, whatever it is.
            let have = if gx_state::mutant::on("yard-count-ignores-filter") {
                let r = cx.g.regions();
                zone::segment(
                    r.order,
                    r.zones,
                    r.index,
                    zone::graveyard(usize::from(seat)),
                )
                .len()
            } else {
                super::members(&set, 0).count()
            };
            have >= usize::from(l.n)
        }
    }
}

/// The tips of `YARD_TYPES` (CR 205.2a, 110.4): the different card or permanent
/// types among the cards of `set`, each counted once.
fn yard_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    set: &super::super::super::combat::SlotSet,
) -> usize {
    // Engine point: counts the cards, not the types among them.
    if gx_state::mutant::on("act-yard-types-counts-cards") {
        return super::members(set, 0).count();
    }
    let v = cx.d.view();
    let permanent = l.n & spell_legs::YARD_PERMANENT_TYPES != 0;
    // Engine point (wrong): permanent types are read as every card type.
    let all = gx_state::mutant::on("permanent-types-count-card-types");
    let mask = if permanent && !all {
        gx_prog::filter::atom::PERMANENT_TYPES
    } else {
        u32::MAX
    };
    let types = |si: usize| {
        gx_view::chars::get(&v, si).map_or(0, |e| {
            gx_view::chars::sig::type_bits(u128::from_le_bytes(e.signature)) & mask
        })
    };
    super::members(set, 0)
        .fold(0u32, |m, si| m | types(si))
        .count_ones() as usize
}

/// Whether the slots of `set` show `n & 0xFF` or more different names (CR
/// 201.2, [`spell_legs::DIFF_NAMES`]; a nameless object, id 0, adds none) or
/// colours (CR 105.2, the five colour bits; colourless adds none).
fn different(
    v: &gx_view::derive::View<'_>,
    set: &super::super::super::combat::SlotSet,
    n: u16,
) -> bool {
    let want = usize::from(n & 0xFF);
    // Engine point: every passing object counts as a value of its own.
    if gx_state::mutant::on("act-different-counts-objects") {
        return super::members(set, 0).count() >= want;
    }
    if n & spell_legs::DIFF_COLOURS != 0 {
        return colours(v, set).count_ones() as usize >= want;
    }
    let name = |si: usize| gx_view::chars::get(v, si).map_or(0, |e| e.name);
    let first = |a: usize| {
        name(a) != 0
            && !super::members(set, 0)
                .any(|b| b != a && shares(name(b), name(a)) && stays(name(b), name(a), b < a))
    };
    super::members(set, 0).filter(|&a| first(a)).count() >= want
}

/// The cards in exile that the permanent in `slot` exiled under `link` (CR 607.2a).
fn with_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    link: u16,
) -> super::super::super::combat::SlotSet {
    let r = cx.g.regions();
    let mut set = [0u32; SLOT_WORDS];
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return set;
    };
    let incarnation = s.incarnation;
    let source = gx_state::store::ObjRef { slot, incarnation }.to_u32();
    // CR 607.5: an ability gained with the one it is linked to reads the cards that one exiled.
    let origin = crate::exec::origin(crate::chosen::choices(&r), (0, source));
    let by = gx_view::ce::linked::Asker {
        source,
        link,
        origin,
    };
    for &si in zone::segment(r.order, r.zones, r.index, zone::exile(r.n)) {
        // Engine point (wrong): every card in exile, whoever exiled it.
        let there = gx_state::mutant::on("mana-among-every-exiled-card")
            || crate::exec::exiled_by(crate::facts::pair_cells(&r), by, si);
        if let Some(w) = set.get_mut(usize::from(si) / 32).filter(|_| there) {
            *w |= 1 << (si % 32);
        }
    }
    set
}

/// The colours of the slots of `set`, together (CR 105.2): bits 0 to 4 are W U B R G.
fn colours(v: &gx_view::derive::View<'_>, set: &super::super::super::combat::SlotSet) -> u8 {
    let one = |si| gx_view::chars::get(v, si).map_or(0, |e| gx_view::chars::colours(&e));
    super::members(set, 0).fold(0, |m, si| m | one(si)) & 0x1F
}

/// Whether one of the colours in `n` is among the slots of `set` ([`spell_legs::AMONG`]), or with
/// [`spell_legs::AMONG_NONE`] none is (CR 106.1, 106.5).
fn among(
    v: &gx_view::derive::View<'_>,
    set: &super::super::super::combat::SlotSet,
    n: u16,
) -> bool {
    let mut there = colours(v, set);
    // Engine point (wrong): with one colour there, any will do.
    if gx_state::mutant::on("mana-among-takes-any-colour") && there != 0 {
        there = 0x1F;
    }
    (u16::from(there) & n & 0x1F != 0) != (n & spell_legs::AMONG_NONE != 0)
}

/// How many cards in exile `seat` owns, face down ones too (CR 406.1, 108.3).
/// Engine point: every exiled card counts, whoever owns it.
fn exiled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> usize {
    let all = gx_state::mutant::on("act-exile-reads-every-owner");
    let r = cx.g.regions();
    zone::segment(r.order, r.zones, r.index, zone::exile(r.n))
        .iter()
        .filter(|&&si| {
            all || r
                .slots
                .get(usize::from(si))
                .is_some_and(|s| s.owner() == seat && !zone::no_card(s, r.n))
        })
        .count()
}

/// Whether the permanent the source in `slot` is attached to passes the leg's
/// filter (CR 602.5b, 301.5, 303.4), tested as the count tests a permanent,
/// its own controller in the activator's place; a source attached to nothing
/// never holds. Engine point: the filter is not read, so any host passes.
#[cold]
#[inline(never)]
fn host_matches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    l: &Leg,
) -> bool {
    let Some(h) = super::taphost::host(cx, slot) else {
        return false;
    };
    if gx_state::mutant::on("act-host-filter-unread") {
        return true;
    }
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    let ctl = {
        let v = cx.d.view();
        gx_view::chars::get(&v, usize::from(h)).map(|e| e.controller())
    };
    ctl.is_some_and(|c| super::fits(cx, l, (c, slot, false, None, None), usize::from(h)))
}

/// Whether some opponent of `seat` still in the game controls more
/// phased-in permanents passing the leg's filter than `seat` does, by more than `l.n & 0xFF`
/// (`spell_legs::OPP_MORE`, CR 602.5b, 109.5): each side counted as [`count`]
/// counts. Engine points: an equal count is taken as more; any lead is enough.
#[cold]
#[inline(never)]
fn more<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    let base = Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 0,
        ..*l
    };
    let lead = if gx_state::mutant::on("act-opponent-lead-unread") {
        0
    } else {
        l.n & 0xFF
    };
    let mine = count(cx, seat, slot, &base).saturating_add(lead);
    let ties = gx_state::mutant::on("act-opponent-more-takes-equal");
    let n = crate::exec::seats(cx.g).min(8) as u8;
    (0..n).any(|o| {
        o != seat && !crate::exec::each::left(cx.g, o) && {
            let theirs = count(cx, o, slot, &base);
            theirs > mine || (ties && theirs == mine)
        }
    })
}

/// The most uses this turn a `spell_legs::MAX_PER_TURN` leg allows (CR
/// 602.5b): `l.n`, or with [`spell_legs::MAX_PER_COUNT`] the number of `seat`'s
/// phased-in permanents passing the filter as the ability is begun, uncapped
/// (the uses are a tally, `loyalty::tally`). Engine points: the count is not
/// read, and [`spell_legs::MAX_PER_TURN_N`] is allowed; the count is capped at
/// that many uses.
pub(super) fn max_uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> u16 {
    if l.n & spell_legs::MAX_PER_COUNT == 0 {
        return l.n;
    }
    // CR 602.2: the uses are counted alone, and nothing limits them.
    if l.n & spell_legs::COUNT_ONLY != 0 {
        // Wrong engine (CR 118.3): it can be activated three times.
        if gx_state::mutant::on("counted-activations-limited") {
            return 3;
        }
        return u16::MAX;
    }
    if gx_state::mutant::on("act-max-count-unread") {
        return spell_legs::MAX_PER_TURN_N;
    }
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let base = Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 0,
        ..*l
    };
    let n = count(cx, seat, slot, &base);
    // Wrong engine (CR 602.5b): uses past the eighth `ACT_COUNT` mark are refused.
    if gx_state::mutant::on("act-count-uses-capped") {
        return n.min(spell_legs::MAX_PER_TURN_N);
    }
    n
}
