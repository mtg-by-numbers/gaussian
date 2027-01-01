//! Strict reader of one ability's printed JSON into [`forms`].
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod forms;
mod library;
mod token;
mod words;

use crate::template::face::{arr_at, at, str_at};
pub use forms::*;
use gx_front::json::Value;
pub use library::wanted;
pub use words::kind as counter_kind;

thread_local! {
    static NODE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The node the last read failed on: the innermost part that was not read since a part was, as
/// `reader:kind`, or `key:name` for a key no reader takes. A diagnostic for ranking what to teach
/// next (`gx-template --proof --unread`); nothing decides by it.
pub fn take_node() -> Option<String> {
    NODE.take()
}

pub(super) fn at_node<T>(reader: &str, v: &Value, r: Option<T>) -> Option<T> {
    if r.is_some() {
        NODE.set(None);
    } else {
        NODE.with_borrow_mut(|n| {
            if n.is_none() {
                let kind = str_at(v, &["kind"]).or_else(|| variant(v).map(|x| x.0));
                *n = Some(format!("{reader}:{}", kind.unwrap_or("?")));
            }
        });
    }
    r
}

fn quiet(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Bool(false)) || matches!(v, Value::Arr(a) if a.is_empty())
}

pub fn only<'a>(v: &'a Value, read: &[&str]) -> Option<&'a Value> {
    claim(v, read, &[], &mut Vec::new())
}

/// Checks `v`'s keys: `read` are checked, `known` are unclaimed by default, others fail.
pub fn claim<'a>(
    v: &'a Value,
    read: &[&str],
    known: &[&'static str],
    u: &mut Vec<&'static str>,
) -> Option<&'a Value> {
    for (k, x) in v.obj()? {
        if !read.contains(&k.as_str()) && !quiet(x) {
            let Some(&w) = known.iter().find(|w| **w == k) else {
                NODE.with_borrow_mut(|n| _ = n.get_or_insert_with(|| format!("key:{k}")));
                return None;
            };
            u.extend((!u.contains(&w)).then_some(w));
        }
    }
    Some(v)
}

pub fn has_word(v: &Value, keys: bool, words: &str) -> bool {
    let hit = |s: &str| words.split(' ').any(|w| w == s);
    match v {
        Value::Str(s) => !keys && hit(s),
        Value::Obj(kv) => kv
            .iter()
            .any(|(k, x)| keys && hit(k) || has_word(x, keys, words)),
        Value::Arr(xs) => xs.iter().any(|x| has_word(x, keys, words)),
        _ => false,
    }
}

pub(super) fn tag(v: &Value) -> Option<(&str, &Value)> {
    only(v, &["kind", "args"])?;
    static NONE: Value = Value::Null;
    Some((str_at(v, &["kind"])?, v.get("args").unwrap_or(&NONE)))
}

pub(super) fn variant(v: &Value) -> Option<(&str, &Value)> {
    static NONE: Value = Value::Null;
    if let Some(s) = v.str() {
        return Some((s, &NONE));
    }
    match v.obj()? {
        [(k, x)] => Some((k, x)),
        _ => None,
    }
}

fn index(v: &Value) -> Option<usize> {
    usize::try_from(v.int()?).ok()
}

fn words(v: Option<&Value>) -> Option<Vec<String>> {
    v?.arr()?
        .iter()
        .map(|s| s.str().map(String::from))
        .collect()
}

pub fn colour(v: &Value) -> Option<char> {
    let i = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .position(|n| v.str() == Some(n))?;
    "WUBRG".chars().nth(i)
}

fn slot(v: &Value) -> Option<usize> {
    (v.get("index")?.int()? == 0).then(|| usize::try_from(v.get("slot")?.int()?).ok())?
}

fn player(v: &Value) -> Option<Who> {
    at_node("player", v, read_player(v))
}

fn read_player(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    Some(match k {
        "AbilityController" => Who::You,
        "Target" => Who::Target(slot(a)?),
        "Bound" => Who::Bound(index(a)?),
        "ControllerOf" | "OwnerOf" if object(a) == Some(Sel::This) => Who::You,
        "ControllerOf" | "OwnerOf" => {
            let ("Target", t) = tag(a)? else { return None };
            (if k == "OwnerOf" {
                Who::OwnerOf
            } else {
                Who::ControllerOf
            })(slot(t)?)
        }
        _ => return None,
    })
}

pub fn who(v: &Value) -> Option<Who> {
    at_node("who", v, read_who(v))
}

