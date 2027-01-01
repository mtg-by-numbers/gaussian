//! `gx-compile::routine::sacrifice_special`: sacrificing a trigger's held objects (CR 701.21a); see `sacrifice`.

use super::*;

/// Sacrifices held objects into a set register so a later `Count(Moved(i))` reads whether any were
/// actually sacrificed (CR 701.21a, 608.2c).
fn held_sacrifice_counted(
    only_you: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let reg = super::sacrifice::free_set(t, "sacrifice")?;
    let f = super::event_group_filter_ref(c);
    let mark = t.next;
    let o = t.reg()?;
    let ctl = only_you.then(|| t.reg()).transpose()?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    let skip = if let Some(ctl) = ctl {
        t.lines
            .push(format!("GET r{ctl}, r{o}, #{}", prop::CONTROLLER));
        t.lines.push(format!("EQ r{ctl}, r{ctl}, ctx.controller"));
        let skip = t.pc();
        t.lines.push(String::new());
        Some((ctl, skip))
    } else {
        None
    };
    t.lines.push(format!("SET_ADD s{reg}, r{o}, #0"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
    }
    if let Some((ctl, skip)) = skip
        && let Some(l) = t.lines.get_mut(skip)
    {
        *l = format!("JUMP_IF_NOT r{ctl}, #{next}");
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    super::sacrifice::capture(reg, true, t)?;
    t.lines.push(format!(
        "MOVE_SET s{reg}, #3, #{}",
        2 | t.this_way.lki_flag()
    ));
    super::sacrifice::record_this_way_reg(t, reg);
    Ok(())
}

/// Sacrifices every held object the trigger's controller still controls (CR 701.21a).
pub(super) fn held_sacrifice(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.this_way.read() && !t.batched {
        return held_sacrifice_counted(true, c, t);
    }
    let f = super::event_group_filter_ref(c);
    let mark = t.next;
    let o = t.reg()?;
    let ctl = t.reg()?;
    if !t.batched {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("GET r{ctl}, r{o}, #{}", prop::CONTROLLER));
    t.lines.push(format!("EQ r{ctl}, r{ctl}, ctx.controller"));
    let skip = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("MOVE r{o}, #3, #2"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if !t.batched {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{ctl}, #{next}");
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Each held object is sacrificed by the player who controls it (CR 701.21a):
/// "its controller sacrifices it".
pub(super) fn held_sacrifice_own(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong engine (scenario mutant): only the trigger's controller sacrifices.
    if crate::toggle::on("held-sacrifice-by-you-only") {
        return held_sacrifice(c, t);
    }
    if t.this_way.read() && !t.batched {
        return held_sacrifice_counted(false, c, t);
    }
    super::each_obj::each_obj_ops(&ObjSet::Held, (t.batched, true, false), t, c, |o, lines| {
        lines.push(format!("MOVE {o}, #3, #2"))
    })
}
