//! `gx-compile::routine::put_from_hand`: putting cards from a hand onto the
//! battlefield (CR 608.2d, 400.6, 614.1d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutFromHand { filter, upto: 1, tapped }` | `CHOOSE_HAND r0, #f, ctx.controller`; `BATCH_OPEN`; `FOR_EACH_IN r1, s0, #end`; `PUT_ONTO_BATTLEFIELD r1, ctx.controller, #tapped`; `NEXT`; `BATCH_CLOSE` | 608.2d, 400.6, 614.1d |
//! | `ChooseCards { player, set: hand or graveyard, n, upto, to: Some(zone) }` ([`cards`]) | `ADD rK, seat, #word`; `CHOOSE_HAND r0, #f, rK`; `MOVE_SET s0, #zone, #cause`; for `n > 1` into a library (`LibraryTop` / `LibraryBottom`), an ordering loop over `s1` (`SEARCH` with `0x8000`, `SET_OP s1, s0, #3`, `MOVE_SET s0`, then `MOVE_SET s1` for the last card) | 608.2d, 400.3, 609.3, 401.4 |
//! | the same, `to: None` (the battlefield) | `ADD rK, seat, #word`; `CHOOSE_HAND r0, #f, rK`, then the put loop above | 608.2d, 110.2a, 614.1d |
//! | `Move(set, d)` read later as `Moved(i)` (`sacrifice::move_this_way`), `set` one player's hand or graveyard, `d` the top or bottom of a library ([`order_moved`]) | after `MOVE_SET s0`: `SET_OP sK, s0, #1` (the set the read names), then the ordering loop above, each card added back to `sK` as it lands (`SET_OP sK, s0, #2`) | 401.4, 400.7, 608.2c |
//! | the same over the cards exiled with the source (`linked`), the controller choosing | `LINKED_SET sP, #link`; `ADD rK, seat, #word`; `CHOOSE_HAND rP, #f, rK` (set mode), then the move or the put loop | 607.2a, 608.2d |
//!
//! `CHOOSE_HAND` poses an `OBJECT` choice at the chooser's own hand (the
//! `HAND_ZONE` flag, `min` 0, so "you may" may choose none: CR 608.2d) and
//! delivers the pick into set register `s0`. The put is one batch, so several
//! cards enter together; the entry itself is `PUT_ONTO_BATTLEFIELD`, which
//! stages one `ZoneMove` through `act`, under the ability controller's
//! control (CR 110.2a) and tapped when `tapped` (CR 614.1d: the move carries
//! `enter_face::TAPPED`, so no "becomes tapped" event occurs).
//!
//! When an earlier line already names `s0`, the pick goes to the first set
//! register no line names (`sacrifice::free_set`), so an earlier
//! instruction's set is never overwritten (CR 608.2c).
//!
//! `CHOOSE_HAND`'s seat operand carries a count word above the seat
//! ([`choose_word`]): `n` in bits 8-12, "up to" in bit 13 and "from the
//! graveyard" in bit 14; a word of 0 is the one optional card of a hand. The
//! chosen cards move as one batch (`MOVE_SET`), exiled cards with the exile
//! cause (CR 406.7). Several cards put into a library together are ordered by
//! their owner (CR 401.4): after the initial `MOVE_SET` puts them into the
//! library, a loop over `s1` poses `SEARCH` with the look-choice bit (`0x8000`)
//! to pick one card at a time (without revealing the order) and moves each pick
//! to the top or bottom, then moves the last remaining card. For 0 or 1 moved
//! cards no order choice is posed.
//!
//! Refusals: `engine:put from hand in a mana ability`, `engine:put from hand
//! in a batch` (a suspension would split the batch, D4), `engine:put from
//! hand count` (not exactly one card), and `engine:put from hand beside a set
//! register` from [`free_set`](super::sacrifice::free_set) when every set
//! register is named.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::results::{self, fact};
use super::{
    Compiled, Text, emit_choose_hand_word, filter_ref, mill_this_way, player, resolve_obj,
    sacrifice,
};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseCards, Destination};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::op::{choose_hand, choose_objs};

/// The most cards one `CHOOSE_HAND` picks (bits 8-12 of its seat word).
const CHOOSE_N_MAX: u8 = 31;
/// `SEARCH`'s counts word for picking exactly one card from `s1`: `max = 1`
/// (bits 0-7), `min = 1` (bits 8-14), `SEARCH_LOOK` (bit 15).
const PICK_ONE_FROM_LOOK: u32 = 1 | (1 << 8) | 0x8000;

