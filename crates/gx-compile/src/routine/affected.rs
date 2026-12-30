//! `gx-compile::routine::affected`: "those creatures" after an instruction that
//! acted on a set (CR 608.2c, 611.2c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | effect `k` over a set that a later `ObjSet::Affected(k)` reads | `SET_OP sN, sN, #0`; the set's `FOR_EACH_OBJ` loop of `SET_ADD sN, r, #0`; then the effect itself over `sN` | 608.2c, 611.2c |
//! | the same read inside effect `k` itself: the group of the one earlier step of the same arm that acts on a set | as above, around that step | 608.2c |
//! | `Untap(Affected(k))` and every other per-object instruction | `BATCH_OPEN`; `FOR_EACH_IN r, sN, #end`; the op on `r`; `NEXT`; `BATCH_CLOSE` | 608.2c, 608.2f |
//! | `Count(Affected(k))` | `COUNT_SET r, sN` | 608.2c |
//! | `Continuous { on: Objects(Affected(k)) }` | `ADD_EFFECT #part` scoped to `sN` | 611.2c |
//!
//! The group is fixed once, before the effect acts, so an effect that changes
//! who controls a member, its types or its size does not change who "those
//! creatures" are. `sN` is never `s0`, which a set effect and a creation fill
//! anew. An effect that is no such instruction (one that moves its objects has
//! `Moved(k)`), a read inside a batch and a doubling over the group refuse
//! `engine:affected set`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, mill_this_way, sacrifice, targets};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};

/// The refusal for a group this module does not keep or read.
const SET: &str = "engine:affected set";

/// The groups kept so far: effect index, set register, the set gathered.
pub(super) type Kept = Vec<(u8, u8, ObjSet)>;

/// A body's effects, each one a later instruction reads acting on its kept
/// group, and the sets to gather before them.
pub(super) struct Plan {
    /// The effects to compile in place of the body's.
    pub(super) list: Vec<Effect>,
    sets: Vec<(usize, u8, ObjSet)>,
}

