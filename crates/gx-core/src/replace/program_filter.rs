//! `gx-core::replace::program_filter`: the cold arm of a replacement entry's
//! affected or source filter that names a compiled filter row of its card
//! (`gx_view::repl_index::program`; CR 614.1, 615.1).
//!
//! The probe reaches it only after every fixed relation failed, so the fixed
//! codes pay one bit test. The row is `Program::repl_filter(card, face, k)` of
//! the entry's source's ability face, tested with `gx_prog::filter::test`. An
//! affected object is read as it is now; a damage source that has left is read
//! as it last existed (CR 113.7a, 608.2h, 609.7). A row an effect made names the
//! rows of its routine, side table `SHIELD_ROW` ([`made_row`]). A player
//! relation passes a seat and no object; a source that is a seat passes no row.
//! Nothing here allocates.

use super::{
    Affected, Rows, affected, filters::doer_of, filters::zone_class_of, slot_of,
    source as source_mod, you_of,
};
use gx_prog::filter::{self as pf, Candidate, FilterCx};
use gx_prog::side;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::store::{self, ObjRef};
use gx_state::zone::ZoneClass;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{NIL, ReplIndex, program};

/// Whether `ev`'s affected player or object passes `e`'s program affected filter.
#[cold]
#[inline(never)]
pub(super) fn affected_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    (ev, staged): (&Event, &[Event]),
) -> bool {
    let code = e.affected_filter;
    if let Some(k) = program::cond_row(code) {
        return cond_ok(g, prog, ch, e, k, (ev, staged));
    }
    if let Some(parts) = program::union_parts(code) {
        return union_ok(g, prog, ch, e, parts, (ev, staged));
    }
    if program::is_player(code) {
        let you = doer_of(g, ch, e);
        // "During your turn" (CR 102.1, 500.1): the controller is the active player.
        // Wrong engine (scenario mutant `repl-turn-gate-ignored`): any turn.
        let their_turn = gx_state::mutant::on("repl-turn-gate-ignored")
            || you == Some(g.regions().turn_plan.active);
        return match (code, affected(ev)) {
            (program::PLAYER_YOU, Affected::Seat(s)) => you == Some(s),
            (program::PLAYER_OPPONENT, Affected::Seat(s)) => you.is_some_and(|y| y != s),
            (program::PLAYER_ANY, Affected::Seat(_)) => true,
            (program::PLAYER_YOU_ACTIVE, Affected::Seat(s)) => you == Some(s) && their_turn,
            (program::PLAYER_CHOSEN, Affected::Seat(s)) => is_chosen(g, e, s),
            // CR 303.4b: the player the Aura is attached to now, none when it is attached to none.
            (program::PLAYER_ENCHANTED, Affected::Seat(s)) => {
                you.is_some_and(|y| crate::trigger::host::enchanted(g, e.source, (s, y)))
            }
            (program::SELF_ACTIVE, Affected::Obj(v)) => v == e.source && their_turn,
            _ => false,
        };
    }
    let Some(k) = program::row(code) else {
        return false;
    };
    let Some((f, fx)) = row(g, prog, ch, e, k) else {
        return false;
    };
    // Wrong engine (scenario mutant `ReplProgramFilterIgnored`): the row is not tested.
    if ignored() {
        return matches!(affected(ev), Affected::Obj(_));
    }
    // An object a move puts onto the battlefield is read as it would exist there
    // (CR 614.12), never from the zone it leaves.
    // Wrong engine (scenario mutant `ReplEnteringReadFromZone`): the object is read
    // where it is, and a card in a hand has no characteristics to read.
    if ev.event_kind() == Some(K::ZoneMove)
        && zone_class_of(g, ev) == ZoneClass::Enter
        && !gx_state::mutant::on("repl-entering-read-from-zone")
    {
        if !names_cards(e) {
            return entering_ok(g, prog, ch, (f, &fx), (ev, staged));
        }
        return zone_card_ok(g, prog, ch, (f, &fx), (ev, staged));
    }
    // CR 122.6, 614.12: counters a permanent enters with are put on it.
    if let Some(ok) = super::put_counters::entering_ok(g, prog, ch, (f, &fx), (ev, staged)) {
        return ok;
    }
    match affected(ev) {
        Affected::Obj(v) => {
            object_ok(g, prog, ch, (f, &fx), v)
                || card_under_token(g, ev) && under_ok(g, prog, ch, (f, &fx), v)
                || super::drawn::is_about_to(ev) && gone_ok(g, prog, (f, &fx), v)
        }
        _ => false,
    }
}

