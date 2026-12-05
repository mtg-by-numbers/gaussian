//! `gx-compile::routine::m1p_fight`: the M1P-12b lane's compile path, one
//! object fighting another (CR 701.14a, 701.14b, 701.14c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Fight { a, b }` | `SET_OP s4, s4, #0`; `SET_ADD s4, a, #0`; `SET_OP s5, s5, #0`; `SET_ADD s5, b, #0`; `FIGHT_EACH s4, s5` | 701.14a |
//!
//! `FIGHT_EACH` (`gx-core::exec::damage::fight`) pairs the one member of each
//! set: each deals damage equal to its power to the other in one batch
//! (701.14a); a member gone from the battlefield or no longer a creature
//! deals and takes none (701.14b); an object fighting itself is paired with
//! itself and takes twice its power (701.14c). A body whose earlier lines
//! already use `s4` or `s5` refuses `shape:fight sets`.

use crate::filter::Refusal;
use crate::routine::Text;
use crate::routine::guards::resolve_obj;
use gx_ir::effect::Effect;

/// The M1P-12b lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p fight not built".into())
}

/// Compiles `Effect::Fight`.
pub(crate) fn line(e: &Effect, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::Fight { a, b } = e else {
        return not_built();
    };
    let used = |l: &String| l.split([' ', ',']).any(|w| w == "s4" || w == "s5");
    if t.lines.iter().any(used) {
        return Err("shape:fight sets".into());
    }
    let (a, b) = (resolve_obj(*a, t)?, resolve_obj(*b, t)?);
    t.lines.push("SET_OP s4, s4, #0".into());
    t.lines.push(format!("SET_ADD s4, {a}, #0"));
    t.lines.push("SET_OP s5, s5, #0".into());
    // Scoped wrong compile (CR 701.14a): the first object fights itself.
    let b = if crate::toggle::on("fight-first-fights-itself") {
        &a
    } else {
        &b
    };
    t.lines.push(format!("SET_ADD s5, {b}, #0"));
    t.lines.push("FIGHT_EACH s4, s5".into());
    Ok(())
}