/// The `MOVE_SET` zone and cause operands of `d` (gx-core `exec::codes`), and
/// whether `n` (0: any number) requires the owner's library-order loop (CR 401.4).
pub(super) fn set_move(
    d: Destination,
    n: u8,
    c: &mut Compiled,
) -> Result<(u16, u8, bool), Refusal> {
    Ok(match d {
        Destination::Hand => (1, 0, false),
        Destination::Graveyard => (3, 0, false),
        Destination::Exile => (5, 3, false),
        // CR 406.3.
        Destination::ExileFaceDown => (5 | super::library::EXILE_FACE_DOWN, 3, false),
        Destination::LibraryTop => {
            c.library = true;
            (0, 0, n != 1)
        }
        Destination::LibraryBottom => {
            c.library = true;
            (256, 0, n != 1)
        }
        _ => return Err("engine:choose cards destination".into()),
    })
}

/// The `MOVE_SET` operands of `x.to`; `None` for the battlefield, attached or not. Cards
/// shuffled into a library go to its top and [`finish_cards`] shuffles it, when `one`: they
/// are one player's.
fn zone_move(
    x: &ChooseCards,
    one: bool,
    c: &mut Compiled,
) -> Result<Option<(u16, u8, bool)>, Refusal> {
    match x.to {
        Some(Destination::BattlefieldAttached(_) | Destination::BattlefieldYours) => Ok(None),
        Some(Destination::LibraryShuffled) if !one => {
            Err("engine:chosen cards shuffled by several owners".into())
        }
        Some(Destination::LibraryShuffled) => {
            c.library = true;
            Ok(Some((0, 0, false)))
        }
        d => d.map(|d| set_move(d, x.n, c)).transpose(),
    }
}

/// Poses the owner's order choice (CR 401.4) over the chosen cards already
/// moved into their library in `s0`: `SEARCH` with `SEARCH_LOOK` (`0x8000`)
/// picks one card at a time from `s1` into `s0` without revealing the order,
/// removes it from `s1`, and moves it to `zone` (top or bottom) until one card
/// remains, then moves that last card. For 0 or 1 moved cards no choice is
/// posed and no extra move runs.
pub(super) fn order_in_library(
    zone: u16,
    cause: u8,
    seat: &str,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    order_kept(zone, (cause, None), seat, k, c, t)
}

/// [`order_in_library`], with `keep` (a set register past `s1`) holding the
/// moved cards throughout: each move to the library end makes a card a new
/// object, whose old slot leaves every set register (CR 400.7), so the loop
/// adds each card back as it lands (`SET_OP sK, s0, #2`).
pub(super) fn order_kept(
    zone: u16,
    (cause, keep): (u8, Option<u8>),
    seat: &str,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let any = filter_ref(c, &Filter::Any, t)?;
    let count = t.reg()?;
    t.lines.push(format!("COUNT_SET r{count}, s0, #0"));
    t.lines.push(format!("LE r{count}, r{count}, #1"));
    let to_end = t.pc();
    t.lines.push(String::new());
    t.lines.push("SET_OP s1, s0, #1".into());
    one_by_one((zone, cause, keep), (&any, seat), (k, count), t);
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(to_end) {
        *l = format!("JUMP_IF r{count}, #{end}");
    }
    Ok(())
}