fn read_who(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    match k {
        "All" => Some(Who::All),
        "One" => player(a),
        "OpponentsOf" if player(a) == Some(Who::You) => Some(Who::Opponents),
        "OthersThan" if player(a) == Some(Who::You) => Some(Who::Others),
        "Targets" => Some(Who::Target(usize::try_from(a.int()?).ok()?)),
        _ => None,
    }
}

pub fn num(v: &Value) -> Option<Num> {
    at_node("num", v, read_num(v))
}

fn read_num(v: &Value) -> Option<Num> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(num).collect::<Option<Vec<_>>>();
    Some(match k {
        "Constant" => Num::Is(a.int()?),
        "AnnouncedX" => Num::X,
        "CountObjects" => Num::Count(Box::new(sel(a)?)),
        "ObjectProperty" => {
            only(a, &["information", "object", "property"])?;
            Num::Of(
                measure(a.get("property")?)?,
                Box::new(object(a.get("object")?)?),
            )
        }
        "Aggregate" => {
            only(a, &["aggregation", "objects", "property"])?;
            let most = match str_at(a, &["aggregation"])? {
                "Maximum" => true,
                "Sum" => false,
                _ => return None,
            };
            Num::Over(
                most,
                measure(a.get("property")?)?,
                Box::new(sel(a.get("objects")?)?),
            )
        }
        "Multiply" => Num::Times(list(a)?),
        "Add" => Num::Plus(list(a)?),
        _ => return words::number(k, a),
    })
}

fn measure(v: &Value) -> Option<String> {
    let s = v.str()?;
    ["Power", "Toughness", "ManaValue"]
        .contains(&s)
        .then(|| s.into())
}

fn object(v: &Value) -> Option<Sel> {
    at_node("object", v, read_object(v))
}

fn read_object(v: &Value) -> Option<Sel> {
    let (k, a) = tag(v)?;
    match k {
        "Source" => Some(Sel::This),
        "Target" => Some(Sel::Target(slot(a)?)),
        "AttachedTo" | "AttachedToCurrentOrLastKnown" => {
            (object(a)? == Sel::This).then_some(Sel::Host)
        }
        _ => words::one(k, a),
    }
}

pub fn sel(v: &Value) -> Option<Sel> {
    at_node("sel", v, read_sel(v))
}

