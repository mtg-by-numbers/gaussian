//! `gx-front::lower::player_rule::named`: a permission a player has for a time to play the cards an
//! earlier instruction put into exile (CR 601.3, 611.2a, 118.9, 609.4b).
//!
//! `CreateContinuousEffect` over one player with one `PlayPermission` whose `cards` are what a move
//! `r` of the same body made is [`Effect::PlayGrant`]; each term is one of its fields:
//!
//! | Parser node | Field | CR |
//! |---|---|---|
//! | `duration` `EndOfTurn`, `UntilEndOfNextTurn`, `UntilNext` (`EndStepBegins`, `UpkeepBegins`), `UntilNextTurn`, `DuringNextTurn`, `EndOfCombatOnNextTurn`, `UntilAnotherExiled`, `WhileControlled` of the source, `WhileExiled`, `WhileAnyExiled`, of the player | `until` | 611.2a, 502.4, 511.3, 400.7 |
//! | `condition` that the player attacked with the source this turn | `until` `TurnsExilerAttacked` | 508.1k |
//! | `action` `CastSpell`, `Either`; `PlayLand`, whose `spells` are the lands: none | `cast_only` | 305.1, 305.9 |
//! | `cost` `Normal`, `Free` or generic mana beside its own, `spend_as` | `price` | 118.9, 601.2f, 609.4b |
//! | `filter` | `spells` | 601.3e |
//! | `into_exile` | `into_exile` | 614.1a |
//! | `may_look` | `look` | 406.3 |
//! | `effects` "enters tapped", of lands alone | `tapped` | 614.1d |
//!
//! A player's look at cards that are exiled face down, said before the exile, after it or beside the
//! permission, is a term of the permission: [`super::looked`].
//!
//! The cards are written as a transition, its first result or the cards in exile among them;
//! [`ability`] writes the one form the reader of moved sets takes, `InZone(Exile, Transition)`: a
//! card a replacement sent elsewhere is no exiled card (CR 614.6). A set that an earlier
//! instruction kept (`library::until`'s exile) is taken as it is. It takes the permissions that the
//! one instruction of `player_rule::top` has no room for ([`wants`]); that one reads the terms here
//! too ([`play`]).
//!
//! `cards` a target card or the source, `origins` the graveyard: the card itself. An earlier pick
//! there too, if the permission exiles its spell.
//!
//! `cards` the source, `origins` exile, with no stated end: the card that its ability's cost
//! exiled, `SourceBecame`.
//!
//! `cards` the ones exiled with the source, for the turn, with a term that `player_rule::turn` has no room
//! for: all that it exiles in that turn, before or after (CR 607.2a, 611.2c). `limit` `Total` 1, and the
//! `SpecialAction` that plays exactly one of them once in the turn, are "one of them"
//! ([`GrantCount::One`]); every other number is refused ([`from_source`]).
//!
//! Every other term, duration or player refuses `shape:permission to play named cards`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{looked, only};
use crate::fields;
use crate::json::Value;
use crate::lower::effect_on::{in_exile, moved};
use crate::lower::filter::{filter, is_linked, player_ref, set};
use crate::lower::lanes::m1_thisway::with;
use crate::lower::lanes::pick_set::{KEPT_SET, KEPT_WHERE};
use crate::lower::library::look_read::exiled_as;
use crate::lower::statics::check_keys;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantCount, GrantPrice, GrantUntil, PlayGrant, PlayTerms};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Relation};

pub(super) fn deny() -> Refusal {
    shape("permission to play named cards")
}

/// The one permission of the arguments `a` of a `CreateContinuousEffect`, over cards in exile that
/// an instruction moved or [`one_form`] names, or over a card in a graveyard.
pub(super) fn permission(a: &Value) -> Option<&Value> {
    let [change] = a.get("changes")?.arr()? else {
        return None;
    };
    let ("PlayPermission", p) = (kind(change) == Some("PlayerRule"))
        .then(|| only(args(change)))
        .flatten()?
    else {
        return None;
    };
    let cards = p.get("cards")?;
    let from = match p.get("origins")?.arr()? {
        [Value::Str(from)] => from,
        // Cards an instruction milled, in whichever of the two zones they went to (CR 701.17c).
        [Value::Str(x), Value::Str(y)] if (x.as_str(), y.as_str()) == ("Exile", "Graveyard") => {
            // Without a term and for this turn it is `Effect::MayPlayThisTurn`.
            let turn = a.get("duration").and_then(Value::str) == Some("EndOfTurn");
            let more = !turn || !crate::lower::play::bare(p);
            let named = moved(cards).is_some() || cards.get(AS_IT_IS).is_some();
            return (named && more).then_some(p);
        }
        _ => return None,
    };
    let named = match from.as_str() {
        "Exile" => {
            cards_of(cards).is_some()
                || one_set(cards)
                || own_card(cards)
                || paid_card(cards)
                || bound_card(cards)
                || among_exiled(cards)
        }
        "Graveyard" => {
            target(cards) || own_card(cards) || event_dest(cards) || exiles(p) && one_set(cards)
        }
        _ => false,
    };
    named.then_some(p)
}

/// Whether the permission `p` is for cards in exile and in a graveyard.
fn either_zone(p: &Value) -> bool {
    p.get("origins")
        .and_then(Value::arr)
        .is_some_and(|o| o.len() == 2)
}

/// Whether the permission `p` exiles its spell instead of it going to a graveyard (CR 614.1a).
fn exiles(p: &Value) -> bool {
    p.get("terms").and_then(|t| t.get("into_exile")) == Some(&Value::Bool(true))
}

/// Whether `cards` is the card a loop binds (CR 608.2c): a `ForEachObject` over the cards an
/// instruction exiled.
fn bound_card(cards: &Value) -> bool {
    kind(cards) == Some("One") && kind(args(cards)) == Some("Bound")
}

/// The move an `InSet` conjunct of the zone filter `cards` names: those among the cards it moved.
fn exiled_move(cards: &Value) -> Option<&Value> {
    let f = args(cards).get("filter")?;
    let all = match kind(f) {
        Some("AllOf") => args(f).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(f),
    };
    all.iter().find_map(|x| {
        (kind(x) == Some("InSet") && matches!(kind(args(x)), Some("Earlier" | "Transition")))
            .then(|| moved(args(x)))
            .flatten()
    })
}