/// Puts the cards of `s1`, two or more, at `zone` one at a time in the order `seat` picks them (CR
/// 401.4), the last one without a question, and returns where the line for the last one is. `keep` is
/// as in [`order_kept`]; `k` and `count` are free registers. A player who left the game picks none
/// (CR 800.4a): no order is asked of anyone, and the cards still there go together, in no order that
/// a player knows.
///
/// ```text
///        LOAD k, #1 of a look
/// next:  SEARCH k, any, seat       ; the pick, in s0
///        COUNT_SET count, s0
///        JUMP_IF_NOT count, #last  ; nobody picks any more
///        SET_OP s1, s0, #3         ; s1 is the rest
///        MOVE_SET s0, #zone
///        COUNT_SET count, s1
///        LE count, count, #1
///        JUMP_IF count, #last
///        JUMP #next
/// last:  MOVE_SET s1, #zone
/// ```
pub(super) fn one_by_one(
    (zone, cause, keep): (u16, u8, Option<u8>),
    (any, seat): (&str, &str),
    (k, count): (u8, u8),
    t: &mut Text<'_>,
) -> usize {
    // The one place where cards go back, one picked card or the last ones: they are in set `from`
    // before and after these lines, and `count` is free.
    let put = |t: &mut Text<'_>, from: u8| {
        t.lines.push(format!("MOVE_SET s{from}, #{zone}, #{cause}"));
        super::m1p::look::still_known(from, count, false, seat, t);
        if let Some(g) = keep {
            t.lines.push(format!("SET_OP s{g}, s{from}, #2"));
        }
    };
    t.lines.push(format!("LOAD r{k}, #{PICK_ONE_FROM_LOOK}"));
    let next = t.pc();
    t.lines.push(format!("SEARCH r{k}, {any}, {seat}"));
    t.lines.push(format!("COUNT_SET r{count}, s0, #0"));
    let nobody = super::flow::hole(t);
    t.lines.push("SET_OP s1, s0, #3".into());
    put(t, 0);
    t.lines.push(format!("COUNT_SET r{count}, s1, #0"));
    t.lines.push(format!("LE r{count}, r{count}, #1"));
    let one = super::flow::hole(t);
    t.lines.push(format!("JUMP #{next}"));
    let last = t.pc();
    put(t, 1);
    super::flow::fill(t, nobody, format!("JUMP_IF_NOT r{count}, #{last}"));
    super::flow::fill(t, one, format!("JUMP_IF r{count}, #{last}"));
    last
}

/// After `sacrifice::move_this_way` moved `s` to `d` in `s0`: when `s` is one
/// player's hand or graveyard and `d` the top or bottom of a library, the
/// cards arrived together and their owner orders them (CR 401.4). The read of
/// the move is pointed at a set register the loop refills ([`order_kept`]),
/// since the loop leaves only its last card in `s0` ([`order_moved_set`]).
pub(super) fn order_moved(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let owner = match (s, d) {
        (
            ObjSet::Zone {
                zone: Zone::Hand | Zone::Graveyard,
                players: Some(PlayerSet::One(p)),
                ..
            },
            Destination::LibraryTop | Destination::LibraryBottom,
        ) => p,
        _ => return Ok(()),
    };
    if t.this_way.shuffled_next(owner) {
        return Ok(());
    }
    let zone = if d == Destination::LibraryTop { 0 } else { 256 };
    // Scenario mutant: the cards stay in the order they were collected in.
    if crate::toggle::on("library-set-no-order") {
        return Ok(());
    }
    let moved = t.lines.last().and_then(|l| l.strip_prefix("MOVE_SET s"));
    let Some(reg) = moved.and_then(|l| l.split(',').next()?.parse().ok()) else {
        return Ok(());
    };
    let seat = player(owner, t)?;
    let r = t.reg()?;
    order_moved_set(reg, (zone, 0), &seat, r, c, t)
}

/// The owner's order choice (CR 401.4) over the cards a `MOVE_SET s{reg}` just put into a library.
/// The loop works in `s0` and `s1`: what an earlier instruction left there is put aside and back, for
/// a later one may read it (CR 608.2c). Ordering the cards makes each a new object (CR 400.7), so a
/// later read of the move is pointed at a register the loop fills again.
fn order_moved_set(
    reg: u8,
    (zone, cause): (u16, u8),
    seat: &str,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let aside = |t: &mut Text<'_>, i: u8| {
        let to = (2..sacrifice::MAX_SET).find(|&i| i != reg && !sacrifice::names_set(t, i));
        let to = to.ok_or("engine:choose cards beside a set register")?;
        t.lines.push(format!("SET_OP s{to}, s{i}, #1"));
        Ok::<u8, Refusal>(to)
    };
    let keep = match results::has_set_in(t, reg) {
        true if reg < 2 => Some(aside(t, reg)?),
        read => read.then_some(reg),
    };
    let mut parked = Vec::new();
    for i in (0..2).filter(|&i| i != reg) {
        if sacrifice::names_set(t, i) {
            parked.push((i, aside(t, i)?));
        }
    }
    if reg != 0 {
        t.lines.push(format!("SET_OP s0, s{reg}, #1"));
    }
    order_kept(zone, (cause, keep), seat, k, c, t)?;
    for (i, from) in parked {
        t.lines.push(format!("SET_OP s{i}, s{from}, #1"));
    }
    if let Some(kept) = keep {
        results::moved_to(t, reg, kept);
    }
    Ok(())
}

