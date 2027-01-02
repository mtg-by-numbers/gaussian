//! `gx-compile::routine::keyword_act`: `Effect::KeywordAct` (CR 701) as
//! routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `KeywordAct::Connive(o, Fixed(n))`, `o` the source or a target | `GET rW, o, #CONTROLLER`; `DRAW rW, #n`; `ADD rK, rW, #(n << 8)`; `CHOOSE_HAND rN, #any, rK`; `MOVE_SET sN, #GRAVEYARD, #DISCARD`; `LOAD rA, #0`; `FOR_EACH_IN rO, sN, #end`; `TEST rY, #nonland, rO`; `ADD rA, rA, rY`; `NEXT`; `JUMP_IF_NOT rA, #done`; `ADD_COUNTERS o, #PLUS_ONE, rA` | 701.50a, 701.50e |
//! | `KeywordAct::ExtraTurn(p)` | `ADD_TURN p` | 500.7 |
//! | `KeywordAct::SkipNext { player, part }` | `SKIP_NEXT player, #part` | 500.11, 614.10 |
//! | `KeywordAct::BecomeDayNight(d)` | `DESIGNATE ctx.controller, #DESIGNATE_DAY_NIGHT, #1` (day) or `#2` (night) | 732.1 |
//! | `KeywordAct::PhaseOut(s)`, a set or one object | `PHASE_OUT o`, in one batch over a set | 702.26a, 702.26g |
//! | `KeywordAct::PhaseOutUntilLeaves { .. }` | the same and one return record, unless the source has left (`until::phase_out`) | 610.4 |
//! | `KeywordAct::Monstrosity(n)` | `GET rM, ctx.self, #MONSTROUS`; `JUMP_IF rM, #end`; `ADD_COUNTERS ctx.self, #PLUS_ONE, n`; `DESIGNATE ctx.self, #OBJ_MONSTROUS, #0` | 701.37a, 701.37b |
//! | `KeywordAct::EndTurn`, `EndCombat` | `END_TURN`, `END_COMBAT`, the last instruction ([`end_is_last`]) | 725.1, 725.2 |
//! | `KeywordAct::TurnFaceUp(s)`, `Unattach(s)`, `BecomeBlocked(s)` | `TURN_FACE_UP o`, `UNATTACH o`, `BECOME_BLOCKED o`, in one batch over a set | 708.8, 701.3d, 509.1h |
//! | `KeywordAct::TimeTravel` | two pick lists, then the counters of both in one batch (`time_travel`) | 701.56a |
//! | `KeywordAct::CastKeptCard` | `COPY_OF_CARD sN, ctx.event_n, ctx.controller`; `CAST sN, #flags, #65535`, free, one or none | 702.192a, 707.12 |
//! | `KeywordAct::Pair(s)` | `DESIGNATE o, #DESIGNATE_PAIR, ctx.self`, `o` the one object or the pick (`chosen`) | 702.95b, 702.95c |
//! | `KeywordAct::Airbend(o)` | `AIRBEND o, #i`, `i` the permission in `Compiled::permits` | 701.65a |
//! | `KeywordAct::Suspect(s)`, `Unsuspect(s)` | `ADD_EFFECT` of the marked parts, `UNDESIGNATE o, OBJ_SUSPECT`, one per object | 701.60a, 701.60c |
//! | `KeywordAct::AirbendEach(s)` | `AIRBEND o, #i`, in one batch over a set | 701.65a, 608.2f |
//! | `KeywordAct::Manifest { who, kind, count }` | `ADD rN, count, #0`; `MAX rN, rN, #0`; per card: `JUMP_IF_NOT rN, #end`; `MANIFEST rD, who, #kind`; `SUB rN, rN, #1`; `JUMP #head` (one `MANIFEST` for a count of 1) | 701.40a, 701.40e, 701.58a, 701.62a |
//! | `KeywordAct::CountersOnChosen { set, counter, n }` | the pick, then `ADD_COUNTERS` on it (`chosen`) | 122.1, 608.2d, 701.71a |
//! | `KeywordAct::Clash { with, won, lost }` | the opponent chosen, both reveal, each may bottom, the move, the effects of `win` when the controller's value is greater (`clash`) | 701.30a-d |
//! | `KeywordAct::KeepChosen(k)` | `DESIGNATE ctx.self, #DESIGNATE_KEEP_CHOICE + kind * 256, value` ([`chosen`]) | 607.2d |
//! | `KeywordAct::ChosePlayer { binding, chooser, from }` | `CHOOSE_SEAT` among the set ([`pick_player`]); the instructions after it read the seat's register | 608.2d, 102.3 |
//!
//! The permanent's controller draws, then discards, then the permanent gets a
//! +1/+1 counter for each nonland card of the set the discard collected (the
//! cards that reached the graveyard, not a graveyard's count before and
//! after). `GET` reads a permanent that has left the battlefield as it last
//! existed, so its last controller still draws and discards (CR 701.50c); the
//! counter on a gone object does nothing (CR 608.2b). An empty library or
//! hand still connives (CR 701.50f). A count read from the game is read once,
//! before the draw, and 0 of it is no connive at all (CR 701.50e). A constant
//! over 31, the event subject (several permanents connive at once, CR 701.50f) and
//! a body in a batch refuse by name.
//!
//! An extra turn goes right after the current turn, ahead of those added
//! earlier (CR 500.7): the engine's `ADD_TURN` does it, so two extra turns are
//! two ops. Monstrosity reads the monstrous
//! flag first: a permanent that is monstrous already gets nothing, no counter
//! and no second designation; a source that is gone has no flag and nothing
//! to put the counters on (CR 701.37a, 608.2b). A monstrosity in a batch
//! refuses by name.

