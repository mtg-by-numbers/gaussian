//! `gx-compile::routine::m1p`: the M1+ lanes' compile files (M1P-0a seam).
//! Each lane fills its own `m1p_<lane>.rs`; this parent only declares them,
//! so `routine.rs` gains one line. Until a lane lands, its stub refuses every
//! IR shape it owns by name, and a stub no shape calls yet is allowed unused.

#[allow(dead_code)]
#[path = "m1p_addcost.rs"]
pub(crate) mod addcost;
#[path = "m1p_castcond.rs"]
pub(crate) mod castcond;
#[allow(dead_code)]
#[path = "m1p_choose.rs"]
pub(crate) mod choose;
#[allow(dead_code)]
#[path = "m1p_combat.rs"]
pub(crate) mod combat;
#[allow(dead_code)]
#[path = "m1p_copytok.rs"]
pub(crate) mod copytok;
#[path = "m1p_costred.rs"]
pub(crate) mod costred;
#[allow(dead_code)]
#[path = "m1p_count.rs"]
pub(crate) mod count;
#[allow(dead_code)]
#[path = "m1p_created.rs"]
pub(crate) mod created;
#[allow(dead_code)]
#[path = "m1p_delayed.rs"]
pub(crate) mod delayed;
#[allow(dead_code)]
#[path = "m1p_dmgrepl.rs"]
pub(crate) mod dmgrepl;
#[path = "m1p_dmgrepl_any.rs"]
pub(crate) mod dmgrepl_any;
#[allow(dead_code)]
#[path = "m1p_fight.rs"]
pub(crate) mod fight;
#[allow(dead_code)]
#[path = "m1p_history.rs"]
pub(crate) mod history;
#[allow(dead_code)]
#[path = "m1p_impulse.rs"]
pub(crate) mod impulse;
#[allow(dead_code)]
#[path = "m1p_look.rs"]
pub(crate) mod look;
#[allow(dead_code)]
#[path = "m1p_loyalty.rs"]
pub(crate) mod loyalty;
#[allow(dead_code)]
#[path = "m1p_mana.rs"]
pub(crate) mod mana;
#[allow(dead_code)]
#[path = "m1p_permit.rs"]
pub(crate) mod permit;
#[allow(dead_code)]
#[path = "m1p_raid.rs"]
pub(crate) mod raid;
#[allow(dead_code)]
#[path = "m1p_reveal.rs"]
pub(crate) mod reveal;
#[allow(dead_code)]
#[path = "m1p_small.rs"]
pub(crate) mod small;
#[allow(dead_code)]
#[path = "m1p_subject.rs"]
pub(crate) mod subject;
#[allow(dead_code)]
#[path = "m1p_targets.rs"]
pub(crate) mod targets;
#[allow(dead_code)]
#[path = "m1p_yard.rs"]
pub(crate) mod yard;
#[allow(dead_code)]
#[path = "m1p_zonerepl.rs"]
pub(crate) mod zonerepl;

/// The refusal of an M1P seam static change (M1P-0b): the permit, mana and
/// small lanes build these; until then each refuses by its lane's name. A
/// retained-mana change under an object scope has no home (a seat's rule,
/// `player_rule`).
pub(crate) fn change<T>(c: &gx_ir::change::Change) -> Result<T, crate::filter::Refusal> {
    use gx_ir::change::Change;
    match c {
        Change::NoLifeGain | Change::NoLifeLoss => small::not_built(),
        _ => permit::object_scope(),
    }
}
