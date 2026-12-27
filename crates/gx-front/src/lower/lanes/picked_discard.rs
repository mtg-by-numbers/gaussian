//! `gx-front::lower::lanes::picked_discard`: a player discards cards they pick from their
//! own hand, every card of a hand that matches, or all but the cards they keep
//! (CR 608.2d, 609.3, 701.9a, 701.9b).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `ChooseObjects { player: p, objects: cards of p's hand, count: AnyNumber, UpTo n, AsManyAsCan n or Exactly n }` then `DiscardObjects { Selected(r) }` | `Discard::Picked` | 608.2d, 609.3, 701.9b |
//! | `Reveal { p's hand }` then `DiscardObjects { cards of p's hand }` | `Effect::Reveal`, `Discard::Objects` of the hand set | 701.20a, 701.9a |
//! | `ChooseObjects { player: p, objects: p's hand, count: AsManyAsCan 1 }` then `DiscardObjects { p's hand but Result(r) }` | `Discard::AllBut` | 608.2d, 609.3 |
//! | a loop of every player over `ChooseObjects { p's hand, AsManyAsCan n }`, then one over `DiscardObjects { p's hand in Unselected(r) }` | one loop over `Discard::AllBut` | 101.4, 608.2d |
//! | cards shown, and another player's choice among them | `super::shown_discard` | 608.2d, 701.20a |
//! | `DiscardAllBut { keep, players: One(p) }` | `Discard::AllBut` | 608.2d, 609.3 |
//!
//! Any other choice or discard of objects keeps its refusal by name. "Discarded
//! this way" reads the discard by its effect index (`m1_thisway`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, number, player_ref};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers; the others it reads are in `lower::kinds::LOWERED`.
pub const KINDS: &[&str] = &["Operation::DiscardAllBut"];

/// This lane's hooks; its runs are asked by `ability::instructions`.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ability: Some(misplaced),
    ..Hooks::NONE
};

/// The most cards a pick of a number names (`Discard::Picked`; 255 is any number).
const MAX_PICK: i64 = 31;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

fn effect_op(inst: &Value) -> Option<(i64, &str, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    keys(a, &["operation", "result"])
        .then_some((field(a, "result").int()?, kind(op)?, args(op)))
}

/// The player and the filter of a set of cards in one player's hand.
fn hand(v: &Value) -> Option<(&Value, &Value)> {
    let a = (kind(v) == Some("Zone")).then(|| args(v))?;
    let ps = field(a, "scope").get("Players")?;
    let players = field(ps, "players");
    (keys(a, &["filter", "kind", "scope"])
        && field(a, "kind").str() == Some("Card")
        && keys(ps, &["players", "zone"])
        && field(ps, "zone").str() == Some("Hand")
        && kind(players) == Some("One"))
    .then(|| (args(players), field(a, "filter")))
}

/// A pick's count: how many at most, and whether fewer may be picked
/// (CR 107.1c, 608.2d); 255 is any number.
fn picks(v: &Value) -> Option<(u8, bool)> {
    if v.str() == Some("AnyNumber") {
        return Some((u8::MAX, true));
    }
    let (n, upto) = match v.get("UpTo") {
        Some(n) => (n, true),
        None => (v.get("AsManyAsCan").or_else(|| v.get("Exactly"))?, false),
    };
    let n = (kind(n) == Some("Constant")).then(|| args(n).int())??;
    (1..=MAX_PICK).contains(&n).then_some((n as u8, upto))
}

/// Whether `f` is "every card but the one the choice `r` picked".
fn not_result(f: &Value, r: i64) -> bool {
    let o = args(args(f));
    kind(f) == Some("Not")
        && kind(args(f)) == Some("SameObject")
        && kind(o) == Some("Result")
        && field(args(o), "result").int() == Some(r)
        && field(args(o), "index").int() == Some(0)
        && field(args(o), "phase").str() == Some("After")
}

/// A choice of cards of the chooser's own hand and what is done with them.
fn chosen(ins: &[Value], at: usize) -> Option<Result<Effect, Refusal>> {
    let (r, "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, "DiscardObjects", da) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let (who, f) = hand(field(ca, "objects"))?;
    // CR 608.2d: the player whose hand it is chooses.
    let own = field(ca, "player") == who
        && ca.get("constraints").is_none_or(|c| c.arr().is_some_and(<[_]>::is_empty))
        && keys(da, &["objects"]);
    let (n, upto) = picks(field(ca, "count")).filter(|_| own)?;
    // The chooser is that player: read as such.
    let _ = player_ref(field(ca, "player"));
    let objects = field(da, "objects");
    if kind(objects) == Some("Selected") && args(objects).int() == Some(r) {
        return Some(picked(who, f, n, upto));
    }
    // "Chooses a card in their hand and discards the rest."
    let (of, rest) = hand(objects)?;
    (of == who && n == 1 && !upto && kind(f) == Some("Any") && not_result(rest, r))
        .then(|| {
            player_ref(of)?;
            player_ref(who).map(|p| all_but(p, Num::Fixed(1)))
        })
}

/// The binding and the one instruction of a loop over every player.
fn each_player(v: &Value) -> Option<(&Value, &Value)> {
    let a = (kind(v) == Some("ForEachPlayer")).then(|| args(v))?;
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    (kind(field(a, "players")) == Some("All")
        && field(a, "starting_with").is_null()
        && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true))))
    .then(|| (field(a, "binding"), one))
}