/// Whether `cards` is one target of the ability.
fn target(cards: &Value) -> bool {
    kind(cards) == Some("One") && kind(args(cards)) == Some("Target")
}

/// Whether `cards` is the card an event put into a graveyard (CR 400.7e, 603.10a).
fn event_dest(cards: &Value) -> bool {
    kind(cards) == Some("One") && matches!(kind(args(cards)), Some("Query" | "EventDestination"))
}

/// Whether `cards` is the source: the card where it is, or the one its ability's cost put into exile
/// (CR 113.6b, 400.7j).
fn own_card(cards: &Value) -> bool {
    kind(cards) == Some("One") && kind(args(cards)) == Some("Source")
}

/// Whether `cards` is the card an activation cost put into exile (CR 400.7j).
fn paid_card(cards: &Value) -> bool {
    kind(cards) == Some("One")
        && crate::lower::filter::paid_object(args(cards), ("After", "Performed")).is_some()
}

/// Whether `cards` is a set the reader of sets takes as it is: the one form of a move's cards, or
/// a set an earlier instruction kept (`lanes::pick_set`), or those of it that are still in exile,
/// or the trigger's event group.
fn one_set(cards: &Value) -> bool {
    matches!(
        kind(cards),
        Some("InZone" | "EventGroup" | KEPT_SET | KEPT_WHERE)
    )
}

/// The member that [`one_form`] gives a set it leaves as it is.
const AS_IT_IS: &str = "as it is";

/// Whether `cards` are those among the cards in exile that an earlier instruction put there and that pass
/// the other tests, which the reader of sets takes as they are (`lower::results`).
fn among_exiled(cards: &Value) -> bool {
    let z = args(cards);
    let f = z.get("filter").unwrap_or(&Value::Null);
    let all = match kind(f) {
        Some("AllOf") => args(f).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(f),
    };
    let put = |x: &Value| {
        kind(x) == Some("InSet") && matches!(kind(args(x)), Some("Earlier" | "Transition"))
    };
    kind(cards) == Some("Zone")
        && z.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Exile")
        && all.iter().any(put)
}

/// The one player the effect is about.
pub(super) fn player(a: &Value) -> Option<&Value> {
    let p = a.get("affected")?.get("Players")?;
    (kind(p) == Some("One")).then(|| args(p))
}

/// Whether the permission `p` of the effect `a` says something that `player_rule::top` has no room for.
fn wants(a: &Value, p: &Value) -> bool {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let term = |k: &str| {
        p.get("terms")
            .and_then(|t| t.get(k))
            .filter(|v| !null(Some(v)))
    };
    let held = d.get("WhileExiled").is_some()
        || d.get("WhileAnyExiled").is_some()
        || d.get("UntilCast").is_some();
    let upkeep = d
        .get("UntilNext")
        .and_then(|u| u.get("point"))
        .and_then(Value::str)
        == Some("UpkeepBegins");
    term("cost").and_then(Value::str) == Some("Free")
        || exiles(p)
        || p.get("filter").and_then(kind) != Some("Any")
        || !held && (term("spend_as").is_some() || term("condition").is_some())
        || upkeep
        || d.get("UntilNextTurn").is_some()
        || d.get("DuringNextTurn").is_some()
        || d.get("EndOfCombatOnNextTurn").is_some()
        || d.get("UntilAnotherExiled").is_some()
        || d.get("WhileControlled").is_some()
        || exiler_attacked(p)
        || player(a).and_then(kind) != Some("AbilityController")
}

/// Whether `v` exiles cards a player looked at face down (CR 406.3): each permission to play them,
/// however plain, is of this module, since no older mark names the cards of a look.
fn hides(v: &Value) -> bool {
    let own = kind(v) == Some("Move")
        && args(v)
            .get("destination")
            .is_some_and(|d| exiled_as(d, "FaceDown"))
        && args(v).get("objects").is_some_and(|o| {
            let looked = args(o).get("objects").and_then(kind) == Some("Observed");
            kind(o) == Some("Selected") || kind(o) == Some("InZone") && looked
        });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| hides(x)),
        Value::Arr(xs) => xs.iter().any(hides),
        _ => false,
    }
}

/// The changes of the effect `a` but the leave to look at the cards its permission names, when it
/// says both: the player who looked may look at them already (CR 406.3).
fn without_look(a: &Value) -> Option<Value> {
    let [look, play] = a.get("changes")?.arr()? else {
        return None;
    };
    let rule = |c| (kind(c) == Some("PlayerRule")).then(|| only(args(c)))?;
    let ("Visibility", v) = rule(look)? else {
        return None;
    };
    let ("PlayPermission", p) = rule(play)? else {
        return None;
    };
    // The look of a chain this module reads is the ability's controller's.
    let looker = player(a).and_then(kind) == Some("AbilityController");
    (looker
        && v.get("audience").and_then(Value::str) == Some("AffectedPlayer")
        && v.get("objects") == p.get("cards"))
    .then(|| with(a, "changes", Value::Arr(vec![play.clone()])))
}

/// Whether an effect of `v` still says both that a player may look at cards and that they may play
/// them: the leave to look is another player's than the one who looked, and is not lowered.
fn shows_others(v: &Value) -> bool {
    let own = kind(v) == Some("CreateContinuousEffect")
        && args(v)
            .get("changes")
            .and_then(Value::arr)
            .is_some_and(|c| {
                c.iter()
                    .filter_map(|x| only(args(x)))
                    .any(|(k, _)| k == "Visibility")
            });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| shows_others(x)),
        Value::Arr(xs) => xs.iter().any(shows_others),
        _ => false,
    }
}

/// `v` with each effect of cards exiled face down after a look without its leave to look.
fn unlooked(v: &Value) -> Value {
    if kind(v) == Some("CreateContinuousEffect")
        && let Some(a) = without_look(args(v))
    {
        return with(v, "args", a);
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), unlooked(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(unlooked).collect()),
        _ => v.clone(),
    }
}

/// Whether `v` names a library, or the top cards of one.
fn library(v: &Value) -> bool {
    match v {
        Value::Str(s) => matches!(s.as_str(), "Library" | "LibraryTops"),
        Value::Obj(m) => m.iter().any(|(_, x)| library(x)),
        Value::Arr(xs) => xs.iter().any(library),
        _ => false,
    }
}

