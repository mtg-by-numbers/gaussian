//! `gx-compile::routine::reveal_set`: more cards revealed as one set that later instructions
//! read (CR 701.20a, 701.20b, 608.2c).
//!
//! | IR, effect `i` | Ops | CR |
//! |---|---|---|
//! | `Library::RevealMatching { player, filter, count }` | `SET_OP sN, sN, #0`; `rK` = the count, at least 0; loop: none left of `rK` ends; `TAKE_TOP sT, seat, rI` (the one card at the next depth); no card there ends; `REVEAL`; `SET_ADD sN`; `TEST rY, #filter`; `SUB rK, rK, rY` | 701.20a, 107.1b |
//! | `Library::RevealTops { players, n }` | `SET_OP sN, sN, #0`; `FOR_EACH_SEAT`: `TAKE_TOP sT, seat, n` joined to `sN`; then one batch of a `REVEAL` of each card. One player: `TAKE_TOP sN, seat, n` alone | 701.20a, 101.4 |
//! | `Library::RevealAtRandom { player }` | `CHOOSE_RANDOM r, #any, seat` over the hand; `SET_ADD sN, r`; `REVEAL r`; an empty hand leaves an empty set | 701.20a, 701.9b |
//!
//! Each then reads the properties a later `Sum(p, Moved(i))` asks for and records the set
//! (`sacrifice::capture`, `record_this_way_reg`). A count of the set after an instruction that
//! can move cards is taken here, right after the reveal (`look_back`, CR 608.2i). A reveal in a
//! mana ability, in a batch or with no set register to spare refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::library::look::{ONE_ROOT, each_in, reveal_mask};
use super::{
    Compiled, Text, amount, emit_choose_hand_word, filter_ref, mill_this_way, player, sacrifice,
};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::Library;
use gx_ir::value::Value;
use gx_prog::filter::seats;
use gx_prog::op::choose_hand;

/// Compiles the three reveals above; any other instruction is refused.
pub(super) fn line(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::RevealMatching {
            player,
            filter,
            count,
        } => matching(player, filter, count, c, t),
        Library::RevealTops { players, n } => tops(players, n, c, t),
        Library::RevealAtRandom { player, n, random } => at_random(player, n, *random, c, t),
        _ => Err("compile:reveal set".into()),
    }
}

/// Whether `l` reveals cards from the top of one player's library.
pub(super) fn is_tops_of_one(l: &Library) -> bool {
    matches!(
        l,
        Library::RevealTops {
            players: PlayerSet::One(_),
            ..
        }
    )
}

/// Whether `l` is the reveal of the top card of one player's library: a set of one object at most.
pub(super) fn is_top_card(l: &Library) -> bool {
    matches!(
        l,
        Library::RevealTops {
            players: PlayerSet::One(_),
            n: Value::Fixed(1)
        }
    )
}

/// The set register the reveal leaves its cards in, not emptied yet.
fn room(c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    if t.batched {
        return Err(sacrifice::THIS_WAY.into());
    }
    if c.in_mana_ability() {
        return Err("engine:look in a mana ability".into());
    }
    c.library = true;
    sacrifice::free_set(t, "reveal")
}

/// [`room`], emptied.
fn open(c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let set = room(c, t)?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    Ok(set)
}

/// The set is whole: later reads of it.
fn close(set: u8, mark: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    c.regs = c.regs.max(t.next);
    t.next = mark;
    sacrifice::capture(set, true, t)?;
    sacrifice::record_this_way_reg(t, set);
    Ok(())
}