/// Whether `ev` moves a merged permanent that is a token and has a card among its components, whose cards no
/// replacement sends elsewhere yet (CR 731.3e).
#[inline]
fn card_under_token<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    use gx_state::event::emit::pile::{self, COMP_TOKEN, comp_flags, pile_comp};
    if ev.kind != K::ZoneMove as u8 {
        return false;
    }
    let (r, (piles, free)) = g.regions_piles();
    if !pile::any(piles, free) || ev.gone().is_some() || ev.b & pile::ORIG_DEST != 0 {
        return false;
    }
    let si = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from);
    si.and_then(|si| r.slots.get(si))
        .filter(|s| s.pile != 0 && s.status & gx_state::zone::status::TOKEN != 0)
        .and_then(|s| piles.get(usize::from(s.pile) - 1))
        .is_some_and(|p| {
            (0..usize::from(p.len)).any(|i| comp_flags(pile_comp(p, i)) & COMP_TOKEN == 0)
        })
        // Engine point (CR 731.3e): wrong, a token has no card for such an effect.
        && !gx_state::mutant::on("card-under-a-token-not-replaced")
}

/// Whether entry `i`, about to replace the move `ev`, replaces only that of the cards under a merged token
/// (CR 731.3e). Costs a game without a merged permanent one test a replaced move.
#[inline(always)]
pub(super) fn cards_alone<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    i: usize,
    ev: &Event,
) -> bool {
    let (_, (piles, free)) = g.regions_piles();
    gx_state::event::emit::pile::any(piles, free) && cards_alone_cold(g, prog, (idx, ch), i, ev)
}

#[cold]
#[inline(never)]
fn cards_alone_cold<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    i: usize,
    ev: &Event,
) -> bool {
    card_under_token(g, ev) && !takes_token(g, prog, ch, &idx.entry(i), ev)
}

/// Whether `e` is about the token itself that `ev` moves, and not only about the cards under it.
#[cold]
fn takes_token<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    // With a second destination the cards are not asked about ([`card_under_token`]).
    let alone = ev.with_b(ev.b | gx_state::event::emit::pile::ORIG_DEST);
    super::zone_redirect::affected_ok(g, prog, ch, e, (&alone, &[]))
        .unwrap_or_else(|| super::filters::affected_ok(g, prog, ch, e, (&alone, &[])))
}

/// Whether the cards under the merged token `v` pass `f`, which asks for a card (CR 731.3e).
#[cold]
fn under_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (f, fx): (&pf::Filter, &FilterCx),
    v: u32,
) -> bool {
    let r = g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(v)).map(usize::from);
    let Some((si, entry)) = si.and_then(|si| Some((si, chars::get(ch, si)?))) else {
        return false;
    };
    let mut c = chars::candidate(prog, &entry, v, f, r.slots.get(si));
    c.sig |= 1 << (pf::sig::STATUS + pf::status::CARD);
    pf::test(f, &c, fx)
}

/// The rows as an effect that replaced only the cards of the merged token which `was` moves leaves them: the token
/// and its components that are tokens go where they went, the cards where the row now says (CR 731.3e).
#[cold]
#[inline(never)]
pub(super) fn cards_apart(was: &Event, rows: &mut Rows<'_>) {
    use gx_state::event::emit::pile::with_orig_dest;
    for row in rows.ev.iter_mut().take(rows.n) {
        if row.kind == was.kind && row.a == was.a && row.c() != was.c() {
            *row = row.with_b(with_orig_dest(row.b, row.c())).with_c(was.c());
        }
    }
}