/// Whether the result `r` is what an instruction in `v` moved from elsewhere than a library.
fn from_elsewhere(v: &Value, r: &Value) -> bool {
    let own = v.get("operation").is_some_and(|op| {
        // A move of cards a player or chance chose first has them in its steps (CR 608.2d).
        let chosen = args(op).get("action").and_then(kind) == Some("Move");
        let of = match kind(op) {
            Some("Move") => args(op).get("objects"),
            Some("WithSelections") if chosen => args(op).get("steps"),
            _ => None,
        };
        v.get("result") == Some(r) && !of.is_none_or(library)
    });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| from_elsewhere(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| from_elsewhere(x, r)),
        _ => false,
    }
}

/// Whether each change of the effect `a`, two or more, is a permission to play cards, or more land plays beside
/// one (CR 305.2).
fn several(a: &Value) -> bool {
    let is = |c: &Value, name: &str| only(args(c)).is_some_and(|(k, _)| k == name);
    let play = |c: &Value| is(c, "PlayPermission");
    let changes = a.get("changes").and_then(Value::arr).unwrap_or(&[]);
    changes.len() > 1
        && changes.iter().any(play)
        && (changes.iter()).all(|c| play(c) || is(c, "AdditionalLandPlays"))
}

/// Whether an effect of `v` lets a player play cards and more lands in one ([`several`]): no other reader takes
/// the two together.
fn land_beside(v: &Value) -> bool {
    let is = |c: &Value| only(args(c)).is_some_and(|(k, _)| k == "AdditionalLandPlays");
    let own = kind(v) == Some("CreateContinuousEffect")
        && several(args(v))
        && (args(v).get("changes").and_then(Value::arr)).is_some_and(|c| c.iter().any(is));
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| land_beside(x)),
        Value::Arr(xs) => xs.iter().any(land_beside),
        _ => false,
    }
}

/// The effects of the instruction `i`: one for each change of [`several`] (CR 611.2a), when it
/// has several.
fn apart(i: &Value) -> Vec<Value> {
    let op = args(i).get("operation");
    let Some(op) = op.filter(|op| kind(op) == Some("CreateContinuousEffect") && several(args(op)))
    else {
        return vec![each_apart(i)];
    };
    let of = |c: &Value| {
        let a = with(args(op), "changes", Value::Arr(vec![c.clone()]));
        with(i, "args", with(args(i), "operation", with(op, "args", a)))
    };
    let changes = args(op).get("changes").and_then(Value::arr);
    changes.unwrap_or(&[]).iter().map(of).collect()
}

/// `v` with each effect of several permissions as one effect for each.
fn each_apart(v: &Value) -> Value {
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), each_apart(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().flat_map(apart).collect()),
        _ => v.clone(),
    }
}

/// Whether some permission in `v`, a part of the ability `all`, is one this module takes; `hides`:
/// whatever it says.
fn any(v: &Value, all: &Value, hides: bool) -> bool {
    let own = kind(v) == Some("CreateContinuousEffect")
        && permission(args(v)).is_some_and(|p| {
            let d = args(v).get("duration");
            let d = d.and_then(|d| d.str().or_else(|| only(d).map(|(d, _)| d)));
            let lasts = matches!(
                d,
                Some("EndOfTurn" | "UntilEndOfNextTurn" | "WhileExiled" | "WhileAnyExiled")
            );
            let cards = p.get("cards").filter(|c| c.get(AS_IT_IS).is_none());
            cards.and_then(cards_of).map_or_else(
                || cards.is_some_and(|c| among_exiled(c) || bound_card(c)) && wants(args(v), p),
                |r| hides || wants(args(v), p) || lasts && from_elsewhere(all, r),
            )
        });
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| any(x, all, hides)),
        Value::Arr(xs) => xs.iter().any(|x| any(x, all, hides)),
        _ => false,
    }
}

/// The move whose cards a permission's `cards` are: as [`moved`], or the cards in exile among them.
pub(super) fn cards_of(cards: &Value) -> Option<&Value> {
    moved(cards).or_else(|| {
        let z = args(cards);
        let exile = z.get("scope")?.get("Shared")?.str()? == "Exile";
        let set = z.get("filter").filter(|f| kind(f) == Some("InSet"))?;
        (exile && kind(cards) == Some("Zone") && kind(z) == Some("Card"))
            .then(|| moved(args(set)))
            .flatten()
    })
}

/// `v` with the cards of each permission over moved cards in the one form.
fn one_form(v: &Value) -> Value {
    if kind(v) == Some("PlayerRule")
        && let Some(("PlayPermission", p)) = only(args(v))
        && let Some(cards) = p.get("cards")
        && let Some(set) = match moved(cards).filter(|_| either_zone(p)) {
            Some(r) => args(&in_exile(r)).get("objects").cloned(),
            None => cards_of(cards).map(in_exile),
        }
        .or_else(|| (among_exiled(cards) || bound_card(cards)).then(|| cards.clone()))
        .map(|set| match kind(&set) {
            Some("InZone") => set,
            _ => with(&set, AS_IT_IS, Value::Bool(true)),
        })
    {
        let p = with(p, "cards", set);
        return with(v, "args", Value::Obj(vec![("PlayPermission".into(), p)]));
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), one_form(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(one_form).collect()),
        _ => v.clone(),
    }
}

/// Credits the cards of each permission of `v`, which the one form names another way.
fn credit(v: &Value) {
    if kind(v) == Some("CreateContinuousEffect") && several(args(v)) {
        fields::consume(
            v,
            "CR 611.2a: each permission is lowered as an effect of its own",
        );
    }
    if kind(v) == Some("CreateContinuousEffect") && as_permission(args(v)).is_some() {
        fields::consume(
            v,
            "CR 601.3: one play of the cards is lowered as a permission for one of them",
        );
    }
    let cards = v.get("PlayPermission").and_then(|p| p.get("cards"));
    // The tests of those that are not each card the move exiled are read as the set they are.
    if let Some(cards) = cards.filter(|c| !among_exiled(c) || cards_of(c).is_some()) {
        fields::consume(cards, "CR 400.7: the cards the move put into exile");
    }
    if let Some(look) = v.get("Visibility") {
        fields::consume(
            look,
            "CR 406.3: who looked at a card may look at it in exile",
        );
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| credit(x)),
        Value::Arr(xs) => xs.iter().for_each(credit),
        _ => {}
    }
}