mod attraction;
mod chosen;
mod suspect;
mod time_travel;

use super::pick_player;
use super::sacrifice::free_set;
use super::{
    Compiled, Text, counter::PLUS_ONE, emit_choose_hand_word, filter_ref, guards::resolve_obj,
};
use crate::filter::Refusal;
use gx_ir::effect::{KeywordAct, ManifestKind};
use gx_ir::filter::{CardType, Designation, Filter, ObjRef, ObjSet, PlayerRef, Relation, Zone};
use gx_ir::flow::DayNight;
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::{SHIELD_SKIP_STEP_THIS_TURN, choose_hand};
use gx_prog::side::{Permit, price, until};

/// The most cards one `CHOOSE_HAND` picks (bits 8-12 of its seat word).
const PICK_MAX: i32 = 31;
/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u8 = 3;
/// `MOVE_SET`'s cause operand: `Cause::Discard` (`gx-state::zone`).
const DISCARD: u8 = 4;
/// `DESIGNATE`'s id of the city's blessing (`gx_state::event::designation::CITYS_BLESSING`,
/// CR 702.131c).
const CITYS_BLESSING: u8 = 2;

/// Compiles `Effect::KeywordAct(a)` into `t`.
pub(super) fn line(a: &KeywordAct, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match a {
        KeywordAct::Connive(o, n) => connive(*o, n, c, t),
        KeywordAct::ExtraTurn(p) => extra_turn(p, t),
        KeywordAct::Monstrosity(n) => monstrosity(n, c, t),
        KeywordAct::PhaseOut(s) => phase_out(s, c, t),
        KeywordAct::PhaseOutUntilLeaves { objects, tapped } => {
            super::until::phase_out(objects, *tapped, c, t)
        }
        KeywordAct::Manifest {
            who,
            library,
            kind,
            count,
        } => manifest((who, library.as_ref()), *kind, count, c, t),
        KeywordAct::RingTempts(p) => ring_tempts(p, c, t),
        KeywordAct::BecomeDayNight(d) => become_day_night(*d, t),
        KeywordAct::Airbend(o) => airbend(*o, c, t),
        KeywordAct::AirbendEach(s) => airbend_each(s, c, t),
        KeywordAct::BecomeCrewed => become_crewed(t),
        KeywordAct::Exploit => chosen::exploit(c, t),
        KeywordAct::Did(p, deed) => super::acts::line(p, *deed, t),
        KeywordAct::Evolve(n) => super::acts::evolve(n, c, t),
        KeywordAct::OpenAttraction(p) => attraction::open(p, t),
        KeywordAct::RollToVisit(p) => attraction::roll(p, t),
        KeywordAct::Suspect(s) => suspect::suspect(s, c, t),
        KeywordAct::Unsuspect(s) => suspect::unsuspect(s, c, t),
        KeywordAct::AttachChosen { .. } => super::attach::chosen(a, false, &[], c, t),
        KeywordAct::Clash { with, won, lost } => super::clash::line(*with, (won, lost), c, t),
        KeywordAct::ChosePlayer {
            binding,
            chooser,
            from,
            only,
            at_random: false,
            gains,
        } => {
            let among = (from, only.as_ref());
            pick_player::bind(*binding, chooser, (among, gains.as_ref()), c, t)
        }
        KeywordAct::ChosePlayer { only: Some(_), .. } => {
            Err("engine:player drawn from some of them".into())
        }
        KeywordAct::ChosePlayer { binding, from, .. } => {
            pick_player::bind_random(*binding, from, t)
        }
        KeywordAct::AttackNextTurn { player, object } => attack_next_turn(player, *object, t),
        KeywordAct::CountersOnChosen { set, counter, n } => {
            chosen::counters_on(set, *counter, n, c, t)
        }
        KeywordAct::SkipNext { player, part } => skip_next(player, *part, t),
        KeywordAct::SkipThisTurn { player, part } => skip_this_turn(player, *part, t),
        KeywordAct::EndTurn => end(END_TURN, t),
        KeywordAct::EndCombat => end(END_COMBAT, t),
        KeywordAct::TurnFaceUp(s) => on_battlefield(s, "TURN_FACE_UP", "", c, t),
        // Wrong compile (scenario mutant): an unattach of the object a delayed trigger holds does nothing.
        KeywordAct::Unattach(gx_ir::filter::ObjSet::Held)
            if crate::toggle::on("held-unattach-dropped") =>
        {
            Ok(())
        }
        KeywordAct::Unattach(s) => on_battlefield(s, "UNATTACH", "", c, t),
        KeywordAct::BecomeBlocked(s) => on_battlefield(s, "BECOME_BLOCKED", "", c, t),
        KeywordAct::Become(as_what, s) => become_designated(*as_what, s, c, t),
        KeywordAct::TimeTravel => time_travel::line(c, t),
        KeywordAct::CastKeptCard if t.batched => Err("engine:cast kept card in a batch".into()),
        KeywordAct::CastKeptCard => crate::effects::cast_kept_card(t),
        KeywordAct::Pair(s) => chosen::pair(s, c, t),
        KeywordAct::KeepChosen(k) => chosen::keep(*k, c, t),
        KeywordAct::GetCitysBlessing(p) => {
            let s = super::player(p, t)?;
            t.lines
                .push(format!("DESIGNATE {s}, #{CITYS_BLESSING}, #0"));
            Ok(())
        }
    }
}

