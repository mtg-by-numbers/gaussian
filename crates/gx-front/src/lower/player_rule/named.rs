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
//! | `cost` `Normal` or `Free`, `spend_as` | `price` | 118.9, 609.4b |
//! | `filter` | `spells` | 601.3e |
//! | `into_exile` | `into_exile` | 614.1a |
//! | `may_look` | `look` | 406.3 |
//!
//! A player's look at the top cards of a library, all then exiled face down for that player to play
//! and look at, is the exile and the permission: [`seen_by_its_player`].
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

use super::only;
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
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet};

pub(super) fn deny() -> Refusal {
    shape("permission to play named cards")
}

/// The one permission of the arguments `a` of a `CreateContinuousEffect`, over cards in exile that
/// an instruction moved or [`one_form`] names, or over a card in a graveyard.
fn permission(a: &Value) -> Option<&Value> {
    let [change] = a.get("changes")?.arr()? else {
        return None;
    };
    let ("PlayPermission", p) = (kind(change) == Some("PlayerRule"))
        .then(|| only(args(change)))
        .flatten()?
    else {
        return None;
    };
    let [Value::Str(from)] = p.get("origins")?.arr()? else {
        return None;
    };
    let cards = p.get("cards")?;
    let named = match from.as_str() {
        "Exile" => {
            cards_of(cards).is_some() || one_set(cards) || own_card(cards) || among_exiled(cards)
        }
        "Graveyard" => target(cards) || own_card(cards) || exiles(p) && one_set(cards),
        _ => false,
    };
    named.then_some(p)
}

/// Whether the permission `p` exiles its spell instead of it going to a graveyard (CR 614.1a).
fn exiles(p: &Value) -> bool {
    p.get("terms").and_then(|t| t.get("into_exile")) == Some(&Value::Bool(true))
}

/// Whether `cards` is one target of the ability.
fn target(cards: &Value) -> bool {
    kind(cards) == Some("One") && kind(args(cards)) == Some("Target")
}

/// Whether `cards` is the source: the card where it is, or the one its ability's cost put into exile
/// (CR 113.6b, 400.7j).
fn own_card(cards: &Value) -> bool {
    kind(cards) == Some("One") && kind(args(cards)) == Some("Source")
}

/// Whether `cards` is a set the reader of sets takes as it is: the one form of a move's cards, or
/// a set an earlier instruction kept (`lanes::pick_set`), or those of it that are still in exile.
fn one_set(cards: &Value) -> bool {
    matches!(kind(cards), Some("InZone" | KEPT_SET | KEPT_WHERE))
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
fn player(a: &Value) -> Option<&Value> {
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
    let held = d.get("WhileExiled").is_some() || d.get("WhileAnyExiled").is_some();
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

/// The permission's player in `v` who may look at and play what the instruction `r` moved.
fn may_look<'a>(v: &'a Value, r: &Value) -> Option<&'a Value> {
    if kind(v) == Some("CreateContinuousEffect") {
        let p = permission(args(v))?;
        let look = p.get("terms")?.get("may_look")? == &Value::Bool(true);
        return (look && cards_of(p.get("cards")?)? == r)
            .then(|| player(args(v)))
            .flatten();
    }
    match v {
        Value::Obj(m) => m.iter().find_map(|(_, x)| may_look(x, r)),
        Value::Arr(xs) => xs.iter().find_map(|x| may_look(x, r)),
        _ => None,
    }
}

/// `[LookAt(top n of a library, by p), Move(those cards, exile face down)]`, the pair before `all`'s
/// permission for `p` to look at and play them: the exile of the top cards. All that `p` saw is
/// what `p` may look at (CR 701.20e, 406.3).
fn seen_and_exiled(look: &Value, exile: &Value, all: &Value) -> Option<Value> {
    let (l, m) = (args(look).get("operation")?, args(exile).get("operation")?);
    if kind(l) != Some("LookAt") || kind(m) != Some("Move") {
        return None;
    }
    let (l, a) = (args(l), args(m));
    let seen = a.get("objects").filter(|o| kind(o) == Some("Observed"))?;
    let same = args(look).get("result") == Some(args(seen));
    let down = exiled_as(a.get("destination")?, "FaceDown");
    let who = may_look(all, args(exile).get("result")?)?;
    let cards = l.get("objects").filter(|o| kind(o) == Some("Take"))?;
    (same && down && l.get("player") == Some(who)).then(|| {
        let a = with(a, "objects", cards.clone());
        with(
            exile,
            "args",
            with(args(exile), "operation", with(m, "args", a)),
        )
    })
}