/// Whether `x` puts chosen cards directly onto the battlefield as one instruction
/// (CR 608.2d, 101.2, 614.17), rather than choosing in one instruction and putting under another
/// player's control in the next (`BattlefieldYours`, CR 608.2c).
pub(super) fn enters_battlefield(x: &ChooseCards) -> bool {
    matches!(x.to, None | Some(Destination::BattlefieldAttached(_)))
}

/// Compiles `x`: its player picks cards of their own hand or graveyard and
/// they move (CR 608.2d, 400.3); fewer candidates than `n` are all picked
/// (CR 609.3) unless "up to" lets the chooser stop.
pub(super) fn cards(x: &ChooseCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    cards_into(x, None, enters_battlefield(x), c, t)
}

/// [`cards`], and with `gather` (a set register) the picks are added to that
/// set and nothing moves: "each player chooses" asks every seat first and the
/// caller moves the union at once (CR 101.4). `enter` marks the pick op with
/// `ENTER` when choosing and putting onto the battlefield are one instruction.
pub(super) fn cards_into(
    x: &ChooseCards,
    gather: Option<u8>,
    enter: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // CR 607.2a, 608.2d: a card among those exiled with the source.
    if let Some(picked) = super::linked::picked_mapped(&x.set) {
        return linked(x, picked, (gather, enter), c, t);
    }
    // CR 608.2d, 400.3: a card of a graveyard that is not the chooser's own.
    match (other_yards(x), &x.set) {
        (Some(from), _) => yards(x, from, (gather, None, enter), c, t),
        // CR 608.2c: "another card", none of those an earlier instruction moved.
        (None, ObjSet::Without(all, those)) => {
            let part = super::each_obj::earlier_set(those, c, t)?;
            match &**all {
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(whose),
                    filter,
                } => yards(x, (whose, filter), (gather, Some(part), enter), c, t),
                _ => Err("engine:choose cards set".into()),
            }
        }
        (None, _) => own_cards(x, (gather, enter), c, t),
    }
}

fn own_cards(
    x: &ChooseCards,
    (gather, enter): (Option<u8>, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose cards in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose cards in a batch".into());
    }
    if let ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(from)),
        filter,
    } = &x.set
        && *from != x.player
        && !matches!(from, PlayerRef::Bound(_))
    {
        return other_hand(x, (*from, choose_objs::HAND), filter, (gather, enter), c, t);
    }
    // CR 608.2d, 400.3: "a card from your hand or graveyard" is one pick list.
    if let Some((from, filter)) = hand_or_grave(x) {
        // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
        // the pick list offers the hand and never the graveyard.
        let mode = if crate::toggle::on("choose-hand-or-grave-hand-only") {
            choose_objs::HAND
        } else {
            choose_objs::HAND_GRAVE
        };
        return other_hand(x, (from, mode), filter, (gather, enter), c, t);
    }
    let (zone, filter, milled) = pool(x, t)?;
    let grave = match zone {
        Zone::Hand => false,
        Zone::Graveyard => true,
        _ => return Err("engine:choose cards set".into()),
    };
    if x.n > CHOOSE_N_MAX {
        return Err("engine:choose cards count".into());
    }
    // CR 101.4: "each player" chooses in turn order and then the cards move
    // at once (`players::chosen` gathers the picks); a bare loop of
    // choose-and-move would show each later chooser the earlier moves.
    if matches!(x.player, PlayerRef::Bound(_)) {
        return Err("engine:each player chooses cards".into());
    }
    let to = zone_move(x, gather.is_none(), c)?;
    if gather.is_some() && matches!(to, Some((_, _, true))) {
        return Err("engine:each player orders chosen cards".into());
    }
    let set_reg = pick_reg(milled, matches!(to, Some((_, _, true))), t)?;
    let f = filter_ref(c, &filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Oracle faces"):
    // the chooser's graveyard read as their hand, or one card for any count.
    let grave = grave && !crate::toggle::on("chosen-cards-from-hand");
    let mode = if milled.is_some() && !crate::toggle::on("milled-choice-any-card") {
        choose_hand::SET
    } else {
        [choose_hand::HAND, choose_hand::GRAVE][usize::from(grave)]
    } | if enter { choose_hand::ENTER } else { 0 };
    let (min, max) = bounds(choose_n(x.n), x.upto);
    // CR 101.4b: a player knows which cards of a graveyard those before picked, and not which of a hand (101.4a).
    let mode = match gather {
        Some(all) if mode & !choose_hand::ENTER == choose_hand::GRAVE => {
            choose_hand::after(mode, all)
        }
        _ => mode,
    };
    emit_choose_hand_word(k, &seat, min, max, mode, c, t);
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, r{k}"));
    if let Some(all) = gather {
        t.lines.push(format!("SET_OP s{all}, s{set_reg}, #2"));
        return Ok(());
    }
    finish_cards((set_reg, k), to, x, (&seat, &seat), c, t)
}