/// Whether `v`, which has left and is about to do a keyword action, passed `f` as it last existed (CR 701.44c).
#[cold]
fn gone_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (f, fx): (&pf::Filter, &FilterCx),
    v: u32,
) -> bool {
    store::resolve(g.regions().slots, ObjRef::from_u32(v)).is_none()
        && crate::act::lki::gone(g, v)
            .is_some_and(|e| pf::test(f, &chars::candidate(prog, &e, v, f, None), fx))
}

/// Whether `e` says that cards *in a zone* can't enter (graveyard or library), so the card is read
/// as it lies in its zone: its front face, with no continuous effect on permanents (CR 712.6a,
/// 101.2, 614.17).
fn names_cards(e: &ReplEntry) -> bool {
    use gx_view::repl_index::{
        class,
        rebound::{FROM_GRAVEYARD, FROM_LIBRARY},
    };
    e.class() == class::CANT
        && matches!(e.qualifier, FROM_GRAVEYARD | FROM_LIBRARY)
        // Engine point (CR 712.6a): wrong, the permanent the card would be is read.
        && !gx_state::mutant::on("zone-ban-reads-the-permanent")
}

/// Whether `ev` entering under a zone-card ban passes `f`: read as the card lies in its zone, face
/// down or not (CR 101.2, 614.17, 712.6a), and for a face-down entry also by its face-down profile
/// alone (so a card that would enter as a face-down creature stays barred while a noncreature card
/// returning face down as a land is not; CR 614.17d, 701.40f, 701.58f).
fn zone_card_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (f, fx): (&pf::Filter, &FilterCx),
    (ev, staged): (&Event, &[Event]),
) -> bool {
    let down = crate::act::entering::face_down_profile(staged, ev);
    // Engine point (CR 101.2, 614.17): wrong, a face-down entry skips reading the card in its zone.
    if !(down.is_some() && gx_state::mutant::on("face-down-zone-ban-skips-card"))
        && let Affected::Obj(v) = affected(ev)
        && object_ok(g, prog, ch, (f, fx), v)
    {
        return true;
    }
    let Some(profile) = down else {
        return false;
    };
    let si = ObjRef::from_u32(ev.a).slot as usize;
    let Some(info) =
        crate::act::entering::grant::entering_info(g, prog, staged, si, ev, Some(profile))
    else {
        return false;
    };
    let entry = info.entry(prog);
    pf::test(f, &chars::candidate(prog, &entry, ev.a, f, None), fx)
}

/// Whether `ev` passes the half of `e`'s union code its recipient is: a player
/// the player code, anything else the object code (CR 614.5).
fn union_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    (player, object): (u16, u16),
    at: (&Event, &[Event]),
) -> bool {
    let affected_filter = match affected(at.0) {
        Affected::Seat(_) => player,
        _ => object,
    };
    let inner = ReplEntry {
        affected_filter,
        ..*e
    };
    super::zone_redirect::affected_ok(g, prog, ch, &inner, at)
        .unwrap_or_else(|| super::filters::affected_ok(g, prog, ch, &inner, at))
}

/// Whether `e`'s conditional replacement row `k` holds now and `ev` passes its
/// inner affected filter (CR 614.1, 615.1, 611.3a).
fn cond_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    k: u16,
    at: (&Event, &[Event]),
) -> bool {
    let Some((cond, inner_affected, you)) = (|| {
        if e.shield != NIL {
            return None;
        }
        let si = slot_of(g, e.source)?;
        let (card, face) = entry_face(g, prog, ch, (e, si))?;
        let (cond, inner) = prog.repl_cond(card, face, k)?;
        Some((cond, inner, you_of(g, ch, e)?))
    })() else {
        return false;
    };
    // Wrong engine (mutant `repl-cond-gate-ignored`): skip the condition gate.
    let later;
    let cond = if at.0.kind == K::Draw as u8 && !at.1.is_empty() {
        later = super::drawn::counted(g, cond, you, at.1);
        &later
    } else {
        cond
    };
    let holds = if cond.kind == gx_prog::spell::cond::CAUSED {
        crate::trigger::cond::caused_view((&mut *g, ch, prog), cond, (you, e.source), at.0)
    } else {
        crate::trigger::cond::holds_view(g, ch, prog, cond, you, e.source)
    };
    if !holds && !gx_state::mutant::on("repl-cond-gate-ignored") {
        return false;
    }
    if program::cond_row(inner_affected).is_some() {
        return false;
    }
    let inner = ReplEntry {
        affected_filter: inner_affected,
        ..*e
    };
    super::zone_redirect::affected_ok(g, prog, ch, &inner, at)
        .unwrap_or_else(|| super::filters::affected_ok(g, prog, ch, &inner, at))
}