/// `v`, a part of the ability `all`, with each such pair as its exile; `None` when it has none.
fn seen_by_its_player(v: &Value, all: &Value) -> Option<Value> {
    match v {
        Value::Obj(m) => {
            let new: Vec<_> = m.iter().map(|(_, x)| seen_by_its_player(x, all)).collect();
            new.iter().any(Option::is_some).then(|| {
                let of = |((k, x), n): (&(String, Value), Option<Value>)| {
                    (k.clone(), n.unwrap_or_else(|| x.clone()))
                };
                Value::Obj(m.iter().zip(new).map(of).collect())
            })
        }
        Value::Arr(xs) => {
            let (mut out, mut found, mut i) = (Vec::with_capacity(xs.len()), false, 0);
            while let Some(x) = xs.get(i) {
                let pair = xs.get(i + 1).and_then(|y| seen_and_exiled(x, y, all));
                i += 1 + usize::from(pair.is_some());
                let new = pair.or_else(|| seen_by_its_player(x, all));
                found |= new.is_some();
                out.push(new.unwrap_or_else(|| x.clone()));
            }
            found.then_some(Value::Arr(out))
        }
        _ => None,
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

/// Whether each change of the effect `a`, two or more, is a permission to play cards.
fn several(a: &Value) -> bool {
    let play = |c: &Value| only(args(c)).is_some_and(|(k, _)| k == "PlayPermission");
    let changes = a.get("changes").and_then(Value::arr).unwrap_or(&[]);
    changes.len() > 1 && changes.iter().all(play)
}

/// The effects of the instruction `i`: one for each permission it gives (CR 611.2a), when it
/// gives several.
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
            let cards = p.get("cards");
            cards.and_then(cards_of).map_or_else(
                || {
                    cards.is_some_and(|c| among_exiled(c) && c.get(AS_IT_IS).is_none())
                        && wants(args(v), p)
                },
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
        && let Some(set) = cards_of(cards)
            .map(in_exile)
            .or_else(|| among_exiled(cards).then(|| with(cards, AS_IT_IS, Value::Bool(true))))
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

/// Credits the look of each pair in `v`, a part of the ability `all`, that [`seen_by_its_player`]
/// says as its exile.
fn credit_seen(v: &Value, all: &Value) {
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| credit_seen(x, all)),
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                let pair = xs.get(i + 1).and_then(|y| seen_and_exiled(x, y, all));
                if pair.is_some() {
                    let why = "CR 406.3: who looked at the cards is who may look at them in exile";
                    fields::consume(x, why);
                }
                credit_seen(x, all);
            }
        }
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
    let seen = seen_by_its_player(a, a);
    let hides = seen.is_some() || hides(a);
    let plain = each_apart(&match seen {
        Some(copy) => copy,
        None if hides => unlooked(a),
        None => a.clone(),
    });
    if hides && shows_others(&plain) {
        return Some(Err(shape("hidden cards another player may look at")));
    }
    if !any(&plain, &plain, hides) {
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
        credit_seen(a, a);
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
    // No stated end: for as long as the card is that object (CR 611.2a, 400.7).
    if own_card(cards) && d.str() == Some("Indefinite") {
        return Some(GrantUntil::WhileThere);
    }
    let same = |v: &Value| (v == who).then_some(());
    match only(d)? {
        ("UntilEndOfNextTurn", p) => same(p).map(|()| GrantUntil::EndOfNextTurn),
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
        ("WhileExiled" | "WhileAnyExiled", x) => {
            let same = || {
                let r = moved(x).or_else(|| moved(args(x).get("objects")?))?;
                let own = cards_of(cards).or_else(|| moved(args(cards).get("objects")?))?;
                Some(r == own)
            };
            // Or the cards a player picked, which a set keeps (`lanes::pick_set`).
            let picked = |v| (kind(v) == Some(KEPT_SET)).then(|| args(v).int()).flatten();
            let kept = picked(x).is_some() && picked(x) == picked(cards);
            // Wrong lowering (scenario mutant `PickedPermissionThisTurn`, CR 611.2a).
            if kept && crate::toggle::on("picked-permission-this-turn") {
                return Some(GrantUntil::EndOfTurn);
            }
            (kept || same()?).then_some(match exiler_attacked(p) {
                true => GrantUntil::TurnsExilerAttacked,
                false => GrantUntil::WhileThere,
            })
        }
        _ => None,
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

/// The price of a permission's terms, whether they exile its spell and whether they let the player look; `None` for any other term
/// but the condition, which [`condition`] reads.
fn terms(p: &Value) -> Option<(GrantPrice, bool, bool)> {
    let Some(t) = p.get("terms").filter(|t| !t.is_null()) else {
        return Some((GrantPrice::Own, false, false));
    };
    let (mut free, mut spend, mut into_exile, mut look) = (false, None, false, false);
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
            ("may_look", _) if v == &Value::Bool(true) => look = true,
            ("cost", Some("Free")) => free = true,
            ("spend_as", Some("AnyColor")) => spend = Some(GrantPrice::AnyColour),
            ("spend_as", Some("AnyType")) => spend = Some(GrantPrice::AnyType),
            _ => return None,
        }
    }
    let price = match (free, spend) {
        (true, None) => GrantPrice::Free,
        (false, s) => s.unwrap_or(GrantPrice::Own),
        (true, Some(_)) => return None,
    };
    Some((price, into_exile, look))
}

/// One `CreateContinuousEffect` by its arguments: a permission in the one form, else `None`.
pub(super) fn effect(a: &Value) -> Option<Result<Effect, Refusal>> {
    if let Some(p) = from_source(a) {
        return Some(p.and_then(|p| grant_from_source(a, &p)));
    }
    let p = permission(a).filter(|p| {
        p.get("cards")
            .is_some_and(|c| one_set(c) || own_card(c) || target(c) || c.get(AS_IT_IS).is_some())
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
    if d.get("WhileExiled").is_none() && d.get("WhileAnyExiled").is_none() {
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
    if !matches!(p.get("origins").and_then(Value::arr), Some([Value::Str(z)]) if z == "Exile" || z == "Graveyard")
        || a.get("source").and_then(kind) != Some("Source")
    {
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
        player: player_ref(who)?,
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
        look,
        count: count(p).ok_or_else(deny)?,
    })
}

fn grant(a: &Value, p: &Value) -> Result<Effect, Refusal> {
    let play = play(a, p)?;
    if play.count != GrantCount::Each {
        return Err(deny());
    }
    let exile =
        matches!(p.get("origins").and_then(Value::arr), Some([Value::Str(z)]) if z == "Exile");
    let cards = match set(p.get("cards").ok_or_else(deny)?)? {
        ObjSet::One(ObjRef::Source) if exile => ObjSet::One(ObjRef::SourceBecame),
        // Wrong lowering (scenario mutant `AmongExiledIsEach`, CR 608.2c).
        ObjSet::MovedWhere(k, _) if crate::toggle::on("among-exiled-is-each") => ObjSet::Moved(k),
        s @ (ObjSet::MovedWhere(..)
        | ObjSet::Moved(_)
        | ObjSet::One(ObjRef::Source | ObjRef::Target(_))) => s,
        _ => return Err(deny()),
    };
    Ok(Effect::PlayGrant(Box::new(PlayGrant { cards, play })))
}

/// How many cards the permission `p` is for: its term `limit`, none of which means each of them.
fn count(p: &Value) -> Option<GrantCount> {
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
        return more.then(|| {
            check_keys(v, &keys)?;
            Ok(FromSource {
                of: v,
                cards,
                spells: v.get("filter"),
                count: count(v).ok_or_else(deny)?,
            })
        });
    }
    // "You may cast a spell from among them": one play of exactly one of them, once in the turn, at the
    // spell's own timing (CR 601.3, 304.5).
    let program = (name == "SpecialAction")
        .then(|| v.get("body").filter(|b| kind(b) == Some("Program")))??;
    let program = args(program);
    let [one] = program.get("instructions")?.arr()? else {
        return None;
    };
    let play = args(one)
        .get("operation")
        .filter(|o| kind(o) == Some("PlayCards"))?;
    let (play, set) = (args(play), args(play).get("cards")?);
    let (spells, cards) = match kind(set) {
        Some("Matching") => (args(set).get("filter"), args(set).get("objects")?),
        _ => (None, set),
    };
    is_linked(cards).then(|| {
        check_keys(v, &["body", "instant_speed", "limit"])?;
        check_keys(program, &["instructions"])?;
        check_keys(play, &["action", "actor", "cards", "count", "terms"])?;
        let one = |n: Option<(&str, &Value)>, name: &str| {
            n.is_some_and(|(k, n)| k == name && n.int().or_else(|| args(n).int()) == Some(1))
        };
        let once = one(v.get("limit").and_then(only), "EachTurn")
            && one(play.get("count").and_then(only), "Exactly")
            && v.get("instant_speed") == Some(&Value::Bool(false));
        let own = play.get("actor").filter(|p| kind(p) == Some("One"));
        let own = own.is_some_and(|p| kind(args(p)) == Some("AbilityController"));
        if !once || !own || count(play) != Some(GrantCount::Each) {
            return Err(deny());
        }
        Ok(FromSource {
            of: play,
            cards,
            spells,
            count: GrantCount::One,
        })
    })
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
    let (price, into_exile, look) = terms(p.of).ok_or_else(deny)?;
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