/// The copy of a spell's branch `v` with its permissions of this module in the one form, or `None`
/// for a branch without one. Whoever lowers the copy credits the original by [`credited`].
pub(in crate::lower) fn branch(v: &Value) -> Option<Value> {
    any(v, v, false).then(|| one_form(v))
}

/// Credits what was read of `copy`, the [`branch`] of `v`, to `v`.
pub(in crate::lower) fn credited(since: fields::Mark, v: &Value, copy: &Value) {
    fields::read_rewritten(since, v, copy);
    credit(v);
}

/// Whether the ability `a` targets any number of cards of a graveyard and says no owner of it.
/// The one card of this shape says whose, and the data has lost it: any graveyard would be a
/// wrong play (CR 115.1).
fn graveyard_of_nobody(a: &Value) -> bool {
    fn owned(v: &Value) -> bool {
        match v {
            Value::Obj(m) => kind(v) == Some("InZone") || m.iter().any(|(_, x)| owned(x)),
            Value::Arr(xs) => xs.iter().any(owned),
            _ => false,
        }
    }
    let targets = args(a).get("announcement").and_then(|n| n.get("targets"));
    targets.and_then(Value::arr).unwrap_or(&[]).iter().any(|t| {
        let zones = t
            .get("kind")
            .and_then(|k| k.get("Object"))
            .and_then(|o| o.get("zones"));
        let zones = zones.and_then(Value::arr).unwrap_or(&[]);
        t.get("count").and_then(Value::str) == Some("AnyNumber")
            && zones.iter().any(|z| z.str() == Some("Graveyard"))
            && null(t.get("players"))
            && !t.get("filter").is_some_and(owned)
    })
}

/// An ability with a permission of this module, lowered from a copy with it in the one form.
pub fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    lowered(a, false)
}

/// The same for the permissions that this module leaves to others (`player_rule::top` pairs one with the exile
/// before it) and that none of them takes: the exile counts by another kind of number, or a later instruction
/// reads the cards too.
pub fn unpaired(a: &Value) -> Option<Result<Ability, Refusal>> {
    lowered(a, true)
}

/// Whether `v` exiles a card face down or lets a player look at cards, as a term of the permission too: who may see them is read by the readers
/// that pair the exile with its permission alone (CR 406.3).
fn unseen(v: &Value) -> bool {
    match v {
        Value::Str(s) => s == "FaceDown",
        Value::Obj(m) => m.iter().any(|(k, x)| {
            k == "Visibility" || k == "may_look" && x == &Value::Bool(true) || unseen(x)
        }),
        Value::Arr(xs) => xs.iter().any(unseen),
        _ => false,
    }
}

/// [`ability`]; `all`: a permission that says no more than `player_rule::top` has room for too.
fn lowered(a: &Value, all: bool) -> Option<Result<Ability, Refusal>> {
    if all && unseen(a) {
        return None;
    }
    let seen = looked::one_form(a);
    let hides = seen.is_some() || hides(a);
    let plain = each_apart(&match seen {
        Some(copy) => copy,
        None if hides => unlooked(a),
        None => a.clone(),
    });
    if hides && shows_others(&plain) {
        return Some(Err(shape("hidden cards another player may look at")));
    }
    let plain = permissions(&plain);
    if !any(&plain, &plain, hides || all) && !land_beside(a) {
        return None;
    }
    if graveyard_of_nobody(a) {
        return Some(Err(shape(
            "permission over any number of cards of any graveyard",
        )));
    }
    let copy = one_form(&plain);
    let since = fields::mark();
    let mut r = crate::lower::ability::ability(&copy);
    if r.is_ok() {
        credited(since, a, &copy);
        looked::credit(a);
    }
    // Test-only wrong lowering (CR 611.2a): of several permissions the first alone is given.
    if let Ok(Ability::Activated { body, .. }) = &mut r
        && crate::toggle::on("earlier-one-permission-of-several")
    {
        let mut n = 0;
        body.effects.retain(|e| {
            n += u8::from(matches!(e, Effect::PlayGrant(_)));
            n < 2 || !matches!(e, Effect::PlayGrant(_))
        });
    }
    Some(r)
}

/// How long the permission of the effect `a` lasts for the player `who`.
fn until(a: &Value, who: &Value, p: &Value) -> Option<GrantUntil> {
    let cards = p.get("cards")?;
    let d = a.get("duration")?;
    if d.str() == Some("EndOfTurn") {
        return Some(GrantUntil::EndOfTurn);
    }
    let own = || {
        cards_of(cards)
            .or_else(|| exiled_move(cards))
            .or_else(|| moved(args(cards).get("objects")?))
    };
    // No stated end: for as long as the card is that object (CR 611.2a, 400.7).
    if d.str() == Some("Indefinite") && (own_card(cards) || own().is_some()) {
        return Some(GrantUntil::WhileThere);
    }
    let same = |v: &Value| (v == who).then_some(());
    match only(d)? {
        ("UntilEndOfNextTurn", p) => owner_next_turn(p, &same),
        ("UntilNextTurn", p) => same(p).map(|()| GrantUntil::NextTurn),
        ("DuringNextTurn", p) => same(p).map(|()| GrantUntil::DuringNextTurn),
        ("UntilNext", u) => {
            let p = u.get("players").filter(|p| kind(p) == Some("One"))?;
            same(args(p))?;
            match u.get("point")?.str()? {
                "EndStepBegins" => Some(GrantUntil::NextEndStep),
                "UpkeepBegins" => Some(GrantUntil::NextUpkeep),
                _ => None,
            }
        }
        ("EndOfCombatOnNextTurn", p) => same(p).map(|()| GrantUntil::NextTurnCombatEnds),
        ("UntilAnotherExiled", x) => {
            let by = x.get("by").filter(|p| kind(p) == Some("One"))?;
            same(args(by))?;
            (x.get("with").and_then(kind) == Some("Source")).then_some(GrantUntil::AnotherExiled)
        }
        ("WhileControlled", _) if crate::lower::effects::while_you_control_source(d) => {
            (kind(who) == Some("AbilityController")).then_some(GrantUntil::WhileSourceControlled)
        }
        // Each card's permission ends as it leaves, whether or not another stays.
        ("WhileExiled" | "WhileAnyExiled" | "UntilCast", x) => {
            let same = || {
                let r = moved(x).or_else(|| moved(args(x).get("objects")?))?;
                Some(r == own()?)
            };
            // Or the cards a player picked, which a set keeps (`lanes::pick_set`).
            let picked = |v| (kind(v) == Some(KEPT_SET)).then(|| args(v).int()).flatten();
            let kept = picked(x).is_some() && picked(x) == picked(cards);
            // Wrong lowering (scenario mutant `PickedPermissionThisTurn`, CR 611.2a).
            if kept && crate::toggle::on("picked-permission-this-turn") {
                return Some(GrantUntil::EndOfTurn);
            }
            // Or those among the cards in exile that the permission is for, said again.
            let again = cards.get(AS_IT_IS).is_some() && among_exiled(x) && args(x) == args(cards);
            (kept || again || same()?).then_some(while_exiled_until(p))
        }
        _ => None,
    }
}

