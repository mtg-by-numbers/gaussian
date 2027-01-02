//! `gx-compile::routine::m1z_10`: `Recipient::AttackedBy` (CR 120.3, 506.3,
//! 508.1b): damage to the player or planeswalker an attacking object is
//! attacking.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Damage { to: AttackedBy(Source), amount }` | `GET rD, ctx.self, #ATTACKED`; `DEAL_DAMAGE ctx.self, rD, n` | 120.3, 506.3 |
//! | `Damage { to: AttackedBy(EventSubject), amount }` | the same of the event group's member, in `evmember`'s loop | 603.2, 608.2h |
//!
//! `GET` of `prop::ATTACKED` reads the attacker's attack target when the
//! routine runs (after any reselect, CR 508.7a): a seat or a planeswalker.
//! It leaves `rD` dead for an object that is not attacking, for a battle
//! (CR 608.2b: the player or planeswalker the words describe does not
//! exist) and for a planeswalker that has left, and `DEAL_DAMAGE` skips a
//! dead operand, so no damage is dealt. Damage is dealt by the source, so
//! lifelink and deathtouch apply as for any damage (CR 120.3). The attacker is
//! the ability's own source or the object its event names: any other refuses
//! `compile:attacked by object`, and `AttackedBy` as an effect's subjects
//! (not damage) refuses `engine:attacked by recipient not built`.

use super::{Compiled, Refusal, Text};
use gx_ir::filter::ObjRef;
use gx_prog::filter::prop;

/// A recipient `AttackedBy(o)` outside damage (an effect's subjects): not
/// built.
pub(crate) fn attacked_by() -> Result<(), Refusal> {
    Err("engine:attacked by recipient not built".into())
}

/// Damage to what `o` is attacking (`op` makes the line for one recipient
/// operand), CR 120.3, 506.3.
pub(super) fn damage_to(
    o: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let hit = |t: &mut Text<'_>, attacker: &str| {
        let d = t.reg()?;
        t.lines
            .push(format!("GET r{d}, {attacker}, #{}", prop::ATTACKED));
        t.lines.push(op(&format!("r{d}")));
        Ok(())
    };
    match o {
        // A spell attacks nothing.
        ObjRef::Source if !t.trigger => Err("compile:attacked by outside a trigger".into()),
        ObjRef::Source => hit(t, "ctx.self"),
        ObjRef::EventSubject => super::evmember::each(c, t, |_, t, member| hit(t, member)),
        _ => Err("compile:attacked by object".into()),
    }
}