const END_TURN: &str = "END_TURN";
const END_COMBAT: &str = "END_COMBAT";

/// The turn or the combat phase ends (CR 725.1, 725.2), which is a step of its own.
fn end(op: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("compile:end of the turn in a batch".into());
    }
    t.lines.push(op.into());
    Ok(())
}

/// Refuses a routine with an instruction after the one that ends the turn or the phase: the
/// engine follows none (CR 725.1), so an effect made after it would be lost.
pub(super) fn end_is_last(lines: &[String]) -> Result<(), Refusal> {
    let end = lines.iter().position(|l| l == END_TURN || l == END_COMBAT);
    let after = end.and_then(|i| lines.get(i + 1..)).unwrap_or(&[]);
    if after.iter().any(|l| l != "RET") {
        return Err("compile:instruction after the end of the turn".into());
    }
    Ok(())
}

/// `op`, with the operands `rest` after the object, for each permanent of `s`. The op does nothing to a card in another zone, so a set that
/// is not on the battlefield refuses.
fn on_battlefield(
    s: &ObjSet,
    op: &str,
    rest: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if matches!(s, ObjSet::Zone { zone, .. } if *zone != Zone::Battlefield)
        || super::linked::picked_mapped(s).is_some()
    {
        return Err(format!("compile:{op} outside the battlefield"));
    }
    super::each_obj(s, t.batched, false, t, c, |o| format!("{op} {o}{rest}"))
}