/// The end of the owning player's next turn (CR 611.2a).
fn owner_next_turn(p: &Value, same: &impl Fn(&Value) -> Option<()>) -> Option<GrantUntil> {
    same(p)?;
    // Wrong lowering (`owner-next-turn-never-ends`, CR 611.2a).
    if crate::toggle::on("owner-next-turn-never-ends") && kind(p) == Some("OwnerOf") {
        Some(GrantUntil::WhileThere)
    } else {
        Some(GrantUntil::EndOfNextTurn)
    }
}

/// For as long as the card remains exiled (CR 611.2a), as far as it leaves at end of turn instead.
fn while_exiled_until(p: &Value) -> GrantUntil {
    // Wrong lowering (`while-exiled-ends-with-turn`, CR 611.2a).
    if crate::toggle::on("while-exiled-ends-with-turn") {
        GrantUntil::EndOfTurn
    } else if exiler_attacked(p) {
        GrantUntil::TurnsExilerAttacked
    } else {
        GrantUntil::WhileThere
    }
}

/// Whether the permission `p` holds in each turn its player attacked with the source of the ability
/// (CR 508.1k): a term of how long, for the creature that attacked is the one that exiled the card.
fn exiler_attacked(p: &Value) -> bool {
    let read = || {
        let cond = p.get("terms")?.get("condition")?;
        let a = args(cond);
        let with = a.get("event")?.get("AttackedWith")?;
        Some(
            kind(cond) == Some("PlayerDid")
                && (kind(with), kind(args(with))) == (Some("SameObject"), Some("Source"))
                && kind(a.get("player")?) == Some("AbilityController")
                && a.get("window")?.str() == Some("ThisTurn"),
        )
    };
    read() == Some(true)
}

/// Whether a land played by the permission `p`, for land plays alone, enters tapped and no more is said of it (CR 614.1d).
fn tapped(p: &Value) -> bool {
    let t = p.get("terms").filter(|t| !t.is_null());
    p.get("action").and_then(Value::str) == Some("PlayLand")
        && t.is_some_and(|t| {
            super::permit::entering(t)
                .is_ok_and(|e| e.is_some_and(|e| e.tapped && e.counters.is_empty() && !e.creature))
        })
}

/// The generic mana that the cost `v` of a permission is beside the spell's own ("a spell cast this way costs {2} more",
/// CR 601.2f); `None` for any other cost.
fn generic_more(v: &Value) -> Option<u8> {
    let c = v.get("Additional").filter(|c| kind(c) == Some("Cost"))?;
    let [part] = args(c).get("parts")?.arr()? else {
        return None;
    };
    let ("Mana", mana) = only(part)? else {
        return None;
    };
    let [sym] = mana.arr()? else {
        return None;
    };
    let ("Generic", n) = only(sym)? else {
        return None;
    };
    u8::try_from(n.int()?).ok().filter(|n| *n > 0)
}

/// The price of a permission's terms, whether they exile its spell and whether they let the player look; `None` for any other term
/// but the condition, which [`condition`] reads.
fn terms(p: &Value) -> Option<(GrantPrice, bool, bool)> {
    let Some(t) = p.get("terms").filter(|t| !t.is_null()) else {
        return Some((GrantPrice::Own, false, false));
    };
    let (mut free, mut adventure, mut spend, mut into_exile, mut look) =
        (false, false, None, false, false);
    let mut instead = None;
    for (k, _) in t.obj()? {
        let v = t.get(k)?;
        let inert =
            v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty);
        match (k.as_str(), v.str()) {
            _ if inert => {}
            // Each caller reads it: [`count`].
            ("condition" | "limit", _) => {}
            ("cost", Some("Normal")) => {}
            ("into_exile", _) if v == &Value::Bool(true) => into_exile = true,
            // Each caller reads it: [`tapped`].
            ("effects", _) if tapped(p) => {}
            ("may_look", _) if v == &Value::Bool(true) => look = true,
            ("cost", Some("Free")) => free = true,
            ("cost", None) if v.get("Using").and_then(Value::str) == Some("Adventure") => {
                adventure = true;
            }
            ("cost", None) => {
                let more = generic_more(v).map(GrantPrice::More);
                let given = || {
                    Some(GrantPrice::Instead(Box::new(super::permit::cost_instead(
                        p,
                    )?)))
                };
                instead = Some(more.or_else(given)?);
            }
            ("spend_as", Some("AnyColor")) => spend = Some(GrantPrice::AnyColour),
            ("spend_as", Some("AnyType")) => spend = Some(GrantPrice::AnyType),
            _ => return None,
        }
    }
    let price = match (free, adventure, spend, instead) {
        (true, false, None, None) => GrantPrice::Free,
        (false, true, None, None) => GrantPrice::Adventure,
        (false, false, s, None) => s.unwrap_or(GrantPrice::Own),
        (false, false, None, Some(c)) => c,
        _ => return None,
    };
    Some((price, into_exile, look))
}

