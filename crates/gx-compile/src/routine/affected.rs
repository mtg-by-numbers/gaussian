//! `gx-compile::routine::affected`: "those creatures" after an instruction that
//! acted on a set (CR 608.2c, 611.2c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | effect `k` over a set that a later `ObjSet::Affected(k)` reads | `SET_OP sN, sN, #0`; the set's `FOR_EACH_OBJ` loop of `SET_ADD sN, r, #0`; then the effect itself over `sN` | 608.2c, 611.2c |
//! | `Untap(Affected(k))` and every other per-object instruction | `BATCH_OPEN`; `FOR_EACH_IN r, sN, #end`; the op on `r`; `NEXT`; `BATCH_CLOSE` | 608.2c, 608.2f |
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
use gx_ir::filter::ObjSet;

/// The refusal for a group this module does not keep or read.
const SET: &str = "engine:affected set";

/// The groups kept so far: effect index, set register, the set gathered.
pub(super) type Kept = Vec<(u8, u8, ObjSet)>;

/// A body's effects, each one a later instruction reads acting on its kept
/// group, and the sets to gather before them.
pub(super) struct Plan {
    /// The effects to compile in place of the body's.
    pub(super) list: Vec<Effect>,
    sets: Vec<(usize, ObjSet)>,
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
    .filter(|s| matches!(s, ObjSet::Zone { .. }))
}

/// The plan of `list`, or `None` when nothing in it reads a group.
pub(super) fn plan(list: &[Effect]) -> Result<Option<Plan>, Refusal> {
    // CR 700.2a: the reads in a mode, or in a branch of the spell's text, name
    // effects of that mode or branch.
    let own_index = |e: &&Effect| match e {
        Effect::Modal(_) | Effect::ModalPick(_) | Effect::ModalCommander(_) => true,
        Effect::If { cond, .. } => super::created::own_index(cond),
        _ => false,
    };
    let reads = (list.iter().filter(|e| !own_index(e)))
        .fold(0, |m, e| m | targets::affected(core::slice::from_ref(e)));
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
        out.sets.push((usize::from(k), was));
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
    let Some((k, set)) = p.and_then(|p| p.sets.iter().find(|s| s.0 == i)) else {
        return Ok(());
    };
    let k = u8::try_from(*k).map_err(|_| SET)?;
    let reg = (1..sacrifice::MAX_SET)
        .find(|&r| !sacrifice::names_set(t, r))
        .ok_or("engine:affected set beside a set register")?;
    fill(set, reg, c, t)?;
    t.affected.push((k, reg, set.clone()));
    Ok(())
}

fn fill(set: &ObjSet, reg: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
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
