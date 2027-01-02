//! `gx-core::replace::rider`: "if a nontoken creature an opponent controls
//! would die, instead exile it and create a token" (CR 614.1a, 614.6, 111.1).
//!
//! The entry is a `ZoneMove` of the `Die` class whose affected filter is
//! `filter::OPPONENT_NONTOKEN_CREATURE` and whose routine is
//! `routine::EXILE_RIDER`: [`super::rewrite`] sends the move to exile, and
//! [`after`] stages the creation of the rider's token as a child row of that
//! move, so the exile and the creation are one modified event (not a trigger);
//! with `reflex::REFLEX` ("exile it instead. When you do, create ...", CR
//! 603.12) it stages a `LinkSet` mark instead, which `trigger::repl_reflex`
//! pends as a triggered ability of the source.
//! The token's card id is `Program::repl_token(card, rider index)` of the card
//! whose ability the source has ([`token_of`]), it
//! is made under the source's controller (CR 111.2), and a controller who has
//! left the game makes none (CR 800.4b).
//!
//! Madness (CR 702.35a) shares the shape: a `routine::MADNESS` entry sends a
//! discard of its card to exile ([`super::rewrite`]), and [`after`] stages a
//! `LinkSet` of `marks::link::MADNESS` on the card the move makes in exile as
//! its child row, the one mark `trigger::madness` pends the madness trigger
//! from ("when this card is exiled this way").

use super::{Event, K, ReplEntry, ReplError, Rows, controller_of, shield, slot_of};
use gx_state::event::EmitStore;
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::free_scan;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status, unpack_dest};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{EMPTY, ReplIndex, permanent, qual, reflex, routine};

/// Tag, in the high half of `a`, of a staged creation row whose token is made in place of a move: the low bits are
/// the slot of the object that moves, or [`DEALT`]. Any other row has the card there, which `b` has too, and a row an older
/// engine saved is always one of those. A frame saves the tag with the row, and [`unlink`] takes it off before the
/// batch is written.
const FOR_MOVE: u32 = 0xE000;
/// Beside [`FOR_MOVE`]: one token added to the whole creation, not to one of its tokens (CR 614.5).
const FOR_ALL: u32 = 0x1000;
/// The slot under the tag.
const SLOT: u32 = 0x07FF;
/// In place of a slot, with the seat below it: the token is made for damage that player would have been dealt.
const DEALT: u32 = 0x0800;
const _: () = assert!(gx_state::store::n8::S as u32 <= SLOT);

/// The tag of creation `ev`, if its token is made in place of a move.
const fn tag(ev: &Event) -> Option<u32> {
    let tag = ev.a >> 16;
    if tag & FOR_MOVE == FOR_MOVE && tag != ev.b & 0xFFFF {
        Some(tag)
    } else {
        None
    }
}

/// `make`, a creation, with `tag` in the high half of `a`.
const fn tagged(make: Event, tag: u32) -> Event {
    make.with_a((make.a & 0xFFFF) | tag << 16)
}

/// `make`, the creation of a token in place of the move of the object in `slot` (CR 614.6).
fn for_move(make: Event, slot: u32) -> Event {
    instead(make, slot & SLOT)
}

/// `make`, the creation of a token in place of damage to player `seat` (CR 614.6, 615.5).
pub(super) fn for_damage(make: Event, seat: u8) -> Event {
    instead(make, DEALT | u32::from(seat))
}

/// `make` with the tag of what it replaces.
fn instead(make: Event, of: u32) -> Event {
    // Engine point (CR 614.6, 800.4a, wrong): the row names the card, as in a save of an older engine, and the
    // token is made though what it replaces no longer happens.
    if gx_state::mutant::on("token-for-a-move-that-is-gone") {
        return tagged(make, make.b & 0xFFFF);
    }
    tagged(make, FOR_MOVE | of)
}

/// Whether creation `ev` is made in place of a move or of damage.
pub(super) const fn made_for(ev: &Event) -> bool {
    tag(ev).is_some()
}

/// `make`, a creation, for the same event as the creation `of` is made for, if there is one.
pub(super) const fn for_move_of(make: Event, of: &Event) -> Event {
    match tag(of) {
        Some(t) => tagged(make, t),
        None => make,
    }
}