fn choose_n(n: u8) -> u8 {
    if crate::toggle::on("chosen-cards-count-one") {
        1
    } else {
        n
    }
}

/// The player and the one filter that both arms of `x.set` share when it is one player's hand
/// and graveyard, in either order (`Union` of two `Zone` sets).
fn hand_or_grave(x: &ChooseCards) -> Option<(PlayerRef, &Filter)> {
    let ObjSet::Union(arms) = &x.set else {
        return None;
    };
    let [
        ObjSet::Zone {
            zone: a,
            players: Some(PlayerSet::One(pa)),
            filter: fa,
        },
        ObjSet::Zone {
            zone: b,
            players: Some(PlayerSet::One(pb)),
            filter: fb,
        },
    ] = arms.as_slice()
    else {
        return None;
    };
    let zones = matches!(
        (a, b),
        (Zone::Hand, Zone::Graveyard) | (Zone::Graveyard, Zone::Hand)
    );
    (zones
        && fa == fb
        && pa == pb
        && ![*pa, x.player]
            .iter()
            .any(|p| matches!(p, PlayerRef::Bound(_))))
    .then_some((*pa, fa))
}

/// The graveyards and filter of `x` when it picks cards that are not only the
/// chooser's own.
fn other_yards(x: &ChooseCards) -> Option<(&PlayerSet, &Filter)> {
    match &x.set {
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(whose),
            filter,
        } if *whose != PlayerSet::One(x.player) => Some((whose, filter)),
        _ => None,
    }
}

/// Compiles [`ChooseCards`] when `x.player` picks cards of the graveyards
/// `whose` names, which are not only their own (CR 608.2d, 400.3, 609.3): the
/// cards that pass the filter are gathered into a set register, and the
/// chooser's one pick list (`CHOOSE_HAND`, set mode) is over that set.
fn yards(
    x: &ChooseCards,
    (whose, filter): (&PlayerSet, &Filter),
    (gather, without, enter): (Option<u8>, Option<u8>, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let bound = |p: &PlayerRef| matches!(p, PlayerRef::Bound(_));
    let named = match whose {
        PlayerSet::One(p) | PlayerSet::Opponents(p) | PlayerSet::OpponentsExcept(p) => bound(p),
        PlayerSet::All => false,
    };
    if named || bound(&x.player) {
        return Err("engine:each player chooses cards".into());
    }
    if x.n > CHOOSE_N_MAX {
        return Err("engine:choose cards count".into());
    }
    let to = zone_move(x, false, c)?;
    if gather.is_some() && matches!(to, Some((_, _, true))) {
        return Err("engine:each player orders chosen cards".into());
    }
    let pool = sacrifice::free_set(t, "choose cards")?;
    t.lines.push(format!("SET_OP s{pool}, s{pool}, #0"));
    // Wrong compile (scenario mutant): only the chooser's own graveyard is read.
    let from = if crate::toggle::on("yards-own-only") {
        PlayerSet::One(x.player)
    } else {
        *whose
    };
    let zone = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(from),
        filter: filter.clone(),
    };
    let mark = t.next;
    super::each_obj(&zone, true, false, t, c, |o| {
        format!("SET_ADD s{pool}, {o}, #0")
    })?;
    if let Some(taken) = without {
        t.lines.push(format!("SET_OP s{pool}, s{taken}, #3"));
    }
    t.release(mark, c);
    // The pool holds the targets the filter names already (`members::tested`).
    let test = super::members::of_targets(filter).map(|x| x.1);
    let f = filter_ref(c, test.as_ref().unwrap_or(filter), t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    let (min, max) = bounds(choose_n(x.n), x.upto);
    let mode = choose_hand::SET | if enter { choose_hand::ENTER } else { 0 };
    emit_choose_hand_word(k, &seat, min, max, mode, c, t);
    t.lines.push(format!("CHOOSE_HAND r{pool}, {f}, r{k}"));
    if let Some(all) = gather {
        t.lines.push(format!("SET_OP s{all}, s{pool}, #2"));
        return Ok(());
    }
    finish_cards((pool, k), to, x, (&seat, &seat), c, t)
}

/// One pick of `Effect::ChooseCardsTogether` ([`super::pick_together`]): the
/// chooser's own graveyard without the cards of `all`, whose pick joins `all`.
pub(super) fn pick_into(
    x: &ChooseCards,
    all: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(whose),
        filter,
    } = &x.set
    else {
        return Err("engine:choose cards set".into());
    };
    // Scoped wrong compile (CR 608.2c): a card already picked is offered again.
    let without = (!crate::toggle::on("cards-picked-together-again")).then_some(all);
    yards(
        x,
        (whose, filter),
        (Some(all), without, enters_battlefield(x)),
        c,
        t,
    )
}

