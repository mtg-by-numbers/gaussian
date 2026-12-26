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

use super::{Compiled, Text, each_obj, filter_ref_regs, player};
use crate::filter::Refusal;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_prog::filter::prop;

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
    let s = format!("s{i}");
    let choose = format!("CHOOSE_OBJ r{i},");
    t.lines.iter().any(|l| {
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
pub(super) fn free_set(t: &Text<'_>, what: &str) -> Result<u8, Refusal> {
    (0..MAX_SET)
        .find(|&i| !names_set(t, i))
        .ok_or_else(|| format!("engine:{what} beside a set register"))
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

/// Compiles an optional single-permanent `Effect::Sacrifice` (`min` 0, `max` 1,
/// CR 608.2d) into `t`.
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
    if !c.adds.is_empty() {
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
    let f = filter_ref_regs(c, chosen_filter, t)?;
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
    if *set == ObjSet::One(ObjRef::Source) {
        return source(players, t);
    }
    if let ObjSet::One(ObjRef::Target(i)) = *set {
        let obj = super::resolve_obj(ObjRef::Target(i), t)?;
        return fixed_obj(players, &obj, false, t).map(|_| ());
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
    if matches!(
        (set, players),
        (
            ObjSet::One(ObjRef::AttachedToSourceLki),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSourceLki))
        ) | (
            ObjSet::One(ObjRef::AttachedToSource),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource))
        )
    ) {
        let host = super::host_lki(t)?;
        t.lines.push(format!("MOVE {host}, #3, #2"));
        return Ok(());
    }
    match players {
        PlayerSet::One(PlayerRef::You) if !requires_you(set) => {
            Err("engine:sacrifice players".into())
        }
        PlayerSet::All | PlayerSet::One(PlayerRef::You) => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            } = set
            else {
                return Err("engine:sacrifice set".into());
            };
            if t.this_way.read() && !t.batched {
                return sacrifice_all_this_way(set, c, t);
            }
            each_obj(set, t.batched, true, t, c, |o| format!("MOVE {o}, #3, #2"))
        }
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
        let s = player(&PlayerRef::You, t)?;
        let k = t.reg()?;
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
    source_at(players, false, t).map(|_| ())
}

/// "Sacrifice this" that a reflexive trigger follows (CR 603.12): the move is
/// a `MOVE_SET` of a set holding the source, so the set says whether it was
/// sacrificed (a member a replacement sent elsewhere is dropped, 614.1a);
/// returns the register counting it, 0 when the source had left or another
/// player controls it.
pub(super) fn source_counted(players: &PlayerSet, t: &mut Text<'_>) -> Result<u8, Refusal> {
    source_at(players, true, t)?.ok_or_else(|| "engine:reflexive after Sacrifice".into())
}

