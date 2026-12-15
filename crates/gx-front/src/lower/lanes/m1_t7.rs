//! `gx-front::lower::lanes::m1_t7`: the M1T-7 lane's lowering (CR 601.3,
//! 611.2a).
//!
//! A resolving ability that lets its controller cast one card from its
//! graveyard until end of turn (a tap ability to cast a target Zombie card
//! from it) is one `CreateContinuousEffect`
//! over the controller with one `PlayerRule::PlayPermission` of `CastSpell`
//! for exactly one target card (or the ability's own source card), `filter` `Any`, `origins` `["Graveyard"]`,
//! `duration` `EndOfTurn` and source the ability's itself. It lowers to
//! [`Effect::MayCastThisTurn`]: the permission names one designated object,
//! so both readings of the effect (live and snapshot) name the same card
//! (CR 611.2c) and both take it.
//!
//! The shared lowering refuses this shape twice — a live effect on a player
//! set as `EffectEvaluation::LiveObjects`, and any player subject as
//! `EffectSubjects::Players` — so this lane answers before either. Every
//! other permission (another action, another set of cards, another origin
//! zone) refuses under this lane's one name, `shape:cast permission`; a
//! shape that is not a permission at all keeps today's lowering and
//! today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`). Every kind
/// it meets is already lowered by the shared families; this lane adds one
/// *shape* of `Operation`, not a new kind.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: `CreateContinuousEffect` over one cast permission.
pub const HOOKS: Hooks = Hooks {
    effect: Some(cast_permit),
    ..Hooks::NONE
};

/// The change's one `PlayPermission` argument, when `c` is a `PlayerRule`
/// whose body is exactly that permission.
fn permission(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, p)] if k == "PlayPermission" && crate::lower::play::bare(p) => Some(p),
        _ => None,
    }
}

/// Whether `affected` is the ability's controller alone (CR 109.5).
fn controller(affected: &Value) -> bool {
    let Some([(k, players)]) = affected.obj() else {
        return false;
    };
    k == "Players"
        && kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
}

/// The whole effect's frame, up to but not including the permission itself:
/// end of turn, made by the ability's source, over the controller, with one
/// `PlayerRule::PlayPermission` change and a reading of one designated
/// object. `None` for any other effect, which keeps the shared lowering.
fn frame(a: &Value) -> Option<&Value> {
    if a.get("duration").and_then(Value::str) != Some("EndOfTurn") {
        return None;
    }
    if kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source") {
        return None;
    }
    // CR 611.2c: a live reading and a snapshot one name the same card.
    match a.get("evaluation").and_then(Value::str) {
        Some("Snapshot" | "LiveObjects") => {}
        _ => return None,
    }
    if !controller(a.get("affected").unwrap_or(&Value::Null)) {
        return None;
    }
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    permission(change)
}

/// The permission's one target card, when every part is the shape this lane
/// lowers (CR 601.2c, 601.3); anything else is this lane's shape refusal.
fn target_card(p: &Value) -> Result<ObjRef, String> {
    let deny = || shape("cast permission");
    // TC1-I363: a key this lane does not read would lower a broader
    // permission, so it refuses by shape instead.
    super::super::statics::check_keys(p, &["action", "cards", "filter", "origins"])
        .map_err(|_| deny())?;
    if p.get("action").and_then(Value::str) != Some("CastSpell")
        || kind(p.get("filter").unwrap_or(&Value::Null)) != Some("Any")
    {
        return Err(deny());
    }
    // CR 601.3: a card cast from the graveyard it lies in.
    if !matches!(
        p.get("origins").and_then(Value::arr),
        Some([Value::Str(z)]) if z == "Graveyard"
    ) {
        return Err(deny());
    }
    let cards = p.get("cards").unwrap_or(&Value::Null);
    if kind(cards) != Some("One") {
        return Err(deny());
    }
    // CR 611.2c: exactly one designated card, never a set of them: a target,
    // or the ability's own source card ("cast it from your graveyard", CR 113.6b).
    match super::super::filter::set(cards) {
        Ok(ObjSet::One(o @ (ObjRef::Target(_) | ObjRef::Source))) => Ok(o),
        _ => Err(deny()),
    }
}

/// One `Operation` by kind: `CreateContinuousEffect` over one cast
/// permission is this lane's, else today's lowering and refusal.
fn cast_permit(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateContinuousEffect" {
        return None;
    }
    let p = frame(a)?;
    Some(target_card(p).map(Effect::MayCastThisTurn))
}