/// The player `p` skips their next occurrence of `part` (CR 500.11, 614.10).
fn skip_next(p: &PlayerRef, part: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    if part > 4 {
        return Err("compile:skip part".into());
    }
    // Scoped wrong compile (CR 500.11): hits the ability's controller instead
    // of the named player.
    let seat = if crate::toggle::on("skip-next-hits-controller") {
        "ctx.controller".to_owned()
    } else {
        super::player(p, t)?
    };
    // Scoped wrong compile (CR 500.11): skips the upkeep step instead of the
    // named turn, phase or step.
    let part = if crate::toggle::on("skip-next-wrong-part") {
        1
    } else {
        part
    };
    // Scoped wrong compile (CR 614.10b): emits at most one skip per routine,
    // collapsing stacked skips to one.
    let op = format!("SKIP_NEXT {seat}, #{part}");
    if crate::toggle::on("skip-next-collapses-stack") && t.lines.iter().any(|l| l == &op) {
        return Ok(());
    }
    t.lines.push(op);
    Ok(())
}

/// The player `p` skips their next occurrence of step `part` (`0` untap, `1`
/// upkeep, `2` draw) this turn (CR 500.11, 614.10, 514.2): stages a `ONCE`,
/// `END_OF_TURN` step-skip shield row.
fn skip_this_turn(p: &PlayerRef, part: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    if part > 2 {
        return Err("compile:skip part".into());
    }
    let seat = super::player(p, t)?;
    t.lines.push(format!(
        "SHIELD {seat}, #{}, #{SHIELD_SKIP_STEP_THIS_TURN}",
        part + 1
    ));
    Ok(())
}

/// `ATTACK_NEXT_TURN seat, obj` (CR 508.1d, 611.2a): `gx-core`'s `exec::attack_next_turn`
/// writes a row the declare-attackers frame reads at that seat's next turn.
fn attack_next_turn(p: &PlayerRef, o: ObjRef, t: &mut Text<'_>) -> Result<(), Refusal> {
    let s = super::player(p, t)?;
    let d = resolve_obj(o, t)?;
    // Test-only wrong compile (`mutant::cr2_combat`): a requirement lowered as a
    // prohibition would never be read, so nothing is made.
    if !crate::toggle::on("must-attack-as-cant") {
        t.lines.push(format!("ATTACK_NEXT_TURN {s}, {d}"));
    }
    Ok(())
}

/// Each permanent of `s` becomes saddled, which the engine clears as the turn ends (CR 702.171b), or harnessed (CR
/// 701.64a).
fn become_designated(
    as_what: Designation,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compiles (CR 702.171b, 701.64a): nothing is marked.
    let (id, unmarked) = match as_what {
        Designation::Saddled => (OBJ_SADDLED, crate::toggle::on("saddle-undesignated")),
        Designation::Harnessed => (OBJ_HARNESSED, crate::toggle::on("harness-undesignated")),
        _ => return Err("engine:designation by a keyword action".into()),
    };
    if unmarked {
        return Ok(());
    }
    on_battlefield(s, "DESIGNATE", &format!(", #{id}, #0"), c, t)
}

/// The source Vehicle becomes crewed (CR 702.122e): `DESIGNATE ctx.self, #OBJ_CREWED,
/// ctx.controller` stages `Act(CREWED)` when the crew ability resolves.
fn become_crewed(t: &mut Text<'_>) -> Result<(), Refusal> {
    let me = resolve_obj(ObjRef::Source, t)?;
    t.lines
        .push(format!("DESIGNATE {me}, #{OBJ_CREWED}, ctx.controller"));
    Ok(())
}

/// `DESIGNATE`'s object id of a Vehicle becoming crewed (CR 702.122e):
/// `gx_core::control::combat::require::OBJ_CREWED`.
pub const OBJ_CREWED: u8 = 20;

/// `DESIGNATE`'s object id of the saddled designation (CR 702.171b):
/// `gx_core::control::combat::require::OBJ_SADDLED`.
pub const OBJ_SADDLED: u8 = 21;

/// `DESIGNATE`'s object id of the harnessed designation (CR 701.64a):
/// `gx_core::control::combat::require::OBJ_HARNESSED`.
pub const OBJ_HARNESSED: u8 = 40;

/// The permanent `o` is airbent (CR 701.65a): `AIRBEND` exiles it and marks
/// it, on its new object, for its owner to cast for {2} while it stays in
/// exile (`gx-core::exec::airbend`). A scoped wrong compile only exiles it.
fn airbend(o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let card = resolve_obj(o, t)?;
    if crate::toggle::on("airbend-only-exiles") {
        t.lines.push(format!("EXILE {card}"));
    } else {
        let i = airbent(c)?;
        t.lines.push(format!("AIRBEND {card}, #{i}"));
    }
    Ok(())
}

