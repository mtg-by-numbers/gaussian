//! `gx-compile::routine::each_object`: instructions done for each object of a set (CR 608.2c,
//! 608.2f) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ForEachObj { binding, set, body }`, `set` a zone's | `SET_OP sN` cleared, the members collected (`SET_ADD`); `BATCH_OPEN`; `FOR_EACH_IN o, sN, #end`; the body; `NEXT`; `BATCH_CLOSE` | 608.2f, 608.2h |
//! | the same, `set` what effect `k` moved, or of it what is in a zone | the loop over the set register that move left, a member outside the zone passed over (`TEST`) | 608.2c, 400.7j, 614.6 |
//! | the same, `set` the word's one target the enclosing word loop is at (`routine::word`) | the body on that register | 601.2c, 107.3a |
//! | the same, the body neither makes nor deals anything (a draw, life) | as above without the batch | 121.2, 608.2f |
//! | the same over what effect `k` moved, the body a turning over of its controller's library until a card is found, or a manifest or cloak | `SET_OP sM, sN, #1`; `FOR_EACH_SEAT p`; `FOR_EACH_IN o, sM`; the body where `p` controlled `o`; `NEXT`; `NEXT` | 608.2f, 101.4, 701.58e |
//!
//! Inside the body `ObjRef::Bound` of the loop's binding is the loop's register. Its controller
//! is read as it is; of an object an earlier step moved, as it last existed (`GET` with
//! `prop::MOVED_LKI` of the image the move kept, CR 608.2h). The set is found once, before the
//! first pass: a token a pass makes is no member (CR 608.2h).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, filter_ref, flow, mill_this_way, results, sacrifice};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::each::ForEachObj;
use gx_ir::effect::{Effect, KeywordAct, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::library::Library;
use gx_ir::value::Value;
use gx_prog::filter::prop;

/// The object a loop in scope is at.
#[derive(Clone, Copy)]
pub(super) struct At {
    binding: u8,
    /// The register that holds it.
    reg: u8,
    /// The set register whose move kept its last-known image.
    moved: Option<u8>,
}

/// The loop in scope that binds `k`.
fn at(k: u8, t: &Text<'_>) -> Result<At, Refusal> {
    let a = t.bound_objects.iter().rev().find(|a| a.binding == k);
    a.copied().ok_or_else(|| "engine:bound object".into())
}

impl Text<'_> {
    /// The register of the object binding `k` names.
    pub(crate) fn bound_object(&self, k: u8) -> Result<String, Refusal> {
        Ok(format!("r{}", at(k, self)?.reg))
    }
}

/// [`Text::bound_object`] for a read of the object's own numbers: of one an earlier step moved they are
/// its last-known ones (CR 608.2h), which no op here reads yet.
pub(super) fn unmoved(k: u8, t: &Text<'_>) -> Result<String, Refusal> {
    match at(k, t)?.moved {
        Some(_) => Err("engine:bound object moved before its number".into()),
        None => t.bound_object(k),
    }
}

/// The controller or owner (`code`) of the object binding `k` names (CR 608.2h).
pub(super) fn whose(k: u8, code: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let a = at(k, t)?;
    let r = t.reg()?;
    // Wrong compile (scenario mutant, CR 608.2h): the object is read where it is now.
    let moved = (a.moved).filter(|_| !crate::toggle::on("each-object-controller-now"));
    let code = match moved {
        Some(s) if code == prop::CONTROLLER => {
            u16::from(code) | u16::from(prop::MOVED_LKI | s) << 8
        }
        _ => u16::from(code),
    };
    t.lines.push(format!("GET r{r}, r{}, #{code}", a.reg));
    Ok(format!("r{r}"))
}

/// Whether `e` is a test with only draws behind it.
pub(super) fn draws_if(e: &Effect) -> bool {
    matches!(e, Effect::If { then, otherwise, .. }
        if !then.is_empty() && otherwise.is_empty() && then.iter().all(|e| matches!(e, Effect::Draw(..))))
}

/// Whether `e` asks for a number (CR 608.2d): no question is put within a batch, so such passes are in turn.
fn asks_number(e: &Effect) -> bool {
    matches!(e, Effect::BindValue(_, Value::Expr(x)) if matches!(**x, Expr::PickNumber(..)))
}

