//! `gx-compile::routine::sacrifice`: sacrificing permanents (CR 701.21a, 101.4, 102.3) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Sacrifice { players: All, set, one: true }` | `LOAD rK, #255`; `CHOOSE_OBJ r0, #f, rK`; `MOVE_SET s0, #3, #2` | 701.21a, 101.4 |
//! | `Sacrifice { players: Opponents(You), set, one: true }` | `LOAD rK, #255`; `CHOOSE_OBJ r0, #f', rK`; `MOVE_SET s0, #3, #2` (`f' = f` and opponent controls) | 701.21a, 101.4, 102.3 |
//! | `Sacrifice { players: One(p), set, one: true }` | `CHOOSE_OBJ r0, #f, seat`; `MOVE_SET s0, #3, #2` | 701.21a |
//! | `SacrificeN { players: All, set, count: n }` | `LOAD rK, #(255 \| n << 8)`; `CHOOSE_OBJ r0, #f, rK`; `MOVE_SET s0, #3, #2` (each chooser picks `n`, or all it has) | 701.21a, 101.4 |
//! | `SacrificeN { players: One(p), set, count: n }` | `ADD rK, seat, #(n << 8)`; `CHOOSE_OBJ r0, #f, rK`; `MOVE_SET s0, #3, #2` (`p` is you, a target, or the event's player) | 701.21a |
//! | `Sacrifice { players: One(You), set, one: false }` (the set's filter holds `Controller(You)`) | as the `All` row below: every match is the sacrificer's | 701.21a |
//! | `Sacrifice { players: All, set, one: false }` | `BATCH_OPEN`; `FOR_EACH_OBJ r, #f, #end`; `MOVE r, #3, #2`; `NEXT`; `BATCH_CLOSE` | 701.21a, 101.4 |
//! | `Sacrifice { players: One(You), set: One(Source), one: false }` ("sacrifice this") | `GET rK, ctx.self, #CONTROLLER`; `EQ rK, rK, you`; `JUMP_IF rK, #move`; `JUMP #end`; `MOVE ctx.self, #3, #2` (a source that left is a new object and its dead register skips the move; one another player controls is not sacrificed) | 701.21a, 400.7 |
//! | `Sacrifice { players: One(ControllerOf(Source)), set: One(Source), one: false }` ("its controller sacrifices it", CR 702.74a) | as the row above with the test reading the source's own controller, so it is sacrificed under whoever controls it now | 701.21a, 702.74a |
//!
//! | `Count(Moved(i))` after effect `i`'s choice sacrifice | `COUNT_SET rD, sN, #0` over the register the sacrifice's `MOVE_SET` filled | 608.2c, 400.7j |
//! | `Sum(p, Moved(i))` after effect `i`, one player's sacrifice of one ("that creature's toughness") | between its `CHOOSE_OBJ` and `MOVE_SET`: `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `GET rA, rO, #p`; `NEXT` (at most one member); the read is `rA`, the creature as it last existed on the battlefield | 608.2c, 608.2h |
//! | the same after a sacrifice of several picks (each player's, or `n` of one) | the same loop adding each member's read: `GET rV, rO, #p`; `ADD rA, rA, rV` | 608.2c, 608.2h |
//! | `Sacrifice { players: All or One(You), set, one: false }` effect `i` that a later `Moved(i)` read names | the destroy's set form below with cause sacrifice (`MOVE_SET sN, #3, #2`), the properties read captured before it; one nobody reads keeps its per-object `MOVE`s | 701.21a, 608.2c, 608.2h |
//! | `Destroy(set)` effect `i` that a later `Count(Moved(i))` reads | `SET_OP sN, sN, #0`; `FOR_EACH_OBJ r, #f, #end`; `SET_ADD sN, r, #0`; `NEXT`; `MOVE_SET sN, #3, #1` (indestructible members are spared, a member a replacement sent elsewhere is dropped); every other `Destroy` keeps its batch loop | 701.8a, 614.1a |
//! | `Move(set, d)` effect `i` that a later `Moved(i)` read names, `d` any zone but the battlefield and a shuffle | the destroy's set form, the properties read captured as for a sacrifice (a move of a group adds each member's read: `GET rV, rO, #p`; `ADD rA, rA, rV`), then `MOVE_SET sN, #<zone>, #<cause>` (`dest::set_zone`); every other `Move` keeps its per-object ops | 608.2c, 608.2h, 614.1a |
//! | `Sum(p, Moved(i))` after a `Destroy` | the destroy's set form with cause bit 8 (each member's image kept), then a fold after the move over the members it destroyed: `FOR_EACH_IN rO, sN`; `GET rV, rO, #(p \| MOVED_LKI)`; `ADD` (a member it spared adds nothing) | 608.2c, 608.2h, 701.8a |
//! | `DestroyNoRegen(set)` that a later `Moved*` read names | the destroy's set form with cause bit 9 (`MOVE_SET sN, #3, #(1 \| 0x200 \| lki)`): no regeneration shield saves a member | 701.19c |
//!
//! `Moved` anywhere but a count or that property read, a count of a move that left no set register (a
//! move in a nested body, an unrecorded index), one
//! whose register a later line names, and a destroy of anything but a zone set refuse
//! `compile:this way set`: limitations of this compile, not rules.
//!
//! Choice-based sacrifice (`one: true`) poses an `OBJECT` choice through
//! `CHOOSE_OBJ` (APNAP when `All` or `Opponents(You)` via seat `#255`, or a
//! single seat for `One(p)`), which delivers all picks into set register `s0`,
//! then moves them to their owners' graveyards at once with cause `Sacrifice`
//! (`#2`). When an earlier line already names `s0` (a search, an earlier
//! sacrifice or another mode's), the picks go to the first set register no
//! line names instead (`CHOOSE_OBJ rN` and `MOVE_SET sN`). For `Opponents(You)`, `Filter::Controller(Relation::Opponent)` is
//! conjoined into the filter so the spell's controller has no candidate
//! (CR 109.5, 102.3).
//! Refusals: `engine:sacrifice in a mana ability`, `engine:sacrifice choice in a batch`,
//! `engine:<instruction> beside a set register` (every set register named;
//! [`free_set`]'s, so each caller names itself), `engine:sacrifice players`,
//! and `engine:sacrifice set`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(super) use super::results::{THIS_WAY, capture, record_this_way, record_this_way_reg};
use super::{Compiled, Text, each_obj, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Effect, Pick};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Library};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::choose_hand;