/// One `CreateContinuousEffect` by its arguments: a permission in the one form, else `None`.
pub(super) fn effect(a: &Value) -> Option<Result<Effect, Refusal>> {
    if let Some(p) = from_source(a) {
        return Some(p.and_then(|p| grant_from_source(a, &p)));
    }
    let p = permission(a).filter(|p| {
        p.get("cards").is_some_and(|c| {
            one_set(c)
                || own_card(c)
                || paid_card(c)
                || bound_card(c)
                || target(c)
                || event_dest(c)
                || c.get(AS_IT_IS).is_some()
        })
    })?;
    Some(grant(a, p))
}

/// The condition of the permission `p` of the effect `a` (CR 611.2a). One beside a window that ends
/// on time is refused: no card has the two together.
fn condition(a: &Value, p: &Value) -> Result<Option<gx_ir::flow::Cond>, Refusal> {
    let cond = p.get("terms").and_then(|t| t.get("condition"));
    let Some(cond) = cond.filter(|k| !k.is_null() && !exiler_attacked(p)) else {
        return Ok(None);
    };
    let d = a.get("duration").unwrap_or(&Value::Null);
    let held = d.str() == Some("Indefinite")
        || d.get("WhileExiled").is_some()
        || d.get("WhileAnyExiled").is_some();
    if !held {
        return Err(deny());
    }
    Ok(Some(crate::lower::history::held(cond)?))
}

/// The terms of the permission `p` that the effect `a` gives one player, of its cards in exile, in a
/// graveyard or in either form ([`until`]): the one reader of them.
pub(super) fn play(a: &Value, p: &Value) -> Result<PlayTerms, Refusal> {
    check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    )?;
    check_keys(p, &["action", "cards", "filter", "origins", "terms"])?;
    let origins = match p.get("origins").and_then(Value::arr) {
        Some([Value::Str(z)]) => z == "Exile" || z == "Graveyard",
        Some([Value::Str(x), Value::Str(y)]) => (x.as_str(), y.as_str()) == ("Exile", "Graveyard"),
        _ => false,
    };
    if !origins || a.get("source").and_then(kind) != Some("Source") {
        return Err(deny());
    }
    let who = player(a).ok_or_else(deny)?;
    let until = until(a, who, p).ok_or_else(deny)?;
    let (price, into_exile, look) = terms(p).ok_or_else(deny)?;
    let action = p.get("action").and_then(Value::str);
    let spells = match (action, filter(p.get("filter").ok_or_else(deny)?)?) {
        // No spell is a land (CR 305.1, 305.9): the permission covers land plays alone.
        (Some("PlayLand"), Filter::Any) => Filter::Type(CardType::Land),
        (Some("PlayLand"), _) => return Err(deny()),
        (_, f) => f,
    };
    Ok(PlayTerms {
        player: match owner_of_it(who, p) {
            Some(r) => {
                // Wrong lowering (`bound-owner-is-controller`, CR 108.3).
                if crate::toggle::on("bound-owner-is-controller")
                    && p.get("cards").is_some_and(bound_card)
                    && let PlayerRef::OwnerOf(ObjRef::Bound(n)) = r
                {
                    PlayerRef::ControllerOf(ObjRef::Bound(n))
                } else {
                    r
                }
            }
            None => player_ref(who)?,
        },
        until,
        cast_only: match action {
            Some("Either" | "PlayLand") => false,
            Some("CastSpell") => true,
            _ => return Err(deny()),
        },
        price,
        spells,
        cond: condition(a, p)?,
        into_exile,
        tapped: tapped(p),
        look,
        count: count(p).ok_or_else(deny)?,
    })
}

/// The owner of the one card that the permission `p` is for, when `who` is that player: "its owner may play it" (CR 108.3).
fn owner_of_it(who: &Value, p: &Value) -> Option<PlayerRef> {
    if kind(who) != Some("OwnerOf") {
        return None;
    }
    let cards = p.get("cards")?;
    let own = set(cards).ok()?;
    if bound_card(cards) {
        let (Some(ObjSet::One(ObjRef::Bound(k))), Ok(ObjRef::Bound(n))) =
            (Some(own), crate::lower::filter::obj_ref(args(who)))
        else {
            return None;
        };
        return (k == n).then_some(PlayerRef::OwnerOf(ObjRef::Bound(k)));
    }
    let of = moved(args(who))?;
    let own = cards_of(cards)
        .or_else(|| exiled_move(cards))
        .or_else(|| moved(args(cards).get("objects")?))?;
    let (ObjSet::Moved(k) | ObjSet::MovedWhere(k, _)) = own_set(cards)? else {
        return None;
    };
    (own == of).then_some(PlayerRef::OwnerOf(ObjRef::Moved(k)))
}

/// The set `cards` alone, for [`owner_of_it`] (a bound loop card is not a moved set).
fn own_set(cards: &Value) -> Option<ObjSet> {
    set(cards).ok()
}

/// The permission `p` without its one term that a spell cast by an opponent of the ability's controller costs {`n`} more,
/// and that `n` (CR 601.2f).
fn dearer_for_opponents(p: &Value) -> Option<(Value, u8)> {
    let t = p.get("terms")?;
    let [list] = t.get("effects")?.arr()? else {
        return None;
    };
    let term = |v: &Value, (family, form): (&str, &str)| {
        let a = args(v);
        let says = |key: &str| a.get(key).and_then(Value::str);
        let is =
            kind(v) == Some("Term") && (says("family"), says("form")) == (Some(family), Some(form));
        is.then(|| a.get("operands")?.arr().map(<[_]>::to_vec))?
    };
    let [one] = args(list).arr().filter(|_| kind(list) == Some("List"))? else {
        return None;
    };
    let ops = term(one, ("SpellEffect", "If"))?;
    let [when, then] = ops.as_slice() else {
        return None;
    };
    let is = args(when);
    let by = args(is).get("filter").filter(|f| kind(f) == Some("Cast"))?;
    let who = args(by).get("by")?;
    let of = kind(when) == Some("Condition")
        && kind(is) == Some("ObjectMatches")
        && args(is).get("object").and_then(kind) == Some("Scoped")
        && null(args(by).get("from"))
        && (kind(who), kind(args(who))) == (Some("OpponentsOf"), Some("AbilityController"));
    let more = term(then, ("SpellEffect", "IncreaseManaCost")).filter(|_| of)?;
    let [cost] = more.as_slice() else {
        return None;
    };
    let n = term(cost, ("ManaSymbol", "ManaCostGeneric"))?;
    let [n] = n.as_slice() else {
        return None;
    };
    let n = args(n).int().filter(|_| kind(n) == Some("Integer"))?;
    let plain = with(t, "effects", Value::Arr(Vec::new()));
    Some((with(p, "terms", plain), u8::try_from(n).ok()?))
}

