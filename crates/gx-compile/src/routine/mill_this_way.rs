//! `gx-compile::routine::mill_this_way`: "if a land card was milled this way"
//! (CR 701.17a, 608.2c, 400.7j) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Mill(One(p), n)` effect `i` that a later `MovedWhere(i, f)` reads | `TAKE_TOP sN, seat, n`; `MOVE_SET sN, #(graveyard, in library order), #5`: one batch with cause mill, the top card first as `MILL` does, and `sN` then holds the milled cards that are in a public zone | 701.17a, 701.17c |
//! | `Count(MovedWhere(i, f))` after it | `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `TEST rT, #((graveyard or exile) and f), rO`; `ADD rA, rA, rT`; `NEXT`; the count is `rA` (a milled card exiled instead is found there; "put into a graveyard this way" has the graveyard in `f`, CR 614.6) | 608.2c, 701.17c |
//!
//! | `Count(MovedWhere(i, f))` after a `Move` ("for each creature card exiled this way") | the same loop with `f` alone: the set `MOVE_SET` left holds only the cards that arrived | 608.2c, 400.7j, 614.1a |
//! | `ChooseCards { set: MovedWhere(i, f), to }` after it | `CHOOSE_HAND sN, #f, rK` with the set bit of the count word (candidates: the milled cards in a graveyard or in exile that pass `f`; the picks replace `sN`); `MOVE_SET sN, #zone, #cause` (`put_from_hand::cards`) | 608.2c, 608.2d, 701.17a |
//!
//! | `Count`, `Sum` or `Most` of `MovedBefore(i, f)` | `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; per test of `f`, `GET rV, rO, #(code \| MOVED_LKI)`; `EQ rV, rV, want` (the controller, or a card type bit `LKI_TYPE + t` equal to 1 or 0), or `TEST rV, #nontoken, rO` on the member now; `JUMP_IF_NOT` past it for each but a count's last; then the fold | 608.2h, 111.7 |
//! | `ForEach` whose body is the bound player's `Mill` alone, or that under `Kept` ([`each_own`]) | one batch over the seats, each with its own number; a number that is no constant is first tested for every seat (`LE`, `MUL`), and one over 80 leaves a batch to each player | 101.4, 701.17a |
//!
//! A move over a discard's set skips a card a replacement put into a library: a later part finds a card only in a public zone (CR 400.7j), while a count or a test still reads it (CR 701.9c).
//!
//! `MovedWhere` anywhere but a count or a choice by the controller of cards they milled, a mill of several players, one in a
//! batch, and a count of a mill that left no set register refuse
//! `compile:this way set`: limitations of this compile, not rules.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::flow::{self, fill, hole};
use super::m1p::look;
use super::results::{self, Place, fact};
use super::{Compiled, Text, amount, dest, filter_ref, player, players, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Effect, KEPT};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::ForEach;
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};

/// `MOVE_SET`'s zone operand: the graveyard (3), cards moved in library order
/// (`gx-core::exec::position::IN_LIBRARY_ORDER`, bit 4 of the position byte).
const GRAVEYARD_IN_ORDER: u16 = 0x10 << 8 | 3;
/// `MOVE_SET`'s cause operand: `Cause::Mill` (`gx-state::zone`).
const MILL: u8 = 5;

/// The most cards each of several players mills in one batch. A batch stages half a row for each object of
/// the game (`gx-state::scratch`), 80 for each seat in every layout.
const AT_ONCE: i64 = 80;

/// The mill of `n` cards by each of several players, whose text `each` writes: one batch, for they mill at
/// the same time (CR 101.4, 701.17a), or one for each player (its argument true) where `n` is over
/// [`AT_ONCE`]. An `n` the game gives is tested as the routine runs.
pub(super) fn at_once(
    n: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
    each: impl Fn(bool, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 101.4): a batch for each player.
    if crate::toggle::on("each-player-mills-in-turn") {
        return each(true, t);
    }
    if let Some(k) = n.strip_prefix('#').and_then(|k| k.parse::<i64>().ok()) {
        return each(k > AT_ONCE, t);
    }
    let few = t.reg()?;
    t.lines.push(format!("LE r{few}, {n}, #{AT_ONCE}"));
    at_once_if(few, c, t, |split, _, t| each(split, t))
}