/// Conjoins `Filter::Controller(Relation::Opponent)` into `f`, flattening
/// when `f` is already `Filter::AllOf` (CR 102.3, 109.5).
fn with_opponent(f: &Filter) -> Filter {
    let mut parts = match f {
        Filter::AllOf(v) => v.clone(),
        other => vec![other.clone()],
    };
    parts.push(Filter::Controller(Relation::Opponent));
    Filter::AllOf(parts)
}

/// Whether every permanent of `set` is one `You` controls: its filter holds
/// `Controller(You)` as a conjunct (through nested `AllOf`), so the sacrificer
/// can sacrifice each match (CR 701.21a).
fn requires_you(set: &ObjSet) -> bool {
    fn has(f: &Filter) -> bool {
        match f {
            Filter::Controller(Relation::You) => true,
            Filter::AllOf(v) => v.iter().any(has),
            _ => false,
        }
    }
    matches!(set, ObjSet::Zone { filter, .. } if has(filter))
}

/// Whether an earlier line of the routine names set register `i`: as `sN`,
/// as a `CHOOSE_OBJ`'s delivery register `rN`, or (for `s0`) through
/// `SEARCH`, which writes it.
pub(super) fn names_set(t: &Text<'_>, i: u8) -> bool {
    let from = t.again.map_or(0, |p| p.body);
    names_in(&t.lines[from..], i)
}

/// [`names_set`] of the lines `lines`.
fn names_in(lines: &[String], i: u8) -> bool {
    let s = format!("s{i}");
    let choose = format!("CHOOSE_OBJ r{i},");
    lines.iter().any(|l| {
        l.starts_with(&choose)
            || (i == 0 && l.starts_with("SEARCH "))
            || l.split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|w| w == s)
    })
}

/// The set register a choice's picks go to: `s0`, or, when an earlier line
/// already names it, the first set register no line names, so a set an
/// earlier instruction filled is never overwritten (CR 608.2c: each
/// instruction acts on its own objects). Asked by every choice-based
/// instruction, `what` naming it in the refusal (`sacrifice`,
/// `put from hand`) when every set register is taken.
pub(crate) fn free_set(t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    free_from(0, t, what)
}

/// The first set register that no line names and no search (`s0`) or look (`s1`) takes, for a set
/// kept while they run.
pub(crate) fn free_set_past_library(t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    free_from(2, t, what)
}

fn free_from(first: u8, t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    (first..MAX_SET)
        .find(|&i| !names_set(t, i))
        // CR 702.96a: one text or the other resolves, so a set of the other one alone is free.
        .or_else(|| {
            let (before, here) = (t.other_arm.start, t.other_arm.end);
            (first..MAX_SET).find(|&i| {
                here > 0 && !names_in(&t.lines[..before], i) && !names_in(&t.lines[here..], i)
            })
        })
        .ok_or_else(|| format!("engine:{what} beside a set register"))
}

/// The first of two set registers side by side that no line names.
pub(crate) fn free_pair(t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    (0..MAX_SET - 1)
        .find(|&i| !names_set(t, i) && !names_set(t, i + 1))
        .ok_or_else(|| format!("engine:{what} beside a set register"))
}

