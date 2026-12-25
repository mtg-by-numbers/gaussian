//! `gx-compile::routine::each_obj`: an op over one object or every member of a set.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::*;

/// Emits `op` once for one object, or in a `FOR_EACH_OBJ` loop over every
/// member of a set. When `alone` is false, a set loop opens and closes its
/// own batch (`BATCH_OPEN`/`BATCH_CLOSE`); when `alone` is true (inside a
/// simultaneous union batch, CR 608.2f), it omits them and excludes single-
/// object arms of the same batch.
pub(super) fn each_obj(
    s: &ObjSet,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    each_obj_ops(s, (alone, moves, false), t, c, |o, lines| lines.push(op(o)))
}

/// Multi-op [`each_obj`]: `opts` is `(alone, moves, batch_one)`. When
/// `batch_one` is true, single-object arms outside a union batch also open and
/// close a batch and keep their object in a register so a follow-up op can
/// reference the object made by the first op (CR 122.6, 614.1c).
pub(super) fn each_obj_ops(
    s: &ObjSet,
    opts @ (alone, moves, batch_one): (bool, bool, bool),
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    match s {
        ObjSet::One(ObjRef::SourceBecame) => {
            each_obj_ops(&follow::source_became(t.became)?, opts, t, c, emit)
        }
        ObjSet::One(oref) => one_obj_ops(*oref, (alone, moves, batch_one), t, emit),
        ObjSet::Moved(k) if sacrifice::drawn_reg(*k, t).is_some() => {
            let reg = sacrifice::drawn_reg(*k, t).unwrap();
            if batch_one && !alone {
                t.lines.push("BATCH_OPEN".into());
            }
            emit(&format!("r{reg}"), &mut t.lines);
            if batch_one && !alone {
                t.lines.push("BATCH_CLOSE".into());
            }
            Ok(())
        }
        // CR 608.2c: the objects an earlier instruction picked and kept.
        ObjSet::Moved(k) if pick::kept(*k) => {
            mill_this_way::each_moved_ops(*k, &Filter::Any, !alone, c, t, emit)
        }
        ObjSet::MovedWhere(k, f) if pick::kept(*k) => {
            mill_this_way::each_moved_ops(*k, f, !alone, c, t, emit)
        }
        ObjSet::Created(_) => created::each_ops(alone, t, emit),
        // CR 608.2c, 611.2c: the group an earlier effect acted on.
        ObjSet::Affected(k) if !alone => affected::each_ops(*k, c, t, emit),
        ObjSet::Held if t.held => each_obj_ops(&ObjSet::EventGroup, opts, t, c, emit),
        set => each_zone_ops(set, alone, t, c, emit),
    }
}

/// Emits the live-owner pre-check jump before a zone loop when needed.
fn dead_owner_jump(
    r: u8,
    owner: Option<&(String, bool)>,
    need: bool,
    t: &mut Text<'_>,
) -> Option<usize> {
    let (who, _) = owner.filter(|_| need)?;
    t.lines.push(format!("LOAD r{r}, #0"));
    t.lines.push(format!("EQ r{r}, {who}, {who}"));
    let at = t.pc();
    t.lines.push(String::new());
    Some(at)
}

/// Whether target `i` may be unchosen or dead on resolution (CR 601.2c, 608.2b).
fn target_may_be_dead(i: u8, targets: &[Target]) -> bool {
    targets.get(usize::from(i)).is_some_and(|x| {
        !matches!(
            x.kind,
            gx_ir::effect::TargetKind::Player
                | gx_ir::effect::TargetKind::Object(_)
                | gx_ir::effect::TargetKind::Any
        ) || targets.len() > 1
    })
}

/// Emits a `FOR_EACH_OBJ` loop over a zone/event-group set, running `emit`
/// for each surviving member register.
fn each_zone_ops(
    set: &ObjSet,
    alone: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let mut zs = set_filter_owner(set)?;
    if alone {
        for &o in &t.batch_zone_skip {
            if !zs.excluded.contains(&o) {
                zs.excluded.push(o);
            }
        }
    }
    let need_guard = zs.owner.as_ref().is_some_and(|(p, _)| {
        owner_needs_live_guard(p)
            || matches!(p, PlayerRef::Target(i) if target_may_be_dead(*i, t.targets))
    });
    let owner = zs
        .owner
        .map(|(p, eq)| Ok::<_, Refusal>((player(&p, t)?, eq)))
        .transpose()?;
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = if zs.event_group {
        event_group_filter_ref(c)
    } else {
        filter_ref(c, &zs.filter, t.st)?
    };
    let r = t.reg()?;
    let dead_skip = dead_owner_jump(r, owner.as_ref(), need_guard, t);
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
    emit(&format!("r{r}"), &mut t.lines);
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    let after = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    if let Some(at) = dead_skip
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF_NOT r{r}, #{after}");
    }
    patch_guards(&skips, next, t);
    Ok(())
}

/// Compiles `Effect::Tap`: host LKI, chosen up-to, a zone set whose members a
/// later `Moved(k)` reads (collected into a set register while tapping in one
/// batch, CR 608.2c, 608.2f), or a plain per-object tap.
pub(super) fn tap(
    s: &ObjSet,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match s {
        ObjSet::One(ObjRef::AttachedToSourceLki) => guards::tap_host_lki(t),
        ObjSet::ChosenUpTo(x) => chosen::tap(x, c, t),
        ObjSet::Zone { .. } if t.this_way.read() && !t.batched => {
            let reg = sacrifice::free_set(t, "tap")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            each_obj_ops(s, (false, false, false), t, c, |o, lines| {
                if !crate::toggle::on("tapped-this-way-empty") {
                    lines.push(format!("SET_ADD s{reg}, {o}, #0"));
                }
                lines.push(format!("TAP {o}"));
            })?;
            sacrifice::record_this_way_reg(t, reg);
            Ok(())
        }
        _ => each_obj(s, alone, false, t, c, |o| format!("TAP {o}")),
    }
}