/// The creation rows `from..to` were added once for the whole creation.
pub(super) fn for_all(rows: &mut Rows<'_>, from: usize, to: usize) {
    for ev in rows.ev.get_mut(from..to).into_iter().flatten() {
        if let Some(t) = tag(ev) {
            *ev = tagged(*ev, t | FOR_ALL);
        }
    }
}

/// Whether row `at` makes a token in place of a move that is no longer in the batch, or makes a token or mills in
/// place of damage to a player who is not among the seats `live`: a player has left, and the event the row was part
/// of does not happen (CR 614.6, 800.4a).
pub(crate) fn orphan(rows: &[Event], at: usize, live: u8) -> bool {
    use super::each_token::{creates, creator};
    if rows.get(at).is_some_and(|ev| super::milled::void(ev, live)) {
        return true;
    }
    let Some((ev, mine)) = rows
        .get(at)
        .filter(|ev| creates(ev))
        .and_then(|ev| Some((ev, tag(ev)?)))
    else {
        return false;
    };
    let happens = |tag: u32| {
        if tag & DEALT != 0 {
            return u32::from(live) >> (tag & 0xF) & 1 != 0;
        }
        let slot = tag & SLOT;
        (rows.iter())
            .any(|r| r.event_kind() == Some(K::ZoneMove) && !creates(r) && r.a & 0xFFFF == slot)
    };
    if mine & FOR_ALL == 0 {
        return !happens(mine);
    }
    // One more token for the whole creation goes when no other token of it is left.
    !rows
        .iter()
        .any(|r| creator(r) == creator(ev) && tag(r).is_none_or(|t| t & FOR_ALL == 0 && happens(t)))
}

/// No smaller batch ends inside a library.
pub(crate) const FULL: usize = 128;

/// Takes off what the staged rows say about the event they replace before the batch is written: `a` of a creation
/// ([`FOR_MOVE`]) names the card again, and `b` of a mill nothing. A row says it only after an `EXILE_RIDER` entry
/// (`MODIFIED`) or a prevention ([`super::then_from`], `PREVENTED`), or in a batch that is full ([`super::milled::cut`]).
#[inline(always)]
pub(crate) fn unlink(rows: &mut Rows<'_>) {
    use super::result::{MODIFIED, PREVENTED};
    if rows.result & (MODIFIED | PREVENTED) != 0 || rows.n >= FULL {
        unlinked(rows);
    }
}

#[cold]
#[inline(never)]
fn unlinked(rows: &mut Rows<'_>) {
    for ev in rows.ev.iter_mut().take(rows.n) {
        if super::each_token::creates(ev) && made_for(ev) {
            *ev = tagged(*ev, ev.b & 0xFFFF);
        } else if super::milled::noted(ev) {
            *ev = ev.with_b(0);
        }
    }
}

/// Whether `ev`'s object is a nontoken creature controlled by a player other
/// than `you` (the `OPPONENT_NONTOKEN_CREATURE` affected filter).
pub(super) fn nontoken_opponent_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    obj: u32,
    you: Option<u8>,
) -> bool {
    let (Some(si), Some(you)) = (slot_of(g, obj), you) else {
        return false;
    };
    let Some(seat) = controller_of(g, ch, obj) else {
        return false;
    };
    let token = g
        .regions()
        .slots
        .get(si)
        .is_none_or(|s| s.status & status::TOKEN != 0);
    let creature = gx_view::chars::get(ch, si)
        .is_some_and(|e| gx_view::chars::types(&e) & gx_view::trig_index::TYPE_CREATURE != 0);
    seat != you && creature && !token
}

