//! `gx-front::lower::lanes::attack_next_turn`: "during target player's next turn,
//! creatures that player controls attack this permanent if able" (CR 508.1d,
//! 611.2a, 500.1).
//!
//! One `CreateContinuousEffect` over one `Players` target with one `PlayerRule`
//! of `MustAttack` (every creature, no count, `defenders` the source itself)
//! and `duration` `DuringNextTurn` of that same player. It lowers to
//! [`KeywordAct::AttackNextTurn`] of the player and [`ObjRef::Source`]. The player
//! is the same target in both places; a count, another attacker filter, another
//! defender or a second change refuses by shape. [`exempt`] spares the three
//! kinds of that one shape (`PlayerRule::MustAttack`, `AttackDefenders::Objects`,
//! `Duration::DuringNextTurn`) and no other use of them.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{obj_ref, player_ref};
use crate::lower::{args, kind, shape};
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{ObjRef, PlayerRef};

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the one effect and the exemption of its three kinds.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The `MustAttack` change of the one `PlayerRule` in `a`, when `a` is this shape.
fn must_attack(a: &Value) -> Option<&Value> {
    let [c] = at(a, "changes").arr()? else {
        return None;
    };
    (kind(c) == Some("PlayerRule")).then_some(())?;
    args(c).get("MustAttack")
}

/// Whether `v` is `One` of one player ref: the target, read twice below.
fn one(v: &Value) -> Option<&Value> {
    (kind(v) == Some("One")).then(|| args(v))
}

/// Whether `a`, the arguments of an `Operation`, is a `CreateContinuousEffect` of
/// this lane's shape: a must-attack rule that lasts `DuringNextTurn`.
fn is_ours(k: &str, a: &Value) -> bool {
    k == "CreateContinuousEffect"
        && at(a, "duration").get("DuringNextTurn").is_some()
        && must_attack(a).is_some()
}

/// One `Operation` by kind and arguments.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if !is_ours(k, a) {
        return None;
    }
    Some((|| {
        super::super::statics::check_keys(
            a,
            &["kind", "affected", "changes", "duration", "evaluation", "source"],
        )
        .map_err(|_| shape("attack next turn"))?;
        // The creatures that player controls as the turn goes on, not those
        // they controlled when it resolved (CR 611.2c: a rules-only effect).
        if at(a, "evaluation").str() != Some("LiveObjects") {
            return Err(shape("attack next turn evaluation"));
        }
        if kind(at(a, "source")) != Some("Source") {
            return Err(shape("effect source"));
        }
        let m = must_attack(a).ok_or_else(|| shape("attack next turn"))?;
        // Every creature, no count, the source itself as the one defender.
        let creatures = kind(at(m, "attackers")) == Some("CardType")
            && args(at(m, "attackers")).str() == Some("Creature");
        let defender = at(m, "defenders").get("Objects").filter(|d| kind(d) == Some("SameObject"));
        if !creatures || !matches!(at(m, "count"), Value::Null) {
            return Err(shape("attack next turn attackers"));
        }
        let Some(defender) = defender.map(args) else {
            return Err(shape("attack next turn defenders"));
        };
        let o = obj_ref(defender)?;
        if o != ObjRef::Source {
            return Err(shape("attack next turn defender"));
        }
        let who = at(a, "affected")
            .get("Players")
            .and_then(one)
            .ok_or_else(|| shape("attack next turn affected"))?;
        let player = player_ref(who)?;
        let turn = at(a, "duration")
            .get("DuringNextTurn")
            .ok_or_else(|| shape("attack next turn duration"))?;
        // The turn is the affected player's own: the same target.
        if !matches!(player, PlayerRef::Target(_)) || player_ref(turn)? != player {
            return Err(shape("attack next turn player"));
        }
        // Wrong lowering under a mutant (`mutant::cr_compile_b`, CR 508.1d): the requirement
        // is lost, as a host-controller one lowered as a plain one is.
        if crate::toggle::on("must-attack-host-as-any") {
            return Ok(Effect::TurnRule(gx_ir::rule::Rule::ExtraLands(1)));
        }
        Ok(Effect::KeywordAct(Box::new(KeywordAct::AttackNextTurn { player, object: o })))
    })())
}

/// Whether `k` is one of the three kinds of this lane's shape and `a` holds one.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "PlayerRule::MustAttack" | "AttackDefenders::Objects" | "Duration::DuringNextTurn"
    ) && ours_in(a)
}

/// Whether some `Operation` anywhere in `v` is this lane's shape.
fn ours_in(v: &Value) -> bool {
    if let Some(items) = v.arr() {
        return items.iter().any(ours_in);
    }
    let Some(members) = v.obj() else {
        return false;
    };
    is_ours(kind(v).unwrap_or(""), args(v)) || members.iter().any(|(_, x)| ours_in(x))
}