/// Runs `body` while `s0` is free for an op (`CHOOSE_OBJS`) that always writes
/// its picks into `s0`, parking any earlier live `s0` around it and returning
/// the set register holding the new picks (`0` when `s0` was free).
pub(super) fn with_s0(
    what: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
    body: impl FnOnce(&mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<u8, Refusal> {
    let parked = free_set(t, what)?;
    let into = if parked == 0 {
        0
    } else {
        t.lines.push(format!("SET_OP s{parked}, s0, #1"));
        free_set(t, what)?
    };
    body(c, t)?;
    if parked != 0 {
        t.lines.push(format!("SET_OP s{into}, s0, #1"));
        t.lines.push(format!("SET_OP s0, s{parked}, #1"));
    }
    Ok(into)
}

/// Set registers a routine may name (`s0` to `s5`, `effects::sets`).
pub(super) const MAX_SET: u8 = 6;

/// `CHOOSE_OBJ`'s seat-word "up to" bit (`gx-core::exec::choice`): `min` 0 so
/// `DONE` is offered immediately (CR 608.2d).
pub(super) const CHOOSE_OBJ_UPTO: u32 = 1 << 15;

/// Compiles an `Effect::Sacrifice` instruction `e` into `t`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    line_with(e, false, c, t)
}

/// Compiles an optional `Effect::Sacrifice` of one permanent by each of its players (`min` 0,
/// `max` 1, CR 608.2d) into `t`.
pub(super) fn line_optional(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    line_with(e, true, c, t)
}

fn line_with(e: &Effect, upto: bool, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (players, set, one, count) = match e {
        Effect::Sacrifice { players, set, one } => (players, set, one, 1),
        // CR 701.21a: each chooser picks `count` (the op packs it in the
        // seat operand's high byte, `gx-core::exec::choice`).
        Effect::SacrificeN {
            players,
            set,
            count,
        } => (players, set, &true, *count),
        _ => return Ok(()),
    };
    if count > 127 {
        return Err("engine:sacrifice players".into());
    }
    // CR 605.3b, 701.21a: a mana ability may sacrifice its own source as it resolves, once its
    // counters are gone: one move with nothing to choose.
    let own = !*one && *set == ObjSet::One(ObjRef::Source);
    // CR 702.24a: a triggered ability that also adds mana gives up a whole set, no choice either.
    let whole = t.trigger && !*one;
    if c.in_mana_ability() && !own && !whole {
        return Err("engine:sacrifice in a mana ability".into());
    }
    if !*one {
        return line_fixed(players, set, c, t);
    }
    if t.batched {
        return Err("engine:sacrifice choice in a batch".into());
    }
    let set_reg = free_set(t, "sacrifice")?;
    if !matches!(
        players,
        PlayerSet::All | PlayerSet::One(_) | PlayerSet::Opponents(PlayerRef::You)
    ) {
        return Err("engine:sacrifice players".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:sacrifice set".into());
    };
    let opp_filter;
    let chosen_filter = if matches!(players, PlayerSet::Opponents(PlayerRef::You)) {
        opp_filter = with_opponent(filter);
        &opp_filter
    } else {
        filter
    };
    // The filter's computed operands and the seat operand are read by the
    // choice op alone: their registers are free again after it.
    let mark = t.next;
    let f = filter_ref(c, chosen_filter, t)?;
    let seat = seat_operand(players, count, upto, t)?;
    t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {seat}"));
    t.next = mark;
    // One pick of one player is one member; several choosers' picks (or
    // several picks) add each member's read (CR 608.2h: "the total power of
    // the creatures sacrificed this way").
    let many = !(count == 1 && matches!(players, PlayerSet::One(_)));
    // Scenario mutant: the read after the move, of a creature no longer there.
    let late = crate::toggle::on("sacrificed-read-after-move");
    if !late {
        capture(set_reg, many, t)?;
    }
    super::look_back::sacrificed(set_reg, c, t)?;
    // CR 608.2h: "each player who can't" reads who controlled each permanent, as it last was.
    t.lines.push(format!(
        "MOVE_SET s{set_reg}, #3, #{}",
        2 | t.this_way.lki_flag()
    ));
    record_this_way(t);
    if late {
        capture(set_reg, many, t)?;
    }
    Ok(())
}

/// A sacrifice with no choice (CR 701.21a): the source itself, an aura's host, or every
/// matching permanent.
fn line_fixed(
    players: &PlayerSet,
    set: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some((new_set, id, seat)) = bound_share(set) {
        return bound_fixed(&new_set, id, seat, c, t);
    }
    line_fixed_at(players, set, c, t)
}

/// [`line_fixed`] with no per-seat pick to bind first.
fn line_fixed_at(
    players: &PlayerSet,
    set: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if *set == ObjSet::One(ObjRef::Source) {
        return source(players, t);
    }
    // CR 701.21a: what the source is or was attached to, by you, if you control it.
    if *set == ObjSet::One(ObjRef::AttachedToSource) && *players == PlayerSet::One(PlayerRef::You) {
        let host = super::host_lki(t)?;
        return fixed_obj(players, &host, false, t).map(|_| ());
    }
    // CR 113.10, 701.21a: a target or the object that gave the ability, by whoever controls it
    // now; one that is gone is not moved (CR 400.7).
    if let ObjSet::One(o @ (ObjRef::Target(_) | ObjRef::GrantingObject)) = *set {
        let obj = super::resolve_obj(o, t)?;
        if *players != PlayerSet::One(PlayerRef::ControllerOf(o)) {
            return fixed_obj(players, &obj, false, t).map(|_| ());
        }
        t.lines.push(format!("MOVE {obj}, #3, #2"));
        return Ok(());
    }
    // CR 603.2, 701.21a: the object the event is about, while that player controls it.
    if *set == ObjSet::EventGroup && t.trigger {
        return super::evmember::each(c, t, |_, t, m| {
            // Wrong compile (scenario mutant, CR 701.21a): whoever controls it.
            if crate::toggle::on("event-object-sacrificed-by-anyone") {
                t.lines.push(format!("MOVE {m}, #3, #2"));
                return Ok(());
            }
            fixed_obj(players, m, false, t).map(|_| ())
        });
    }
    if *set == ObjSet::Held && t.held {
        match players {
            PlayerSet::One(PlayerRef::You) => {
                return super::sacrifice_special::held_sacrifice(c, t);
            }
            // CR 701.21a: "its controller sacrifices it", whoever that is now.
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)) => {
                return super::sacrifice_special::held_sacrifice_own(c, t);
            }
            _ => {}
        }
    }
    if let Some(host) = attached_host(set, players, t)? {
        t.lines.push(format!("MOVE {host}, #3, #2"));
        return Ok(());
    }
    match players {
        PlayerSet::One(PlayerRef::You) if !requires_you(set) => {
            Err("engine:sacrifice players".into())
        }
        // CR 608.2c: what everybody picked, or left, at one time.
        PlayerSet::All if matches!(set, ObjSet::Moved(gx_ir::effect::KEPT..)) && !t.batched => {
            sacrifice_all_this_way(set, c, t)
        }
        PlayerSet::All | PlayerSet::One(PlayerRef::You) => fixed_all(set, c, t),
        _ => Err("engine:sacrifice players".into()),
    }
}