/// The card id of the token that rider `rider` of entry `e` creates, `0` for none (CR 111.1): the
/// rider is one of the card whose ability the source in slot `si` has, the copied card of a copy
/// (CR 707.2) and, of a merged permanent, the component that says it (CR 702.140e).
pub(super) fn token_of<G: Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (e, si): (&ReplEntry, usize),
    rider: u16,
) -> u16 {
    let f = g.facts();
    let Some(slot) = f.slots.get(si) else {
        return 0;
    };
    // The entry of one face of "one of each" has a routine of its own (`each_token`).
    let says = |id: u16| {
        id == e.routine
            || routine::each_faces(id).is_some_and(|(at, more)| (at..=at + more).contains(&rider))
    };
    let copies = (chars::copies(ch.ce_orders), f.patches);
    let mut faces = chars::ability_faces(prog, copies, slot, ch.chars, si);
    let of = faces.find(|&(card, face)| {
        let mut defs = prog.repl_defs(card, face).iter();
        defs.any(|d| says(d.routine))
    });
    // Engine point (CR 707.2, wrong): a copy looks for the token at its own card.
    let own = gx_state::mutant::on("rider-token-of-own-card");
    let card = of.filter(|_| !own).map_or(slot.card, |(card, _)| card);
    prog.repl_token(card, rider)
}

/// After entry `e` applied to row `at`: for an `EXILE_RIDER` entry whose move
/// now ends in exile, stages the creation of its token right after it.
#[cold]
#[inline(never)]
pub(super) fn after<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    at: usize,
    e: &ReplEntry,
) -> Result<(), ReplError> {
    if routine::form(e.routine) == routine::MADNESS {
        return madness(g, ch, rows, at, e);
    }
    if e.qualifier == qual::MILLED {
        return crate::control::rad::recount((g, prog, ch), rows, at);
    }
    if super::then_from::is_from(e.routine) {
        return super::then_from::after(g, prog, ch, rows, at, e);
    }
    if let Some(k) = gx_prog::repl::body::row(e.routine) {
        return super::body::after(g, prog, ch, rows, at, (e, k));
    }
    if let Some(k) = gx_prog::repl::body::shield_row(e.routine) {
        return super::body::behind_shield(g, prog, rows, at, (e, k));
    }
    if let Some(faces) = routine::each_faces(e.routine) {
        return super::each_token::after(g, prog, ch, (idx, rows), (at, e, faces));
    }
    if routine::is_token_rider(e.routine) {
        return super::each_token::rider(g, prog, ch, (idx, rows), at, e);
    }
    if routine::form(e.routine) != routine::EXILE_RIDER {
        return Ok(());
    }
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let n = g.regions().n;
    if ev.event_kind() != Some(K::ZoneMove) || unpack_dest(ev.c()).0 != zone::exile(n) {
        return Ok(());
    }
    let (Some(src), Some(seat)) = (slot_of(g, e.source), controller_of(g, ch, e.source)) else {
        return Ok(());
    };
    let arg = routine::arg(e.routine);
    let token = token_of(g, prog, ch, (e, src), arg & reflex::INDEX);
    if token == 0 || crate::exec::each::left(g, seat) {
        return Ok(());
    }
    // CR 603.12, 603.7a: "When you do" is a reflexive trigger, not part of the
    // modified event: the mark row names the source and the token, and phase 4
    // pends the trigger (`trigger::repl_reflex`).
    if arg & reflex::REFLEX != 0 && !gx_state::mutant::on("repl-reflex-in-event") {
        // The mark rides on the card the move makes in exile (the source may
        // leave in the same batch, as the madness mark does), naming the
        // source in `c` and the controlling seat in the cause (CR 603.7f).
        let o = ObjRef::from_u32(ev.a);
        let made = ObjRef {
            slot: o.slot,
            incarnation: zone::next_incarnation(o.incarnation),
        };
        let mark = Event::new(K::LinkSet, ev.batch)
            .with_a(made.to_u32())
            .with_b(u32::from(crate::marks::link::REPL_REFLEX) | u32::from(token) << 16)
            .with_c(e.source)
            .with_cause(seat << 1);
        rows.insert_child(at, mark)?;
        return rows.set_applied(at + 1, EMPTY);
    }
    // Staged creations carry a pre-picked free slot: start past every one a
    // row of this batch already holds (CR 111.1).
    let floor = rows
        .rows()
        .iter()
        .filter(|r| r.event_kind() == Some(K::ZoneMove) && r.cause == Cause::Create as u8)
        .map(|r| (r.a & 0xFFFF) as usize + 1)
        .max()
        .unwrap_or(0);
    let r = g.regions();
    let slot = free_scan::first_set_from(r.free, floor, r.slots.len()).ok_or(ReplError::Staging)?;
    let make = Event::zone_move(
        ev.batch,
        slot as u32,
        pack_dest(zone::battlefield(n), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(token) | u32::from(seat) << 24)
    .with_flags(CREATE_TOKEN);
    join(g, rows, at + 1, for_move(make, ev.a & 0xFFFF))
}

/// Puts `make`, the creation of a token in place of a death or of damage, into the batch at row
/// `from` or later: behind the last move and the last damage, whose own effects may still make
/// tokens, and in turn order of the players who create the tokens. A permanent that enters for a player
/// behind them makes none by itself, so the token comes before it.
///
/// Objects that die, or are dealt damage, at the same time are replaced one after the other. An
/// effect on "one or more tokens" that would be created looks for one event, the creation of all of
/// them (CR 700.1), and has one opportunity to affect it (CR 614.5), so the first creation is reached
/// when every token is known. A reading: no rule names this case. Two players then choose for their
/// tokens at the same time, the active player first (CR 616.1, 101.4).
pub(super) fn join<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    from: usize,
    make: Event,
) -> Result<(), ReplError> {
    use super::each_token::{creates, creator};
    // Engine point (CR 700.1, 614.5, wrong): the first token is settled before the next is known.
    if gx_state::mutant::on("death-token-settled-alone") {
        return crate::act::entering::insert(rows, from, make);
    }
    let open = |r: &Event| matches!(r.event_kind(), Some(K::ZoneMove | K::DamageDealt));
    let rank = |g: &mut G, r: &Event| {
        creator(r).map(|seat| crate::act::entering::stamps::rank_of(g, seat))
    };
    let mine = rank(g, &make);
    // Engine point (CR 101.4, wrong): the players behind choose for what enters for them first.
    let behind = !gx_state::mutant::on("token-after-every-entry");
    let later = |g: &mut G, r: &Event| {
        let seat = behind
            .then(|| crate::act::entering::stamps::enters_seat(g, r))
            .flatten();
        seat.map(|s| crate::act::entering::stamps::rank_of(g, s)) > mine
    };
    let last = (0..rows.n).rev().find(|&i| {
        let r = rows.ev.get(i).copied().unwrap_or(Event::ZERO);
        open(&r) && !creates(&r) && !later(g, &r)
    });
    let mut place = last.map_or(from, |i| from.max(i + 1));
    // Engine point (CR 101.4, wrong): the tokens keep the order of what they were made for.
    let unsorted = gx_state::mutant::on("tokens-not-in-turn-order");
    while let Some(r) = rows.rows().get(place).filter(|r| creates(r)) {
        if !unsorted && rank(g, r) > mine {
            break;
        }
        place += 1;
    }
    crate::act::entering::insert(rows, place, make)
}