/// `RevealMatching` (module docs).
fn matching(
    who: &PlayerRef,
    filter: &Filter,
    count: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let set = open(c, t)?;
    let one = sacrifice::free_set(t, "reveal")?;
    let found = (*count == Value::Fixed(1) && t.this_way.reads_copy())
        .then(|| t.reg())
        .transpose()?;
    if let Some(freg) = found {
        t.lines.push(format!("LOAD r{freg}, #0"));
    }
    let mark = t.next;
    // Wrong compile (scenario mutant, CR 701.20a): the controller's library.
    let seat = if on("shown-until-your-library") {
        "ctx.controller".to_owned()
    } else {
        player(who, t)?
    };
    let f = filter_ref(c, filter, t)?;
    let n = amount(count, c, t)?;
    let (left, depth, card, yes) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    // Wrong compile (scenario mutant, CR 608.2c): the first match ends the reveal.
    let n = if on("shown-until-stops-at-the-first") {
        "#1"
    } else {
        &n
    };
    t.lines.push(format!("MAX r{left}, {n}, #0"));
    t.lines.push(format!("LOAD r{depth}, #{ONE_ROOT}"));
    t.lines.push(format!("MUL r{depth}, r{depth}, #{ONE_ROOT}"));
    let again = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ADD r{depth}, r{depth}, #1"));
    t.lines.push(format!("TAKE_TOP s{one}, {seat}, r{depth}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("REVEAL r{card}, #{}", reveal_mask()));
    t.lines.push(format!("SET_ADD s{set}, r{card}, #0"));
    t.lines.push(format!("TEST r{yes}, {f}, r{card}"));
    if let Some(freg) = found {
        let skip = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("LOAD r{freg}, r{card}"));
        let after = t.pc();
        t.lines[skip] = format!("JUMP_IF_NOT r{yes}, #{after}");
    }
    t.lines.push(format!("SUB r{left}, r{left}, r{yes}"));
    t.lines.push(format!("JUMP #{again}"));
    let end = t.pc();
    t.lines[again] = format!("JUMP_IF_NOT r{left}, #{end}");
    t.lines[head] = format!("FOR_EACH_IN r{card}, s{one}, #{end}");
    close(set, mark, c, t)?;
    if let Some(freg) = found {
        super::results::leave(t, t.this_way.at, super::results::Place::Card(freg));
    }
    Ok(())
}

/// `ForEachPlayer` over kept seats revealing the top `n` cards of each kept seat's library
/// into one shared revealed set (CR 701.20a, 101.4, 608.2b).
pub(super) fn tops_kept(
    x: &gx_ir::players::ForEach,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let me = PlayerRef::Bound(x.binding);
    let [
        gx_ir::effect::Effect::If {
            cond: gx_ir::flow::Cond::Kept(p),
            then,
            otherwise,
        },
    ] = &x.body[..]
    else {
        return Ok(false);
    };
    let [gx_ir::effect::Effect::Library(l)] = &then[..] else {
        return Ok(false);
    };
    let Library::RevealTops {
        players: PlayerSet::One(q),
        n,
    } = &**l
    else {
        return Ok(false);
    };
    if !otherwise.is_empty() || *p != me || *q != me {
        return Ok(false);
    }
    let m = t.kept_players.ok_or("compile:kept players not found")?;
    let set = open(c, t)?;
    let mark = t.next;
    let n = amount(n, c, t)?;
    let scope = super::seats::code(x.seats);
    let one = sacrifice::free_set(t, "reveal")?;
    let seat = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    let has = super::players::kept::bit_of_seat(m, seat, t)?;
    let skip = super::flow::hole(t);
    t.lines.push(format!("TAKE_TOP s{one}, r{seat}, {n}"));
    t.lines.push(format!("SET_OP s{set}, s{one}, #2"));
    let next = t.pc();
    super::flow::fill(t, skip, format!("JUMP_IF_NOT r{has}, #{next}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{seat}, #{scope}, #{end}");
    let r = t.reg()?;
    each_in(set, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    close(set, mark, c, t)?;
    Ok(true)
}

/// `RevealTops` (module docs).
fn tops(players: &PlayerSet, n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let PlayerSet::One(who) = players {
        return tops_of_one(who, n, c, t);
    }
    let set = open(c, t)?;
    let mark = t.next;
    let n = amount(n, c, t)?;
    let scope = match players {
        // Wrong compile (scenario mutant, CR 101.4): "each player" is each opponent.
        PlayerSet::All if on("shown-tops-of-opponents-only") => seats::OPPONENTS,
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        _ => return Err("engine:reveal tops players".into()),
    };
    let one = sacrifice::free_set(t, "reveal")?;
    let seat = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TAKE_TOP s{one}, r{seat}, {n}"));
    t.lines.push(format!("SET_OP s{set}, s{one}, #2"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_SEAT r{seat}, #{scope}, #{end}");
    let r = t.reg()?;
    each_in(set, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    close(set, mark, c, t)
}

/// `RevealTops` of one player: the set is what `TAKE_TOP` took.
fn tops_of_one(
    who: &PlayerRef,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let set = room(c, t)?;
    let found = (*n == Value::Fixed(1) && t.this_way.reads_copy())
        .then(|| t.reg())
        .transpose()?;
    if let Some(freg) = found {
        t.lines.push(format!("LOAD r{freg}, #0"));
    }
    // Wrong compile (scenario mutant, CR 701.20a, 400.3): the controller's library.
    let seat = if on("reveal-top-of-the-controller") {
        "ctx.controller".to_owned()
    } else {
        player(who, t)?
    };
    let cards = amount(n, c, t)?;
    // Wrong compile (scenario mutant, CR 701.20a): the second card from the top, not the top.
    if on("reveal-top-reads-the-next-card") {
        let k = t.reg()?;
        t.lines.push(format!("LOAD r{k}, #{ONE_ROOT}"));
        t.lines.push(format!("MUL r{k}, r{k}, #{ONE_ROOT}"));
        t.lines.push(format!("ADD r{k}, r{k}, {cards}"));
        t.lines.push(format!("ADD r{k}, r{k}, #1"));
        t.lines.push(format!("TAKE_TOP s{set}, {seat}, r{k}"));
    } else {
        t.lines.push(format!("TAKE_TOP s{set}, {seat}, {cards}"));
    }
    let r = t.reg()?;
    if let Some(freg) = found {
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("REVEAL r{r}, #{}", reveal_mask()));
        t.lines.push(format!("LOAD r{freg}, r{r}"));
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        t.lines[head] = format!("FOR_EACH_IN r{r}, s{set}, #{end}");
    } else {
        each_in(set, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    }
    sacrifice::capture(set, *n != Value::Fixed(1), t)?;
    sacrifice::record_this_way_reg(t, set);
    if let Some(freg) = found {
        super::results::leave(t, t.this_way.at, super::results::Place::Card(freg));
    }
    Ok(())
}

/// `RevealAtRandom` (module docs): 1 random card via `CHOOSE_RANDOM`, or `n` random/chosen
/// cards from `who`'s hand via `CHOOSE_RANDOM`/`CHOOSE_HAND` in `AMONG` mode (CR 701.20a, 701.9b).
fn at_random(
    who: &PlayerRef,
    n: &Value,
    random: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let set = open(c, t)?;
    let mark = t.next;
    // Wrong compile (scenario mutant, CR 701.20a): a card of the controller's hand.
    let seat = if on("shown-at-random-from-your-hand") {
        "ctx.controller".to_owned()
    } else {
        player(who, t)?
    };
    if random && *n == Value::Fixed(1) {
        let any = filter_ref(c, &Filter::Any, t)?;
        let r = t.reg()?;
        t.lines.push(format!("CHOOSE_RANDOM r{r}, {any}, {seat}"));
        t.lines.push(format!("SET_ADD s{set}, r{r}, #0"));
        t.lines.push(format!("REVEAL r{r}, #{}", reveal_mask()));
        return close(set, mark, c, t);
    }
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(*who)),
        filter: Filter::Any,
    };
    mill_this_way::collect_into(&hand, set, c, t)?;
    let k = match n {
        Value::Fixed(v) => {
            let v = u8::try_from(*v)
                .ok()
                .filter(|&v| v < u8::MAX)
                .ok_or("engine:reveal count")?;
            let k = t.reg()?;
            emit_choose_hand_word(k, &seat, v, v, choose_hand::AMONG, c, t);
            k
        }
        v => super::discard::picked::counted((v, false), who, choose_hand::AMONG, c, t)?,
    };
    let op = if random {
        "CHOOSE_RANDOM"
    } else {
        "CHOOSE_HAND"
    };
    t.lines.push(format!("{op} r{set}, #0, r{k}"));
    // Wrong compile (scenario mutant, CR 701.20a): drops the revealed hand cards from the kept set.
    if on("shown-hand-reveal-dropped") {
        t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    }
    let r = t.reg()?;
    each_in(set, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    close(set, mark, c, t)
}