/// Whether the passes' instances of `e` are one simultaneous step: it makes, moves or changes
/// objects, puts counters on one, deals damage or makes a prevention. Cards are drawn one at a time (CR 121.2) and life is one player's.
fn at_once(e: &Effect) -> Result<bool, Refusal> {
    Ok(match e {
        Effect::CreateTokens(_)
        | Effect::CreateTokensSized(..)
        | Effect::TokensEnter(_)
        | Effect::CreateTokenCopies(_)
        | Effect::Damage { .. }
        | Effect::DamageFrom { .. }
        | Effect::Attach { .. }
        | Effect::CreateShield(_)
        | Effect::AddCounters {
            on: ObjSet::One(_), ..
        } => true,
        // CR 611.2c: the effect on each of them is of one instruction, so of one time (CR 613.7a).
        Effect::Continuous(x)
            if matches!(x.on, Recipient::Objects(ObjSet::One(ObjRef::Bound(_)))) =>
        {
            true
        }
        _ if asks_number(e) => true,
        // CR 611.2c: each card's permission is of the one instruction, so at one time.
        Effect::PlayGrant(_) => true,
        Effect::Draw(..) | Effect::GainLife(..) | Effect::LoseLife(..) => false,
        // CR 611.2a, 608.2f: each of a set gained, all at one time.
        Effect::GainControlThen(_, ObjRef::Bound(_), then) if then.is_empty() => true,
        // CR 121.2: cards drawn for those of a set that pass a test, one at a time.
        _ if draws_if(e) => false,
        // CR 508.7, 608.2d: whom one attacks is chosen after the other.
        Effect::ReselectAttack(..) => false,
        // CR 608.2c: "for each of them that ...": the test is read before the step changes anything.
        Effect::If {
            then, otherwise, ..
        } if !then.is_empty() => {
            for e in then.iter().chain(otherwise) {
                if !at_once(e)? {
                    return Err("engine:each object body".into());
                }
            }
            true
        }
        // CR 608.2d, 608.2f: a host is picked for one attachment after the other.
        Effect::May(v) if matches!(v[..], [Effect::AttachToChosen { .. }]) => false,
        // CR 608.2d: one choice made separately for each object of the set.
        Effect::ChooseAmong(lists) if !lists.is_empty() => {
            for l in lists {
                if l.is_empty() {
                    return Err("engine:each object body".into());
                }
                for inner in l {
                    if !at_once(inner)? {
                        return Err("engine:each object body".into());
                    }
                }
            }
            false
        }
        _ => return Err("engine:each object body".into()),
    })
}

/// Compiles the loop `e`, over players or over objects.
pub(super) fn either(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ForEachPlayer(x) => {
            super::results::gather(&x.body, t, |t| super::players::line(x, c, t))
        }
        Effect::ForEachObject(x) => line(x, c, t),
        _ => Err("compile:loop".into()),
    }
}

