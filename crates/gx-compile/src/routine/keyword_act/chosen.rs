//! `gx-compile::routine::keyword_act::chosen`: `KeywordAct::CountersOnChosen`,
//! one permanent the controller chooses gets counters (CR 122.1, 608.2d, 701.71a),
//! `KeywordAct::Exploit`, one creature they may sacrifice (CR 702.110a), and `KeywordAct::Pair`, one
//! they may pair the source with (CR 702.95a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CountersOnChosen { set, counter, n }` | `COUNT rK, #f`; `LE rK, rK, #1`; `JUMP_IF rK, #one`; `CHOOSE_OBJ rS, #f, ctx.controller`; `JUMP #put`; one: `SET_OP sS, sS, #0`; `FOR_EACH_OBJ rO, #f, #put`; `SET_ADD sS, rO, #0`; `NEXT #..`; put: `FOR_EACH_IN rO, sS, #end`; `ADD_COUNTERS rO, #counter, n`; `NEXT #put` | 122.1, 608.2d |
//! | `Exploit` | `CHOOSE_OBJ rS, #creatures you control, ctx.controller` up to one; `FOR_EACH_IN rO, sS, #end`; `BATCH_OPEN`; `MOVE rO, #3, #2`; `DESIGNATE rO, #DESIGNATE_EXPLOITED, ctx.controller`; `BATCH_CLOSE`; `NEXT` | 702.110a, 702.110b |
//! | `Pair(set)` | `CHOOSE_OBJ rS, #f, ctx.controller` up to one; `FOR_EACH_IN rO, sS, #end`; `DESIGNATE rO, #DESIGNATE_PAIR, ctx.self`; `NEXT` | 702.95a, 702.95b |
//! | `Pair(One(EventSubject))` | `DESIGNATE o, #DESIGNATE_PAIR, ctx.self` for the object of the event (`evmember`) | 702.95a, 702.95b |
//!
//! With two or more candidates the controller chooses one, in one pick list.
//! With one it is taken and nothing is asked, and with none nothing happens.
//! `sS` is a set register no earlier line names (`sacrifice::free_set`).
//!
//! Refusals: `engine:choose one in a batch` and `engine:choose one in a mana
//! ability` (a suspension there is not built, D4), `engine:choose one set` for
//! anything but a battlefield set, and `routine::amount`'s for `n`.

use super::super::sacrifice::{CHOOSE_OBJ_UPTO, free_set};
use super::super::{Compiled, Text, amount, counter, evmember, filter_ref};
use crate::filter::Refusal;
use gx_ir::effect::{Counter, KeptChoice};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::chosen::kind;
use gx_prog::enter::{DESIGNATE_EXPLOITED, DESIGNATE_KEEP_CHOICE, DESIGNATE_PAIR};

/// Compiles `KeywordAct::CountersOnChosen { set, counter: k, n }` into `t`.
pub(super) fn counters_on(
    set: &ObjSet,
    k: Counter,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose one in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose one in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose one set".into());
    };
    let id = counter::of(k, t.st)?;
    let n = amount(n, c, t)?;
    // CR 701.39a, 608.2h: a number the filter compares with is read once, before the choice.
    let f = filter_ref(c, filter, t)?;
    let s = free_set(t, "choose one")?;
    let (few, o) = (t.reg()?, t.reg()?);
    let at = t.lines.len();
    let (one, put, end) = (at + 5, at + 9, at + 12);
    t.lines.extend([
        format!("COUNT r{few}, {f}"),
        format!("LE r{few}, r{few}, #1"),
        format!("JUMP_IF r{few}, #{one}"),
        format!("CHOOSE_OBJ r{s}, {f}, ctx.controller"),
        format!("JUMP #{put}"),
        format!("SET_OP s{s}, s{s}, #0"),
        format!("FOR_EACH_OBJ r{o}, {f}, #{put}"),
        format!("SET_ADD s{s}, r{o}, #0"),
        format!("NEXT #{}", one + 1),
        format!("FOR_EACH_IN r{o}, s{s}, #{end}"),
        format!("ADD_COUNTERS r{o}, #{id}, {n}"),
        format!("NEXT #{put}"),
    ]);
    Ok(())
}