/// The one move of the cards picked into `all`, all going where `x` says.
pub(super) fn move_picked(
    all: u8,
    x: &ChooseCards,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let to = zone_move(x, false, c)?;
    let seat = player(&x.player, t)?;
    // The register is for a library's order alone, which `pick_together` refuses.
    finish_cards((all, 0), to, x, (&seat, &seat), c, t)
}

/// Compiles [`ChooseCards`] over the cards exiled with the source under
/// `link` that pass `filter` (CR 607.2a, 608.2d, 609.3): `LINKED_SET` fills a
/// set register, and the controller's one pick list (`CHOOSE_HAND`, set mode)
/// is over that set, so a card another source exiled is never offered.
fn linked(
    x: &ChooseCards,
    (link, filter): (u8, Filter),
    (gather, enter): (Option<u8>, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose cards in a mana ability".into());
    }
    if t.batched || t.found_live {
        return Err("engine:linked set in a batch".into());
    }
    if gather.is_some() || x.player != PlayerRef::You {
        return Err("engine:linked pick chooser".into());
    }
    if x.n > CHOOSE_N_MAX {
        return Err("engine:choose cards count".into());
    }
    let to = zone_move(x, false, c)?;
    let pool = sacrifice::free_set(t, "choose cards")?;
    t.lines.push(format!("LINKED_SET s{pool}, #{link}"));
    // CR 406.4: nobody may look at the cards, so one is picked at random, and none for what it is.
    let blind = super::linked::picks_blind();
    if blind && (x.upto || filter != Filter::Any) {
        return Err("engine:pick among cards exiled face down".into());
    }
    let f = filter_ref(c, &filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    let (min, max) = bounds(choose_n(x.n), x.upto);
    let enter = if enter { choose_hand::ENTER } else { 0 };
    let (op, mode) = match blind {
        true => ("CHOOSE_RANDOM", choose_hand::AMONG),
        false => ("CHOOSE_HAND", choose_hand::SET | enter),
    };
    emit_choose_hand_word(k, &seat, min, max, mode, c, t);
    t.lines.push(format!("{op} r{pool}, {f}, r{k}"));
    finish_cards((pool, k), to, x, (&seat, &seat), c, t)
}

/// Compiles [`ChooseCards`] when `x.player` picks cards from another player
/// `from`'s hand (`CHOOSE_OBJS` with `choose_objs::HAND`; CR 608.2d, 609.3).
fn other_hand(
    x: &ChooseCards,
    (from, mode): (PlayerRef, u8),
    filter: &Filter,
    (gather, enter): (Option<u8>, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if gather.is_some() || matches!(x.player, PlayerRef::Bound(_)) {
        return Err("engine:each player chooses cards".into());
    }
    if x.n > 127 {
        return Err("engine:choose cards count".into());
    }
    let to = zone_move(x, true, c)?;
    if sacrifice::free_set(t, "choose cards")? != 0 {
        return Err("engine:choose cards beside a set register".into());
    }
    let from_seat = player(&from, t)?;
    let seat = player(&x.player, t)?;
    let f = filter_ref(c, filter, t)?;
    let (min, max) = bounds(choose_n(x.n), x.upto);
    let (shift, base) = (c.words.len(), c.words.len() + 1);
    c.words.push(1u32 << 28);
    let mode = mode | if enter { choose_objs::ENTER } else { 0 };
    c.words.push(choose_objs::pack(min, max, mode));
    let (w, mask) = (t.reg()?, t.reg()?);
    t.lines.push(format!("MUL r{w}, {from_seat}, k@F{shift}"));
    t.lines.push(format!("ADD r{w}, r{w}, {seat}"));
    t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{w}"));
    finish_cards((0, w), to, x, (&seat, &from_seat), c, t)
}

/// Moves the chosen cards in `s{set_reg}` to `to` (or battlefield) and links
/// exiled cards when the face holds a linked-exile reader (CR 607.2a).
fn finish_cards(
    (set_reg, k): (u8, u8),
    to: Option<(u16, u8, bool)>,
    x: &ChooseCards,
    (put_seat, order_seat): (&str, &str),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // CR 110.2a: "under your control" is the ability controller, not the chooser;
    // wrong compile (scenario mutant): the chooser controls what they picked.
    let put_seat = match x.to {
        Some(Destination::BattlefieldYours) if !crate::toggle::on("yours-put-under-chooser") => {
            "ctx.controller"
        }
        _ => put_seat,
    };
    let Some((zone, cause, order)) = to else {
        let host = match x.to {
            Some(Destination::BattlefieldAttached(h)) => Some(resolve_obj(h, t)?),
            _ => None,
        };
        return put_loop((set_reg, x.n == 1), put_seat, (x.tapped, host), c, t);
    };
    results::capture(set_reg, x.n != 1, t)?;
    let lki = t.this_way.lki_flag();
    t.lines.push(format!(
        "MOVE_SET s{set_reg}, #{zone}, #{}",
        u16::from(cause) | lki
    ));
    if !order || t.this_way.read() {
        results::leave(t, t.this_way.at, results::Place::Set(set_reg));
    }
    super::linked::moved_kept(set_reg, zone, t)?;
    // CR 701.24a, 701.24d: the cards' owner shuffles, also when none was chosen.
    if x.to == Some(Destination::LibraryShuffled)
        && !crate::toggle::on("chosen-cards-library-unshuffled")
    {
        t.lines.push(format!("SHUFFLE {order_seat}"));
    }
    let order = order && !t.this_way.shuffled_next(&x.player);
    if order && !crate::toggle::on("chosen-library-no-order") {
        order_moved_set(set_reg, (zone, cause), order_seat, k, c, t)?;
    }
    Ok(())
}

/// Compiles putting up to `upto` cards passing `filter` from hand into `t`.
pub(super) fn line(
    filter: &Filter,
    upto: u8,
    tapped: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:put from hand in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put from hand in a batch".into());
    }
    if upto != 1 {
        return Err("engine:put from hand count".into());
    }
    let set_reg = sacrifice::free_set(t, "put from hand")?;
    let f = filter_ref(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let mark = t.next;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, 0, 1, choose_hand::HAND | choose_hand::ENTER, c, t);
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, r{k}"));
    t.next = mark;
    put_loop((set_reg, true), &seat, (tapped, None), c, t)
}

/// Like [`line`], keeping `s0` free for `COLLECT_NEXT s0` and arming it only
/// inside the taken branch after a card is picked from hand (CR 608.2c, 608.2d).
/// Returns `(chosen_reg, skip_hole)` for the caller to fill with
/// `JUMP_IF_NOT r{chosen_reg}, #{end}`.
pub(super) fn line_collected(
    filter: &Filter,
    upto: u8,
    tapped: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u8, usize), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:put from hand in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put from hand in a batch".into());
    }
    if upto != 1 {
        return Err("engine:put from hand count".into());
    }
    let pick = (1..sacrifice::MAX_SET)
        .find(|&i| !sacrifice::names_set(t, i))
        .ok_or_else(|| "engine:put from hand beside a set register".to_string())?;
    let f = filter_ref(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let mark = t.next;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, 0, 1, choose_hand::HAND | choose_hand::ENTER, c, t);
    t.lines.push(format!("CHOOSE_HAND r{pick}, {f}, r{k}"));
    t.next = mark;
    let chosen = t.reg()?;
    t.lines.push(format!("COUNT_SET r{chosen}, s{pick}, #0"));
    let skip = super::flow::hole(t);
    t.next = mark;
    t.lines.push("COLLECT_NEXT s0".into());
    put_loop((pick, true), &seat, (tapped, None), c, t)?;
    Ok((chosen, skip))
}