/// A sacrifice of every matching permanent that a later instruction reads
/// ("sacrifice all creatures you control, then create that many tokens"):
/// the permanents go to a set register, the properties read of them are
/// captured as they last existed (CR 608.2h), and one `MOVE_SET` of cause
/// sacrifice moves them at once, so `Moved(i)` reads the set (CR 701.21a,
/// 608.2c, 400.7j). A sacrifice nobody reads keeps its per-object moves.
fn sacrifice_all_this_way(set: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let reg = free_set(t, "sacrifice")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let mark = t.next;
    super::mill_this_way::collect_into(set, reg, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    capture(reg, true, t)?;
    super::look_back::sacrificed(reg, c, t)?;
    // Scenario mutant: the sacrifice moves as a destroy, which spares an
    // indestructible permanent (CR 701.21a broken).
    let cause = if crate::toggle::on("sacrifice-all-as-destroy") {
        1
    } else {
        2
    };
    t.lines.push(format!(
        "MOVE_SET s{reg}, #3, #{}",
        cause | t.this_way.lki_flag()
    ));
    record_this_way(t);
    Ok(())
}

/// The seat operand of a sacrifice choice: every seat's bare `255` (the count
/// above it when more than one), or the one player's seat plus the count/upto.
fn seat_operand(
    players: &PlayerSet,
    count: u8,
    upto: bool,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if upto {
        let k = t.reg()?;
        let PlayerSet::One(p) = players else {
            // CR 101.4, 608.2d: every seat in turn order picks one or none.
            t.lines
                .push(format!("LOAD r{k}, #{}", 255 | CHOOSE_OBJ_UPTO));
            return Ok(format!("r{k}"));
        };
        let s = player(p, t)?;
        t.lines.push(format!("ADD r{k}, {s}, #{CHOOSE_OBJ_UPTO}"));
        return Ok(format!("r{k}"));
    }
    Ok(match players {
        PlayerSet::All | PlayerSet::Opponents(PlayerRef::You) => {
            let k = t.reg()?;
            // One pick stays the bare `255`: programs that sacrifice one are unchanged.
            let seats = if count > 1 {
                255 | u32::from(count) << 8
            } else {
                255
            };
            t.lines.push(format!("LOAD r{k}, #{seats}"));
            format!("r{k}")
        }
        PlayerSet::One(p) => {
            let seat = player(p, t)?;
            if count > 1 {
                // The count rides above the seat: `seat + n * 256`.
                let k = t.reg()?;
                t.lines
                    .push(format!("ADD r{k}, {seat}, #{}", u32::from(count) << 8));
                format!("r{k}")
            } else {
                seat
            }
        }
        _ => return Err("engine:sacrifice players".into()),
    })
}

/// "Sacrifice this" (CR 701.21a): the ability's controller sacrifices the
/// source only while it is the same object (CR 400.7) and they control it.
/// The controller test reads a dead register once the source is gone, so
/// neither jump of the guard is taken and the move is skipped.
fn source(players: &PlayerSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    fixed_obj(players, "ctx.self", false, t).map(|_| ())
}

/// [`source`] of the object `o` (the source, or the object that gave the ability), and the register
/// holding how many were sacrificed: 0 when it is gone or another player controls it.
pub(super) fn one_counted(o: ObjRef, players: &PlayerSet, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let obj = super::resolve_obj(o, t)?;
    fixed_obj(players, &obj, true, t)?.ok_or_else(|| "engine:reflexive after Sacrifice".into())
}

/// Sacrifices one resolved object `obj` (the source or a target, CR 701.21a)
/// while it is live and controlled by the sacrificing seat.
fn fixed_obj(
    players: &PlayerSet,
    obj: &str,
    counted: bool,
    t: &mut Text<'_>,
) -> Result<Option<u8>, Refusal> {
    // "Its controller sacrifices it" (CR 702.74a): the object's own current
    // controller, whoever that is, so the guard tests liveness only.
    let own =
        obj == "ctx.self" && *players == PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source));
    let by = match *players {
        PlayerSet::One(
            p @ (PlayerRef::You | PlayerRef::EventSubject | PlayerRef::ActivePlayer),
        ) => p,
        _ if own => PlayerRef::You,
        _ => return Err("engine:sacrifice players".into()),
    };
    if t.batched {
        return Err("engine:sacrifice this in a batch".into());
    }
    let set = if counted {
        let s = free_set(t, "sacrifice")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        Some(s)
    } else {
        None
    };
    let you = if own { String::new() } else { player(&by, t)? };
    let k = t.reg()?;
    t.lines.push(format!(
        "GET r{k}, {obj}, #{}",
        gx_prog::filter::prop::CONTROLLER
    ));
    let rhs = if own { format!("r{k}") } else { you };
    t.lines.push(format!("EQ r{k}, r{k}, {rhs}"));
    let at = t.pc();
    let body = if counted { 2 } else { 1 };
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"):
    // the pass jump skips the move too.
    let pass = if obj == "ctx.self" && crate::toggle::on("sacrifice-this-skipped") {
        at + 2 + body
    } else {
        at + 2
    };
    t.lines.push(format!("JUMP_IF r{k}, #{pass}"));
    t.lines.push(format!("JUMP #{}", at + 2 + body));
    let Some(s) = set else {
        t.lines.push(format!("MOVE {obj}, #3, #2"));
        return Ok(None);
    };
    t.lines.push(format!("SET_ADD s{s}, {obj}, #0"));
    t.lines.push(format!("MOVE_SET s{s}, #3, #2"));
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s{s}, #0"));
    Ok(Some(d))
}