/// After a `routine::MADNESS` entry applied to row `at` (CR 702.35a): a
/// discard that now ends in exile is followed by a `LinkSet` of
/// `marks::link::MADNESS` on the card it makes there (its next incarnation,
/// CR 400.7), which `trigger::madness` pends the madness trigger from.
fn madness<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let n = g.regions().n;
    // The wrong engine (scoped point `MadnessNotMarked`) exiles the card and
    // pends no trigger.
    if ev.event_kind() != Some(K::ZoneMove)
        || unpack_dest(ev.c()).0 != zone::exile(n)
        || gx_state::mutant::on("madness-not-marked")
    {
        return Ok(());
    }
    let o = ObjRef::from_u32(ev.a);
    let made = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    // CR 702.88a: a rebound entry's mark holds one more than the seat that
    // controls the spell (the delayed trigger's controller, CR 603.7f), where
    // a madness mark holds 0.
    let value = if routine::arg(e.routine) == gx_view::repl_index::rebound::ARG {
        let seat = controller_of(g, ch, ev.a).ok_or(ReplError::Staging)?;
        u32::from(seat) + 1
    } else {
        0
    };
    let mark = Event::new(K::LinkSet, ev.batch)
        .with_a(made.to_u32())
        .with_b(u32::from(crate::marks::link::MADNESS) | value << 16);
    rows.insert_child(at, mark)?;
    rows.set_applied(at + 1, EMPTY)
}