/// [`source`], or [`source_counted`] when `counted`.
fn source_at(players: &PlayerSet, counted: bool, t: &mut Text<'_>) -> Result<Option<u8>, Refusal> {
    fixed_obj(players, "ctx.self", counted, t)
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
    if *players != PlayerSet::One(PlayerRef::You) && !own {
        return Err("engine:sacrifice players".into());
    }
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
    let you = if own {
        String::new()
    } else {
        player(&PlayerRef::You, t)?
    };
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
    if !c.adds.is_empty() {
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
    let f = filter_ref_regs(c, filter, t)?;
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
    t.lines.push(format!("MOVE_SET s{set_reg}, #1, #0"));
    Ok(())
}

// "For each creature sacrificed (destroyed) this way" (CR 608.2c, 400.7j).

/// The refusal for a moved set this compile cannot serve.
pub(super) const THIS_WAY: &str = "compile:this way set";

/// What a body's "this way" reads need while it compiles ([`record_this_way`], [`count_this_way`]).
#[derive(Default)]
pub(super) struct ThisWay {
    /// Bit `k` set: a `Moved*` read in the body reads effect `k`'s move.
    reads: u8,
    /// Bit `k` set: `MovedBefore(k, _)` needs `MOVE_SET` LKI capture (bit 8).
    lki_reads: u8,
    /// The index of the top-level effect being compiled.
    pub(super) at: usize,
    /// Each recorded move: (effect index, set register, the pc after its
    /// `MOVE_SET`).
    pub(super) moves: Vec<(usize, u8, usize)>,
    /// Each recorded move of one target: (effect index, target index).
    pub(super) of_target: Vec<(usize, u8)>,
    /// Bit `k` set: effect `k` is an exile a later return reads (`until::mask`).
    pub(super) returns: u8,
    /// Bit `k` set: that return is at the next end step, not when the source
    /// leaves (`m1p_delayed::mask`).
    ends: u8,
    /// Bit `k` set: `until::exile` compiled effect `k` with its return.
    pub(super) returned: u8,
    /// Each `(k, p)` a later `Sum(p, Moved(k))` reads ([`prop_reads`]).
    props: Vec<(usize, Prop)>,
    /// Each captured read: (effect index, property, the register holding it).
    captured: Vec<(usize, Prop, u8)>,
    /// Each read of a move made right after it, and its register (`look_back`).
    pub(super) kept: Vec<(gx_ir::value::Value, u8)>,
    /// The body's reads of what an earlier move did (`look_back::before`).
    pub(super) reads_back: Vec<gx_ir::value::Value>,
    /// Bit `k` set: effect `k` is a mill of the ability's controller.
    yours: u8,
    /// Bit `k` set: effect `k` is a mill (of any player set); bit `8 + k`: it is
    /// a discard, whose set also holds a card a replacement sent on (CR 701.9c).
    pub(super) milled: u16,
    /// Each recorded single-card draw: (effect index, register filled by `DRAWN`).
    drawn: Vec<(usize, u8)>,
    /// The steps being compiled only read the move of the one before them in
    /// a "may" (`flow::may`): none of them is read itself.
    pub(super) quiet: bool,
}

impl ThisWay {
    /// The state for compiling `b`.
    pub(super) fn new(b: &Body) -> ThisWay {
        let ends = super::m1p::delayed::mask(b);
        let (reads, lki_reads) = super::asof::Plan::of(b).this_way();
        let props = prop_reads(b);
        ThisWay {
            reads,
            lki_reads: lki_reads | destroyed_props(b, &props),
            returns: super::until::mask(b) | ends,
            ends,
            props,
            reads_back: (super::targets::reads_back(&b.effects).into_iter())
                .map(|x| x.0)
                .collect(),
            ..ThisWay::default()
        }
    }

    /// Whether an earlier instruction recorded a move for a later read.
    pub(crate) fn has_moves(&self) -> bool {
        !self.moves.is_empty()
    }

    /// Whether a later return reads the exile of the effect being compiled.
    pub(super) fn returns(&self) -> bool {
        self.at < 8 && self.returns & (1 << self.at) != 0
    }

    /// Whether the return of the exile being compiled is at the next end step.
    pub(super) fn ends(&self) -> bool {
        self.at < 8 && self.ends & (1 << self.at) != 0
    }

    /// Notes that the effect being compiled milled the controller's library.
    pub(super) fn note_yours(&mut self) {
        if self.at < 8 {
            self.yours |= 1 << self.at;
        }
    }

    /// Whether effect `k` milled the controller's library.
    pub(super) fn yours(&self, k: u8) -> bool {
        k < 8 && self.yours & (1 << k) != 0
    }

    /// Notes that the effect being compiled milled cards into a set register.
    pub(super) fn note_milled(&mut self) {
        if self.at < 8 {
            self.milled |= 1 << self.at;
        }
    }

    /// Whether effect `k` milled cards into a set register.
    pub(super) fn is_milled(&self, k: u8) -> bool {
        k < 8 && self.milled & (1 << k) != 0
    }

    /// Whether some line reads the move of an effect before index `j`.
    pub(super) fn reads_before(&self, j: usize) -> bool {
        let below = 1u16
            .checked_shl(u32::try_from(j).unwrap_or(u32::MAX))
            .map_or(u16::MAX, |b| b - 1);
        u16::from(self.reads) & below != 0
    }

    /// Whether effect `k`'s move captures its members' last-known images
    /// (`MOVE_SET` cause bit 8), so a read folds them after the move.
    pub(super) fn lki_of(&self, k: u8) -> bool {
        k < 8 && self.lki_reads & (1 << k) != 0
    }

    /// Whether a later instruction reads the move of the effect being compiled.
    pub(super) fn read(&self) -> bool {
        !self.quiet && self.at < 8 && self.reads & (1 << self.at) != 0
    }
    pub(super) fn lki_flag(&self) -> u16 {
        if !self.quiet && self.at < 8 && self.lki_reads & (1 << self.at) != 0 {
            0x100
        } else {
            0
        }
    }

    /// One past the highest scalar register holding captured properties or drawn cards.
    pub(super) fn live_floor(&self) -> u8 {
        let cap = self
            .captured
            .iter()
            .map(|&(_, _, r)| r + 1)
            .max()
            .unwrap_or(0);
        let drn = self.drawn.iter().map(|&(_, r)| r + 1).max().unwrap_or(0);
        let kept = self.kept.iter().map(|k| k.1 + 1).max().unwrap_or(0);
        cap.max(drn).max(kept)
    }
}

/// Notes that the single-card `Draw` being compiled left its drawn card in
/// register `reg` (CR 121.6c, 614.11b).
pub(super) fn record_drawn(t: &mut Text<'_>, reg: u8) {
    if t.this_way.read() {
        t.this_way.drawn.push((t.this_way.at, reg));
    }
}

/// The register holding the card effect `k`'s single-card `Draw` drew, if any.
pub(super) fn drawn_reg(k: u8, t: &Text<'_>) -> Option<u8> {
    t.this_way
        .drawn
        .iter()
        .find(|&&(at, _)| at == usize::from(k))
        .map(|&(_, reg)| reg)
}

/// Notes that the effect being compiled left its move in set register `reg`,
/// when a later instruction reads it.
pub(super) fn record_this_way(t: &mut Text<'_>) {
    let Some(reg) = t.lines.last().and_then(|l| {
        l.strip_prefix("MOVE_SET s")?
            .split(',')
            .next()?
            .parse::<u8>()
            .ok()
    }) else {
        return;
    };
    record_this_way_reg(t, reg);
}

/// Notes that the effect being compiled left its moved objects in set register
/// `reg`, when a later instruction reads it.
pub(super) fn record_this_way_reg(t: &mut Text<'_>, reg: u8) {
    if t.this_way.read() {
        let at = (t.this_way.at, reg, t.lines.len());
        t.this_way.moves.push(at);
    }
}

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
    t.lines.push(format!(
        "MOVE_SET s{reg}, #{zone}, #{}",
        u16::from(cause) | t.this_way.lki_flag()
    ));
    record_this_way(t);
    super::look_back::arrived(tested, reg, t)?;
    super::mill_this_way::note_target_move(s, reg, c, t)?;
    super::linked::moved(reg, zone, t)
}

