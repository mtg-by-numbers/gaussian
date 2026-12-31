//! `gx-front::lower::lanes::m1p_implied`: one target that may be of either of two
//! or three kinds ("target spell or permanent", "target card in a graveyard or
//! permanent"; CR 115.1, 601.2c, 707.10c).
//!
//! The parser writes such a word as modes nobody announces
//! (`ModeMechanism::Implied`), one option for each kind. It is no choice of a
//! mode: the spell has one target, and a player who may change it (CR 115.7,
//! 707.10c) may take the other kind. [`flat`] writes the holder of such modes (a
//! spell, a trigger, an activated ability, or one option of an announced "choose
//! one") again with one target spec whose kind is `Union`, and the one body its
//! options share; [`target`] lowers that spec to one [`TargetKind::Either`] (or
//! `Among`) whose filter names the zone beside each kind's own words.
//!
//! The options share a body when they are alike but for the numbers of unread
//! results, "in exile" said of a target chosen in exile, and a change of a spell
//! beside the same change of a permanent with no duration ([`spell_change`]). Refused by name:
//! `shape:mode requires` (options under conditions that are not one and its opposite: such a
//! pair is settled as the ability is cast or put on the stack, [`by_condition`]),
//! `shape:implied retarget` ("change the target of target spell or ability": the
//! parser drops what the new target must be) and `shape:implied modes` for the rest.
//!
//! "Target permanent or player" (CR 115.1) is an option of each: one [`TargetKind::Any`] whose
//! filter is every permanent. Only a body of counters copied onto their own holder takes it, the
//! one the parser writes so: `Objects` in the one option is `Players` in the other.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::ability::{ability, object_target};
use super::super::effects::spell_change;
use super::super::{Refusal, args, empty, filter, flow, kind, modal, null, shape};
use super::Hooks;
use crate::fields;
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Players, Target, TargetKind};
use gx_ir::filter::{Filter, Zone};
use gx_ir::flow::Cond;

/// No hook: the readers of a holder ask [`flat`].
pub const HOOKS: Hooks = Hooks::NONE;

/// The first result number the parser gives an instruction nothing reads.
pub(in crate::lower) const UNREAD: i64 = u32::MAX as i64 - 0xFFFF;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn is(v: &Value, k: &str, want: &str) -> bool {
    v.get(k).and_then(Value::str) == Some(want)
}

fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    a
}

/// The spell, trigger or activated ability `a` whose own modes are implied (CR 115.1).
pub fn whole(a: &Value) -> Option<Result<Ability, Refusal>> {
    let a = presented(a);
    let k = kind(a).filter(|k| matches!(*k, "Spell" | "Triggered" | "Activated"))?;
    if let Some(r) = by_condition(k, args(a)) {
        return Some(r);
    }
    let copy = match flat(args(a))? {
        Ok(copy) => copy,
        Err(why) => return Some(Err(why)),
    };
    let copy = Value::Obj(vec![
        ("kind".to_owned(), Value::Str(k.to_owned())),
        ("args".to_owned(), copy),
    ]);
    let since = fields::mark();
    let r = ability(&copy);
    credit(since, args(a), args(&copy));
    Some(r)
}

/// The ability of kind `k` and arguments `x` whose two implied modes are under a condition and
/// its opposite: what it does, or who chooses its modes, is settled as it is cast or put on the
/// stack ([`modal::either`]). `None` when no mode has a condition; `shape:mode requires` for
/// other modes that have one.
fn by_condition(k: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let modes = implied(x)?;
    let options = modes.get("options").and_then(Value::arr)?;
    if options.iter().all(|o| null(o.get("requires"))) {
        return None;
    }
    Some(two_ways(k, x, options).and_then(|(cond, [then, otherwise])| {
        if !plain(modes) {
            return Err(shape("mode requires"));
        }
        modal::either(cond, then, otherwise).ok_or_else(|| shape("mode requires"))
    }))
}