/// Compiles `KeywordAct::KeepChosen` (CR 607.2d): the ability's source keeps the choice, of a kind of
/// [`gx_prog::chosen`]. With nobody chosen the register is dead, and the op does nothing.
pub(super) fn keep(k: KeptChoice, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choice kept by a mana ability".into());
    }
    let (kind, value) = match k {
        KeptChoice::Player(p) => (kind::PLAYER, super::super::player(&p, t)?),
        KeptChoice::Word(i) => (kind::WORD, format!("#{i}")),
        KeptChoice::Name => {
            let r = super::super::choose_type::name_reg(t).ok_or("engine:no name to keep")?;
            (kind::NAME, format!("r{r}"))
        }
        // Wrong compile (CR 607.2d): the source forgets what it chose.
        KeptChoice::Object if crate::toggle::on("chosen-object-unkept") => return Ok(()),
        KeptChoice::Object => {
            let r = *t.picked.last().ok_or("engine:no object to keep")?;
            (kind::OBJECT, format!("r{r}"))
        }
    };
    let id = u16::from(DESIGNATE_KEEP_CHOICE) | u16::from(kind) << 8;
    t.lines.push(format!("DESIGNATE ctx.self, #{id}, {value}"));
    Ok(())
}

/// Compiles `KeywordAct::Exploit` (CR 702.110a, 702.110b) into `t`: one pick of up
/// to one creature the controller controls. The sacrifice and the exploit are one
/// batch, so a creature that exploits itself is still seen to have done it.
pub(super) fn exploit(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() || t.batched {
        return Err("engine:exploit in a batch or a mana ability".into());
    }
    let yours = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    // Mutant: a creature must be sacrificed.
    let must = crate::toggle::on("exploit-must-sacrifice");
    let s = one_or_none(&yours, "exploit", must, c, t)?;
    let o = t.reg()?;
    let at = t.lines.len();
    let heard = format!("DESIGNATE r{o}, #{DESIGNATE_EXPLOITED}, ctx.controller");
    let mut each = vec![
        "BATCH_OPEN".to_owned(),
        // The register names the new object once `MOVE` ran (CR 400.7), so the
        // exploit is staged first, while it names the creature.
        heard,
        format!("MOVE r{o}, #3, #2"),
        "BATCH_CLOSE".to_owned(),
    ];
    // Mutant: the exploit is an event of its own after the sacrifice.
    if crate::toggle::on("exploit-after-the-sacrifice") {
        each[1..].rotate_left(1);
    }
    t.lines
        .push(format!("FOR_EACH_IN r{o}, s{s}, #{}", at + each.len() + 2));
    t.lines.extend(each);
    t.lines.push(format!("NEXT #{at}"));
    Ok(())
}

/// Emits the pick of up to one permanent `of` passes (of one if `must`), and returns its set register.
fn one_or_none(
    of: &Filter,
    what: &str,
    must: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let f = filter_ref(c, of, t)?;
    let s = free_set(t, what)?;
    let k = t.reg()?;
    let upto = if must { 0 } else { CHOOSE_OBJ_UPTO };
    t.lines.push(format!("ADD r{k}, ctx.controller, #{upto}"));
    t.lines.push(format!("CHOOSE_OBJ r{s}, {f}, r{k}"));
    Ok(s)
}

/// Compiles `KeywordAct::Pair(set)` (CR 702.95a to 702.95c) into `t`: the source is paired with the
/// one object `set` names, or with the creature its controller picks, if they pick one.
pub(super) fn pair(set: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() || t.batched {
        return Err("engine:pair in a batch or a mana ability".into());
    }
    let op = |o: &str| format!("DESIGNATE {o}, #{DESIGNATE_PAIR}, ctx.self");
    match set {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => {
            let s = one_or_none(filter, "pair", false, c, t)?;
            let o = format!("r{}", t.reg()?);
            let at = t.lines.len();
            t.lines.extend([
                format!("FOR_EACH_IN {o}, s{s}, #{}", at + 3),
                op(&o),
                format!("NEXT #{at}"),
            ]);
        }
        ObjSet::One(ObjRef::EventSubject) => {
            return evmember::each(c, t, |_, t, member| {
                t.lines.push(op(member));
                Ok(())
            });
        }
        _ => return Err("engine:pair with a set".into()),
    }
    Ok(())
}