/// Puts the cards of set register `set_reg` onto the battlefield under
/// `seat`'s control as one batch, tapped when `tapped` (CR 110.2a, 614.1d), or
/// attached to the object operand `host` as each enters (CR 303.4h, 303.4i). `one`: the
/// set holds at most one card, which a later instruction reads as the permanent it became
/// (CR 608.2c, 400.7).
fn put_loop(
    (set_reg, one): (u8, bool),
    seat: &str,
    (tapped, host): (bool, Option<String>),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let read = one && t.this_way.read();
    let r = t.reg()?;
    if read {
        t.lines.push(format!("LOAD r{r}, #0"));
    }
    let enter = super::entering::take(t);
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // card enters and is never attached.
    let host = host.filter(|_| !crate::toggle::on("choose-cards-attach-dropped"));
    t.lines.push(match host {
        Some(h) => format!("PUT_ATTACHED r{r}, {seat}, {h}"),
        None => format!("PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{}", u8::from(tapped)),
    });
    super::entering::with(&enter, &format!("r{r}"), &mut t.lines);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set_reg}, #{end}");
    }
    if read {
        super::library::read_card(r, Zone::Battlefield, c, t)?;
    }
    Ok(())
}

/// The zone, the filter and, of a set an earlier instruction moved, the register of the cards that
/// `x` picks among.
fn pool(x: &ChooseCards, t: &mut Text<'_>) -> Result<(Zone, Filter, Option<u8>), Refusal> {
    // CR 608.2c: "a creature card from among the cards milled this way".
    let yours = |r: results::Read<'_>| {
        !r.before && x.player == PlayerRef::You && results::facts(r.k, t) & fact::YOURS != 0
    };
    // "One of the cards discarded this way", by whomever.
    let theirs = |r: results::Read<'_>| {
        let f = r.filter_or_any();
        !r.before && x.player == PlayerRef::You && mill_this_way::to_pick_from(r.k, f, t)
    };
    Ok(match (&x.set, results::any(&x.set)) {
        (ObjSet::Zone { zone, filter, .. }, _) => (*zone, filter.clone(), None),
        (_, Some(r)) if yours(r) => (Zone::Graveyard, r.filter_or_any().clone(), Some(r.set(t)?)),
        (_, Some(r)) if theirs(r) => {
            let f = mill_this_way::to_act_on(r.k, r.filter_or_any(), t);
            (Zone::Graveyard, f.unwrap_or(Filter::Any), Some(r.set(t)?))
        }
        (_, Some(r)) if r.before || r.filter.is_some() => return Err(results::THIS_WAY.into()),
        (ObjSet::Held, _) => return Err("engine:held set".into()),
        _ => return Err("engine:choose cards set".into()),
    })
}

/// The set register `CHOOSE_HAND` delivers into: a fresh copy of a milled set
/// (unless library ordering needs `s0` itself), else the first free one.
fn pick_reg(milled: Option<u8>, ordered: bool, t: &mut Text<'_>) -> Result<u8, Refusal> {
    Ok(match milled {
        // Copy into a fresh set register so `CHOOSE_HAND` does not overwrite
        // the mill's set register when a later instruction reads it too.
        Some(reg) if !ordered => {
            let pick = sacrifice::free_set(t, "choose cards")?;
            t.lines.push(format!("SET_OP s{pick}, s{reg}, #1"));
            pick
        }
        Some(reg) => reg,
        None => sacrifice::free_set(t, "choose cards")?,
    })
}

/// The fewest and most cards `CHOOSE_HAND` picks for `n` (CR 609.3).
fn bounds(n: u8, upto: bool) -> (u8, u8) {
    match (n, upto) {
        (0, true) => (0, u8::MAX),
        (0, false) => (0, 1),
        (n, true) => (0, n),
        (n, false) => (n, n),
    }
}