/// The set effect `e` acts on, when the group can be kept.
fn own(e: &mut Effect) -> Option<&mut ObjSet> {
    match e {
        Effect::Untap(s) | Effect::Tap(s) => Some(s),
        Effect::Continuous(x) => match &mut x.on {
            Recipient::Objects(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
    .filter(|s| match s {
        ObjSet::Zone { .. } | ObjSet::RunWord | ObjSet::EventGroup => true,
        // The targets of one word: those still legal as it resolves (CR 608.2b).
        ObjSet::Union(v) => (v.iter()).all(|s| matches!(s, ObjSet::One(ObjRef::Target(_)))),
        _ => false,
    })
}

/// The one step of `list` before the first that reads (`reads`) an effect's own result for
/// which `made` answers: what a read in effect `k`'s own arm of effect `k` names, since a step
/// of an arm has no index of its own (CR 608.2c). `None` when `list` holds no such step (the
/// read is another list's); two of them are not told apart.
pub(super) fn arm_step(
    list: &[Effect],
    reads: impl Fn(&Effect) -> bool,
    made: impl Fn(&Effect) -> bool,
) -> Result<Option<usize>, Refusal> {
    let Some(at) = list.iter().position(reads) else {
        return Ok(None);
    };
    let mut steps = (0..at).filter(|&i| made(&list[i]));
    match (steps.next(), steps.next()) {
        (_, Some(_)) => Err("compile:two steps an arm's read may name".into()),
        (one, None) => Ok(one),
    }
}

/// The plan of an arm's steps `list` inside effect `k`, one of which acts on the group a later
/// step reads as `Affected(k)`; `None` when none does.
pub(super) fn arm(list: &[Effect], k: usize) -> Result<Option<Plan>, Refusal> {
    let Some(bit) = u32::try_from(k).ok().and_then(|k| 1u8.checked_shl(k)) else {
        return Ok(None);
    };
    let reads = |e: &Effect| targets::affected(core::slice::from_ref(e)) & bit != 0;
    let Some(i) = arm_step(list, reads, |e| own(&mut e.clone()).is_some())? else {
        return Ok(None);
    };
    let mut list = list.to_vec();
    let set = list.get_mut(i).and_then(own).ok_or(SET)?;
    let key = u8::try_from(k).map_err(|_| SET)?;
    let was = core::mem::replace(set, ObjSet::Affected(key));
    Ok(Some(Plan {
        list,
        sets: vec![(i, key, was)],
    }))
}

/// The plan of `list`, or `None` when nothing in it reads a group of another effect.
pub(super) fn plan(list: &[Effect]) -> Result<Option<Plan>, Refusal> {
    // CR 700.2a: the reads in a mode, or in a branch of the spell's text, name
    // effects of that mode or branch.
    let own_index = |e: &&Effect| match e {
        Effect::Modal(_) | Effect::ModalPick(_) => true,
        Effect::If { cond, .. } => super::created::own_index(cond),
        _ => false,
    };
    // An effect that reads its own index reads a step of its own arm ([`arm`]).
    let reads = (list.iter().enumerate().filter(|(_, e)| !own_index(e))).fold(0, |m, (i, e)| {
        let own = u32::try_from(i).ok().and_then(|i| 1u8.checked_shl(i));
        m | targets::affected(core::slice::from_ref(e)) & !own.unwrap_or(0)
    });
    if reads == 0 {
        return Ok(None);
    }
    let mut out = Plan {
        list: list.to_vec(),
        sets: Vec::new(),
    };
    for k in (0..8u8).filter(|k| reads & (1 << k) != 0) {
        let set = out.list.get_mut(usize::from(k)).and_then(own).ok_or(SET)?;
        let was = core::mem::replace(set, ObjSet::Affected(k));
        out.sets.push((usize::from(k), k, was));
    }
    Ok(Some(out))
}

/// Gathers the group effect `i` of `p` acts on, when a later one reads it.
pub(super) fn gather(
    p: Option<&Plan>,
    i: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some((_, k, set)) = p.and_then(|p| p.sets.iter().find(|s| s.0 == i)) else {
        return Ok(());
    };
    let reg = (1..sacrifice::MAX_SET)
        .find(|&r| !sacrifice::names_set(t, r))
        .ok_or("engine:affected set beside a set register")?;
    fill(set, reg, c, t)?;
    t.affected.push((*k, reg, set.clone()));
    Ok(())
}

fn fill(set: &ObjSet, reg: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    if let Some(word) = super::word::gathered(set, t) {
        t.lines.push(format!("SET_OP s{reg}, {word}, #1"));
        return Ok(());
    }
    let mark = t.next;
    mill_this_way::collect_into(set, reg, c, t)?;
    t.release(mark, c);
    Ok(())
}

/// The set register holding the group of effect `k`.
pub(crate) fn reg(k: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let kept = t.affected.iter().find(|x| x.0 == k).cloned();
    let (_, reg, set) = kept.filter(|_| !t.batched).ok_or(SET)?;
    // Wrong compile (scenario mutant, CR 608.2c): the group is whatever the
    // set's description fits as each instruction runs.
    if crate::toggle::on("affected-reread-live") {
        fill(&set, reg, c, t)?;
    }
    Ok(reg)
}

/// How many are in the group `s` an earlier effect acted on, or created (CR 608.2c); `None` for any other set.
pub(super) fn count(
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    let set = match s {
        ObjSet::Affected(k) => reg(*k, c, t)?,
        ObjSet::CreatedWhere(_, f) => super::created::passing(f, c, t)?,
        _ => return Ok(None),
    };
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, s{set}, #0"));
    Ok(Some(format!("r{n}")))
}

/// The ops `emit` makes for each member of effect `k`'s group, in one batch.
pub(super) fn each_ops(
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let reg = reg(k, c, t)?;
    let r = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    emit(&format!("r{r}"), &mut t.lines);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{reg}, #{end}");
    }
    t.lines.push("BATCH_CLOSE".into());
    Ok(())
}