/// The loops of a choice of `n` cards to keep in each hand and of the discard of the others.
fn each_keeps(ins: &[Value], at: usize) -> Option<Result<Effect, Refusal>> {
    let (own, choice) = each_player(ins.get(at)?)?;
    let (also, act) = each_player(ins.get(at + 1)?)?;
    let ((r, "ChooseObjects", ca), (_, "DiscardObjects", da)) = (effect_op(choice)?, effect_op(act)?) else {
        return None;
    };
    let ((who, f), (of, rest)) = (hand(field(ca, "objects"))?, hand(field(da, "objects"))?);
    let bound = |v: &Value, b: &Value| kind(v) == Some("Bound") && args(v) == b;
    let left = args(rest);
    let ok = bound(who, own)
        && field(ca, "player") == who
        && bound(of, also)
        && kind(f) == Some("Any")
        && ca.get("constraints").is_none_or(|c| c.arr().is_some_and(<[_]>::is_empty))
        && keys(da, &["objects"])
        && kind(rest) == Some("InSet")
        && kind(left) == Some("Unselected")
        && args(left).int() == Some(r);
    let n = field(ca, "count").get("AsManyAsCan").filter(|_| ok)?;
    let binding = own.int().and_then(|b| u8::try_from(b).ok())?;
    Some(number(n).and_then(|keep| {
        Ok(Effect::ForEachPlayer(Box::new(ForEach {
            seats: Seats::All,
            binding,
            body: vec![all_but(player_ref(who)?, keep)],
        })))
    }))
}

fn picked(who: &Value, f: &Value, n: u8, upto: bool) -> Result<Effect, Refusal> {
    Ok(Effect::Discard(Box::new(Discard::Picked {
        player: player_ref(who)?,
        filter: filter(f)?,
        n,
        upto,
    })))
}

fn all_but(player: PlayerRef, keep: Num) -> Effect {
    Effect::Discard(Box::new(Discard::AllBut { player, keep }))
}

/// `Reveal` of a hand, then `DiscardObjects` of the cards in it that match.
fn revealed(ins: &[Value], at: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let (_, "Reveal", ra) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, "DiscardObjects", da) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let (who, all) = hand(field(ra, "objects"))?;
    let (of, f) = hand(field(da, "objects"))?;
    (of == who && kind(all) == Some("Any") && keys(ra, &["objects"]) && keys(da, &["objects"]))
        .then(|| {
            player_ref(of)?;
            let set = |filter| -> Result<ObjSet, Refusal> {
                Ok(ObjSet::Zone {
                    zone: Zone::Hand,
                    players: Some(PlayerSet::One(player_ref(who)?)),
                    filter,
                })
            };
            Ok(vec![
                Effect::Reveal(set(Filter::Any)?),
                Effect::Discard(Box::new(Discard::Objects(set(filter(f)?)?))),
            ])
        })
}

/// Lowers the run that starts at `ins[at]` when it is one of this lane's
/// (module docs) or of `super::shown_discard`: its length and its effects.
pub(crate) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    chosen(ins, at)
        .or_else(|| each_keeps(ins, at))
        .map(|e| e.map(|e| vec![e]))
        .or_else(|| revealed(ins, at))
        .map(|r| (2, r))
        .or_else(|| super::shown_discard::run(ins, at))
}

/// An ability with a run whose "if you do" steps would read the wrong effect refuses.
fn misplaced(a: &Value) -> Answer<Ability> {
    super::shown_discard::misplaced(a).then(|| Err(shape("this way source")))
}

/// `DiscardAllBut` of one player.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "DiscardAllBut" {
        return None;
    }
    let who = field(a, "players");
    Some(if kind(who) == Some("One") && keys(a, &["keep", "players"]) {
        player_ref(args(who)).and_then(|p| Ok(all_but(p, number(field(a, "keep"))?)))
    } else {
        Err(shape("discard all but players"))
    })
}