/// The condition of the first option it is plain in, that option's ability, and the other's.
fn two_ways(k: &str, x: &Value, options: &[Value]) -> Result<(Cond, [Ability; 2]), Refusal> {
    let no = || shape("mode requires");
    let [a, b] = options else {
        return Err(no());
    };
    let opposite =
        |p: &Value, q: &Value| kind(p) == Some("Not") && args(p) == q && kind(q) != Some("Not");
    let (p, q) = (field(a, "requires"), field(b, "requires"));
    let (then, otherwise) = match (opposite(q, p), opposite(p, q)) {
        (true, _) => (a, b),
        (_, true) => (b, a),
        _ => return Err(no()),
    };
    let way = |o: &Value| {
        if o.get("weight").and_then(Value::int) != Some(1) {
            return Err(no());
        }
        let mut copy = x.clone();
        if let Value::Obj(m) = &mut copy {
            for (key, v) in m.iter_mut() {
                if let "announcement" | "body" = key.as_str() {
                    *v = field(o, key).clone();
                }
            }
        }
        let copy = Value::Obj(vec![
            ("kind".to_owned(), Value::Str(k.to_owned())),
            ("args".to_owned(), copy),
        ]);
        let since = fields::mark();
        let r = ability(&copy)?;
        fields::read_rewritten(since, x, args(&copy));
        fields::read_rewritten(since, o, args(&copy));
        Ok(r)
    };
    let cond = flow::condition(field(then, "requires"))?;
    fields::consume(
        field(otherwise, "requires"),
        "CR 601.2b: the opposite of the other option's condition",
    );
    Ok((cond, [way(then)?, way(otherwise)?]))
}

/// The implied modes of `x`, the holder of an `announcement` and a `body`.
fn implied(x: &Value) -> Option<&Value> {
    let modes = x.get("announcement")?.get("modes")?;
    is(modes, "mechanism", "Implied").then_some(modes)
}

/// A copy of `x` whose implied modes are one target and one body, or `None` when it has
/// none. [`credit`] after the copy is lowered.
pub fn flat(x: &Value) -> Option<Result<Value, Refusal>> {
    let modes = implied(x)?;
    let bare = empty(x.get("body").and_then(|b| b.get("instructions")))
        && empty(field(x, "announcement").get("targets"));
    if !bare {
        return Some(Err(shape("implied modes")));
    }
    Some(union(modes).map(|(spec, body)| {
        let ann = Value::Obj(vec![
            ("modes".to_owned(), Value::Null),
            ("targets".to_owned(), Value::Arr(vec![spec])),
        ]);
        let mut out = x.clone();
        if let Value::Obj(m) = &mut out {
            for (k, v) in m.iter_mut() {
                match k.as_str() {
                    "announcement" => *v = ann.clone(),
                    "body" => *v = body.clone(),
                    _ => {}
                }
            }
        }
        out
    }))
}

/// Credits what the lowering of `copy` ([`flat`] of `orig`) read since `since` to `orig`.
pub fn credit(since: fields::Mark, orig: &Value, copy: &Value) {
    fields::read_rewritten(since, orig, copy);
    let options = implied(orig).and_then(|m| m.get("options")).and_then(Value::arr);
    let specs = field(copy, "announcement").get("targets").and_then(Value::arr);
    let kinds = specs
        .and_then(|t| t.first())
        .and_then(|t| t.get("kind")?.get("Union")?.arr());
    let body = copy.get("body");
    for (o, k) in options.unwrap_or(&[]).iter().zip(kinds.unwrap_or(&[])) {
        let spec = field(o, "announcement").get("targets").and_then(Value::arr);
        if let Some(t) = spec.and_then(<[Value]>::first) {
            fields::read_rewritten(since, t, k);
        }
        match (o.get("body"), body) {
            (Some(b), Some(c)) if b == c => fields::read_rewritten(since, b, c),
            // Alike by `same`: the body kept for all options is read in its place. A body that
            // lines up is credited member by member too, for a caller that holds a copy of `orig`.
            (Some(b), c) => {
                if let Some(c) = c {
                    fields::read_rewritten(since, b, c);
                }
                fields::consume(b, "CR 115.1: one body for either kind of target");
            }
            _ => {}
        }
    }
}

