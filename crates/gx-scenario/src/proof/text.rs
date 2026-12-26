//! The typed text of one ability, read strictly into the few forms the rules evaluator knows.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".
//! The input is the release's own printed record, never the lowered card. Every field is read or
//! must be empty: a word this reader does not know makes the whole card "not this template", so
//! no case ever says less than the card does.

mod forms;
mod library;
mod token;
mod words;

use crate::template::face::{arr_at, at, str_at};
pub use forms::*;
use gx_front::json::Value;
pub use library::wanted;
pub use words::kind as counter_kind;

/// Whether a value says nothing: absent words are `null`, `false` or an empty list.
fn quiet(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::Arr(a) => a.is_empty(),
        _ => false,
    }
}

/// `v` as an object whose fields besides `read` all say nothing.
pub fn only<'a>(v: &'a Value, read: &[&str]) -> Option<&'a Value> {
    v.obj()?
        .iter()
        .all(|(k, x)| read.contains(&k.as_str()) || quiet(x))
        .then_some(v)
}

/// The `kind` and `args` of a tagged value.
pub(super) fn tag(v: &Value) -> Option<(&str, &Value)> {
    only(v, &["kind", "args"])?;
    static NONE: Value = Value::Null;
    Some((str_at(v, &["kind"])?, v.get("args").unwrap_or(&NONE)))
}

/// The one key of an untagged variant (`{"OwnersHand": {..}}`), or a bare word.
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
    let all = ["White", "Blue", "Black", "Red", "Green"];
    let i = all.iter().position(|n| v.str() == Some(n))?;
    "WUBRG".chars().nth(i)
}

/// The player one player reference names.
fn player(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    Some(match k {
        "AbilityController" => Who::You,
        "Target" => Who::Target(slot(a)?),
        "Bound" => Who::Bound(index(a)?),
        // Its source stays its controller's: no text read here gives it away before.
        "ControllerOf" | "OwnerOf" if object(a) == Some(Sel::This) => Who::You,
        "ControllerOf" | "OwnerOf" => {
            let ("Target", t) = tag(a)? else { return None };
            let n = slot(t)?;
            if k == "OwnerOf" {
                Who::OwnerOf(n)
            } else {
                Who::ControllerOf(n)
            }
        }
        _ => return None,
    })
}

/// The target word a `{slot, index}` reference reads: its first choice only.
fn slot(v: &Value) -> Option<usize> {
    (v.get("index")?.int()? == 0).then(|| index(v.get("slot")?))?
}

/// A set of players.
pub fn who(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    let mine = |a: &Value| player(a) == Some(Who::You);
    match k {
        "All" => Some(Who::All),
        "One" => player(a),
        "OpponentsOf" if mine(a) => Some(Who::Opponents),
        "OthersThan" if mine(a) => Some(Who::Others),
        "Targets" => Some(Who::Target(index(a)?)),
        _ => None,
    }
}