/// Compiles an `Effect::ChooseMove` instruction `e` into `t` (CR 608.2d,
/// 400.3): the player picks one permanent of `set` they control with
/// `CHOOSE_OBJ`, and `MOVE_SET` sends the pick to its owner's hand. Only the
/// ability's controller chooses, only to the hand, and only among a shared
/// battlefield set; any other shape refuses by name.
pub(super) fn choose_move(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // A choice of cards of a hand or graveyard (`put_from_hand::cards`), or an
    // exile from a hand until the source leaves (`until::exile_hand_cards`).
    if let Effect::ChooseCards(x) = e {
        if t.this_way.returns() && !t.this_way.ends() {
            return super::until::exile_hand_cards(x, c, t);
        }
        return super::put_from_hand::cards(x, c, t);
    }
    choose_move_with(e, false, c, t)
}

/// Compiles an optional `Effect::ChooseMove` (`min` 0, `max` 1, CR 608.2d) into `t`.
pub(super) fn choose_move_optional(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    choose_move_with(e, true, c, t)
}

fn choose_move_with(
    e: &Effect,
    upto: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Effect::ChooseMove { player, set, to } = e else {
        return Ok(());
    };
    if c.in_mana_ability() {
        return Err("engine:choose move in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose move in a batch".into());
    }
    if *player != PlayerRef::You || *to != Destination::Hand {
        return Err("engine:choose move shape".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose move set".into());
    };
    let set_reg = free_set(t, "choose move")?;
    let mark = t.next;
    let f = filter_ref(c, filter, t)?;
    let seat = super::player(player, t)?;
    if upto {
        let k = t.reg()?;
        t.lines
            .push(format!("ADD r{k}, {seat}, #{CHOOSE_OBJ_UPTO}"));
        t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, r{k}"));
        t.next = mark;
    } else {
        t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {seat}"));
    }
    capture(set_reg, false, t)?;
    let tested = super::look_back::picked(set_reg, c, t)?;
    t.lines.push(format!(
        "MOVE_SET s{set_reg}, #1, #{}",
        t.this_way.lki_flag()
    ));
    record_this_way(t);
    super::look_back::arrived(tested, set_reg, t)
}

// "For each creature sacrificed (destroyed) this way" (CR 608.2c, 400.7j).

/// Compiles `Move(s, d)` that a later instruction reads as `Moved(k)`: the
/// objects go to a set register, the properties read of them are captured
/// as they last existed (CR 608.2h), and `MOVE_SET` moves them at once; the
/// register then holds only the members that reached `d` (a member a
/// replacement sent elsewhere is dropped, CR 614.1a).
pub(super) fn move_this_way(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err(THIS_WAY.into());
    }
    let (zone, cause) = super::dest::set_zone(d)?;
    if matches!(d, Destination::LibraryTop | Destination::LibraryBottom) {
        c.library = true;
    }
    let reg = free_set(t, "move")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    // The collecting loop's registers are dead once it closes, which leaves
    // room for the reads of the set (a count of a filtered graveyard, then
    // its tokens, fits the budget of 8).
    let mark = t.next;
    super::mill_this_way::collect_into(s, reg, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    capture(reg, !matches!(s, ObjSet::One(_)), t)?;
    let tested = super::look_back::before(s, c, t)?;
    // CR 400.7j, 614.6: when the later words speak of the card ("it", "that card"), it is found in
    // any public zone a replacement sent it to (never in a hidden zone, CR 400.7j); "cards put
    // there this way" are only those that arrived.
    let found = if crate::toggle::on("move-this-way-finds-redirected") {
        true
    } else {
        d != Destination::Hand && speaks_of_the_card(s, t)
    };
    let public = u16::from(found) * gx_prog::op::FOUND_IN_PUBLIC;
    t.lines.push(format!(
        "MOVE_SET s{reg}, #{zone}, #{}",
        u16::from(cause) | t.this_way.lki_flag() | public
    ));
    record_this_way(t);
    if d == Destination::ExilePileShuffled {
        let key = t.this_way.key();
        t.this_way.piles.push(key);
        c.unordered += 1;
    }
    super::look_back::arrived(tested, reg, t)?;
    // A later return of that set writes what it makes into the target's register (CR 400.7j, 603.7c).
    if let (ObjSet::One(ObjRef::Target(i)), true) = (s, t.this_way.read()) {
        super::results::leave_target(t, *i);
    }
    super::linked::moved(reg, zone, t)
}

/// Whether every later read of this effect in `t.effects` speaks of the moved card itself ("it",
/// "that card": testing its qualities without requiring a zone, moving it on, or letting it be
/// played), rather than counting or aggregating "cards put there this way" (CR 400.7j, 614.6).
fn speaks_of_the_card(s: &ObjSet, t: &Text<'_>) -> bool {
    if !t.this_way.read() {
        return false;
    }
    let k = t.this_way.key();
    if is_moved_k(s, k) || (k < 8 && t.this_way.lki_of(k as u8)) {
        return false;
    }
    let later = if k < 8 {
        t.effects.get(t.this_way.at..).unwrap_or(&[])
    } else {
        t.effects
    };
    let mut saw_card = false;
    for e in crate::walk::all(later) {
        match effect_reads_k(e, k) {
            CardRead::None => {}
            CardRead::TheCard => saw_card = true,
            CardRead::ThisWay => return false,
        }
    }
    saw_card
}

/// How one effect (ignoring child effects, which `walk::all` visits separately) reads key `k`.
fn effect_reads_k(e: &Effect, k: usize) -> CardRead {
    match e {
        Effect::If { cond, .. } => cond_reads_k(cond, k),
        Effect::May { .. } | Effect::ForEachPlayer(_) | Effect::Modal(_) | Effect::Kept(..) => {
            CardRead::None
        }
        Effect::ForEachObject(x) if is_moved_k(&x.set, k) => CardRead::ThisWay,
        Effect::ForEachObject(_) => CardRead::None,
        Effect::Move(ObjSet::Moved(i), _) if usize::from(*i) == k => CardRead::TheCard,
        Effect::Library(l) if puts_moved_k(l, k) => CardRead::TheCard,
        Effect::PlayCards(p) if matches!(p.set, ObjSet::Moved(i) if usize::from(i) == k) => {
            CardRead::TheCard
        }
        Effect::MayPlayThisTurn(ObjSet::Moved(i), _) if usize::from(*i) == k => CardRead::TheCard,
        _ if mentions_moved_k(e, k) => CardRead::ThisWay,
        _ => CardRead::None,
    }
}

fn puts_moved_k(l: &Library, k: usize) -> bool {
    matches!(
        l,
        Library::Put {
            from: Chosen::Set(ObjSet::Moved(i)),
            ..
        } if usize::from(*i) == k
    )
}

/// How a condition reads effect `k`'s moved set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CardRead {
    None,
    TheCard,
    ThisWay,
}