/// Whether `modes` are one of them, with no other rule.
fn plain(modes: &Value) -> bool {
    let rules = field(modes, "rules");
    let one = |k| {
        let n = field(field(modes, "count"), k);
        kind(n) == Some("Constant") && args(n).int() == Some(1)
    };
    one("minimum")
        && one("maximum")
        && null(modes.get("budget"))
        && is(rules, "acceptance", "Required")
        && is(rules, "availability", "Any")
        && is(rules, "repetition", "OnceEach")
        && is(rules, "targets", "MayShare")
        && null(rules.get("surcharge"))
}

/// The one target spec and the one body of implied `modes`.
fn union(modes: &Value) -> Result<(Value, Value), Refusal> {
    let no = || shape("implied modes");
    let options = modes.get("options").and_then(Value::arr).unwrap_or(&[]);
    if !plain(modes) || !(2..=3).contains(&options.len()) {
        return Err(no());
    }
    let mut specs = Vec::new();
    for o in options {
        // CR 601.2b: the condition is asked as the spell is cast, not as it resolves.
        if !null(o.get("requires")) {
            return Err(shape("mode requires"));
        }
        let ann = field(o, "announcement");
        let Some([t]) = ann.get("targets").and_then(Value::arr) else {
            return Err(no());
        };
        if o.get("weight").and_then(Value::int) != Some(1) || !null(ann.get("modes")) {
            return Err(no());
        }
        specs.push((t, target_zone(t).ok_or_else(no)?, field(o, "body")));
    }
    // The body kept is the one that names its target plainly, a permanent's before others.
    let kept = specs.iter().find(|s| s.1 == "Battlefield").unwrap_or(&specs[0]);
    for (t, zone, body) in &specs {
        if !alike(t, kept.0) || !same(kept.2, body, (zone, kept.1)) {
            return Err(no());
        }
    }
    let player = specs.iter().any(|s| s.1 == PLAYER);
    if player && !holds(kept.2, "DuplicateCounters") {
        return Err(no());
    }
    if holds(kept.2, "Retarget") {
        return Err(shape("implied retarget"));
    }
    let specs: Vec<Value> = specs.iter().map(|s| s.0.clone()).collect();
    let mut spec = merged(kept.0, specs, player).ok_or_else(no)?;
    // Wrong lowering (scenario mutant, CR 115.6): up to one target of two kinds must be chosen.
    if crate::toggle::on("up-to-one-of-two-kinds-is-one")
        && let Value::Obj(members) = &mut spec
    {
        for (k, v) in members.iter_mut() {
            let n = v.get("UpTo").cloned();
            if let ("count", Some(n)) = (k.as_str(), n) {
                *v = Value::Obj(vec![("Exactly".to_owned(), n)]);
            }
        }
    }
    Ok((spec, kept.2.clone()))
}

/// The spec `kept` with the `Union` of `specs` as its kind and no filter of its own; of all
/// players when one of them is a player.
fn merged(kept: &Value, specs: Vec<Value>, player: bool) -> Option<Value> {
    let Value::Obj(members) = kept else {
        return None;
    };
    let word = |k: &str| Value::Obj(vec![("kind".to_owned(), Value::Str(k.to_owned()))]);
    let union = Value::Obj(vec![("Union".to_owned(), Value::Arr(specs))]);
    let spec = members.iter().map(|(k, v)| {
        let v = match k.as_str() {
            "kind" => union.clone(),
            "players" if player => word("All"),
            "filter" => word("Any"),
            _ => v.clone(),
        };
        (k.clone(), v)
    });
    Some(Value::Obj(spec.collect()))
}