/// `each` in one batch where the register `few` is 1, else for each player on its own (its argument true).
fn at_once_if(
    few: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
    each: impl Fn(bool, &mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    at_once_if_by(
        few,
        crate::toggle::on("each-player-mills-in-turn"),
        c,
        t,
        each,
    )
}

/// [`at_once_if`], forcing the split loop when `force` is true (a test-only wrong compile).
fn at_once_if_by(
    few: u8,
    force: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
    each: impl Fn(bool, &mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    if force {
        return each(true, c, t);
    }
    let many = hole(t);
    let mark = t.next;
    each(false, c, t)?;
    t.release(mark, c);
    let done = hole(t);
    let at = t.pc();
    fill(t, many, format!("JUMP_IF_NOT r{few}, #{at}"));
    each(true, c, t)?;
    t.release(mark, c);
    let end = t.pc();
    fill(t, done, format!("JUMP #{end}"));
    Ok(())
}

/// The single per-player action of a loop that [`each_own`] combines into one event batch.
enum Sole<'a> {
    Mill(&'a Value),
    ExileTop { n: &'a Value, to: u16 },
    ExileUntil(&'a gx_ir::library::ExileStop),
    RevealUntilGrave(&'a Filter),
}

/// The one action on a loop's own player that is all of its body, for every player or for those in
/// the kept set ("any number of target players each mill"). A loop that does anything else for a
/// player keeps its order (CR 608.2c).
fn sole(x: &ForEach) -> Option<(Option<&Cond>, Sole<'_>)> {
    use gx_ir::library::{Dest, Library, Rest};
    let (only, steps) = match &x.body[..] {
        [
            Effect::If {
                cond,
                then,
                otherwise,
            },
        ] if otherwise.is_empty() => match cond {
            Cond::Kept(_) => (Some(cond), &then[..]),
            _ => return None,
        },
        body => (None, body),
    };
    let kind = match steps {
        [Effect::Mill(PlayerSet::One(PlayerRef::Bound(b)), n)] if *b == x.binding => Sole::Mill(n),
        [Effect::Library(l)] => match &**l {
            Library::ExileTop {
                player: PlayerRef::Bound(b),
                n,
            } if *b == x.binding => Sole::ExileTop {
                n,
                to: super::library::EXILE_IN_ORDER,
            },
            Library::ExileTopFaceDown {
                player: PlayerRef::Bound(b),
                n,
            } if *b == x.binding => Sole::ExileTop {
                n,
                to: super::library::EXILE_IN_ORDER | super::library::EXILE_FACE_DOWN,
            },
            Library::ExileUntil {
                player: PlayerRef::Bound(b),
                stop,
                found: None,
                rest: None,
            } if *b == x.binding => Sole::ExileUntil(stop),
            Library::RevealUntilRest {
                player: PlayerRef::Bound(b),
                filter,
                to: Dest::Zone(Destination::Graveyard),
                rest: Rest::Graveyard,
                cast_free: None,
                into: 0,
            } if *b == x.binding => Sole::RevealUntilGrave(filter),
            _ => return None,
        },
        _ => return None,
    };
    Some((only, kind))
}

/// "Each player mills half their library", "target players each mill two cards", and the same
/// single-batch form for multi-player top-card exile, exile-until, and reveal-until-graveyard
/// (CR 101.4, 701.17a, 406.1, 701.20a). `Ok(false)` for any other loop.
pub(super) fn each_own(
    x: &ForEach,
    code: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let Some((only, kind)) = sole(x) else {
        return Ok(false);
    };
    // These two leave the set of what every player's pass moved.
    let leaves = matches!(kind, Sole::ExileTop { .. } | Sole::ExileUntil(_));
    if t.batched || (t.this_way.read() && !leaves) {
        return Ok(false);
    }
    match kind {
        Sole::Mill(n) => {
            c.library = true;
            each_mill((x.binding, code, only, n), c, t)?;
        }
        Sole::ExileTop { n, to } => {
            if c.in_mana_ability() {
                return Err("engine:exile top in a mana ability".into());
            }
            if let Value::Fixed(k) = n
                && (*k < 0 || *k > i16::MAX.into())
            {
                return Err("engine:exile top amount".into());
            }
            if matches!(n, Value::Fixed(1)) && format!("{:?}", t.effects).contains("Exiled(") {
                return Err("engine:exile top ref in a loop".into());
            }
            c.library = true;
            each_exile_top((x.binding, code, only, n), to, c, t)?;
        }
        Sole::ExileUntil(stop) => {
            if c.in_mana_ability() {
                return Err("engine:look in a mana ability".into());
            }
            c.library = true;
            each_until((x.binding, code, only), Ok(stop), c, t)?;
        }
        Sole::RevealUntilGrave(filter) => {
            super::library::look::guard(&PlayerRef::You, c, t)?;
            t.look_used = true;
            c.library = true;
            each_until((x.binding, code, only), Err(filter), c, t)?;
        }
    }
    Ok(true)
}

/// One batch of mills across all looped seats, or one per seat above [`AT_ONCE`].
fn each_mill(
    own: (u8, u16, Option<&Cond>, &Value),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mill = |s: u8, n: &str| format!("MILL r{s}, {n}");
    if let Value::Fixed(k) = own.3 {
        let split = i64::from(*k) > AT_ONCE || crate::toggle::on("each-player-mills-in-turn");
        return own_loop(own, split, c, t, |s, n, _| Ok(vec![mill(s, n)]));
    }
    let mark = t.next;
    let few = t.reg()?;
    t.lines.push(format!("LOAD r{few}, #1"));
    own_loop(own, true, c, t, |_, n, t| {
        let r = t.reg()?;
        Ok(vec![
            format!("LE r{r}, {n}, #{AT_ONCE}"),
            format!("MUL r{few}, r{few}, r{r}"),
        ])
    })?;
    at_once_if(few, c, t, |split, c, t| {
        own_loop(own, split, c, t, |s, n, _| Ok(vec![mill(s, n)]))
    })?;
    t.release(mark, c);
    Ok(())
}

/// One `MOVE_SET` batch of top-card exiles across all looped seats, or one per seat above `cap`.
/// Face-down exile stages three events per card (`ZoneMove`, `TurnFaceDown`, `Conceal`).
fn each_exile_top(
    own: (u8, u16, Option<&Cond>, &Value),
    to: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let cap = if to & super::library::EXILE_FACE_DOWN != 0 {
        AT_ONCE / 3
    } else {
        AT_ONCE
    };
    let all = sacrifice::free_set(t, "exile top")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let tmp = sacrifice::free_set(t, "exile top")?;
    let exile = super::library::EXILE;
    let act = |split: bool, c: &mut Compiled, t: &mut Text<'_>| {
        own_loop(own, true, c, t, |s, n, _| {
            let mut v = vec![format!("TAKE_TOP s{tmp}, r{s}, {n}")];
            if split {
                v.push(format!("MOVE_SET s{tmp}, #{to}, #{exile}"));
            }
            v.push(format!("SET_OP s{all}, s{tmp}, #2"));
            Ok(v)
        })?;
        if !split {
            t.lines.push(format!("MOVE_SET s{all}, #{to}, #{exile}"));
        }
        Ok(())
    };
    let force = crate::toggle::on("each-player-exiles-in-turn");
    if let Value::Fixed(k) = own.3 {
        act(i64::from(*k) > cap || force, c, t)?;
    } else {
        let mark = t.next;
        let few = t.reg()?;
        t.lines.push(format!("LOAD r{few}, #1"));
        own_loop(own, true, c, t, |_, n, t| {
            let r = t.reg()?;
            Ok(vec![
                format!("LE r{r}, {n}, #{cap}"),
                format!("MUL r{few}, r{few}, r{r}"),
            ])
        })?;
        at_once_if_by(few, force, c, t, act)?;
        t.release(mark, c);
    }
    results::leave(t, t.this_way.at, Place::Set(all));
    results::capture(all, true, t)?;
    super::linked::moved(all, to, t)
}

/// Scans every looped seat's library from the top (without moving cards) into one set, then moves
/// all collected cards in one `MOVE_SET` batch (or one per seat above [`AT_ONCE`]).
fn each_until(
    (binding, code, only): (u8, u16, Option<&Cond>),
    stop: Result<&gx_ir::library::ExileStop, &Filter>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (exile, to, cause) = match stop {
        Ok(_) => (true, super::library::EXILE_IN_ORDER, super::library::EXILE),
        Err(_) => (false, GRAVEYARD_IN_ORDER, 0u8),
    };
    let all = sacrifice::free_set(t, "each player")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let top = sacrifice::free_set(t, "each player")?;
    let mark = t.next;
    let s = t.reg()?;
    let head = hole(t);
    // Wrong compile (scenario mutant, CR 101.4): what the players before exiled is forgotten.
    if crate::toggle::on("each-exile-of-the-last-player") {
        t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    }
    let past = kept_jump(only, binding, s, c, t)?;
    let f = match stop {
        Ok(gx_ir::library::ExileStop::Found(f)) | Err(f) => {
            Some(super::operand::filter_ref_regs_with(c, f, t, None)?)
        }
        Ok(gx_ir::library::ExileStop::ManaValue(_)) => None,
        Ok(gx_ir::library::ExileStop::FoundMany(..) | gx_ir::library::ExileStop::Asked) => {
            return Err("engine:exile until asked for each player".into());
        }
    };
    let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    let one = super::library::look::ONE_ROOT;
    t.lines.push(format!("LOAD r{i}, #{one}"));
    t.lines.push(format!("MUL r{i}, r{i}, #{one}"));
    let sum = match stop {
        Ok(gx_ir::library::ExileStop::ManaValue(n)) => {
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, #0"));
            Some((r, *n))
        }
        _ => None,
    };
    let again = t.pc();
    t.lines.push(format!("ADD r{i}, r{i}, #1"));
    t.lines.push(format!("TAKE_TOP s{top}, r{s}, r{i}"));
    let in_head = hole(t);
    if !exile {
        t.lines.push(format!(
            "REVEAL r{o}, #{}",
            super::library::look::reveal_mask()
        ));
    }
    super::m1p::reveal::stops(f.as_deref(), sum, (yes, o), t)?;
    t.lines.push(format!("SET_ADD s{all}, r{o}, #0"));
    t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    let next = t.pc();
    fill(t, in_head, format!("FOR_EACH_IN r{o}, s{top}, #{next}"));
    if let Some((d, at)) = past {
        fill(t, at, format!("JUMP_IF_NOT {d}, #{next}"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let scanned = t.pc();
    fill(t, head, format!("FOR_EACH_SEAT r{s}, #{code}, #{scanned}"));
    t.release(mark, c);
    let few = t.reg()?;
    t.lines.push(format!("COUNT_SET r{few}, s{all}, #0"));
    t.lines.push(format!("LE r{few}, r{few}, #{AT_ONCE}"));
    let force = crate::toggle::on("each-player-exiles-in-turn");
    at_once_if_by(few, force, c, t, |split, c, t| {
        if !split {
            t.lines.push(format!("MOVE_SET s{all}, #{to}, #{cause}"));
            return if exile {
                super::linked::moved(all, to, t)
            } else {
                Ok(())
            };
        }
        split_move_by_owner((all, top), code, (to, cause, exile), c, t)
    })?;
    t.release(mark, c);
    if exile && t.this_way.read() {
        results::leave(t, t.this_way.at, Place::Set(all));
        results::capture(all, true, t)?;
    }
    Ok(())
}

/// Moves the cards collected in `s{all}` one seat batch at a time (CR 101.4 fallback when total > [`AT_ONCE`]).
fn split_move_by_owner(
    (all, tmp): (u8, u8),
    code: u16,
    (to, cause, exile): (u16, u8, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    // A later instruction reads the cards as the objects they became (CR 400.7).
    let gone = match exile && t.this_way.read() {
        true => Some(sacrifice::free_set(t, "each player")?),
        false => None,
    };
    if let Some(g) = gone {
        t.lines.push(format!("SET_OP s{g}, s{g}, #0"));
    }
    let (s, o, own) = (t.reg()?, t.reg()?, t.reg()?);
    let head = hole(t);
    t.lines.push(format!("SET_OP s{tmp}, s{tmp}, #0"));
    let in_head = hole(t);
    t.lines.push(format!("GET r{own}, r{o}, #{}", prop::OWNER));
    t.lines.push(format!("EQ r{own}, r{own}, r{s}"));
    let skip = hole(t);
    t.lines.push(format!("SET_ADD s{tmp}, r{o}, #0"));
    let in_next = t.pc();
    fill(t, skip, format!("JUMP_IF_NOT r{own}, #{in_next}"));
    t.lines.push(format!("NEXT #{in_head}"));
    let move_at = t.pc();
    fill(t, in_head, format!("FOR_EACH_IN r{o}, s{all}, #{move_at}"));
    t.lines.push(format!("MOVE_SET s{tmp}, #{to}, #{cause}"));
    if exile {
        super::linked::moved(tmp, to, t)?;
    }
    if let Some(g) = gone {
        t.lines.push(format!("SET_OP s{g}, s{tmp}, #2"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let out = t.pc();
    fill(t, head, format!("FOR_EACH_SEAT r{s}, #{code}, #{out}"));
    if let Some(g) = gone {
        t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
        t.lines.push(format!("SET_OP s{all}, s{g}, #2"));
    }
    t.release(mark, c);
    Ok(())
}

/// The test and hole to skip a seat that does not pass `only`, when present.
fn kept_jump(
    only: Option<&Cond>,
    binding: u8,
    s: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(String, usize)>, Refusal> {
    match only {
        Some(k) => {
            let d = flow::test(&players::cond(k, binding, s), c, t)?;
            Ok(Some((d, hole(t))))
        }
        None => Ok(None),
    }
}

/// The lines of `act` for each player of the loop `(binding, seats, only, n)`, given the player's register
/// and number: one batch unless `split`.
fn own_loop(
    (binding, code, only, n): (u8, u16, Option<&Cond>, &Value),
    split: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
    act: impl Fn(u8, &str, &mut Text<'_>) -> Result<Vec<String>, Refusal>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let s = t.reg()?;
    if !split {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = hole(t);
    let past = kept_jump(only, binding, s, c, t)?;
    let n = amount(&players::number(n, binding, s), c, t)?;
    let lines = act(s, &n, t)?;
    t.lines.extend(lines);
    let next = t.pc();
    if let Some((d, at)) = past {
        fill(t, at, format!("JUMP_IF_NOT {d}, #{next}"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(t, head, format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"));
    if !split {
        t.lines.push("BATCH_CLOSE".into());
    }
    t.release(mark, c);
    Ok(())
}

/// Compiles `Mill(p, n)` that a later `MovedWhere` reads: the top cards go to
/// a set register, then to the graveyard as one batch that collects them
/// (CR 400.7j), each in the public zone it went to (CR 701.17c).
pub(super) fn line(
    p: &PlayerSet,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    emit(p, n, None, c, t)
}

/// [`line`]; for a mill of one player, `count` is a register that gets how many cards it takes from
/// the library, fewer than `n` from a shorter one (CR 701.17b). A card that a replacement moves
/// elsewhere, a hidden zone too, was milled all the same (CR 701.17c), so it counts.
pub(super) fn emit(
    p: &PlayerSet,
    n: &Value,
    count: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err(results::THIS_WAY.into());
    }
    match p {
        PlayerSet::One(who) => {
            c.library = true;
            let reg = sacrifice::free_set(t, "mill")?;
            let seat = player(who, t)?;
            let n = amount(n, c, t)?;
            t.lines.push(format!("TAKE_TOP s{reg}, {seat}, {n}"));
            if let Some(r) = count {
                t.lines.push(format!("COUNT_SET r{r}, s{reg}, #0"));
            }
            t.lines
                .push(format!("MOVE_SET s{reg}, #{GRAVEYARD_IN_ORDER}, #{MILL}"));
            results::record_this_way(t);
            let bits = fact::MILLED
                | if *who == PlayerRef::You {
                    fact::YOURS
                } else {
                    0
                };
            results::note(t, bits);
            Ok(())
        }
        PlayerSet::All | PlayerSet::Opponents(PlayerRef::You) => {
            c.library = true;
            let reg = sacrifice::free_set(t, "mill")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            let tmp = sacrifice::free_set(t, "mill")?;
            let n = amount(n, c, t)?;
            let scope = if matches!(p, PlayerSet::All) {
                seats::ALL
            } else {
                seats::OPPONENTS
            };
            let seat = t.reg()?;
            at_once(&n, c, t, |split, t| {
                let mill = |s: u8| format!("MOVE_SET s{s}, #{GRAVEYARD_IN_ORDER}, #{MILL}");
                let head = t.pc();
                t.lines.push(String::new());
                t.lines.push(format!("TAKE_TOP s{tmp}, r{seat}, {n}"));
                if split {
                    t.lines.push(mill(tmp));
                }
                t.lines.push(format!("SET_OP s{reg}, s{tmp}, #2"));
                t.lines.push(format!("NEXT #{head}"));
                let end = t.pc();
                if let Some(l) = t.lines.get_mut(head) {
                    *l = format!("FOR_EACH_SEAT r{seat}, #{scope}, #{end}");
                }
                if !split {
                    t.lines.push(mill(reg));
                }
                Ok(())
            })?;
            results::leave(t, t.this_way.at, Place::Set(reg));
            results::note(t, fact::MILLED);
            Ok(())
        }
        _ => Err(results::THIS_WAY.into()),
    }
}

/// Where a read of effect `k`'s set finds its cards: a milled card in the
/// public zone it went to from the library (CR 701.17c), and not one an
/// instruction since put into a hand. `None` tests no zone: a discard's
/// card a replacement sent elsewhere was still discarded (CR 701.9c).
fn found_in(k: u8, t: &Text<'_>) -> Option<Filter> {
    let on = crate::toggle::on;
    let grave = Filter::Zone(Zone::Graveyard);
    let f = results::facts(k, t);
    if f & fact::MILLED == 0 {
        None
    } else if f & fact::DISCARDED != 0 {
        on("discard-this-way-reads-graveyard").then_some(grave)
    } else if on("milled-found-in-graveyard-only") {
        // Test-only wrong compile (CR 701.17c).
        Some(grave)
    } else {
        Some(Filter::AnyOf(vec![grave, Filter::Zone(Zone::Exile)]))
    }
}

/// `f` over the cards of effect `k`'s set where a read finds them
/// ([`found_in`]). An `f` that names the graveyard ("put into a
/// graveyard this way", CR 614.6) says it already.
fn found(k: u8, f: &Filter, t: &Text<'_>) -> Option<Filter> {
    let named = matches!(f, Filter::AllOf(v) if v.first() == Some(&Filter::Zone(Zone::Graveyard)));
    let zone = found_in(k, t).filter(|_| !named)?;
    Some(Filter::AllOf(vec![zone, f.clone()]))
}

/// `f` without its test "owned" or "controlled by the loop's player", and what is read of a member
/// ([`prop::OWNER`], [`prop::CONTROLLER`]) to be that player's seat register: a filter's words read a
/// target of the stack object, never a register of the routine.
fn of_loops_player(f: &Filter, t: &Text<'_>) -> (Option<(u8, u8, bool)>, Filter) {
    let looped = |x: &Filter| {
        let (whose, r, inv) = match x {
            Filter::Owner(Relation::TargetPlayer(r)) => (prop::OWNER, *r, false),
            Filter::Controller(Relation::TargetPlayer(r)) => (prop::CONTROLLER, *r, false),
            Filter::Not(inner) => match &**inner {
                Filter::Owner(Relation::TargetPlayer(r)) => (prop::OWNER, *r, true),
                _ => return None,
            },
            _ => return None,
        };
        t.bound.iter().any(|b| b.1 == r).then_some((whose, r, inv))
    };
    match f {
        Filter::AllOf(v) => {
            let flat = v.iter().flat_map(|x| match x {
                Filter::AllOf(inner) => &inner[..],
                x => std::slice::from_ref(x),
            });
            let (whose, rest): (Vec<_>, Vec<_>) = flat.partition(|x| looped(x).is_some());
            (
                whose.first().and_then(|x| looped(x)),
                Filter::AllOf(rest.into_iter().cloned().collect()),
            )
        }
        x => looped(x).map_or_else(|| (None, x.clone()), |r| (Some(r), Filter::Any)),
    }
}

/// `Count(MovedWhere(k, f))`: how many of the cards effect `k` milled pass `f`.
pub(super) fn count(
    k: u8,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    // A look that took cards: `MovedWhere` is the cards it took (CR 701.20a),
    // recorded at `TAKEN + k`. Test-only wrong compile (CR 608.2c): the count
    // reads the rest of the look.
    let took = results::has_set(results::TAKEN + usize::from(k), t);
    let reg = if took && !crate::toggle::on("look-taken-reads-rest") {
        results::moved_reg(k + results::TAKEN as u8, t)?
    } else {
        // A batch opened since the move holds none of it back: the set is final
        // (`create that many tokens` for each player, CR 101.4).
        let closed = results::batched_since(usize::from(k), t);
        results::set_at(usize::from(k), closed, t)?
    };
    // Test-only wrong compile: the card test is dropped, every milled card counts.
    let f = if crate::toggle::on("milled-count-ignores-filter") {
        &Filter::Any
    } else {
        f
    };
    // A mill's test adds the zones its cards are found in; a `MOVE_SET` of a
    // `Move` (`sacrifice::move_this_way`) holds only what arrived, wherever
    // that is (CR 614.1a).
    let (seat, f) = &of_loops_player(f, t);
    let both = found(k, f, t).unwrap_or_else(|| f.clone());
    let f = filter_ref(c, &both, t)?;
    let (acc, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
    if let Some((whose, s, inv)) = seat {
        // CR 108.3, 109.5: whose it is, compared with the loop's seat. A member that
        // moved on is no object now (400.7): its dead register skips the ADD.
        let own = t.reg()?;
        let cmp = if *inv { "NE" } else { "EQ" };
        t.lines.push(format!("GET r{own}, r{o}, #{whose}"));
        t.lines.push(format!("{cmp} r{own}, r{own}, r{s}"));
        let at = t.lines.len();
        t.lines.push(format!("JUMP_IF r{own}, #{}", at + 2));
        t.lines.push(format!("JUMP #{}", at + 3));
    }
    t.lines.push(format!("ADD r{acc}, r{acc}, r{yes}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    // Test-only wrong compile (CR 608.2c): a look that took nothing counts one.
    if took && crate::toggle::on("look-taken-never-none") {
        t.lines.push(format!("MAX r{acc}, r{acc}, #1"));
    }
    Ok(format!("r{acc}"))
}

/// `Move(Moved(k) | MovedWhere(k, f), d)`: moves every card in effect `k`'s
/// recorded set that passes `f` (and is still where it was milled to when effect
/// `k` was a mill) to `d` (CR 400.7, 608.2c, 701.17c).
pub(super) fn move_matching(
    k: u8,
    f: &Filter,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if super::pick::one_pile_shown(k, t.effects) {
        return super::pile::moved(k, f, d, c, t);
    }
    if d == Destination::LibraryBottomRandom {
        // CR 401.4, 400.7, 608.2c: collect the remaining cards and move them
        // to the bottom of their owner's library in a random order (position 4).
        if t.batched {
            return Err(results::THIS_WAY.into());
        }
        let tmp = sacrifice::free_set(t, "move matching")?;
        t.lines.push(format!("SET_OP s{tmp}, s{tmp}, #0"));
        each_moved(k, f, false, c, t, |o| format!("SET_ADD s{tmp}, {o}, #0"))?;
        c.library = true;
        // Wrong compile (mutant `exiled-rest-top-of-library`): put the rest on top.
        let zone = u16::from(!crate::toggle::on("exiled-rest-top-of-library")) * 1024;
        let cause = super::pick::shown(k, d, t);
        t.lines.push(format!("MOVE_SET s{tmp}, #{zone}, #{cause}"));
        return Ok(());
    }
    let bottom = d == Destination::LibraryBottom;
    if (d == Destination::LibraryTop || bottom)
        && (*f == Filter::Zone(Zone::Library) || picks_in_exile(k, f, t)?)
        && !t.batched
        && !crate::toggle::on("shown-rest-stays-on-top")
    {
        // CR 401.4, 400.7, 608.2c: collect the remaining revealed cards, or the cards picked in
        // exile, into `s1` and let the controller order them onto that end of their library.
        let reg = results::moved_reg(k, t)?;
        let dst = if reg == 1 {
            sacrifice::free_set(t, "move matching")?
        } else {
            1
        };
        t.lines.push(format!("SET_OP s{dst}, s{dst}, #0"));
        each_moved(k, f, false, c, t, |o| format!("SET_ADD s{dst}, {o}, #0"))?;
        if dst != 1 {
            t.lines.push(format!("SET_OP s1, s{dst}, #1"));
        }
        c.library = true;
        let zone = if bottom {
            look::LIBRARY_BOTTOM
        } else {
            look::LIBRARY_TOP
        };
        if *f == Filter::Zone(Zone::Exile) {
            // CR 401.4: the picks go there together, and their owner arranges them there.
            t.lines.push(format!("MOVE_SET s1, #{zone}, #0"));
        }
        let shown = super::pick::shown(k, d, t) != 0;
        return look::order_rest(zone, "ctx.controller", shown, c, t);
    }
    let op = dest::move_op(d, c)?;
    let shown = super::pick::shown(k, d, t);
    let op = match op.strip_suffix("#0").filter(|_| shown != 0) {
        Some(op) => format!("{op}#{shown}"),
        None => op,
    };
    each_moved(k, f, !t.batched, c, t, |o| op.replace("{o}", o))
}

/// Whether `f` is "still in exile" of the cards pick `k` took. Those that go to a library are
/// ordered by their owner (CR 401.4), so a pick not limited to its controller's own cards is refused.
fn picks_in_exile(k: u8, f: &Filter, t: &Text<'_>) -> Result<bool, Refusal> {
    if k < KEPT || *f != Filter::Zone(Zone::Exile) {
        return Ok(false);
    }
    fn yours(f: &Filter) -> bool {
        *f == Filter::Owner(Relation::You) || matches!(f, Filter::AllOf(v) if v.iter().any(yours))
    }
    let own = t.effects.iter().any(|e| match e {
        Effect::Pick(x) if x.keep == k => {
            matches!(&x.from, ObjSet::Zone { filter, .. } if yours(filter))
        }
        _ => false,
    });
    own.then_some(true)
        .ok_or_else(|| "engine:library order of picks".into())
}

/// Iterates every member of effect `k`'s recorded set register that passes `f`
/// (and is where a mill's cards are found, [`found`],
/// CR 701.17c; a discard's set is read wherever its cards are, CR 701.9c) and emits `op` on each member. When `wrap`
/// is true, wraps the loop in `BATCH_OPEN` / `BATCH_CLOSE` (CR 400.6, 608.2f).
pub(super) fn each_moved(
    k: u8,
    f: &Filter,
    wrap: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    each_moved_ops(k, f, wrap, c, t, |o, lines| lines.push(op(o)))
}

/// [`each_moved`] with an `op` that may emit several lines per member.
pub(super) fn each_moved_ops(
    k: u8,
    f: &Filter,
    wrap: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let f_bits = results::facts(k, t);
    let milled = f_bits & fact::MILLED != 0;
    // Test-only wrong compile: drop the filter and move every milled card.
    let f = if milled && crate::toggle::on("milled-move-ignores-filter") {
        &Filter::Any
    } else {
        f
    };
    match results::moved_reg(k, t) {
        Ok(reg) => each_in(reg, to_act_on(k, f, t).as_ref(), wrap, c, t, op),
        // CR 608.2c, 400.7: one card a search put or a draw left in a register of its
        // own is read as a set of that one card.
        Err(e) => match results::read(&gx_ir::filter::ObjSet::Moved(k)).and_then(|r| r.card(t)) {
            Some(_) if crate::toggle::on("searched-one-card-moves-nothing") => Ok(()),
            Some(reg) => {
                super::each_obj::one_card(reg, to_act_on(k, f, t).as_ref(), wrap, t, c, op)
            }
            None => Err(e),
        },
    }
}

/// The test of the cards of effect `k`'s set that pass `f` and that a later instruction can move;
/// `None` when it can move each of them. CR 400.7j: a later part of a discard finds a card only in
/// a public zone, so a discarded card a replacement put into a library is not moved on (it was
/// still discarded, CR 701.9c, and is counted and tested).
pub(super) fn to_act_on(k: u8, f: &Filter, t: &Text<'_>) -> Option<Filter> {
    if let Some(found) = found(k, f, t) {
        Some(found)
    } else if results::facts(k, t) & fact::DISCARDED != 0 {
        Some(Filter::AllOf(vec![
            Filter::Not(Box::new(Filter::Zone(Zone::Library))),
            f.clone(),
        ]))
    } else {
        (*f != Filter::Any).then(|| f.clone())
    }
}

/// Whether what effect `k` moved is cards a player can pick among by `f`: it milled or discarded
/// them, or `f` names the graveyard they went to (CR 400.7j).
pub(super) fn to_pick_from(k: u8, f: &Filter, t: &Text<'_>) -> bool {
    results::facts(k, t) & fact::MILLED != 0
        || matches!(f, Filter::AllOf(v) if v.first() == Some(&Filter::Zone(Zone::Graveyard)))
}

/// Runs `op` for each object of set register `reg` that passes `f`, in one batch of its own
/// when `wrap`.
pub(super) fn each_in(
    reg: u8,
    f: Option<&Filter>,
    wrap: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let mark = t.next;
    // Whose they are of a loop's players is no word of a filter ([`of_loops_player`]).
    let (seat, f) = match f.map(|f| of_loops_player(f, t)) {
        Some((seat, f)) => (seat, Some(f)),
        None => (None, None),
    };
    let flt = f.map(|f| filter_ref(c, &f, t)).transpose()?;
    // Wrong compile (scenario mutant `LoopOffersEveryPlayersCards`, CR 108.3).
    let seat = seat.filter(|_| !crate::toggle::on("loop-offers-every-players-cards"));
    let o = t.reg()?;
    let yes = if flt.is_some() { Some(t.reg()?) } else { None };
    // CR 701.24a: a shuffled pile is taken one member at random at a time out of a copy of its set.
    // Wrong compile (scenario mutant): the pile comes back in the order of the old places.
    let random =
        core::mem::take(&mut t.this_way.random) && !crate::toggle::on("pile-is-not-shuffled");
    let pile = if random {
        if !wrap {
            return Err("compile:shuffled pile".into());
        }
        let s = super::sacrifice::free_set(t, "shuffled pile")?;
        t.lines.push(format!("SET_OP s{s}, s{reg}, #1"));
        Some(s)
    } else {
        None
    };
    if wrap {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    let skip = if let (Some(flt), Some(yes)) = (&flt, yes) {
        t.lines.push(format!("TEST r{yes}, {flt}, r{o}"));
        let at = t.pc();
        t.lines.push(String::new());
        Some((at, yes))
    } else {
        None
    };
    // CR 108.3: whose it is, compared with the loop's player.
    let other = match seat {
        Some((whose, s, inv)) => {
            let own = t.reg()?;
            let cmp = if inv { "NE" } else { "EQ" };
            t.lines.push(format!("GET r{own}, r{o}, #{whose}"));
            t.lines.push(format!("{cmp} r{own}, r{own}, r{s}"));
            Some((hole(t), own))
        }
        None => None,
    };
    op(&format!("r{o}"), &mut t.lines);
    let next = t.pc();
    // The random head takes what it loads out of the set, so it is its own next.
    t.lines.push(match pile {
        Some(_) => format!("JUMP #{head}"),
        None => format!("NEXT #{head}"),
    });
    let end = t.pc();
    if wrap {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = match pile {
            Some(s) => format!(
                "FOR_EACH_IN r{o}, #{}, #{end}",
                gx_prog::op::RANDOM_ORDER | u16::from(s)
            ),
            None => format!("FOR_EACH_IN r{o}, s{reg}, #{end}"),
        };
    }
    if let Some((at, yes)) = skip
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    if let Some((at, own)) = other {
        fill(t, at, format!("JUMP_IF_NOT r{own}, #{next}"));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Collects every object of `s` into set register `reg` via `SET_ADD` for a
/// `Move` whose moved set a later instruction reads (CR 608.2c, 608.2f).
pub(crate) fn collect_into(
    s: &ObjSet,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some((k, f)) = results::as_set(s, t) {
        return each_moved(k, f, false, c, t, |o| format!("SET_ADD s{reg}, {o}, #0"));
    }
    if let Some(cards) = super::follow::both_cards(s, t)? {
        super::follow::each_card(&cards, t, |o, lines| {
            lines.push(format!("SET_ADD s{reg}, {o}, #0"));
        });
        return Ok(());
    }
    match s {
        ObjSet::One(ObjRef::SourceBecame) if !t.batched => {
            let o = super::follow::source_destination(t)?;
            t.lines.push(format!("SET_ADD s{reg}, {o}, #0"));
            Ok(())
        }
        ObjSet::One(oref) => super::one_obj(*oref, false, false, t, |o| {
            format!("SET_ADD s{reg}, {o}, #0")
        }),
        ObjSet::Union(arms) => {
            for arm in arms {
                collect_into(arm, reg, c, t)?;
            }
            Ok(())
        }
        other => {
            if let Some(refs) = super::members::named(other) {
                for oref in refs {
                    super::one_obj(oref, false, false, t, |o| {
                        format!("SET_ADD s{reg}, {o}, #0")
                    })?;
                }
                return Ok(());
            }
            super::each_obj(other, true, false, t, c, |o| {
                format!("SET_ADD s{reg}, {o}, #0")
            })
        }
    }
}

/// `Sum(p, Moved(k))` (`op = "ADD"`) or `Most(p, Moved(k))` (`op = "MAX"`):
/// folds characteristic `p` over the cards effect `k` milled, where they are
/// found (CR 608.2c, 701.17c).
pub(super) fn fold(
    op: &str,
    p: Prop,
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let found = found_in(k, t).unwrap_or(Filter::Any);
    fold_where(op, p, (k, &found), c, t)
}

/// [`fold`] over the members of effect `k`'s set that pass `f` as they are now; `f` may ask for the
/// cards the loop's player owns (CR 108.3).
pub(super) fn fold_where(
    op: &str,
    p: Prop,
    (k, f): (u8, &Filter),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let reg = results::moved_reg(k, t)?;
    let code = match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
        Prop::StationPower => prop::STATION_POWER,
    };
    let (seat, f) = &of_loops_player(f, t);
    let found = filter_ref(c, f, t)?;
    let acc = t.reg()?;
    let mark = t.next;
    let (o, yes, val) = (t.reg()?, t.reg()?, t.reg()?);
    // Wrong compiles (scenario mutants `MinFoldInitializesZero` / `MaxFoldInitializesZero`, CR 107.1b):
    // MIN or MAX starts at 0 instead of the extreme sentinel.
    let min = op == "MIN" && !crate::toggle::on("min-fold-initializes-zero");
    let max = op == "MAX" && !crate::toggle::on("max-fold-initializes-zero");
    let sent = i16::MAX as u16;
    if min {
        t.lines.push(format!("LOAD r{acc}, #{sent}"));
    } else if max {
        t.lines.push(format!("LOAD r{acc}, #0"));
        t.lines.push(format!("SUB r{acc}, r{acc}, #{sent}"));
    } else {
        t.lines.push(format!("LOAD r{acc}, #0"));
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {found}, r{o}"));
    let skip = t.pc();
    t.lines.push(String::new());
    // Wrong compile (scenario mutant, CR 108.3): each player's number is of every player's cards.
    let seat = seat.filter(|_| !crate::toggle::on("moved-sum-of-every-owner"));
    let other = seat.map(|(whose, s, inv)| {
        let cmp = if inv { "NE" } else { "EQ" };
        t.lines.push(format!("GET r{val}, r{o}, #{whose}"));
        t.lines.push(format!("{cmp} r{val}, r{val}, r{s}"));
        hole(t)
    });
    t.lines.push(format!("GET r{val}, r{o}, #{code}"));
    t.lines.push(format!("{op} r{acc}, r{acc}, r{val}"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    if let Some(at) = other {
        fill(t, at, format!("JUMP_IF_NOT r{val}, #{next}"));
    }
    if min {
        t.lines.push(format!("EQ r{val}, r{acc}, #{sent}"));
        let done = t.pc() + 2;
        t.lines.push(format!("JUMP_IF_NOT r{val}, #{done}"));
        t.lines.push(format!("LOAD r{acc}, #0"));
    } else if max {
        t.lines.push(format!("LOAD r{val}, #0"));
        t.lines.push(format!("SUB r{val}, r{val}, #{sent}"));
        t.lines.push(format!("EQ r{val}, r{acc}, r{val}"));
        let done = t.pc() + 2;
        t.lines.push(format!("JUMP_IF_NOT r{val}, #{done}"));
        t.lines.push(format!("LOAD r{acc}, #0"));
    }
    t.release(mark, c);
    Ok(format!("r{acc}"))
}

/// Whether `e` is a read `Move` or `Destroy` that collects into its own set register.
pub(super) fn uses_set(e: &gx_ir::effect::Effect, t: &Text<'_>) -> bool {
    matches!(
        e,
        gx_ir::effect::Effect::Move(..)
            | gx_ir::effect::Effect::Destroy(_)
            | gx_ir::effect::Effect::DestroyNoRegen(_)
    ) && t.this_way.read()
        && !t.this_way.returns()
}

/// Compiles `Destroy(s)` that a later instruction reads: collects into a set
/// register and destroys at once via `MOVE_SET` (CR 701.8a, 608.2h); `no_regen`
/// sets cause bit 9, a destroy no regeneration shield replaces (CR 701.19c).
pub(super) fn destroy_this_way(
    s: &ObjSet,
    no_regen: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err(results::THIS_WAY.into());
    }
    let reg = sacrifice::free_set(t, "destroy")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let mark = t.next;
    collect_into(s, reg, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let cause = 1u16 | t.this_way.lki_flag() | if no_regen { 0x200 } else { 0 };
    if crate::toggle::on("destroyed-sum-before-move") {
        results::capture(reg, true, t)?;
    }
    let tested = super::look_back::before(s, c, t)?;
    t.lines.push(format!("MOVE_SET s{reg}, #3, #{cause}"));
    results::record_this_way(t);
    super::look_back::arrived(tested, reg, t)?;
    results::note(t, fact::YOURS);
    Ok(())
}

/// Compiles `DestroyNoRegen(s)`: the set form when a later instruction reads it
/// (cause bit 9), else one `DESTROY_NO_REGEN` per object (CR 701.8a, 701.19c).
pub(super) fn no_regen(
    s: &ObjSet,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.this_way.read() {
        return destroy_this_way(s, true, c, t);
    }
    super::each_obj(s, alone, true, t, c, sacrifice::destroy_no_regen)
}

/// What [`read_before`] makes of the members that pass.
#[derive(Clone, Copy)]
pub(super) enum Fold<'a> {
    /// How many they are.
    Count,
    /// A property of each, folded by this op: `ADD` or `MAX`.
    Of(&'a str, Prop),
    /// They themselves, added to this set register.
    Into(u8),
}

/// `Count(MovedBefore(k, f))` ([`Fold::Count`]), `Sum` or `Most` ([`Fold::Of`]), or the
/// members as they are now ([`Fold::Into`]): reads each moved member as it last existed from
/// the frame's captured set LKI (CR 608.2h, 400.7j), and folds property `p` of
/// the members that pass `f`. `f` is `Filter::Any` (a fold over every member)
/// or a conjunction of a controller test, card type tests (`GET` of the image's
/// type bit) and "nontoken", read of the member now: a token stays one when it
/// leaves the battlefield (CR 111.7, 704.5d).
pub(super) fn read_before(
    fold: Fold<'_>,
    k: u8,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let counts = matches!(fold, Fold::Count);
    let atoms: &[Filter] = match f {
        Filter::AllOf(v) => v,
        Filter::Any if !counts => &[],
        one => core::slice::from_ref(one),
    };
    let reg = results::set_at(usize::from(k), true, t)?;
    let lki = |p: u8| lki_code(p, reg);
    let mut tests = before_tests(atoms, reg)?;
    if tests.is_empty() && counts {
        return Err(results::THIS_WAY.into());
    }
    // CR 713.8e, 731.3: a permanent of several cards is one object that moved, read by its first card.
    if !matches!(fold, Fold::Into(_)) {
        let kept = matches!(fold, Fold::Of(..)) || tests.iter().any(Result::is_ok);
        tests.insert(0, Ok((leads_code(kept.then_some(reg)), "#1".into())));
    }
    let acc = t.reg()?;
    let mark = t.next;
    let (o, v) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    // A count adds the last test's 1 or 0; every other test skips the member.
    let last = tests.len() - usize::from(counts);
    let mut skips = Vec::new();
    for (i, test) in tests.iter().enumerate() {
        match test {
            Ok((code, want)) => {
                t.lines.push(format!("GET r{v}, r{o}, #{code}"));
                t.lines.push(format!("EQ r{v}, r{v}, {want}"));
            }
            Err(live) => {
                let fr = filter_ref(c, live, t)?;
                t.lines.push(format!("TEST r{v}, {fr}, r{o}"));
            }
        }
        if i < last {
            skips.push(t.pc());
            t.lines.push(String::new());
        }
    }
    match fold {
        Fold::Count => t.lines.push(format!("ADD r{acc}, r{acc}, r{v}")),
        Fold::Of(op, p) => {
            let code = super::arith::prop_code(p) as u8;
            t.lines.push(format!("GET r{v}, r{o}, #{}", lki(code)));
            t.lines.push(format!("{op} r{acc}, r{acc}, r{v}"));
        }
        Fold::Into(set) => t.lines.push(format!("SET_ADD s{set}, r{o}, #0")),
    }
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
    }
    for at in skips {
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("JUMP_IF_NOT r{v}, #{next}");
        }
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The `GET` code of [`prop::LEADS`], for a member of the set register `kept` whose move kept images.
pub(super) fn leads_code(kept: Option<u8>) -> u16 {
    kept.map_or(prop::LEADS.into(), |reg| lki_code(prop::LEADS, reg))
}

/// The `GET` code of image property `p` of a member of set register `reg`.
fn lki_code(p: u8, reg: u8) -> u16 {
    u16::from(p) | (u16::from(prop::MOVED_LKI | reg) << 8)
}

/// One test of [`before_tests`]: (`GET` code, the value it equals) or a live filter.
type BeforeTest = Result<(u16, String), Filter>;

/// [`read_before`]'s tests of `atoms` over set register `reg`, each leaving 1 or 0.
fn before_tests(atoms: &[Filter], reg: u8) -> Result<Vec<BeforeTest>, Refusal> {
    let lki = |p: u8| lki_code(p, reg);
    let mut tests: Vec<BeforeTest> = Vec::new();
    for a in atoms {
        tests.push(match a {
            // Scenario mutant: only the controller is tested (CR 608.2h broken).
            Filter::Type(_) | Filter::Not(_)
                if crate::toggle::on("moved-before-filter-ignored") =>
            {
                Err(Filter::Any)
            }
            Filter::Controller(Relation::You) => {
                Ok((lki(prop::CONTROLLER), "ctx.controller".into()))
            }
            Filter::Controller(Relation::TargetPlayer(r)) => {
                Ok((lki(prop::CONTROLLER), format!("r{r}")))
            }
            Filter::Type(ty) => Ok((lki(type_code(*ty)?), "#1".into())),
            // CR 903.3: a card is its owner's commander in every zone.
            // Scenario mutant: any permanent counts as one.
            Filter::Commander if crate::toggle::on("moved-commander-unread") => Err(Filter::Any),
            Filter::Commander => Err(a.clone()),
            Filter::Not(x) => match &**x {
                Filter::Type(ty) => Ok((lki(type_code(*ty)?), "#0".into())),
                Filter::Token => Err(a.clone()),
                _ => return Err(results::THIS_WAY.into()),
            },
            _ => return Err(results::THIS_WAY.into()),
        });
    }
    Ok(tests)
}

/// The `GET` code of a last-known image's card type `ty` (`prop::LKI_TYPE`).
fn type_code(ty: gx_ir::filter::CardType) -> Result<u8, Refusal> {
    u8::try_from(crate::filter::type_bit(ty))
        .ok()
        .filter(|b| *b < 16)
        .map(|b| prop::LKI_TYPE + b)
        .ok_or_else(|| results::THIS_WAY.into())
}