/// Whether the object `ev` puts onto the battlefield passes `f` as it would
/// exist there: its printed face (face down: a colourless creature) with the
/// battlefield's effects on it, under the seat that will control it (CR 614.12).
fn entering_ok<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (f, fx): (&pf::Filter, &FilterCx),
    (ev, staged): (&Event, &[Event]),
) -> bool {
    let Some(info) = crate::act::entering::grant::entering_read(g, prog, ch, staged, ev) else {
        return false;
    };
    let entry = info.entry(prog);
    pf::test(f, &chars::candidate(prog, &entry, ev.a, f, None), fx)
}

/// Whether damage source `src` passes `e`'s program source filter, as it is
/// now or, once it has left, as it last existed (CR 113.7a, 608.2h, 609.7).
#[cold]
#[inline(never)]
pub(super) fn source_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    src: u32,
) -> bool {
    let Some(k) = program::row(e.source_filter) else {
        return false;
    };
    let Some((f, fx)) = row(g, prog, ch, e, k) else {
        return false;
    };
    // Wrong engine (scenario mutant `ReplProgramFilterIgnored`): the row is not tested.
    if ignored() {
        return true;
    }
    if let Some(c) = source_mod::departed_chars(g, src) {
        let mut c = chars::candidate(prog, &c, src, f, None);
        as_it_left(g, &mut c, f, src);
        return pf::test(f, &c, &fx);
    }
    if slot_of(g, src).is_none() {
        return source_mod::source_chars(g, ch, src)
            .is_some_and(|c| pf::test(f, &chars::candidate(prog, &c, src, f, None), &fx));
    }
    object_ok(g, prog, ch, (f, &fx), src)
}

/// Fills what `f` asks of damage source `src`, which has left, beside its characteristics: the
/// counters it had and what the turn had done to it as it left (CR 113.7a, 608.2h). Whether it
/// attacked or blocked stands in its characteristics' copy.
fn as_it_left<G: EmitStore + ?Sized>(g: &mut G, c: &mut Candidate, f: &pf::Filter, src: u32) {
    // Engine point (CR 608.2h): wrong, what has left has no counters and no turn behind it.
    if gx_state::mutant::on("left-source-state-lost") {
        return;
    }
    if f.reads_counters() {
        let kind = match f.counter_kind() {
            pf::atom::ANY_COUNTER => 0,
            kind => kind,
        };
        let n = crate::act::lki::held_lki_counters(g, None, src, kind).unwrap_or(0);
        c.counters = i16::try_from(n).unwrap_or(i16::MAX);
    }
    crate::facts::fill_turn_history_obj(c, f, g, None, src);
}

/// Wrong engine (scenario mutant `ReplProgramFilterIgnored`): the row is not tested.
#[inline(never)]
fn ignored() -> bool {
    gx_state::mutant::on("repl-program-filter-ignored")
}

/// The card and face entry `e` of the source in slot `si` is of ([`repl_index::face_of`]).
#[inline]
fn entry_face<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (e, si): (&ReplEntry, usize),
) -> Option<(u16, u8)> {
    let r = g.regions();
    let patches = &*r.patches;
    let slot = r.slots.get(si)?;
    let copies = chars::copies(ch.ce_orders);
    gx_view::repl_index::face_of(prog, (copies, patches), (slot, ch.chars, si), e)
}