/// The ability `a` with each two words that share one limit ("up to three target creatures or creature
/// cards in graveyards") made the one word they are (CR 115.1, 601.2c): objects of one kind and those of
/// another, chosen in any mix, each two spec the next to the other and each with that same count.
pub(in crate::lower) fn one_limit(a: &Value) -> Option<Value> {
    use crate::lower::total_word::{field_mut, inner};
    let mut out = a.clone();
    let args = field_mut(inner(&mut out)?, "args")?;
    let list = field_mut(field_mut(args, "announcement")?, "targets")?;
    let [first, second] = list.arr()? else {
        return None;
    };
    let [limit] = second.get("constraints")?.arr()? else {
        return None;
    };
    let plain = |k: &str| null(first.get(k)) && null(second.get(k));
    if limit.get("SharesLimitWith").and_then(Value::int) != Some(0)
        || first.get("count") != second.get("count")
        || !empty(first.get("constraints"))
        || !(plain("chooser") && plain("distribute") && plain("players"))
    {
        return None;
    }
    *list = Value::Arr(vec![merged(first, vec![first.clone(), second.clone()], false)?]);
    both_words(field_mut(args, "body")?).then_some(out)
}

/// Makes each "those of both words" in `v` the first word, and says whether nothing in `v` names one alone.
fn both_words(v: &mut Value) -> bool {
    let word = |v: &Value, p: i64| kind(v) == Some("Targets") && args(v).int() == Some(p);
    if kind(v) == Some("Union")
        && let Some([a, b]) = args(v).arr()
        && word(a, 0)
        && word(b, 1)
    {
        *v = a.clone();
        return true;
    }
    if matches!(kind(v), Some("Targets" | "Target")) {
        return false;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().all(both_words),
        Value::Obj(m) => m.iter_mut().all(|(_, x)| both_words(x)),
        _ => true,
    }
}

/// What [`target_zone`] says of a spec of one player.
const PLAYER: &str = "Player";

/// Whether `t` is any one player (CR 115.1).
fn any_player(t: &Value) -> bool {
    is(t, "kind", PLAYER)
        && kind(field(t, "filter")) == Some("Any")
        && kind(field(t, "players")) == Some("All")
}

/// The one zone of a spec of one object target, or of up to one (CR 115.6); [`PLAYER`] of one player.
fn target_zone(t: &Value) -> Option<&str> {
    let count = t.get("count")?;
    let one = |n: &Value| kind(n) == Some("Constant") && args(n).int() == Some(1);
    if any_player(t) {
        return count.get("Exactly").is_some_and(one).then_some(PLAYER);
    }
    let n = count.get("Exactly").or_else(|| count.get("UpTo"))?;
    let [z] = t.get("kind")?.get("Object")?.get("zones")?.arr()? else {
        return None;
    };
    one(n)
        .then(|| z.str())
        .flatten()
}

/// Whether two specs differ in nothing but the kind of object and its filter, or the player.
fn alike(a: &Value, b: &Value) -> bool {
    let (Value::Obj(a), Value::Obj(b)) = (a, b) else {
        return false;
    };
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| {
                x.0 == y.0
                    && (matches!(x.0.as_str(), "kind" | "filter" | "players") || x.1 == y.1)
            })
}

/// Whether `v` is the option's own target.
fn own_target(v: &Value) -> bool {
    kind(v) == Some("Target") && filter::target_index(args(v)).ok() == Some(0)
}