/// Every permanent of the set is airbent, in one batch (CR 701.65a, 608.2f).
/// A scoped wrong compile airbends only the first target of the set.
fn airbend_each(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if crate::toggle::on("airbend-first-target-only")
        && matches!(s, ObjSet::One(ObjRef::Target(i)) if *i > 0)
    {
        return Ok(());
    }
    let i = airbent(c)?;
    super::each_obj(s, t.batched, false, t, c, |o| format!("AIRBEND {o}, #{i}"))
}

/// The permission an airbent card's owner has (CR 701.65a): to cast it for {2} while it is exiled.
fn airbent(c: &mut Compiled) -> Result<u8, Refusal> {
    let row = Permit {
        until: until::WHILE_THERE,
        cast_only: true,
        price: price::TWO,
        ..Permit::PLAIN
    };
    super::cast_permit::made(row, c)
}

/// It becomes day or night (CR 732.1): `DESIGNATE ctx.controller, DAY_NIGHT, #v`.
/// The op leaves a game that already is so alone.
fn become_day_night(d: DayNight, t: &mut Text<'_>) -> Result<(), Refusal> {
    let v = match d {
        DayNight::Day => 1,
        DayNight::Night => 2,
        DayNight::Neither => return Err("engine:become neither day nor night".into()),
    };
    // Scoped wrong compile (CR 732.1): it always becomes day.
    let v = if crate::toggle::on("become-night-is-day") {
        1
    } else {
        v
    };
    let id = gx_prog::enter::DESIGNATE_DAY_NIGHT;
    t.lines
        .push(format!("DESIGNATE ctx.controller, #{id}, #{v}"));
    Ok(())
}

/// `DESIGNATE seat, RING_TEMPT_STEP, emblem`: the seat's Ring level rises by
/// one, and its emblem is made on the first (`gx_core::control::combat::require`,
/// held equal by the scenario crate's `ring_ids_are_the_engine_ones` test).
pub const RING_TEMPT_STEP: u8 = 12;
/// `DESIGNATE seat, RING_TEMPT_ACT, #0`: the event "the Ring tempts you".
pub const RING_TEMPT_ACT: u8 = 13;
/// `ADD_EFFECT`'s duration code "for as long as the controller stays": the
/// Ring-bearer designation ends when its controller changes (CR 701.54a).
const WHILE_CONTROLLED: u16 = 4;

/// The Ring tempts the player `p` (CR 701.54a, 701.54c, 701.54d): the level
/// rises (the emblem is made on the first tempt); the player chooses a
/// creature they control, which becomes their Ring-bearer for as long as they
/// control it, when there is one; and the event happens even with none. The
/// emblem's face is the routine's next one (`CREATE_EMBLEM`'s numbering),
/// linked into operand 2 of the first `DESIGNATE`.
fn ring_tempts(p: &PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:ring tempts in a mana ability".into());
    }
    if t.batched {
        return Err("engine:ring tempts in a batch".into());
    }
    let seat = super::player(p, t)?;
    let face = super::tokens::made(t);
    let set = free_set(t, "ring tempts")?;
    t.lines
        .push(format!("DESIGNATE {seat}, #{RING_TEMPT_STEP}, #{face}"));
    let mine = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let mark = t.next;
    let f = super::filter_ref(c, &mine, t)?;
    t.lines.push(format!("CHOOSE_OBJ r{set}, {f}, {seat}"));
    t.next = mark;
    let part = crate::effects::next_part(t)?;
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("ADD_EFFECT #{part}, r{o}, #{WHILE_CONTROLLED}"));
    super::acts::did(&seat, gx_prog::enter::acts::CHOSE_BEARER, t);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    t.lines
        .push(format!("DESIGNATE {seat}, #{RING_TEMPT_ACT}, #0"));
    Ok(())
}