/// The set register effect `k` left, when nothing since has changed it.
pub(crate) fn moved_reg(k: u8, t: &Text<'_>) -> Result<u8, Refusal> {
    moved_reg_in(k, false, t)
}
pub(super) fn moved_reg_in(k: u8, allow_batched: bool, t: &Text<'_>) -> Result<u8, Refusal> {
    let Some(&(_, reg, from)) = t.this_way.moves.iter().find(|m| m.0 == usize::from(k)) else {
        return Err(THIS_WAY.into());
    };
    let name = format!("s{reg}");
    let set_op_dst = format!("SET_OP {name},");
    let touched = t.lines[from..]
        .iter()
        .filter(|l| {
            !l.starts_with("COUNT_SET ")
                && !l.starts_with("FOR_EACH_IN ")
                && !(l.starts_with("SET_OP ") && !l.starts_with(&set_op_dst))
        })
        .any(|l| {
            (reg == 0 && l.starts_with("SEARCH "))
                || l.split(|ch: char| !ch.is_ascii_alphanumeric())
                    .any(|w| w == name)
        });
    if (!allow_batched && t.batched) || touched {
        return Err(THIS_WAY.into());
    }
    Ok(reg)
}

/// `Count(Moved(k))`: the size of the set effect `k`'s move left.
pub(super) fn count_this_way(k: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let reg = moved_reg(k, t)?;
    // Scenario mutant: the moved set is read as empty, as when the move kept no set.
    if crate::toggle::on("moved-count-reads-empty") {
        return Ok("#0".into());
    }
    // Scenario mutant: the sacrifice nobody could make counts as made.
    if crate::toggle::on("moved-count-never-none") {
        return Ok("#1".into());
    }
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s{reg}, #0"));
    Ok(format!("r{d}"))
}