/// Whether `f` asks for what is attached to one object. Nothing is attached to one that has left by
/// the time the set is read, though the instruction means what was attached as it left
/// (CR 603.10a, 608.2h).
fn worn_by_one(f: &Filter) -> bool {
    match f {
        Filter::AttachedTo(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(worn_by_one),
        Filter::Not(x) => worn_by_one(x),
        _ => false,
    }
}

/// Whether each pass turns over a library until it finds a card, and may shuffle the library after,
/// or puts its top card onto the battlefield face down: no two passes are one step, each finds what
/// the one before left (CR 608.2f, 701.20a, 701.58e).
fn turns_over(x: &ForEachObj) -> bool {
    let finds = |l: &Library| {
        matches!(
            l,
            Library::RevealUntilRest {
                cast_free: None,
                ..
            }
        )
    };
    match &x.body[..] {
        [Effect::KeywordAct(a)] => matches!(**a, KeywordAct::Manifest { .. }),
        [Effect::Library(l)] => finds(l),
        [Effect::Library(l), Effect::Library(then)] => {
            finds(l) && matches!(**then, Library::Shuffle(_))
        }
        _ => false,
    }
}

/// Compiles the loop `x` over what an earlier step moved, one pass at a time: the players in turn
/// order from the active player, and for each the objects that player controlled (CR 608.2f, 101.4).
fn in_turn(x: &ForEachObj, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let of = results::read(&x.set).filter(|r| r.filter.is_none() && r.card(t).is_none());
    let of = of.ok_or("engine:each object body")?;
    let left = of.set(t)?;
    if t.batched {
        return Err("engine:each object in a batch".into());
    }
    // Each pass writes the cards it turns over in `s0` and `s1`.
    let set = sacrifice::free_set_past_library(t, "each object")?;
    t.lines.push(format!("SET_OP s{set}, s{left}, #1"));
    let mark = t.next;
    let (seat, r) = (t.reg()?, t.reg()?);
    let players = flow::hole(t);
    let objects = flow::hole(t);
    t.bound_objects.push(At {
        binding: x.binding,
        reg: r,
        moved: Some(set),
    });
    let theirs = whose(x.binding, prop::CONTROLLER, t);
    t.bound_objects.pop();
    let theirs = theirs?;
    t.lines.push(format!("EQ {theirs}, {theirs}, r{seat}"));
    let other = flow::hole(t);
    let (beside, y) = leads((of.k, set), r, t)?;
    t.release(r + 1, c);
    pass(x, r, Some(set), c, t)?;
    let next = t.pc();
    t.lines.push(format!("NEXT #{objects}"));
    let done = t.pc();
    t.lines.push(format!("NEXT #{players}"));
    let end = t.pc();
    flow::fill(t, other, format!("JUMP_IF_NOT {theirs}, #{next}"));
    flow::fill(t, beside, format!("JUMP_IF_NOT r{y}, #{next}"));
    flow::fill(t, objects, format!("FOR_EACH_IN r{r}, s{set}, #{done}"));
    // Wrong compile (scenario mutant, CR 101.4): the ability's controller is passed over.
    let who = match crate::toggle::on("in-turn-leaves-you-out") {
        true => gx_ir::players::Seats::Opponents,
        false => gx_ir::players::Seats::All,
    };
    let all = super::seats::code(who);
    flow::fill(t, players, format!("FOR_EACH_SEAT r{seat}, #{all}, #{end}"));
    t.release(mark, c);
    Ok(())
}

/// The test that the card in register `r`, of what effect `k` moved and left in `s{set}`, stands for its
/// permanent, which is one object however many cards it became (CR 713.8e, 731.3): the hole of its jump and
/// the register to ask.
fn leads((k, set): (u8, u8), r: u8, t: &mut Text<'_>) -> Result<(usize, u8), Refusal> {
    let y = t.reg()?;
    let code = mill_this_way::leads_code(t.this_way.lki_of(k).then_some(set));
    t.lines.push(format!("GET r{y}, r{r}, #{code}"));
    Ok((flow::hole(t), y))
}

/// Compiles the loop `x`.
fn line(x: &ForEachObj, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if turns_over(x) {
        return in_turn(x, c, t);
    }
    let kinds = (x.body.iter().map(at_once)).collect::<Result<Vec<_>, _>>()?;
    let once = kinds.iter().any(|k| *k) && !x.body.iter().any(asks_number);
    if once && kinds.iter().any(|k| !*k) {
        return Err("engine:each object body".into());
    }
    // CR 608.2b, 608.2c: the targets one after another, each that was chosen and is still legal.
    if !once && let ObjSet::Union(arms) = &x.set {
        return in_order(x, arms, c, t);
    }
    // The word's loop holds the pick in its own register and has the batch open: no draw in it. So
    // does one card an earlier instruction left in a register, if there is one (CR 608.2c).
    let (one, found) = match &x.set {
        ObjSet::One(ObjRef::Target(i)) => (Some(*i), false),
        s => (results::plain(s).and_then(|r| r.card(t)), true),
    };
    if let Some(i) = one {
        // CR 121.2: a loop that only draws has no batch around it.
        if !once && !x.body.iter().all(draws_if) {
            return Err("engine:each object body".into());
        }
        let outer = core::mem::replace(&mut t.batched, once);
        let none = found.then(|| flow::hole(t));
        let done = pass(x, i, None, c, t);
        if let Some(at) = none {
            let end = t.pc();
            flow::fill(t, at, format!("JUMP_IF_NOT r{i}, #{end}"));
        }
        t.batched = outer;
        return done;
    }
    if t.batched {
        return Err("engine:each object in a batch".into());
    }
    if let (ObjSet::Zone { filter, .. }, [Effect::Attach { .. }]) = (&x.set, &x.body[..])
        && worn_by_one(filter)
    {
        return Err("engine:attach what was attached to an object".into());
    }
    let mark = t.next;
    let (set, test, moved) = members(&x.set, c, t)?;
    // Wrong compile (scenario mutant, CR 614.6): a member the zone test leaves out counts too.
    let test = test.filter(|_| !crate::toggle::on("each-object-anywhere"));
    let left = results::read(&x.set).map(|r| (r.k, set));
    let batch = once && !crate::toggle::on("each-object-one-at-a-time");
    if batch {
        t.lines.push("BATCH_OPEN".into());
    }
    let r = t.reg()?;
    let head = flow::hole(t);
    let skip = match test {
        None => None,
        Some(f) => {
            let f = filter_ref(c, f, t)?;
            let y = t.reg()?;
            t.lines.push(format!("TEST r{y}, {f}, r{r}"));
            Some((flow::hole(t), y))
        }
    };
    let beside = left.map(|l| leads(l, r, t)).transpose()?;
    let outer = core::mem::replace(&mut t.batched, batch);
    let done = pass(x, r, moved.then_some(set), c, t);
    t.batched = outer;
    done?;
    // Wrong compile (scenario mutant, CR 608.2c): the body runs for the first one only.
    let next = t.pc();
    if crate::toggle::on("each-object-runs-once") {
        t.lines.push(format!("JUMP #{}", next + 2));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if batch {
        t.lines.push("BATCH_CLOSE".into());
    }
    for (at, y) in skip.into_iter().chain(beside) {
        flow::fill(t, at, format!("JUMP_IF_NOT r{y}, #{}", end - 1));
    }
    flow::fill(t, head, format!("FOR_EACH_IN r{r}, s{set}, #{end}"));
    t.release(mark, c);
    Ok(())
}

/// The passes of `x` over the targets `arms`, in their order: no two of them are one step.
fn in_order(
    x: &ForEachObj,
    arms: &[ObjSet],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    for arm in arms {
        let ObjSet::One(ObjRef::Target(i)) = arm else {
            return Err("compile:one object as a set".into());
        };
        let none = flow::hole(t);
        pass(x, *i, None, c, t)?;
        let end = t.pc();
        flow::fill(t, none, format!("JUMP_IF_NOT r{i}, #{end}"));
    }
    Ok(())
}

/// The body with the loop's object in register `r`.
fn pass(
    x: &ForEachObj,
    r: u8,
    moved: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    t.bound_objects.push(At {
        binding: x.binding,
        reg: r,
        moved,
    });
    let done = x.body.iter().try_for_each(|e| {
        super::line(e, c, t)?;
        t.release(mark, c);
        Ok(())
    });
    t.bound_objects.pop();
    done
}

/// The set register that holds the members of `s`, the test a member has to pass, and whether
/// an earlier step moved them.
fn members<'a>(
    s: &'a ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u8, Option<&'a Filter>, bool), Refusal> {
    if let Some(r) = results::read(s) {
        if let Some(Filter::AllOf(v)) = r.filter
            && !v.iter().all(|x| matches!(x, Filter::Zone(_) | Filter::Any))
        {
            return Err(results::THIS_WAY.into());
        }
        return Ok((r.set(t)?, r.filter, true));
    }
    match s {
        ObjSet::Zone { .. } => {
            let reg = sacrifice::free_set(t, "each object")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            let mark = t.next;
            mill_this_way::collect_into(s, reg, c, t)?;
            t.release(mark, c);
            Ok((reg, None, false))
        }
        // CR 111.1, 608.2c: the objects an earlier instruction created in `s0`.
        ObjSet::Created(_) => {
            super::created::ready(t)?;
            Ok((0, None, false))
        }
        ObjSet::CreatedWhere(_, f) => Ok((super::created::passing(f, c, t)?, None, false)),
        // The picks of an "X target" word, or the targets of one: `routine::word` gathers them and loops.
        ObjSet::RunWord | ObjSet::Union(_) => Err("compile:one object as a set".into()),
        _ => Err("engine:each object set".into()),
    }
}