/// The filter row `k` of entry `e`'s card and its context: "you" the entry's
/// controller, the source itself and its entry choices (CR 109.5, 607.2).
fn row<'p, G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &'p dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    k: u16,
) -> Option<(&'p pf::Filter, FilterCx)> {
    if e.shield != NIL {
        return made_row(g, prog, e, k);
    }
    let si = slot_of(g, e.source)?;
    let (card, face) = entry_face(g, prog, ch, (e, si))?;
    let f = prog.repl_filter(card, face, k)?;
    let mut fx = FilterCx {
        controller: you_of(g, ch, e)?,
        source: e.source,
        origin: crate::filter_cx::asked_by(g, f, (0, e.source)),
        ..FilterCx::default()
    };
    if f.reads_chosen() {
        crate::chosen::fill_cx(g, &mut fx);
    }
    // CR 303.4: "enchanted player's" is read off the source as it is.
    // Engine point (CR 301.5a, 614.1a; wrong): it is attached to nothing.
    if f.reads_attached() && !gx_state::mutant::on("source-row-forgets-its-host") {
        fx.attached = crate::trigger::attached_of(g.regions().slots, e.source);
    }
    Some((f, fx))
}

/// The filter row `k` of the routine that made shield row `e` and its context.
/// The entry's `source` is the row's recipient, so "you" is the seat the row
/// keeps and the source the object that made it, which may have left (CR 109.5,
/// 611.2, 609.7).
fn made_row<'p, G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &'p dyn Program,
    e: &ReplEntry,
    k: u16,
) -> Option<(&'p pf::Filter, FilterCx)> {
    let r = g.regions();
    let sh = *r.shields.get(usize::from(e.shield))?;
    let maker = gx_state::event::emit::maker(r.lki, &sh);
    let key = side::key(sh.rider, 0, u8::try_from(k).ok()?);
    let f = prog.side_filter(side::SHIELD_ROW, key)?;
    let mut fx = FilterCx {
        controller: sh.controller(),
        source: maker,
        ..FilterCx::default()
    };
    // "That player" is the one the row keeps (CR 608.2c, 611.2c).
    if f.reads_event_player()
        && let Ok(seat) = u8::try_from(e.source)
    {
        fx.event_player = seat;
    }
    Some((f, fx))
}

/// Whether seat `s` is the player chosen for the source of `e` (CR 607.2d, 800.4a), none when none was. What an
/// effect made has no choice of its own: this is the player its row keeps (CR 611.2c).
fn is_chosen<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, s: u8) -> bool {
    match e.shield {
        NIL => crate::chosen::seat_of(g, 0, e.source) == Some(s),
        _ => e.source == u32::from(s) || no_player(),
    }
}

/// Engine point (CR 608.2c, 611.2c; wrong): the player that the row of an effect keeps is not asked about.
fn no_player() -> bool {
    gx_state::mutant::on("made-row-forgets-its-player")
}

/// Whether live object `v` passes `f` as it is now (its `chars` entry).
fn object_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (f, fx): (&pf::Filter, &FilterCx),
    v: u32,
) -> bool {
    if v < crate::exec::SEAT_LIMIT {
        return false;
    }
    let r = g.regions();
    let Some(si) = store::resolve(r.slots, ObjRef::from_u32(v)).map(usize::from) else {
        return false;
    };
    let Some(entry) = chars::get(ch, si) else {
        return false;
    };
    let slot = r.slots.get(si);
    let mut c: Candidate = chars::candidate(prog, &entry, v, f, slot);
    chars::fill_counters(&mut c, f, r.counter_spill, slot);
    chars::fill_worn(
        &mut c,
        f,
        (ch, prog),
        (r.slots, r.counter_spill),
        (si, fx.controller),
    );
    if f.reads_defender() {
        c.defender = crate::control::combat::defender_code(&r, ch, si, fx.controller, f);
        c.blocked_by = crate::control::combat::blocked_by_bits(&r, f, v, fx, 0);
    }
    chars::fill_family(&mut c, f, (ch.chars_spill, &*r.patches), prog, &entry);
    crate::facts::fill_turn_history_opt(&mut c, f, &r, Some(si));
    // CR 120.3: "dealt damage by this permanent this turn" reads the pair row.
    // Wrong engine (scenario mutant `ReplDamagePairUnfilled`): the pair is never read.
    if !gx_state::mutant::on("repl-damage-pair-unfilled") {
        crate::facts::fill_damage_pair(&mut c, f, &r, fx, v);
    }
    pf::test(f, &c, fx)
}
