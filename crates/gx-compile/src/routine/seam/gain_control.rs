//! `gx-compile::routine::seam::gain_control`: a player gains control of a
//! permanent indefinitely; `then` runs only when control actually changes
//! (CR 613.1b, 611.2a, 608.2b, 608.2c, 609.3, 800.4b). `Op::Control` reads the
//! seat from `r0` (`from_regs`, CR 611.2d), saving/restoring `r0` when needed.

use super::super::{Compiled, Text, filter_ref, player};
use crate::effects::{INDEFINITE, next_part};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, Zone};
use gx_prog::filter::prop;

/// The effect that gives `obj` to the player in `r{seat}`, with `r0` put back after it.
fn add(t: &mut Text<'_>, part: usize, obj: String, target_0: bool, seat: u8, save: Option<u8>) {
    let Some(sv) = save else {
        t.lines
            .push(format!("ADD_EFFECT #{part}, {obj}, #{INDEFINITE}"));
        return;
    };
    let apply_obj = if target_0 { format!("r{sv}") } else { obj };
    t.lines.push(format!("LOAD r{sv}, r0"));
    t.lines.push(format!("LOAD r0, r{seat}"));
    t.lines
        .push(format!("ADD_EFFECT #{part}, {apply_obj}, #{INDEFINITE}"));
    t.lines.push(format!("LOAD r0, r{sv}"));
}

/// What is true of the permanent `on` while a player may gain control of it (CR 400.7): it is on the
/// battlefield, the object it was.
pub(in crate::routine) fn there(on: ObjRef) -> Filter {
    Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::SameObject(on),
    ])
}

/// Compiles `Effect::GainControlThen(to, on, then)` into `t`.
pub(in crate::routine) fn line(
    to: PlayerRef,
    on: ObjRef,
    then: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let obj = match on {
        ObjRef::Source => "ctx.self".to_owned(),
        ObjRef::Target(i) => {
            c.targets = c.targets.max(i + 1);
            format!("r{i}")
        }
        // CR 603.2: the one object the triggering event names.
        ObjRef::EventSubject => {
            return super::super::evmember::each(c, t, |c, t, m| {
                gains(to, (on, m.to_owned()), then, c, t)
            });
        }
        // Wrong compile (CR 613.1b): no object of a set is given.
        ObjRef::Bound(_) if crate::toggle::on("bound-object-not-given") => return Ok(()),
        // CR 608.2f: each of a set in turn, the object of this pass of the loop.
        ObjRef::Bound(_) => super::super::resolve_obj(on, t)?,
        _ => return Err("engine:gain control object".into()),
    };
    gains(to, (on, obj), then, c, t)
}

/// [`line`] of the object in operand `obj`. A `PlayerRef::Target` here may be a loop's own register
/// (`routine::players::bind`), so it is not counted as a target: `targets::used` has counted those.
fn gains(
    to: PlayerRef,
    (on, obj): (ObjRef, String),
    then: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let part = next_part(t)?;
    // An object held in a register is tested itself; a target or the source is counted.
    let member = matches!(on, ObjRef::EventSubject | ObjRef::Bound(_));
    let live = if member {
        filter_ref(c, &Filter::Zone(Zone::Battlefield), t)?
    } else {
        filter_ref(c, &there(on), t)?
    };
    let mark = t.next;
    let who = player(&to, t)?;
    let save_r0 = !matches!(to, PlayerRef::Target(0)) && t.next > 0;
    let (seat, ctl) = (t.reg()?, t.reg()?);
    let save = if save_r0 { Some(t.reg()?) } else { None };
    // CR 608.2b, 608.2c, 400.7: `COUNT` checks live battlefield presence with no LKI fallback.
    let gone_jump = (!crate::toggle::on("pay-by-doing-gain-control-runs-if-gone")).then(|| {
        t.lines.push(if member {
            format!("TEST r{seat}, {live}, {obj}")
        } else {
            format!("COUNT r{seat}, {live}")
        });
        let j = t.pc();
        t.lines.push(String::new());
        j
    });
    // CR 800.4b, 608.2b: `PLAYER_OR_CONTROLLER` kills `seat` if the player left or is dead.
    t.lines.push(format!(
        "GET r{seat}, {who}, #{}",
        prop::PLAYER_OR_CONTROLLER
    ));
    if then.is_empty() && !crate::toggle::on("gained-again-by-its-controller-is-nothing") {
        // CR 611.2a, 613.7a: nothing asks whether control changed, so a player who already
        // controls the permanent, perhaps only until end of turn, gets the endless effect too.
        // A dead `seat` leaves `ctl` dead, which jumps nowhere.
        t.lines.push(format!("EQ r{ctl}, r{seat}, r{seat}"));
    } else {
        t.lines
            .push(format!("GET r{ctl}, {obj}, #{}", prop::CONTROLLER));
        // CR 608.2c, 609.3: control changes only if `to` is in the game and does not control `on`.
        if crate::toggle::on("pay-by-doing-gain-control-runs-when-unchanged") {
            t.lines.push(format!("LOAD r{ctl}, #1"));
        } else {
            t.lines.push(format!("NE r{ctl}, r{ctl}, r{seat}"));
        }
    }
    let apply_jump = t.pc();
    t.lines.push(String::new());
    let skip_jump = t.pc();
    t.lines.push(String::new());
    let apply = t.pc();
    if !crate::toggle::on("pay-by-doing-gain-control-no-control") {
        let target_0 = obj == "r0";
        add(t, part, obj, target_0, seat, save);
    }
    t.release(mark, c);
    for e in then {
        super::super::line(e, c, t)?;
    }
    let end = t.pc();
    for (j, text) in [
        (gone_jump, format!("JUMP_IF_NOT r{seat}, #{end}")),
        (Some(apply_jump), format!("JUMP_IF r{ctl}, #{apply}")),
        (Some(skip_jump), format!("JUMP #{end}")),
    ] {
        if let Some(j) = j
            && let Some(l) = t.lines.get_mut(j)
        {
            *l = text;
        }
    }
    Ok(())
}