/// The player `who` manifests, cloaks or manifests dread from the top of their
/// own library or of another player's, `count` times, one card at a time: each is its own batch
/// (CR 701.40a, 701.40e, 701.58a, 701.58e, 701.62a). The count is read once
/// (CR 608.2h) and a count under one does nothing.
fn manifest(
    (who, library): (&PlayerRef, Option<&PlayerRef>),
    kind: ManifestKind,
    count: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:manifest in a batch".into());
    }
    // Scoped wrong compile (CR 701.40a): the ability's controller manifests,
    // whoever the card names.
    let seat = if crate::toggle::on("manifest-by-the-caster") {
        "ctx.controller".to_owned()
    } else {
        super::player(who, t)?
    };
    let code = match kind {
        ManifestKind::Manifest => 0,
        ManifestKind::Cloak => 1,
        ManifestKind::Dread => 2,
    };
    // Scoped wrong compile (CR 701.40a): the card comes from the manifesting player's own library.
    let seat = match library.filter(|_| !crate::toggle::on("manifest-from-own-library")) {
        None => seat,
        Some(p) => {
            let of = super::player(p, t)?;
            let r = t.reg()?;
            t.lines.push(format!("ADD r{r}, {of}, #1"));
            t.lines.push(format!("MUL r{r}, r{r}, #256"));
            t.lines.push(format!("ADD r{r}, r{r}, {seat}"));
            format!("r{r}")
        }
    };
    let dst = t.reg()?;
    // CR 608.2c: a later instruction of the body reads the object this made
    // (`ObjRef::Manifested`); one that made a count of cards has no one object.
    if format!("{:?}", t.effects).contains("Manifested(") {
        if !matches!(count, Value::Fixed(1)) {
            return Err("compile:manifested object of a count".into());
        }
        t.made.push(dst);
    }
    let add = t.collect_manifest;
    let one = format!("MANIFEST r{dst}, {seat}, #{code}");
    // Scoped wrong compile (CR 608.2h): a count is ignored; one card each time.
    if crate::toggle::on("manifest-count-ignored") || matches!(count, Value::Fixed(1)) {
        t.lines.push(one);
        if add {
            t.lines.push(format!("SET_ADD s0, r{dst}, #0"));
        }
        return Ok(());
    }
    if matches!(count, Value::Fixed(n) if *n < 1) {
        return Ok(());
    }
    // `MANIFEST` (manifest dread) uses `s0` for its choice, so accumulate into a free set
    // register `hold` across iterations and copy into `s0` once the loop finishes (CR 701.62a).
    let hold = if add {
        let s = super::sacrifice::free_set(t, "manifest")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        Some(s)
    } else {
        None
    };
    let n = super::amount(count, c, t)?;
    let left = t.reg()?;
    t.lines.push(format!("ADD r{left}, {n}, #0"));
    t.lines.push(format!("MAX r{left}, r{left}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(one);
    // Scoped wrong compile (CR 608.2c): only the last manifested creature is collected into s0.
    let last_only = crate::toggle::on("manifest-collect-last-only");
    if let Some(s) = hold.filter(|_| !last_only) {
        t.lines.push(format!("SET_ADD s{s}, r{dst}, #0"));
    }
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("JUMP_IF_NOT r{left}, #{end}");
    }
    if let Some(s) = hold {
        if last_only {
            t.lines.push(format!("SET_ADD s{s}, r{dst}, #0"));
        }
        t.lines.push(format!("SET_OP s0, s{s}, #1"));
    }
    Ok(())
}

/// `DESIGNATE`'s object id of the monstrous designation:
/// `gx-core::control::combat::require::OBJ_MONSTROUS`, held equal by the
/// scenario crate's `monstrous_id_is_the_engine_one` test.
pub const OBJ_MONSTROUS: u8 = 15;

/// The extra turn of the player `p` (CR 500.7).
fn extra_turn(p: &PlayerRef, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 500.7): the turn goes to the ability's
    // controller, whoever the player is.
    let seat = if crate::toggle::on("extra-turn-for-controller") {
        "ctx.controller".to_owned()
    } else {
        super::player(p, t)?
    };
    t.lines.push(format!("ADD_TURN {seat}"));
    Ok(())
}