fn read_sel(v: &Value) -> Option<Sel> {
    let (k, a) = tag(v)?;
    match k {
        "One" => object(a),
        "Targets" => Some(Sel::Target(index(a)?)),
        "Zone" => {
            only(a, &["filter", "kind", "scope"])?;
            let f = filt(a.get("filter")?)?;
            let (s, x) = variant(a.get("scope")?)?;
            match (str_at(a, &["kind"])?, s) {
                ("Permanent", "Shared") if x.str() == Some("Battlefield") => Some(Sel::Field(f)),
                (k @ ("Permanent" | "Card"), "Players") => {
                    only(x, &["players", "zone"])?;
                    let w = who(x.get("players")?)?;
                    match (k, str_at(x, &["zone"])?) {
                        ("Permanent", "Battlefield") => {
                            Some(Sel::Field(Filt::All(vec![f, Filt::Controlled(w)])))
                        }
                        ("Card", "Graveyard") => Some(Sel::Yard(w, f)),
                        ("Card", "Hand") => Some(Sel::Hand(w, f)),
                        ("Card", "Library") => Some(Sel::Deck(w, f)),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        _ => words::set(k, a),
    }
}

pub fn filt(v: &Value) -> Option<Filt> {
    at_node("filt", v, read_filt(v))
}

fn read_filt(v: &Value) -> Option<Filt> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(filt).collect::<Option<Vec<_>>>();
    Some(match k {
        "Any" => Filt::Any,
        "AllOf" => Filt::All(list(a)?),
        "AnyOf" => Filt::Some(list(a)?),
        "Not" => Filt::Not(Box::new(filt(a)?)),
        "CardType" => Filt::Type(a.str()?.into()),
        "Subtype" => Filt::Subtype(a.str()?.into()),
        "Supertype" => Filt::Supertype(a.str()?.into()),
        "Color" => Filt::Colour(colour(a)?),
        "Colorless" => Filt::Colourless,
        "HasKeyword" => Filt::Keyword(keyword(a)?),
        "ControlledBy" => Filt::Controlled(who(a)?),
        "OwnedBy" => Filt::Owned(who(a)?),
        "SameObject" => Filt::Same(Box::new(object(a)?)),
        "Tapped" => Filt::Tapped,
        "Attacking" if matches!(a, Value::Null) => Filt::Attacking,
        "Blocking" if matches!(a, Value::Null) => Filt::Blocking,
        "Token" => Filt::Token,
        "Property" => property(a)?,
        "InZone" => {
            let ("Players", x) = variant(a)? else {
                return None;
            };
            only(x, &["players", "zone"])?;
            (str_at(x, &["zone"])? == "Graveyard").then_some(())?;
            Filt::YardOf(who(x.get("players")?)?)
        }
        _ => return words::quality(k, a),
    })
}

fn property(a: &Value) -> Option<Filt> {
    only(a, &["property", "test"])?;
    let ("Compare", t) = tag(a.get("test")?)? else {
        return None;
    };
    only(t, &["comparison", "value"])?;
    Some(Filt::Measure(
        measure(a.get("property")?)?,
        str_at(t, &["comparison"])?.into(),
        num(t.get("value")?)?,
    ))
}

pub fn keyword(v: &Value) -> Option<String> {
    only(v, &["kind"])?;
    str_at(v, &["kind"]).map(String::from)
}

fn target(v: &Value) -> Option<Target> {
    at_node("target", v, read_target(v))
}

fn read_target(v: &Value) -> Option<Target> {
    only(v, &["slot", "kind", "count", "filter", "players"])?;
    let (c, n) = variant(v.get("count")?)?;
    let n = match num(n)? {
        Num::Is(n) => n,
        Num::X => crate::proof::board::X,
        _ => return None,
    };
    let min = match c {
        "Exactly" => n,
        "UpTo" => 0,
        _ => return None,
    };
    let players = match v.get("players")? {
        Value::Null => Who::All,
        v => who(v)?,
    };
    let kind = match variant(v.get("kind")?)? {
        ("Player", _) => Kind::Player(players),
        ("DamageRecipient", _) if players == Who::All => Kind::Any,
        ("Object", o) if players == Who::All => {
            only(o, &["kind", "zones"])?;
            let [z] = arr_at(o, &["zones"])? else {
                return None;
            };
            match (str_at(o, &["kind"])?, z.str()?) {
                ("Permanent", "Battlefield") => Kind::Permanent,
                ("Spell", "Stack") => Kind::Spell,
                ("Card", "Graveyard") => Kind::YardCard,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Target {
        kind,
        filter: filt(v.get("filter")?)?,
        min,
        max: n,
    })
}

pub fn modes(v: &Value) -> Option<Modes> {
    at_node("modes", v, read_modes(v))
}

fn read_modes(v: &Value) -> Option<Modes> {
    let m = at(v, &["announcement", "modes"])?;
    only(m, &["count", "mechanism", "options", "rules"])?;
    arr_at(v, &["body", "instructions"])?
        .is_empty()
        .then_some(())?;
    let n = |k: &str| match num(at(m, &["count", k])?)? {
        Num::Is(n) => usize::try_from(n).ok(),
        _ => None,
    };
    let (min, max) = (n("minimum")?, n("maximum")?);
    let ok = min <= max
        && min > 0
        && str_at(m, &["rules", "acceptance"]) == Some("Required")
        && str_at(m, &["rules", "availability"]) == Some("Any")
        && str_at(m, &["rules", "repetition"]) == Some("OnceEach")
        && str_at(m, &["mechanism", "Announced", "chooser"]) == Some("Controller")
        && str_at(m, &["mechanism", "Announced", "method"]) == Some("PlayerChoice");
    ok.then_some(())?;
    let each = arr_at(m, &["options"])?
        .iter()
        .map(|o| text(only(o, &["announcement", "body", "weight"])?))
        .collect::<Option<_>>()?;
    Some(Modes {
        min,
        more: min < max,
        each,
    })
}

fn scan_unclaimed(v: &Value, u: &mut Vec<&'static str>) {
    if let Value::Arr(xs) = v {
        return xs.iter().for_each(|x| scan_unclaimed(x, u));
    }
    let Some(kv) = v.obj() else { return };
    if let (Some(k), Some(a)) = (str_at(v, &["kind"]), v.get("args")) {
        let no = |f| a.get(f) == Some(&Value::Bool(false));
        let dur = a.get("duration").and_then(variant).map(|x| x.0);
        let w = match k {
            "Destroy" if no("regeneration") => Some("regeneration"),
            "DealDamage" if no("preventable") => Some("unpreventable"),
            "CreateContinuousEffect" if !matches!(dur, Some("EndOfTurn" | "Indefinite") | None) => {
                Some("duration")
            }
            _ => None,
        };
        u.extend(w.filter(|w| !u.contains(w)));
    }
    kv.iter().for_each(|(_, x)| scan_unclaimed(x, u));
}

pub fn text(v: &Value) -> Option<Text> {
    at_node("text", v, read_text(v))
}

fn read_text(v: &Value) -> Option<Text> {
    let ann = only(v.get("announcement")?, &["targets"])?;
    let targets: Vec<Target> = arr_at(ann, &["targets"])?
        .iter()
        .enumerate()
        .map(|(i, t)| (usize::try_from(t.get("slot")?.int()?).ok()? == i).then(|| target(t))?)
        .collect::<Option<_>>()?;
    let mut unclaimed = Vec::new();
    if let Some(l) = v.get("limits") {
        claim(
            l,
            &["condition", "intervening_if"],
            &["sorcery", "once_each_turn", "once"],
            &mut unclaimed,
        )?;
    }
    if targets.iter().any(|t| t.min == 0) {
        unclaimed.push("up-to");
    }
    let mut said = ["condition", "intervening_if"]
        .into_iter()
        .filter_map(|k| at(v, &["limits", k]))
        .filter(|c| !quiet(c));
    let when = match (said.next(), said.next()) {
        (Some(c), None) => Some(cond(c)?),
        (None, _) => None,
        _ => return None,
    };
    let ops = body(v.get("body")?)?;
    scan_unclaimed(v.get("body")?, &mut unclaimed);
    Some(Text {
        targets,
        ops,
        when,
        unclaimed,
    })
}

pub(super) fn entry(v: &Value) -> Option<Vec<Op>> {
    at_node("entry", v, read_entry(v))
}

fn read_entry(v: &Value) -> Option<Vec<Op>> {
    let mut ops = Vec::new();
    for i in arr_at(only(v, &["instructions"])?, &["instructions"])? {
        ops.push(match tag(i)? {
            ("Effect", a) => {
                let ("ModifyEvent", m) = tag(only(a, &["operation", "result"])?.get("operation")?)?
                else {
                    return None;
                };
                match variant(only(m, &["change"])?.get("change")?)? {
                    ("SetTapped", Value::Bool(true)) => Op::Tap(Sel::This, true),
                    ("AddCounters", c) => {
                        only(c, &["amount", "kind"])?;
                        Op::Counters(
                            Sel::This,
                            words::kind(c.get("kind")?)?,
                            num(c.get("amount")?)?,
                        )
                    }
                    _ => return None,
                }
            }
            ("If", a) => {
                only(a, &["condition", "then", "otherwise"])?;
                Op::If(
                    cond(a.get("condition")?)?,
                    entry(a.get("then")?)?,
                    entry(a.get("otherwise")?)?,
                )
            }
            _ => return None,
        });
    }
    Some(ops)
}

fn body(v: &Value) -> Option<Vec<Op>> {
    at_node("body", v, read_body(v))
}

fn read_body(v: &Value) -> Option<Vec<Op>> {
    let mut ops = Vec::new();
    for i in arr_at(only(v, &["instructions"])?, &["instructions"])? {
        let (k, a) = tag(i)?;
        match k {
            "Effect" => {
                only(a, &["operation", "result"])?;
                ops.extend(words::noted(op(a.get("operation")?)?, a.get("result"))?);
            }
            "ForEachPlayer" => ops.push(words::each_player(a)?),
            "Optional" => {
                only(a, &["body", "decider"])?;
                (player(a.get("decider")?)? == Who::You).then_some(())?;
                ops.push(Op::May(body(a.get("body")?)?));
            }
            "If" => {
                only(a, &["condition", "then", "otherwise"])?;
                ops.push(Op::If(
                    cond(a.get("condition")?)?,
                    body(a.get("then")?)?,
                    body(a.get("otherwise")?)?,
                ));
            }
            _ => return None,
        }
    }
    Some(ops)
}

pub fn cond(v: &Value) -> Option<Cond> {
    at_node("cond", v, read_cond(v))
}

fn read_cond(v: &Value) -> Option<Cond> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(cond).collect::<Option<Vec<_>>>();
    Some(match k {
        "Not" => Cond::Not(Box::new(cond(a)?)),
        "AllOf" => Cond::All(list(a)?),
        "AnyOf" => Cond::Any(list(a)?),
        "PlayerIsActive" if player(a)? == Who::You => Cond::YourTurn,
        "ObjectMatches" => {
            if let Some(c) = words::condition(k, a) {
                return Some(c);
            }
            only(a, &["filter", "object"])?;
            Cond::Is(object(a.get("object")?)?, filt(a.get("filter")?)?)
        }
        "Compare" => {
            only(a, &["left", "test"])?;
            let ("Compare", t) = tag(a.get("test")?)? else {
                return None;
            };
            only(t, &["comparison", "value"])?;
            let (l, c, r) = (
                num(a.get("left")?)?,
                str_at(t, &["comparison"])?.into(),
                num(t.get("value")?)?,
            );
            Cond::Compare(l, c, r)
        }
        _ => return words::condition(k, a),
    })
}

fn deals(a: &Value) -> Option<Vec<Op>> {
    only(
        a,
        &[
            "additional",
            "amount",
            "preventable",
            "recipients",
            "source",
        ],
    )?;
    let from = object(a.get("source")?)?;
    let one = |a: &Value| {
        Some(Op::Damage(
            from.clone(),
            aim(a.get("recipients")?)?,
            num(a.get("amount")?)?,
        ))
    };
    let mut all = vec![one(a)?];
    for more in arr_at(a, &["additional"]).unwrap_or(&[]) {
        all.push(one(only(more, &["amount", "recipients"])?)?);
    }
    Some(all)
}

fn aim(v: &Value) -> Option<Aim> {
    at_node("aim", v, read_aim(v))
}

fn read_aim(v: &Value) -> Option<Aim> {
    let (r, x) = tag(v)?;
    Some(match r {
        "Targets" => Aim::Target(usize::try_from(x.int()?).ok()?),
        "Players" => Aim::Players(who(x)?),
        "Objects" => Aim::Objects(sel(x)?),
        "Union" => Aim::Several(x.arr()?.iter().map(aim).collect::<Option<_>>()?),
        _ => return None,
    })
}

fn player_op(k: &str, a: &Value) -> Option<Vec<Op>> {
    only(a, &["players", "amount"])?;
    let (w, n) = (who(a.get("players")?)?, num(a.get("amount")?)?);
    if matches!(k, "Scry" | "Surveil") {
        return (w == Who::You).then(|| vec![Op::Sort(k == "Surveil", n)]);
    }
    Some(vec![match k {
        "Draw" => Op::Draw(w, n),
        "GainLife" => Op::Gain(w, n),
        "LoseLife" => Op::Lose(w, n),
        "Mill" => Op::Mill(w, n),
        _ => Op::Discard(w, n),
    }])
}

fn obj_op(k: &str, a: &Value) -> Option<Op> {
    Some(match k {
        "Counter" => {
            only(a, &["destination", "objects"])?;
            only(a.get("destination")?, &["OwnersGraveyard"])?;
            Op::Counter(sel(a.get("objects")?)?)
        }
        "Destroy" => Op::Destroy(sel(only(a, &["objects", "regeneration"])?.get("objects")?)?),
        "SetTapped" => {
            let Value::Bool(t) = only(a, &["objects", "tapped"])?.get("tapped")? else {
                return None;
            };
            Op::Tap(sel(a.get("objects")?)?, *t)
        }
        "Move" => {
            only(a, &["objects", "destination"])?;
            Op::Move(sel(a.get("objects")?)?, place(a.get("destination")?)?)
        }
        "ReturnAfter" => {
            only(a, &["duration", "objects"])?;
            (object(at(a, &["duration", "WhileOnBattlefield"])?)? == Sel::This).then_some(())?;
            Op::Return(sel(a.get("objects")?)?)
        }
        _ => return None,
    })
}

fn op(v: &Value) -> Option<Vec<Op>> {
    at_node("op", v, read_op(v))
}

fn read_op(v: &Value) -> Option<Vec<Op>> {
    let (k, a) = tag(v)?;
    match k {
        "Draw" | "GainLife" | "LoseLife" | "Mill" | "Discard" | "Scry" | "Surveil" => {
            player_op(k, a)
        }
        "Counter" | "Destroy" | "SetTapped" | "Move" | "ReturnAfter" => Some(vec![obj_op(k, a)?]),
        "Sacrifice" => sacrifice(a),
        "DealDamage" => deals(a),
        "CreateContinuousEffect" => effect(a),
        "PutCounters" => arr_at(only(a, &["placements"])?, &["placements"])?
            .iter()
            .map(|p| {
                only(p, &["amount", "kind", "recipients"])?;
                let ("Objects", o) = tag(p.get("recipients")?)? else {
                    return None;
                };
                Some(Op::Counters(
                    sel(o)?,
                    words::kind(p.get("kind")?)?,
                    num(p.get("amount")?)?,
                ))
            })
            .collect(),
        "CreateTokens" => token::tokens(a),
        "RemoveCounters" => words::removes(a),
        "CreateRegenerationShields" => Some(vec![Op::Regenerate(sel(
            only(a, &["objects"])?.get("objects")?
        )?)]),
        "CreateReplacement" => words::replaces(a),
        "CreateDelayedTrigger" => words::later(a),
        "Keyword" => at_node("action", a.get("action")?, words::action(a)),
        _ => library::op(k, a),
    }
}

fn sacrifice(a: &Value) -> Option<Vec<Op>> {
    only(a, &["choose", "objects", "players"])?;
    let (w, s) = (who(a.get("players")?)?, sel(a.get("objects")?)?);
    match a.get("choose")? {
        Value::Null if w == Who::You && s == Sel::This => Some(vec![Op::Sacrifice(s)]),
        c => {
            let ("AsManyAsCan", n) = variant(c)? else {
                return None;
            };
            let Sel::Field(f) = s else { return None };
            Some(vec![Op::Edict(w, num(n)?, f)])
        }
    }
}

pub(super) fn place(v: &Value) -> Option<Place> {
    at_node("place", v, read_place(v))
}

fn read_place(v: &Value) -> Option<Place> {
    let (k, a) = variant(v)?;
    match k {
        "OwnersHand" => only(a, &[]).map(|_| Place::Hand),
        "OwnersGraveyard" => only(a, &[]).map(|_| Place::Yard),
        "Exile" => {
            only(a, &["arrival", "visibility"])?;
            only(a.get("arrival")?, &[])?;
            (str_at(a, &["visibility"])? == "FaceUp").then_some(Place::Exile)
        }
        "Library" => {
            only(a, &["arrival", "order", "position"])?;
            only(a.get("arrival")?, &[])?;
            match str_at(a, &["position"])? {
                "Top" => Some(Place::Top),
                "Bottom" => Some(Place::Bottom),
                "Shuffled" => Some(Place::Shuffled),
                _ => None,
            }
        }
        "Battlefield" => {
            only(a, &["arrival", "controller"])?;
            let tapped =
                only(a.get("arrival")?, &["tapped"])?.get("tapped") == Some(&Value::Bool(true));
            match variant(a.get("controller")?)? {
                ("Owner", _) => Some(Place::Field(tapped, true)),
                ("Player", p) if player(p)? == Who::You => Some(Place::Field(tapped, false)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Snapshot continuous effects; `EndOfTurn` is wrapped for cleanup verification (CR 514.2).
fn effect(a: &Value) -> Option<Vec<Op>> {
    only(
        a,
        &["affected", "changes", "duration", "evaluation", "source"],
    )?;
    let long = "EndOfTurn EndOfCombat Indefinite UntilEndOfNextTurn UntilNextTurn WhileControlled";
    let (d, _) = variant(a.get("duration")?)?;
    let lasts = long.split(' ').any(|l| l == d);
    at_node("duration", a.get("duration")?, lasts.then_some(()))?;
    let snap = str_at(a, &["evaluation"])? == "Snapshot";
    at_node("evaluation", a.get("evaluation")?, snap.then_some(()))?;
    let ops = changes(a)?;
    Some(if d == "EndOfTurn" {
        vec![Op::UntilEnd(ops)]
    } else {
        ops
    })
}

pub(super) fn changes(a: &Value) -> Option<Vec<Op>> {
    let whom = a.get("affected")?;
    let ("Objects", who) = variant(whom)? else {
        return at_node("affected", whom, None);
    };
    let s = sel(who)?;
    arr_at(a, &["changes"])?
        .iter()
        .map(|c| {
            let (k, x) = tag(c)?;
            Some(match k {
                "Pump" => {
                    only(x, &["power", "toughness"])?;
                    Op::Pump(s.clone(), num(x.get("power")?)?, num(x.get("toughness")?)?)
                }
                "GrantKeyword" => Op::Grant(s.clone(), keyword(x)?),
                _ => at_node("change", c, words::change(&s, k, x))?,
            })
        })
        .collect()
}