pub fn num(v: &Value) -> Option<Num> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(num).collect::<Option<Vec<_>>>();
    Some(match k {
        "Constant" => Num::Is(a.int()?),
        "AnnouncedX" => Num::X,
        "CountObjects" => Num::Count(Box::new(sel(a)?)),
        "ObjectProperty" => {
            only(a, &["information", "object", "property"])?;
            let p = measure(a.get("property")?)?;
            Num::Of(p, Box::new(object(a.get("object")?)?))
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

/// One object.
fn object(v: &Value) -> Option<Sel> {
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

/// A set of objects.
pub fn sel(v: &Value) -> Option<Sel> {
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
                ("Permanent", "Players") => {
                    only(x, &["players", "zone"])?;
                    let w = who(x.get("players")?)?;
                    (str_at(x, &["zone"])? == "Battlefield")
                        .then(|| Sel::Field(Filt::All(vec![f, Filt::Controlled(w)])))
                }
                ("Card", "Players") => {
                    only(x, &["players", "zone"])?;
                    let w = who(x.get("players")?)?;
                    match str_at(x, &["zone"])? {
                        "Graveyard" => Some(Sel::Yard(w, f)),
                        "Hand" => Some(Sel::Hand(w, f)),
                        "Library" => Some(Sel::Deck(w, f)),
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
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(filt).collect::<Option<Vec<_>>>();
    let word = |a: &Value| a.str().map(String::from);
    Some(match k {
        "Any" => Filt::Any,
        "AllOf" => Filt::All(list(a)?),
        "AnyOf" => Filt::Some(list(a)?),
        "Not" => Filt::Not(Box::new(filt(a)?)),
        "CardType" => Filt::Type(word(a)?),
        "Subtype" => Filt::Subtype(word(a)?),
        "Supertype" => Filt::Supertype(word(a)?),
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
        "Property" => {
            only(a, &["property", "test"])?;
            let ("Compare", t) = tag(a.get("test")?)? else {
                return None;
            };
            only(t, &["comparison", "value"])?;
            let c = str_at(t, &["comparison"])?.to_string();
            Filt::Measure(measure(a.get("property")?)?, c, num(t.get("value")?)?)
        }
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

/// A keyword with no number or quality of its own.
pub fn keyword(v: &Value) -> Option<String> {
    only(v, &["kind"])?;
    str_at(v, &["kind"]).map(String::from)
}

fn target(v: &Value) -> Option<Target> {
    only(v, &["slot", "kind", "count", "filter", "players"])?;
    let (c, n) = variant(v.get("count")?)?;
    let n = match num(n)? {
        Num::Is(n) => n,
        // It is announced before the targets are chosen (CR 601.2b, 601.2c).
        Num::X => crate::proof::board::X,
        _ => return None,
    };
    let min = match c {
        "Exactly" => n,
        "UpTo" => 0,
        _ => return None,
    };
    let of = |v: &Value| match v {
        Value::Null => Some(Who::All),
        v => who(v),
    };
    let players = of(v.get("players")?)?;
    let k = v.get("kind")?;
    let kind = match variant(k)? {
        ("Player", _) => Kind::Player(players),
        ("DamageRecipient", _) if players == Who::All => Kind::Any,
        ("Object", o) if players == Who::All => {
            only(o, &["kind", "zones"])?;
            let zone = match arr_at(o, &["zones"])? {
                [z] => z.str()?,
                _ => return None,
            };
            match (str_at(o, &["kind"])?, zone) {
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

/// The modes of an ability: a fixed number of them, chosen once each as it is announced.
pub fn modes(v: &Value) -> Option<Modes> {
    let m = at(v, &["announcement", "modes"])?;
    only(m, &["count", "mechanism", "options", "rules"])?;
    (arr_at(v, &["body", "instructions"])?.is_empty()).then_some(())?;
    let n = |k: &str| match num(at(m, &["count", k])?)? {
        Num::Is(n) => usize::try_from(n).ok(),
        _ => None,
    };
    (n("minimum")? <= n("maximum")? && n("minimum")? > 0).then_some(())?;
    let rule = |k: &str, w: &str| (str_at(m, &["rules", k]) == Some(w)).then_some(());
    rule("acceptance", "Required")?;
    rule("availability", "Any")?;
    rule("repetition", "OnceEach")?;
    let how = |k: &str| str_at(m, &["mechanism", "Announced", k]);
    (how("chooser") == Some("Controller") && how("method") == Some("PlayerChoice")).then_some(())?;
    let each = arr_at(m, &["options"])?.iter().map(|o| {
        only(o, &["announcement", "body", "weight"])?;
        text(o)
    });
    Some(Modes {
        min: n("minimum")?,
        more: n("minimum")? < n("maximum")?,
        each: each.collect::<Option<_>>()?,
    })
}

/// The text of an ability with `announcement` and `body`: no modes, its target words in order.
pub fn text(v: &Value) -> Option<Text> {
    let ann = only(v.get("announcement")?, &["targets"])?;
    let targets = arr_at(ann, &["targets"])?;
    for (i, t) in targets.iter().enumerate() {
        (index(t.get("slot")?)? == i).then_some(())?;
    }
    Some(Text {
        targets: targets.iter().map(target).collect::<Option<_>>()?,
        ops: body(v.get("body")?)?,
        when: {
            let both = ["condition", "intervening_if"].map(|k| at(v, &["limits", k]));
            let mut said = both.into_iter().flatten().filter(|c| !quiet(c));
            match (said.next(), said.next()) {
                (Some(c), None) => Some(cond(c)?),
                (None, _) => None,
                _ => return None,
            }
        },
    })
}

/// What a replacement of its own entering does to a permanent: it enters tapped or with counters
/// (CR 614.1c).
pub(super) fn entry(v: &Value) -> Option<Vec<Op>> {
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
                        let (kind, n) = (words::kind(c.get("kind")?)?, num(c.get("amount")?)?);
                        Op::Counters(Sel::This, kind, n)
                    }
                    _ => return None,
                }
            }
            ("If", a) => {
                only(a, &["condition", "then", "otherwise"])?;
                let c = cond(a.get("condition")?)?;
                Op::If(c, entry(a.get("then")?)?, entry(a.get("otherwise")?)?)
            }
            _ => return None,
        });
    }
    Some(ops)
}

fn body(v: &Value) -> Option<Vec<Op>> {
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
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(cond).collect::<Option<Vec<_>>>();
    Some(match k {
        "Not" => Cond::Not(Box::new(cond(a)?)),
        "AllOf" => Cond::All(list(a)?),
        "AnyOf" => Cond::Any(list(a)?),
        "PlayerIsActive" if player(a)? == Who::You => Cond::YourTurn,
        "ObjectMatches" => {
            only(a, &["filter", "object"])?;
            Cond::Is(object(a.get("object")?)?, filt(a.get("filter")?)?)
        }
        "Compare" => {
            only(a, &["left", "test"])?;
            let ("Compare", t) = tag(a.get("test")?)? else {
                return None;
            };
            only(t, &["comparison", "value"])?;
            let c = str_at(t, &["comparison"])?.to_string();
            Cond::Compare(num(a.get("left")?)?, c, num(t.get("value")?)?)
        }
        _ => return words::condition(k, a),
    })
}

/// The players and the amount of a plain player operation.
fn counted(a: &Value) -> Option<(Who, Num)> {
    only(a, &["players", "amount"])?;
    Some((who(a.get("players")?)?, num(a.get("amount")?)?))
}

fn taps(a: &Value) -> Option<Vec<Op>> {
    only(a, &["objects", "tapped"])?;
    let Value::Bool(t) = a.get("tapped")? else {
        return None;
    };
    Some(vec![Op::Tap(sel(a.get("objects")?)?, *t)])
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
    // Damage that cannot be prevented is dealt here all the same: nothing prevents any.
    let from = object(a.get("source")?)?;
    let one = |a: &Value| {
        let to = aim(a.get("recipients")?)?;
        Some(Op::Damage(from.clone(), to, num(a.get("amount")?)?))
    };
    let mut all = vec![one(a)?];
    for more in arr_at(a, &["additional"]).unwrap_or(&[]) {
        only(more, &["amount", "recipients"])?;
        all.push(one(more)?);
    }
    Some(all)
}

fn aim(v: &Value) -> Option<Aim> {
    let (r, x) = tag(v)?;
    Some(match r {
        "Targets" => Aim::Target(index(x)?),
        "Players" => Aim::Players(who(x)?),
        "Objects" => Aim::Objects(sel(x)?),
        "Union" => Aim::Several(x.arr()?.iter().map(aim).collect::<Option<_>>()?),
        _ => return None,
    })
}

fn op(v: &Value) -> Option<Vec<Op>> {
    let (k, a) = tag(v)?;
    let one = |o: Op| Some(vec![o]);
    match k {
        "Draw" | "GainLife" | "LoseLife" | "Mill" => {
            let (w, n) = counted(a)?;
            one(match k {
                "Draw" => Op::Draw(w, n),
                "GainLife" => Op::Gain(w, n),
                "LoseLife" => Op::Lose(w, n),
                _ => Op::Mill(w, n),
            })
        }
        "Discard" => {
            only(a, &["players", "amount"])?;
            one(Op::Discard(who(a.get("players")?)?, num(a.get("amount")?)?))
        }
        "Scry" | "Surveil" => {
            let (w, n) = counted(a)?;
            (w == Who::You).then_some(())?;
            one(Op::Sort(k == "Surveil", n))
        }
        "Sacrifice" => sacrifice(a),
        "DealDamage" => deals(a),
        "Counter" => {
            only(a, &["destination", "objects"])?;
            only(a.get("destination")?, &["OwnersGraveyard"])?;
            one(Op::Counter(sel(a.get("objects")?)?))
        }
        "Destroy" => {
            only(a, &["objects", "regeneration"])?;
            one(Op::Destroy(sel(a.get("objects")?)?))
        }
        "SetTapped" => taps(a),
        "Move" => {
            only(a, &["objects", "destination"])?;
            one(Op::Move(
                sel(a.get("objects")?)?,
                place(a.get("destination")?)?,
            ))
        }
        "CreateContinuousEffect" => effect(a),
        "PutCounters" => {
            only(a, &["placements"])?;
            arr_at(a, &["placements"])?.iter().map(counters).collect()
        }
        "CreateTokens" => token::tokens(a),
        "RemoveCounters" => words::removes(a),
        "CreateRegenerationShields" => {
            one(Op::Regenerate(sel(only(a, &["objects"])?.get("objects")?)?))
        }
        "CreateReplacement" => words::replaces(a),
        "CreateDelayedTrigger" => words::later(a),
        "ReturnAfter" => {
            only(a, &["duration", "objects"])?;
            let while_here = at(a, &["duration", "WhileOnBattlefield"])?;
            (object(while_here)? == Sel::This).then_some(())?;
            one(Op::Return(sel(a.get("objects")?)?))
        }
        "Keyword" => words::action(a),
        _ => library::op(k, a),
    }
}

fn sacrifice(a: &Value) -> Option<Vec<Op>> {
    only(a, &["choose", "objects", "players"])?;
    let w = who(a.get("players")?)?;
    let s = sel(a.get("objects")?)?;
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
    let (k, a) = variant(v)?;
    let bare = |a: &Value| only(a, &[]).map(|_| ());
    match k {
        "OwnersHand" => bare(a).map(|()| Place::Hand),
        "OwnersGraveyard" => bare(a).map(|()| Place::Yard),
        "Exile" => {
            only(a, &["arrival", "visibility"])?;
            bare(a.get("arrival")?)?;
            (str_at(a, &["visibility"])? == "FaceUp").then_some(Place::Exile)
        }
        "Library" => {
            only(a, &["arrival", "order", "position"])?;
            bare(a.get("arrival")?)?;
            if let Some(("FromTop", n)) = a.get("position").and_then(variant) {
                let Num::Is(n) = num(n)? else { return None };
                return (n > 0).then_some(Place::Under(n));
            }
            match str_at(a, &["position"])? {
                "Top" => Some(Place::Top),
                "Bottom" => Some(Place::Bottom),
                "Shuffled" => Some(Place::Shuffled),
                _ => None,
            }
        }
        "Battlefield" => {
            only(a, &["arrival", "controller"])?;
            let r = only(a.get("arrival")?, &["tapped"])?;
            let tapped = r.get("tapped") == Some(&Value::Bool(true));
            let own = match variant(a.get("controller")?)? {
                ("Owner", _) => true,
                ("Player", p) if player(p)? == Who::You => false,
                _ => return None,
            };
            Some(Place::Field(tapped, own))
        }
        _ => None,
    }
}

/// Pumps and plain keyword grants until end of turn, over a set locked as it resolves.
fn effect(a: &Value) -> Option<Vec<Op>> {
    only(
        a,
        &["affected", "changes", "duration", "evaluation", "source"],
    )?;
    // The facts are stated at once: how long it lasts is not judged here.
    let long = "EndOfTurn EndOfCombat Indefinite UntilEndOfNextTurn UntilNextTurn WhileControlled";
    let (d, _) = variant(a.get("duration")?)?;
    long.split(' ').any(|l| l == d).then_some(())?;
    (str_at(a, &["evaluation"])? == "Snapshot").then_some(())?;
    changes(a)
}

/// What a continuous effect or a static ability changes, as instructions.
pub(super) fn changes(a: &Value) -> Option<Vec<Op>> {
    let ("Objects", who) = variant(a.get("affected")?)? else {
        return None;
    };
    let s = sel(who)?;
    let changes = arr_at(a, &["changes"])?.iter().map(|c| {
        let (k, x) = tag(c)?;
        Some(match k {
            "Pump" => {
                only(x, &["power", "toughness"])?;
                Op::Pump(s.clone(), num(x.get("power")?)?, num(x.get("toughness")?)?)
            }
            "GrantKeyword" => Op::Grant(s.clone(), keyword(x)?),
            _ => words::change(&s, k, x)?,
        })
    });
    changes.collect()
}

fn counters(p: &Value) -> Option<Op> {
    only(p, &["amount", "kind", "recipients"])?;
    let (kind, n) = (words::kind(p.get("kind")?)?, num(p.get("amount")?)?);
    Some(match tag(p.get("recipients")?)? {
        ("Objects", o) => Op::Counters(sel(o)?, kind, n),
        ("Players", w) => Op::Give(who(w)?, kind, n),
        _ => return None,
    })
}