/// Whether the body part `b` of the option whose target is in zone `zones.0` does to its
/// target what `kept` does (module doc).
fn same(kept: &Value, b: &Value, zones: (&str, &str)) -> bool {
    // "In exile" of a target chosen there: it is one only while it stays (CR 400.7).
    if kind(b) == Some("InZone") && kind(kept) != Some("InZone") {
        let inner = field(args(b), "objects");
        return is(args(b), "zone", zones.0)
            && kind(inner) == Some("One")
            && own_target(args(inner))
            && kept == inner;
    }
    if kind(b) == Some("ChangeSpell") && kind(kept) == Some("CreateContinuousEffect") {
        // CR 105.3, 613.1e, 707.10c: the effect on the spell is the one on the permanent.
        return zones == ("Stack", "Battlefield")
            && spell_change(args(b)).is_some_and(|made| made == *args(kept));
    }
    // CR 122.1: the counters on the player are read and put as those on the object are.
    if zones == (PLAYER, "Battlefield") && kind(b) == Some("Players") {
        let set = args(b);
        return kind(kept) == Some("Objects")
            && kind(set) == Some("One")
            && own_target(args(set))
            && set == args(kept);
    }
    match (kept, b) {
        (Value::Arr(x), Value::Arr(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y, zones))
        }
        (Value::Obj(x), Value::Obj(y)) => {
            x.len() == y.len()
                && x.iter().zip(y).all(|(x, y)| {
                    let unread = |v: &Value| v.int().is_some_and(|n| n >= UNREAD);
                    let free = x.0 == "result" && unread(&x.1) && unread(&y.1);
                    x.0 == y.0 && (free || same(&x.1, &y.1, zones))
                })
        }
        _ => kept == b,
    }
}

/// Whether an operation of kind `k` stands anywhere in `v`.
fn holds(v: &Value, k: &str) -> bool {
    kind(v) == Some(k)
        || match v {
            Value::Arr(a) => a.iter().any(|x| holds(x, k)),
            Value::Obj(m) => m.iter().any(|(_, x)| holds(x, k)),
            _ => false,
        }
}

/// The target of a `Union` of `specs`: an object that is one of them, each in its zone.
pub fn target(specs: &[Value]) -> Result<Target, Refusal> {
    let mut parts = Vec::new();
    if let [a, b] = specs
        && let Some(object) = match (any_player(a), any_player(b)) {
            (true, false) => Some(b),
            (false, true) => Some(a),
            _ => None,
        }
    {
        let one = object_target(field(object, "kind"), filter::filter(field(object, "filter"))?)?;
        if (one.kind, one.filter) != (TargetKind::Object(Zone::Battlefield), Filter::Any) {
            return Err(shape("implied modes"));
        }
        return Ok(Target {
            kind: TargetKind::Any,
            filter: Filter::Permanent,
            players: Players::All,
        });
    }
    for s in specs {
        let one = object_target(field(s, "kind"), filter::filter(field(s, "filter"))?)?;
        let TargetKind::Object(z) = one.kind else {
            return Err(shape("implied modes"));
        };
        parts.push((z, one.filter));
    }
    let mut zones: Vec<Zone> = parts.iter().map(|p| p.0).collect();
    zones.sort_by_key(|&z| (z != Zone::Stack, z));
    zones.dedup();
    // Wrong lowering (scenario mutant, CR 115.1): only the permanents, or the first zone.
    let alone = crate::toggle::on("spell-or-permanent-as-permanent");
    let kept = zones.iter().find(|&&z| z == Zone::Battlefield).or(zones.first());
    let kind = match *zones.as_slice() {
        _ if let (true, Some(&z)) = (alone, kept) => TargetKind::Object(z),
        [z] => TargetKind::Object(z),
        [a, b] => TargetKind::Either(a, b),
        [a, b, c] => TargetKind::Among([a, b, c]),
        _ => return Err(shape("implied modes")),
    };
    let one = zones.len() == 1;
    let filters = parts.into_iter().map(|(z, f)| {
        let of_zone = match z {
            // What is on the stack is named by its kind already: a spell, or an ability.
            _ if one => return f,
            Zone::Stack => return f,
            Zone::Battlefield => Filter::Permanent,
            z => Filter::Zone(z),
        };
        match f {
            Filter::Any => of_zone,
            f => Filter::AllOf(vec![of_zone, f]),
        }
    });
    Ok(Target {
        kind,
        filter: Filter::AnyOf(filters.collect()),
        players: Players::All,
    })
}