/// Each `(k, p)` the body reads as `Sum(p, Moved(k))`: "that creature's
/// toughness" after the sacrifice at effect `k` (CR 608.2h). Read from the
/// effects' debug text so every effect kind is covered without a walker of
/// its own: a read this misses finds no capture and refuses at the read
/// ([`moved_prop`]), and one it finds in a nested body only costs ops.
fn prop_reads(b: &Body) -> Vec<(usize, Prop)> {
    let text = format!("{:?}", b.effects);
    let mut out = Vec::new();
    for k in 0..8usize {
        for (p, name) in [
            (Prop::Power, "Power"),
            (Prop::Toughness, "Toughness"),
            (Prop::ManaValue, "ManaValue"),
        ] {
            if text.contains(&format!("Sum({name}, Moved({k}))")) {
                out.push((k, p));
            }
        }
    }
    out
}

/// Bit `k` set: effect `k` is a destroy whose members' property a later
/// `Sum(p, Moved(k))` reads. A destroy may spare a member (indestructible, a
/// regeneration shield), so the read is not captured before the move but
/// folded after it over the members that moved, each as it last existed
/// (`MOVE_SET` cause bit 8; CR 608.2h, 701.8a, 701.19a).
fn destroyed_props(b: &Body, props: &[(usize, Prop)]) -> u8 {
    // Scenario mutant: the read is captured before the destroy, a spared
    // member included (`mill_this_way::destroy_this_way`).
    if crate::toggle::on("destroyed-sum-before-move") {
        return 0;
    }
    props
        .iter()
        .filter(|(k, _)| {
            *k < 8
                && matches!(
                    b.effects.get(*k),
                    Some(Effect::Destroy(_) | Effect::DestroyNoRegen(_))
                )
        })
        .fold(0, |m, (k, _)| m | 1 << k)
}

/// The prop code of `p` (`GET`'s operand).
fn prop_code(p: Prop) -> u8 {
    match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
    }
}

/// Reads each property a later instruction reads of the objects chosen into
/// set register `s`, before they move: the sum over its members as they last
/// existed on the battlefield (CR 608.2h). `many`: the set can hold several
/// members, so each read adds into its register.
pub(super) fn capture(s: u8, many: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    let at = t.this_way.at;
    let wanted: Vec<Prop> = t
        .this_way
        .props
        .iter()
        .filter(|(k, _)| *k == at)
        .map(|(_, p)| *p)
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    // One loop register, and one register per property read. A set of at most
    // one member (one player, one pick) reads with a plain `GET`; one of
    // several adds each member's read into the register through a scratch
    // one. An empty set leaves 0.
    let o = t.reg()?;
    let regs = wanted
        .iter()
        .map(|_| t.reg())
        .collect::<Result<Vec<u8>, Refusal>>()?;
    for &d in &regs {
        t.lines.push(format!("LOAD r{d}, #0"));
    }
    let head = t.pc();
    t.lines.push(String::new());
    let tmp = if many { Some(t.reg()?) } else { None };
    for (p, d) in wanted.iter().zip(&regs) {
        if let Some(v) = tmp {
            t.lines.push(format!("GET r{v}, r{o}, #{}", prop_code(*p)));
            t.lines.push(format!("ADD r{d}, r{d}, r{v}"));
        } else {
            t.lines.push(format!("GET r{d}, r{o}, #{}", prop_code(*p)));
        }
        t.this_way.captured.push((at, *p, *d));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{s}, #{end}");
    }
    Ok(())
}

/// `Sum(p, Moved(k))`: the register effect `k`'s sacrifice read `p` into
/// before the move ([`capture`]); `compile:this way set` when it read none.
pub(super) fn moved_prop(k: u8, p: Prop, t: &Text<'_>) -> Result<String, Refusal> {
    t.this_way
        .captured
        .iter()
        .find(|c| c.0 == usize::from(k) && c.1 == p)
        .map(|c| format!("r{}", c.2))
        .ok_or_else(|| THIS_WAY.into())
}

/// The op for one object's regeneration shield, for the turn (CR 701.19a, 514.2).
pub(super) fn regenerate(o: &str) -> String {
    format!("REGENERATE {o}, #0")
}

/// The op for one object's destruction that can't be regenerated: no
/// regeneration shield replaces it (CR 701.8, 701.19c).
pub(super) fn destroy_no_regen(o: &str) -> String {
    format!("DESTROY_NO_REGEN {o}")
}