fn cond_reads_k(c: &Cond, k: usize) -> CardRead {
    match c {
        Cond::Compare(Value::Count(s), cmp, Value::Fixed(n))
            if is_moved_k(s, k)
                && matches!(
                    (cmp, n),
                    (Cmp::Ge, 1) | (Cmp::Gt, 0) | (Cmp::Eq, 0) | (Cmp::Lt, 1)
                ) =>
        {
            match &**s {
                ObjSet::MovedWhere(_, f) if !names_zone(f) => CardRead::TheCard,
                _ => CardRead::None,
            }
        }
        Cond::All(v) | Cond::Any(v) => {
            let mut out = CardRead::None;
            for x in v {
                match cond_reads_k(x, k) {
                    CardRead::None => {}
                    CardRead::TheCard => out = CardRead::TheCard,
                    CardRead::ThisWay => return CardRead::ThisWay,
                }
            }
            out
        }
        Cond::Not(x) => cond_reads_k(x, k),
        _ => {
            if mentions_moved_k(c, k) {
                CardRead::ThisWay
            } else {
                CardRead::None
            }
        }
    }
}

fn is_moved_k(s: &ObjSet, k: usize) -> bool {
    matches!(
        s,
        ObjSet::Moved(i) | ObjSet::MovedWhere(i, _) | ObjSet::MovedBefore(i, _)
            if usize::from(*i) == k
    )
}

fn names_zone(f: &Filter) -> bool {
    matches!(f, Filter::Zone(_))
        || matches!(f, Filter::AllOf(v) | Filter::AnyOf(v) if v.iter().any(names_zone))
}