/// The grant of the permission `p` for one card, whose spell costs {`n`} more where its owner, who may play it, is an
/// opponent (CR 102.3, 601.2f): which of the two it is does not change.
fn grant_by_owner(a: &Value, p: &Value, n: u8) -> Result<Effect, Refusal> {
    let Effect::PlayGrant(own) = grant(a, p)? else {
        return Err(deny());
    };
    let (ObjSet::Moved(k) | ObjSet::MovedWhere(k, _)) = own.cards else {
        return Err(deny());
    };
    let it = ObjRef::Moved(k);
    let plain = own.play.price == GrantPrice::Own && !own.play.cast_only;
    if !plain || own.play.spells != Filter::Any || own.play.player != PlayerRef::OwnerOf(it) {
        return Err(deny());
    }
    let mut cast = own.clone();
    (cast.play.cast_only, cast.play.price) = (true, GrantPrice::More(n));
    let mut land = own.clone();
    land.play.spells = Filter::Type(CardType::Land);
    let (then, otherwise) = (
        vec![Effect::PlayGrant(cast), Effect::PlayGrant(land)],
        vec![Effect::PlayGrant(own)],
    );
    // Wrong lowering (scenario mutant, CR 601.2f): it costs its caster more, whoever that is.
    let relation = match crate::toggle::on("dearer-for-an-opponent-is-for-each") {
        true => Filter::Any,
        false => Filter::Owner(Relation::Opponent),
    };
    Ok(Effect::If {
        cond: gx_ir::flow::Cond::Is(it, relation),
        then,
        otherwise,
    })
}

fn grant(a: &Value, p: &Value) -> Result<Effect, Refusal> {
    if let Some((plain, n)) = dearer_for_opponents(p) {
        return grant_by_owner(a, &plain, n);
    }
    let mut play = play(a, p)?;
    let exile =
        matches!(p.get("origins").and_then(Value::arr), Some([Value::Str(z)]) if z == "Exile");
    let mut cards = match set(p.get("cards").ok_or_else(deny)?)? {
        ObjSet::One(ObjRef::Source) if exile => ObjSet::One(ObjRef::SourceBecame),
        // Wrong lowering (scenario mutant `AmongExiledIsEach`, CR 608.2c).
        ObjSet::MovedWhere(k, _) if crate::toggle::on("among-exiled-is-each") => ObjSet::Moved(k),
        s @ (ObjSet::MovedWhere(..)
        | ObjSet::Moved(_)
        | ObjSet::EventGroup
        | ObjSet::One(
            ObjRef::Source
            | ObjRef::SourceBecame
            | ObjRef::EventDestination
            | ObjRef::Target(_)
            | ObjRef::Paid(_)
            | ObjRef::Bound(_),
        )) => s,
        _ => return Err(deny()),
    };
    // Wrong lowering (`bound-card-permission-is-source`, CR 608.2c): the cards a loop binds
    // become the source itself, which is not in exile.
    if crate::toggle::on("bound-card-permission-is-source")
        && matches!(cards, ObjSet::One(ObjRef::Bound(_)))
    {
        cards = ObjSet::One(ObjRef::Source);
    }
    // The card a loop binds is one of the cards the move exiled (CR 608.2c, 611.2a).
    if let ObjSet::One(ObjRef::Bound(n)) = cards {
        cards = ObjSet::MovedWhere(
            n,
            Box::new(gx_ir::filter::Filter::Zone(gx_ir::filter::Zone::Exile)),
        );
    }
    // Wrong lowering (scenario mutant `EventGroupPermitThisTurnOnly`, CR 611.2a).
    if cards == ObjSet::EventGroup && crate::toggle::on("event-group-permit-this-turn-only") {
        play.until = GrantUntil::EndOfTurn;
    }
    let several = matches!(cards, ObjSet::Moved(_) | ObjSet::MovedWhere(..));
    if play.count != GrantCount::Each && !several {
        return Err(deny());
    }
    Ok(Effect::PlayGrant(Box::new(PlayGrant { cards, play })))
}

/// How many cards the permission `p` is for: its term `limit`, none of which means each of them.
pub(super) fn count(p: &Value) -> Option<GrantCount> {
    match p.get("terms").and_then(|t| t.get("limit")) {
        n if null(n) => Some(GrantCount::Each),
        Some(n) => {
            let ("Total", n) = only(n)? else {
                return None;
            };
            (n.int() == Some(1)).then_some(GrantCount::One)
        }
        None => None,
    }
}

/// A permission over the cards exiled with the source: what holds its action and terms, its cards, the
/// spells it is for and how many.
struct FromSource<'a> {
    of: &'a Value,
    cards: &'a Value,
    spells: Option<&'a Value>,
    count: GrantCount,
}

/// The one permission of the effect `a` over the cards exiled with the source that says more than
/// `player_rule::turn` reads (CR 607.2a); `None` for every other effect.
fn from_source(a: &Value) -> Option<Result<FromSource<'_>, Refusal>> {
    let [change] = a.get("changes")?.arr()? else {
        return None;
    };
    let (name, v) = (kind(change) == Some("PlayerRule"))
        .then(|| only(args(change)))
        .flatten()?;
    if name == "PlayPermission" {
        let cards = v.get("cards").filter(|c| is_linked(c))?;
        let more = !crate::lower::play::bare(v);
        let keys = ["action", "cards", "filter", "origins", "terms"];
        let exile = matches!(
            v.get("origins").and_then(Value::arr),
            Some([Value::Str(z)]) if z == "Exile"
        );
        return more.then(|| {
            check_keys(v, &keys)?;
            if !exile {
                return Err(deny());
            }
            Ok(FromSource {
                of: v,
                cards,
                spells: v.get("filter"),
                count: count(v).ok_or_else(deny)?,
            })
        });
    }
    // "You may cast a spell from among them", once in the turn (CR 601.3).
    let one = (name == "SpecialAction").then(|| one_play(v)).flatten()?;
    is_linked(one.cards).then(|| {
        one.check(v)?;
        if one.times != Some("EachTurn") {
            return Err(deny());
        }
        Ok(FromSource {
            of: one.play,
            cards: one.cards,
            spells: one.spells,
            count: GrantCount::One,
        })
    })
}

