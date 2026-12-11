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
    match s {
        ObjSet::One(ObjRef::SourceBecame) => {
            each_obj(&follow::source_became(t.became)?, alone, moves, t, c, op)?
        }
        ObjSet::One(oref) => one_obj(*oref, alone, moves, t, op)?,
        ObjSet::Moved(k) if sacrifice::drawn_reg(*k, t).is_some() => {
            let reg = sacrifice::drawn_reg(*k, t).unwrap();
            t.lines.push(op(&format!("r{reg}")));
        }
        ObjSet::Created(_) => created::each(alone, t, op)?,
        ObjSet::Held if t.held => each_obj(&ObjSet::EventGroup, alone, moves, t, c, op)?,
        set => {
            let mut zs = set_filter_owner(set)?;
            if alone {
                for &o in &t.batch_zone_skip {
                    if !zs.excluded.contains(&o) {
                        zs.excluded.push(o);
                    }
                }
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = if zs.event_group {
                event_group_filter_ref(c)
            } else {
                filter_ref(c, &zs.filter, t.st)?
            };
            let r = t.reg()?;
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{r}, #0"));
                t.lines.push(format!("EQ r{r}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            if !alone {
                t.lines.push("BATCH_OPEN".into());
            }
            let head = t.pc();
            // The exit is patched once the loop's length is known.
            t.lines.push(String::new());
            let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
            t.lines.push(op(&format!("r{r}")));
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
        }
    }
    Ok(())
}