fn mentions_moved_k<T: core::fmt::Debug>(x: &T, k: usize) -> bool {
    let text = format!("{x:?}");
    let exact = format!("Moved({k})");
    let where_ = format!("MovedWhere({k},");
    let before = format!("MovedBefore({k},");
    text.contains(&exact) || text.contains(&where_) || text.contains(&before)
}

/// Extracts [`Pick`] from a dynamically counted sacrifice sentinel.
pub(super) fn counted_pick(e: &Effect) -> Option<&Pick> {
    let Effect::If {
        cond: Cond::All(v),
        then,
        otherwise,
    } = e
    else {
        return None;
    };
    let [
        Effect::Pick(pick),
        Effect::Sacrifice {
            players,
            set: ObjSet::Moved(k),
            one: false,
        },
    ] = then.as_slice()
    else {
        return None;
    };
    (v.is_empty()
        && otherwise.is_empty()
        && *players == PlayerSet::One(pick.by)
        && *k == pick.keep
        && pick.n.is_some())
    .then_some(pick)
}

/// Compiles a single-player dynamically counted sacrifice when `e` matches [`counted_pick`]
/// (CR 701.21a, 608.2d, 609.3).
pub(super) fn counted_if(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    Some(counted_one(counted_pick(e)?, c, t))
}