/// A special action that is to play one card of a set: the play, its cards, the spells it is for, and
/// what its limit of one counts over.
struct OnePlay<'a> {
    program: &'a Value,
    play: &'a Value,
    cards: &'a Value,
    spells: Option<&'a Value>,
    times: Option<&'a str>,
}

fn one_play(v: &Value) -> Option<OnePlay<'_>> {
    let program = args(v.get("body").filter(|b| kind(b) == Some("Program"))?);
    let [one] = program.get("instructions")?.arr()? else {
        return None;
    };
    let play = (kind(one) == Some("Effect"))
        .then(|| args(one).get("operation"))
        .flatten();
    let play = args(play.filter(|o| kind(o) == Some("PlayCards"))?);
    let set = play.get("cards")?;
    let (spells, cards) = match kind(set) {
        Some("Matching") => (args(set).get("filter"), args(set).get("objects")?),
        _ => (None, set),
    };
    let limit = v.get("limit").and_then(only);
    Some(OnePlay {
        program,
        play,
        cards,
        spells,
        times: limit.filter(|l| is_one(l.1)).map(|l| l.0),
    })
}

fn is_one(n: &Value) -> bool {
    n.int().or_else(|| {
        (kind(n) == Some("Constant"))
            .then(|| args(n).int())
            .flatten()
    }) == Some(1)
}

impl OnePlay<'_> {
    /// Refuses an action `v` that is anything but one play of exactly one of the cards by the ability's
    /// controller, at the card's own timing (CR 601.3, 304.5).
    fn check(&self, v: &Value) -> Result<(), Refusal> {
        check_keys(v, &["body", "instant_speed", "limit"])?;
        check_keys(self.program, &["instructions"])?;
        check_keys(self.play, &["action", "actor", "cards", "count", "terms"])?;
        let cards = self.play.get("count").and_then(only);
        let own = self.play.get("actor").filter(|p| kind(p) == Some("One"));
        let plain = cards.is_some_and(|(k, n)| k == "Exactly" && is_one(n))
            && v.get("instant_speed") == Some(&Value::Bool(false))
            && own.is_some_and(|p| kind(args(p)) == Some("AbilityController"))
            && count(self.play) == Some(GrantCount::Each);
        plain.then_some(()).ok_or_else(deny)
    }
}

/// The permission that the effect `a` gives by a special action, one play of the cards an instruction
/// moved: "you may cast a spell from among them" is a permission to play one of them (CR 601.3).
fn as_permission(a: &Value) -> Option<Value> {
    let [change] = a.get("changes")?.arr()? else {
        return None;
    };
    let ("SpecialAction", v) = (kind(change) == Some("PlayerRule"))
        .then(|| only(args(change)))
        .flatten()?
    else {
        return None;
    };
    let one = one_play(v)?;
    moved(one.cards)?;
    let alone = kind(one.cards) == Some("One");
    let turn = a.get("duration").and_then(Value::str) == Some("EndOfTurn");
    // Once in each turn is once in all when there is one turn or one card.
    let once = one.times == Some("Total") || one.times == Some("EachTurn") && (turn || alone);
    if !once || player(a).and_then(kind) != Some("AbilityController") || one.check(v).is_err() {
        return None;
    }
    let terms = one.play.get("terms").filter(|t| !t.is_null()).cloned();
    let terms = terms.unwrap_or_else(|| Value::Obj(Vec::new()));
    let terms = match alone {
        true => terms,
        false => with(
            &terms,
            "limit",
            Value::Obj(vec![("Total".into(), Value::Int(1))]),
        ),
    };
    let any = || Value::Obj(vec![("kind".into(), Value::Str("Any".into()))]);
    let p = Value::Obj(vec![
        ("action".into(), one.play.get("action")?.clone()),
        ("cards".into(), one.cards.clone()),
        ("filter".into(), one.spells.cloned().unwrap_or_else(any)),
        (
            "origins".into(),
            Value::Arr(vec![Value::Str("Exile".into())]),
        ),
        ("terms".into(), terms),
    ]);
    let rule = Value::Obj(vec![("PlayPermission".into(), p)]);
    Some(with(
        a,
        "changes",
        Value::Arr(vec![with(change, "args", rule)]),
    ))
}

/// `v` with each effect of [`as_permission`] as that permission.
fn permissions(v: &Value) -> Value {
    if kind(v) == Some("CreateContinuousEffect")
        && let Some(a) = as_permission(args(v))
    {
        return with(v, "args", a);
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), permissions(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(permissions).collect()),
        _ => v.clone(),
    }
}
/// The effect `a` whose permission [`from_source`] read as `p`: for the turn, and for what its source
/// exiles while it lasts, so the set is not one locked as it begins (CR 611.2c).
fn grant_from_source(a: &Value, p: &FromSource<'_>) -> Result<Effect, Refusal> {
    let keys = [
        "kind",
        "affected",
        "changes",
        "duration",
        "evaluation",
        "source",
    ];
    check_keys(a, &keys)?;
    let live = a.get("evaluation").and_then(Value::str) == Some("LiveObjects");
    let turn = a.get("duration").and_then(Value::str) == Some("EndOfTurn");
    let who = player(a).ok_or_else(deny)?;
    let (price, into_exile, look) = terms(p.of).filter(|_| !tapped(p.of)).ok_or_else(deny)?;
    let cond = p.of.get("terms").and_then(|t| t.get("condition"));
    if !live || !turn || into_exile || look || !null(cond) {
        return Err(deny());
    }
    let play = PlayTerms {
        cast_only: match p.of.get("action").and_then(Value::str) {
            Some("Either") => false,
            Some("CastSpell") => true,
            _ => return Err(deny()),
        },
        price,
        spells: p.spells.map_or(Ok(Filter::Any), filter)?,
        count: p.count,
        ..PlayTerms::plain(player_ref(who)?, GrantUntil::EndOfTurn)
    };
    let cards = set(p.cards)?;
    Ok(Effect::PlayGrant(Box::new(PlayGrant { cards, play })))
}