/// The permanents of `s` phase out in one batch, and what is attached to each
/// goes with it (CR 702.26a, 702.26g: the op).
fn phase_out(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Scoped wrong engine (CR 702.26a): one at a time, so only the first
    // chosen target phases out and the others stay.
    if crate::toggle::on("phase-out-one-by-one")
        && matches!(s, ObjSet::One(ObjRef::Target(i)) if *i > 0)
    {
        return Ok(());
    }
    // Scoped wrong compile (CR 702.26d): it leaves the battlefield instead.
    if crate::toggle::on("phase-out-leaves-the-battlefield") {
        return super::each_obj(s, t.batched, false, t, c, |o| format!("EXILE {o}"));
    }
    // Scoped wrong compile (CR 702.26b): the source, whatever object is named.
    let source = ObjSet::One(ObjRef::Source);
    let s = if crate::toggle::on("phase-out-takes-the-source") {
        &source
    } else {
        s
    };
    super::each_obj(s, t.batched, false, t, c, |o| format!("PHASE_OUT {o}"))
}

/// The source becomes monstrous with `n` +1/+1 counters, unless it is
/// monstrous already (CR 701.37a).
fn monstrosity(n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:monstrosity in a batch".into());
    }
    let o = resolve_obj(ObjRef::Source, t)?;
    // Scoped wrong compile (CR 701.37a): a monstrous permanent gets its
    // counters again.
    let mut guard = None;
    if !crate::toggle::on("monstrosity-repeats") {
        let m = t.reg()?;
        t.lines.push(format!("GET r{m}, {o}, #{}", prop::MONSTROUS));
        guard = Some((m, t.pc()));
        t.lines.push(String::new());
    }
    // CR 701.37c: other abilities of the permanent may refer to an announced X.
    let refers = matches!(n, Value::X) && !crate::toggle::on("monstrous-x-forgotten");
    let n = super::amount(n, c, t)?;
    t.lines.push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, {n}"));
    let x = if refers { &n } else { "#0" };
    t.lines
        .push(format!("DESIGNATE {o}, #{OBJ_MONSTROUS}, {x}"));
    let end = t.pc();
    if let Some((m, at)) = guard
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF r{m}, #{end}");
    }
    Ok(())
}

/// `DESIGNATE`'s object id of a completed connive (CR 701.50f):
/// `gx_core::control::combat::require::OBJ_CONNIVED`.
pub const OBJ_CONNIVED: u8 = 19;

/// An open `FOR_EACH_OBJ` loop: its register, the object operand and the
/// line it starts at.
type OpenLoop = (u8, String, usize);

/// Opens a `FOR_EACH_OBJ` over `EVENT_GROUP` when `on` is `EventSubject`.
fn connive_subject(
    on: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(String, Option<OpenLoop>), Refusal> {
    if on != ObjRef::EventSubject {
        return Ok((resolve_obj(on, t)?, None));
    }
    c.reads_group = true;
    t.reads_event_subject = true;
    let gf = super::event_group_filter_ref(c);
    let r = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    Ok((format!("r{r}"), Some((r, gf, head))))
}

/// Optional wrong-compile seat shift for `connive-gone-next-seat`.
fn connive_shift(on: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<Option<u8>, Refusal> {
    if on == ObjRef::EventSubject || !crate::toggle::on("connive-gone-next-seat") {
        return Ok(None);
    }
    let (here, off) = (t.reg()?, t.reg()?);
    let live = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::SameObject(on),
    ]);
    let live = super::filter_ref(c, &live, t)?;
    t.lines.push(format!("LOAD r{off}, #1"));
    let at = t.lines.len();
    t.lines
        .push(format!("FOR_EACH_OBJ r{here}, {live}, #{}", at + 2));
    t.lines.push(format!("LOAD r{off}, #0"));
    Ok(Some(off))
}