/// Uses the `routine::SHIELD_GAIN` entry `e` on row `at`, then its life ([`shield_gain`]). Out of line: the
/// step every replacement effect goes through has no part in it.
#[cold]
#[inline(never)]
pub(super) fn use_for_life<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    amount: u8,
) -> Result<u8, ReplError> {
    let before = shield::staged_use(rows.rows(), e.shield);
    let bit = shield::use_shield(g, rows, at, e, amount)?;
    if gx_prog::repl::body::shield_row(e.routine).is_none() {
        shield_gain(g, rows, at, e, before)?;
    }
    Ok(bit)
}

/// After a `routine::SHIELD_GAIN` entry was used on row `at` (CR 615.5): the shield's controller
/// gains life equal to all the damage the shield prevents of the batch, `before` of it until this use.
/// It is one gain, whatever number of sources the damage is from, so an effect on it applies once
/// (CR 614.5). The `GainLife` row therefore stands behind the last damage the shield can still be used
/// on, and right after its use where there is none: no such effect has met it while it grows. It follows
/// the prevention at once and is no trigger. Nothing prevented (unpreventable damage, CR 615.12) gains
/// nothing; a controller who has left the game gains none (CR 800.4b).
fn shield_gain<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
    before: u32,
) -> Result<(), ReplError> {
    let mine = |r: &Event| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield);
    let Some(k) = rows.rows().iter().rposition(mine) else {
        return Ok(());
    };
    let used = shield::staged_use(rows.rows(), e.shield);
    // The shield row stores its controller; `e.source` can be empty (no single
    // source), which `controller_of` would read as seat 0.
    let Some(seat) = g
        .facts()
        .shields
        .get(usize::from(e.shield))
        .map(|s| s.bits_controller)
    else {
        return Ok(());
    };
    // Engine point: the gain goes to the first seat.
    let seat = if gx_state::mutant::on("prevention-rider-first-seat") {
        0
    } else {
        seat
    };
    // Engine point: the rider reads the whole event, not what was prevented.
    let n = if gx_state::mutant::on("prevention-rider-skipped") {
        0
    } else if gx_state::mutant::on("prevention-rider-reads-event") {
        used + rows
            .ev
            .get(at)
            .filter(|r| r.event_kind() == Some(K::DamageDealt))
            .map_or(0, |r| r.c())
    } else {
        used
    };
    if n <= before || crate::exec::each::left(g, seat) {
        return Ok(());
    }
    if routine::arg(e.routine) == permanent::EXILE_TOP {
        return exile_top(g, rows, k, seat, n - before);
    }
    // Engine point (CR 615.5, wrong): only the first source's damage gives life.
    if before != 0 && gx_state::mutant::on("shared-shield-gains-once") {
        return Ok(());
    }
    let batch = rows.ev.get(k).map_or(0, |r| r.batch);
    let later = |r: &Event| {
        r.event_kind() == Some(K::DamageDealt) && shield::shield_serves(g, e, rows.rows(), r)
    };
    let last = rows.rows().iter().rposition(later).map_or(0, |j| j + 1);
    let from = last.max(at);
    // The gain staged so far, behind that damage. Where two shields have an equal one, either may be
    // the one that grows: the nearest leaves the other shield the one behind more damage. A game saved
    // in between by an older build has the gain before `at`, settled: the rest is a gain of its own.
    let old = Event::gain_life(batch, seat, before, 0);
    let staged = rows.rows().iter().skip(from).position(|r| *r == old);
    if let Some(r) = staged
        .filter(|_| before != 0)
        .and_then(|j| rows.ev.get_mut(from + j))
    {
        r.b = n;
        return Ok(());
    }
    let gain = Event::gain_life(batch, seat, n - before, 0);
    crate::act::entering::insert(rows, from.max(k + 1), gain)
}

/// The top `n` cards of `seat`'s library go to exile behind the shield's use at row
/// `at`, or as many as there are (CR 615.5, 609.3).
fn exile_top<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    seat: u8,
    n: u32,
) -> Result<(), ReplError> {
    let batch = rows.ev.get(at).map_or(0, |r| r.batch);
    // Engine point (CR 615.5, wrong): one card is exiled, whatever was prevented.
    let n = if gx_state::mutant::on("prevented-exiles-one") {
        1
    } else {
        n
    };
    super::then::top_rows(g, rows, (at, batch), (seat, n as usize, true), 1).map(drop)
}