/// The battlefield filter of the set a counted sacrifice is picked from, or why it cannot be
/// asked here.
pub(super) fn counted_check<'a>(
    from: &'a ObjSet,
    c: &Compiled,
    t: &Text<'_>,
) -> Result<&'a Filter, Refusal> {
    if c.in_mana_ability() {
        return Err("engine:sacrifice in a mana ability".into());
    }
    // CR 101.4: all players' picks are made before any are sacrificed; a
    // dynamic sacrifice inside a multi-step `ForEachPlayer` loop would
    // sacrifice seat by seat.
    if !t.bound.is_empty() {
        return Err("engine:sacrifice choice in a loop".into());
    }
    if t.batched {
        return Err("engine:sacrifice choice in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = from
    else {
        return Err("engine:sacrifice set".into());
    };
    Ok(filter)
}

/// Emits into register `k` the word of a `CHOOSE_OBJ` for `seat`, a pick in a loop over the players that joins set
/// register `all` after it: `bits` say how many, and the later players know what is in `all` by then (CR 101.4b).
pub(super) fn after_word(
    k: u8,
    (seat, bits): (&str, u32),
    all: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) {
    c.words
        .push(bits | choose_hand::pack(0, 0, choose_hand::after(0, all)));
    t.lines
        .push(format!("ADD r{k}, {seat}, k@F{}", c.words.len() - 1));
}

/// Emits clamped dynamic-count `CHOOSE_OBJ` into `dest`, optionally unioning
/// into `union`, skipping cleanly when the clamped count is 0 (CR 609.3).
pub(super) fn emit_counted_choose(
    n: &str,
    seat: &str,
    filter: &Filter,
    dest: u8,
    union: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let k = t.reg()?;
    t.lines.push(format!("MAX r{k}, {n}, #0"));
    t.lines.push(format!("MIN r{k}, r{k}, #127"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("MUL r{k}, r{k}, #256"));
    t.lines.push(format!("ADD r{k}, r{k}, {seat}"));
    if let Some(all) = union {
        after_word(k, (&format!("r{k}"), 0), all, c, t);
    }
    let f = filter_ref(c, filter, t)?;
    t.lines.push(format!("CHOOSE_OBJ r{dest}, {f}, r{k}"));
    if let Some(all) = union {
        t.lines.push(format!("SET_OP s{all}, s{dest}, #2"));
    }
    let after = t.pc();
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{k}, #{after}");
    }
    Ok(())
}

/// Captures LKI reads, moves `set` with cause sacrifice, and records `this_way`.
pub(super) fn finish_counted(set: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    capture(set, true, t)?;
    t.lines.push(format!(
        "MOVE_SET s{set}, #3, #{}",
        2 | t.this_way.lki_flag()
    ));
    record_this_way(t);
    Ok(())
}

fn counted_one(pick: &Pick, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let filter = counted_check(&pick.from, c, t)?;
    let n_expr = pick.n.as_ref().ok_or("engine:sacrifice count")?;
    let set = free_set(t, "sacrifice")?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    let mark = t.next;
    let n = super::amount(n_expr, c, t)?;
    let seat = player(&pick.by, t)?;
    emit_counted_choose(&n, &seat, filter, set, None, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    finish_counted(set, t)
}

/// The op for one object's regeneration shield, for the turn (CR 701.19a, 514.2).
pub(super) fn regenerate(o: &str) -> String {
    format!("REGENERATE {o}, #0")
}

/// The op that removes all damage marked on one object: as much as there can be (CR 120.6).
pub(super) fn heal(o: &str) -> String {
    format!("REMOVE_DAMAGE {o}, #{}", i16::MAX)
}

/// The op for one object that can't be regenerated this turn (CR 701.19c).
pub(super) fn cant_regenerate(o: &str) -> String {
    format!("REGENERATE {o}, #{}", gx_prog::op::CANT_REGENERATE)
}

/// The op for one object's destruction that can't be regenerated: no
/// regeneration shield replaces it (CR 701.8, 701.19c).
pub(super) fn destroy_no_regen(o: &str) -> String {
    format!("DESTROY_NO_REGEN {o}")
}

/// CR 608.2c, 101.4: inside a loop over players, "the chosen object of that player" is the one
/// member of the pick's kept set (effect `id`) whose controller is the loop's seat register
/// (`Relation::TargetPlayer(s)` after binding). Rewrites such a shared-type test to the one
/// picked object, and returns the set, effect id and seat register of the first one found.
fn bound_share(set: &ObjSet) -> Option<(ObjSet, u8, u8)> {
    fn filter(f: &Filter, found: &mut Option<(u8, u8)>) -> Filter {
        match f {
            Filter::AllOf(v) => Filter::AllOf(v.iter().map(|x| filter(x, found)).collect()),
            Filter::AnyOf(v) => Filter::AnyOf(v.iter().map(|x| filter(x, found)).collect()),
            Filter::Not(x) => Filter::Not(Box::new(filter(x, found))),
            Filter::SharesWithSet(p, s) => {
                if let ObjSet::MovedWhere(id, inner) = &**s
                    && let Filter::Controller(Relation::TargetPlayer(seat)) = &**inner
                    && let Some(p) = match p {
                        gx_ir::filter::SetProp::Colours => Some(gx_ir::filter::SharedProp::Colours),
                        gx_ir::filter::SetProp::CardTypes => {
                            Some(gx_ir::filter::SharedProp::CardTypes)
                        }
                        gx_ir::filter::SetProp::CreatureTypes => {
                            Some(gx_ir::filter::SharedProp::CreatureTypes)
                        }
                        _ => None,
                    }
                {
                    if found.is_some_and(|(i, r)| (i, r) != (*id, *seat)) {
                        return f.clone();
                    }
                    *found = Some((*id, *seat));
                    return Filter::SharesWith(p, ObjRef::Picked(u8::MAX));
                }
                f.clone()
            }
            other => other.clone(),
        }
    }
    fn objset(s: &ObjSet, found: &mut Option<(u8, u8)>) -> ObjSet {
        match s {
            ObjSet::Zone {
                zone,
                players,
                filter: f,
            } => ObjSet::Zone {
                zone: *zone,
                players: *players,
                filter: filter(f, found),
            },
            ObjSet::Without(all, those) => {
                ObjSet::Without(Box::new(objset(all, found)), Box::new(objset(those, found)))
            }
            ObjSet::Union(v) => ObjSet::Union(v.iter().map(|x| objset(x, found)).collect()),
            other => other.clone(),
        }
    }
    let mut found = None;
    let new = objset(set, &mut found);
    found.map(|(id, seat)| (new, id, seat))
}

/// Emits the loop over the kept set of `id` that leaves the register holding its one member
/// controlled by `seat`.
fn chosen_seat_pick(id: u8, seat: u8, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let set = super::results::moved_reg(id, t)?;
    let (r, m, k) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{r}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "GET r{k}, r{m}, #{}",
        gx_prog::filter::prop::CONTROLLER
    ));
    t.lines.push(format!("EQ r{k}, r{k}, r{seat}"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("LOAD r{r}, r{m}"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines[head] = format!("FOR_EACH_IN r{m}, s{set}, #{end}");
    // Wrong compile (scenario mutant, CR 608.2c): every pick passes, so the last one stays.
    let pass = if crate::toggle::on("pick-of-any-seat") {
        skip + 1
    } else {
        next
    };
    t.lines[skip] = format!("JUMP_IF_NOT r{k}, #{pass}");
    Ok(r)
}

/// Whether `set` is a battlefield set (or all of one without some).
fn holds_ground(set: &ObjSet) -> bool {
    let ground = |s: &ObjSet| {
        matches!(
            s,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        )
    };
    match set {
        ObjSet::Without(all, _) => ground(all),
        other => ground(other),
    }
}

/// A fixed sacrifice of the set `new_set` with the per-seat pick register of `id` in place.
fn bound_fixed(
    new_set: &ObjSet,
    id: u8,
    seat: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let chosen = chosen_seat_pick(id, seat, t)?;
    t.picked.push(chosen);
    let out = line_fixed_at(&PlayerSet::All, new_set, c, t);
    t.picked.pop();
    out
}

/// The host of a sacrificed Aura that leaves with its host (CR 704.5m), else `None`.
fn attached_host(
    set: &ObjSet,
    players: &PlayerSet,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    const HOST_SET: [ObjRef; 2] = [ObjRef::AttachedToSourceLki, ObjRef::AttachedToSource];
    let mut host = None;
    for r in HOST_SET {
        if matches!(
            (set, players),
            (
                ObjSet::One(s),
                PlayerSet::One(PlayerRef::ControllerOf(c))
            ) if *s == r && *c == r
        ) {
            host = Some(r);
        }
    }
    match host {
        Some(_) => super::host_lki(t).map(Some),
        None => Ok(None),
    }
}

/// A fixed sacrifice of a battlefield set by its controller.
fn fixed_all(set: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !holds_ground(set) {
        return Err("engine:sacrifice set".into());
    }
    if t.this_way.read() && !t.batched {
        return sacrifice_all_this_way(set, c, t);
    }
    each_obj(set, t.batched, true, t, c, |o| format!("MOVE {o}, #3, #2"))
}