/// The connive of the permanent `o` names, `n` times at once (CR 701.50a, 701.50b, 701.50f).
fn connive(o: ObjRef, n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:connive in a batch".into());
    }
    let (n, none) = connive_count(n, c, t)?;
    let on = o;
    let (o, subj_loop) = connive_subject(on, c, t)?;
    c.library = true;
    let reg = free_set(t, "connive")?;
    let any = filter_ref(c, &Filter::Any, t)?;
    // Scoped wrong compile (CR 701.50a): lands count as well.
    let counted = if crate::toggle::on("connive-counts-lands") {
        Filter::Any
    } else {
        Filter::Not(Box::new(Filter::Type(CardType::Land)))
    };
    let counted = filter_ref(c, &counted, t)?;
    let (w, acc, card, yes) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    let gate = super::about_to(&o, (gx_prog::repl::qual::CONNIVES, &n), yes, t);
    let mut gone = None;
    // Scoped wrong compile (CR 701.50c): a permanent gone from the battlefield
    // does not connive at all (the body runs for the permanent only while it
    // is there).
    if on != ObjRef::EventSubject && crate::toggle::on("connive-needs-permanent") {
        let live = Filter::AllOf(vec![
            Filter::Zone(Zone::Battlefield),
            Filter::SameObject(on),
        ]);
        let live = super::filter_ref(c, &live, t)?;
        gone = Some((t.lines.len(), live.clone()));
        t.lines.push(format!("FOR_EACH_OBJ r{yes}, {live}, #0"));
    }
    t.lines
        .push(format!("GET r{w}, {o}, #{}", prop::CONTROLLER));
    let shift = connive_shift(on, c, t)?;
    t.lines.push(format!("DRAW r{w}, {n}"));
    if let Some(off) = shift {
        t.lines.push(format!("ADD r{w}, r{w}, r{off}"));
    }
    let k = connive_pick(&n, &format!("r{w}"), c, t)?;
    t.lines.push(format!("CHOOSE_HAND r{reg}, {any}, r{k}"));
    t.lines
        .push(format!("MOVE_SET s{reg}, #{GRAVEYARD}, #{DISCARD}"));
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {counted}, r{card}"));
    t.lines.push(format!("ADD r{acc}, r{acc}, r{yes}"));
    t.lines.push(format!("NEXT #{head}"));
    let done = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{card}, s{reg}, #{done}");
    }
    t.lines.push(format!("JUMP_IF_NOT r{acc}, #{}", done + 2));
    t.lines
        .push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, r{acc}"));
    if !crate::toggle::on("connive-no-event") {
        t.lines
            .push(format!("DESIGNATE {o}, #{OBJ_CONNIVED}, r{w}"));
    }
    if let Some((at, live)) = gone {
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("FOR_EACH_OBJ r{yes}, {live}, #{end}");
        }
    }
    super::land_gate(gate, t);
    if let Some((r, gf, head)) = subj_loop {
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(head) {
            *l = format!("FOR_EACH_OBJ r{r}, {gf}, #{end}");
        }
    }
    if let Some((r, at)) = none {
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("JUMP_IF_NOT r{r}, #{end}");
        }
    }
    Ok(())
}

/// The operand of the number `n` a permanent connives, read once before the draw, and for one
/// read from the game its register and the line that skips the connive at 0: no connive event
/// occurs then (CR 701.50e).
fn connive_count(
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(String, Option<(u8, usize)>), Refusal> {
    match n {
        Value::Fixed(n) if (1..=PICK_MAX).contains(n) => return Ok((format!("#{n}"), None)),
        Value::Fixed(_) => return Err("engine:connive count".into()),
        _ => {}
    }
    let read = super::amount(n, c, t)?;
    let r = t.reg()?;
    t.lines.push(format!("MAX r{r}, {read}, #0"));
    // Scoped wrong compile (CR 701.50e): a connive of 0 is a connive.
    if crate::toggle::on("connive-zero-connives") {
        return Ok((format!("r{r}"), None));
    }
    let at = t.lines.len();
    t.lines.push(String::new());
    Ok((format!("r{r}"), Some((r, at))))
}

/// The register of the seat word of the discard a connive of `n` makes: exactly `n` cards of
/// the hand of `seat`.
fn connive_pick(n: &str, seat: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let Some(n) = n.strip_prefix('#').and_then(|n| n.parse().ok()) else {
        return super::discard::picked::counted_word((n, false), seat, choose_hand::HAND, c, t);
    };
    let k = t.reg()?;
    emit_choose_hand_word(k, seat, n, n, choose_hand::HAND, c, t);
    Ok(k)
}

/// The register holding 1 when the game's designation is `d` now (CR 732.1).
pub(super) fn day_night_is(d: DayNight, t: &mut Text<'_>) -> Result<String, Refusal> {
    let seat = super::player(&PlayerRef::You, t)?;
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, {seat}, #{}", prop::DAY_NIGHT));
    // Scoped wrong compile (CR 732.1): "night" is tested as day.
    let want = if d == DayNight::Night && crate::toggle::on("night-reads-as-day") {
        DayNight::Day
    } else {
        d
    };
    t.lines.push(format!("EQ r{r}, r{r}, #{}", want as u8));
    Ok(format!("r{r}"))
}
