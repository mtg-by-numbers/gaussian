//! The wrong engine of the `CardMisreadKept` mutant: two cards whose text the
//! grammar release read before g0.22.4 without a word the text has (#5109) are
//! lowered as that old data read them, so the scenarios that pin the right
//! reading fail (CR 110.4a, 603.2c, 608.2k). With the toggle off nothing is
//! touched: the data reads both right.
//!
//! Four more cards are corrected always ([`corrected`]), each beside its reason: nothing in the
//! data tells them from a card that says what the data says.
//!
//! | Text | Old reading |
//! |---|---|
//! | "one or more permanent cards are put into your graveyard" | cards you own, not tokens, of any card type |
//! | "Sacrifice another nontoken creature: Return that card" | the source returns |
//!
//! [`spoil`] holds the wrong readings of every card, for the proof templates
//! (docs/hld/16-scenarios.md, "Proof templates"): they read the release's text without this crate,
//! so they must notice when this crate reads it wrongly.

use crate::json::{Value, parse};
use crate::lower::kind;
use crate::ogram::FaceRec;

/// The card that lost "permanent" from its graveyard trigger.
pub const PERMANENT_CARDS: &str = "a3635b3f-839c-4fe5-83a5-7c70e8630184";
/// The card whose "that card" is read as its source.
pub const THAT_CARD: &str = "5144361a-0308-49b8-96e6-c948d4beae09";

/// The Auras whose damage trigger acts on "the other creature": the one dealt
/// damage by the enchanted creature, and never the enchanted creature itself.
pub const OTHER_CREATURE: [&str; 2] = [
    "a1ee715e-bab5-4edc-89ba-610cf71bb048",
    "d2abfcd1-c00c-43fa-a9ca-a9577b3c8a60",
];

/// The enchantment whose upkeep ability skips its controller's draw step this
/// turn (CR 614.10, 500.11), which schema 241 records as `DrawStep` (next).
pub const DRAW_STEP_THIS_TURN: &str = "6f98f270-f6ff-4029-bcdd-3e7f6483eb5d";

/// The spell that draws a card for each opponent who drew one (CR 608.2c, 121.2), whose data says "as
/// many cards as were drawn" (#7716). Another card has that same data and does draw for each card, so
/// the form tells nothing. It goes when the data counts the players.
pub const FOR_EACH_WHO_DREW: &str = "8b5cffd5-5db3-4151-9275-d91387554412";

/// The two draws of [`FOR_EACH_WHO_DREW`] as a loop over the opponents that counts each one who drew.
fn count_who_drew(v: &mut Value) -> Option<()> {
    let list = at(v, "instructions")?;
    let [each, yours] = list.arr()? else {
        return None;
    };
    let draw = |x: &Value| {
        let op = x.get("args")?.get("operation")?;
        (kind(op) == Some("Draw")).then(|| op.get("args").cloned())?
    };
    let (each, yours) = (draw(each)?, draw(yours)?);
    let one = kind(each.get("amount")?) == Some("Constant")
        && each.get("amount")?.get("args").and_then(Value::int) == Some(1);
    let who = each.get("players")?;
    if !one || kind(who) != Some("OpponentsOf") || kind(yours.get("amount")?) != Some("Performed") {
        return None;
    }
    *list = parse(
        br#"[
        {"kind": "Effect", "args": {"result": 0, "operation": {"kind": "BindValue", "args":
            {"value": {"kind": "Constant", "args": 0}}}}},
        {"kind": "ForEachPlayer", "args": {"binding": 0, "starting_with": null,
            "in_chosen_direction": false,
            "players": {"kind": "OpponentsOf", "args": {"kind": "AbilityController"}},
            "body": {"instructions": [
                {"kind": "Effect", "args": {"result": 1, "operation": {"kind": "Draw", "args":
                    {"amount": {"kind": "Constant", "args": 1},
                     "players": {"kind": "One", "args": {"kind": "Bound", "args": 0}}}}}},
                {"kind": "Effect", "args": {"result": 0, "operation": {"kind": "BindValue", "args":
                    {"value": {"kind": "Add", "args": [{"kind": "BoundValue", "args": 0},
                        {"kind": "Minimum", "args": [{"kind": "Constant", "args": 1},
                            {"kind": "Performed", "args": 1}]}]}}}}}]}}},
        {"kind": "Effect", "args": {"result": 4294967295, "operation": {"kind": "Draw", "args":
            {"amount": {"kind": "BoundValue", "args": 0},
             "players": {"kind": "One", "args": {"kind": "AbilityController"}}}}}}]"#,
    )
    .ok()?;
    Some(())
}

/// Rewrites `Skip { part: "DrawStep" }` to `"DrawStepThisTurn"` so a skip bound
/// to this turn does not carry over into the next turn (CR 614.10, 500.11).
fn draw_step_this_turn(v: &mut Value) -> Option<()> {
    let sk = at(v, "Skip")?;
    let part = at(sk, "part")?;
    if part.str() != Some("DrawStep") {
        return None;
    }
    *part = Value::Str("DrawStepThisTurn".into());
    Some(())
}

/// Takes the enchanted creature, the source of the damage, out of the recipients
/// of a damage event: where it damages itself there is no other creature (CR
/// 603.2, 608.2c).
fn other_than_host(v: &mut Value) -> Option<()> {
    let d = at(v, "Damage")?;
    let host = at(d, "sources")?.clone();
    if kind(&host) != Some("SameObject") {
        return None;
    }
    let o = at(at(d, "recipients")?, "Objects")?;
    let node = |k: &str, a| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), a),
        ])
    };
    let was = std::mem::replace(o, Value::Null);
    *o = node("AllOf", Value::Arr(vec![was, node("Not", host)]));
    Some(())
}

/// The face with its misread text put right, for one of [`OTHER_CREATURE`], [`DRAW_STEP_THIS_TURN`]
/// or [`FOR_EACH_WHO_DREW`]; `None` for any other face.
pub fn corrected(f: &FaceRec) -> Option<FaceRec> {
    let id = f.oracle_id.as_str();
    let fix: fn(&mut Value) -> Option<()> =
        if OTHER_CREATURE.contains(&id) && !crate::toggle::on("other-creature-as-that") {
            other_than_host
        } else if id == DRAW_STEP_THIS_TURN && !crate::toggle::on("draw-step-this-turn-as-next") {
            draw_step_this_turn
        } else if id == FOR_EACH_WHO_DREW {
            count_who_drew
        } else {
            return None;
        };
    let mut card = f.card.clone();
    let n = walk(at(&mut card, "abilities")?, fix);
    (n > 0).then(|| FaceRec { card, ..f.clone() })
}

/// Member `k` of object `v`.
fn at<'a>(v: &'a mut Value, k: &str) -> Option<&'a mut Value> {
    let Value::Obj(kv) = v else { return None };
    kv.iter_mut().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// Takes the permanent types back out of the filter of a move to a graveyard:
/// the reading to g0.22.0, for the wrong engine of `CardMisreadKept`.
fn unpermanent(v: &mut Value) -> Option<()> {
    let z = at(v, "ZoneChange")?;
    if at(z, "to")?.str() != Some("Graveyard") {
        return None;
    }
    let Value::Arr(all) = at(at(z, "objects")?, "args")? else {
        return None;
    };
    let six = |x: &Value| {
        kind(x) == Some("AnyOf")
            && x.get("args")
                .and_then(Value::arr)
                .is_some_and(|m| m.len() == 6)
    };
    let i = all.iter().position(six)?;
    all.remove(i);
    Some(())
}

/// Makes a move of the sacrificed card one of the source again: the reading to
/// g0.22.0, for the wrong engine of `CardMisreadKept`.
fn unthat_card(v: &mut Value) -> Option<()> {
    if kind(v) != Some("Move") {
        return None;
    }
    let o = at(at(v, "args")?, "objects")?;
    let paid = o
        .get("args")
        .and_then(|q| crate::lower::filter::paid_object(q, ("After", "Performed")));
    if kind(o) != Some("One") || paid != Some(1) {
        return None;
    }
    *o = parse(br#"{"kind":"One","args":{"kind":"Source"}}"#).ok()?;
    Some(())
}

/// Applies `f` to every node under `v`; how many it corrected.
fn walk(v: &mut Value, f: fn(&mut Value) -> Option<()>) -> usize {
    if f(v).is_some() {
        return 1;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().map(|x| walk(x, f)).sum(),
        Value::Obj(kv) => kv.iter_mut().map(|(_, x)| walk(x, f)).sum(),
        _ => 0,
    }
}

/// The face lowered as the data read it to g0.22.0, when the wrong engine is on
/// and the face is one of the two; `None` otherwise.
pub fn fix(f: &FaceRec) -> Option<FaceRec> {
    if !crate::toggle::on("card-misread-kept") {
        return None;
    }
    let old = match f.oracle_id.as_str() {
        PERMANENT_CARDS => unpermanent,
        THAT_CARD => unthat_card,
        _ => return None,
    };
    let mut card = f.card.clone();
    (walk(at(&mut card, "abilities")?, old) > 0).then(|| FaceRec { card, ..f.clone() })
}

/// Reads each written constant under any of `keys` one too high.
fn bump(v: &mut Value, keys: &[&str]) -> Option<()> {
    let Value::Obj(kv) = v else { return None };
    let mut some = None;
    for (_, x) in kv.iter_mut().filter(|(k, _)| keys.contains(&k.as_str())) {
        if kind(x) == Some("Constant")
            && let Some(Value::Int(n)) = at(x, "args")
        {
            *n += 1;
            some = Some(());
        }
    }
    some
}

/// Reads each written amount, power and toughness one too high.
fn one_higher(v: &mut Value) -> Option<()> {
    bump(v, &["amount", "power", "toughness"])
}

/// Reads each written number of objects or times one too high.
fn more(v: &mut Value) -> Option<()> {
    bump(v, &["count", "times", "Exactly", "UpTo", "AsManyAsCan"])
}

/// Reads "your opponents" as every player.
fn everyone(v: &mut Value) -> Option<()> {
    let you = v.get("args").and_then(kind) == Some("AbilityController");
    (kind(v) == Some("OpponentsOf") && you).then_some(())?;
    *v = parse(br#"{"kind":"All"}"#).ok()?;
    Some(())
}

/// Leaves the keywords and source-only combat/untap rules out of a list of abilities.
fn wordless(v: &mut Value) -> Option<()> {
    let Value::Arr(all) = v else { return None };
    let own_rule = |a: &Value| {
        if kind(a) != Some("Static") {
            return false;
        }
        let Some(args) = a.get("args") else {
            return false;
        };
        let Some(obj) = args.get("affected").and_then(|x| x.get("Objects")) else {
            return false;
        };
        let is_source =
            kind(obj) == Some("One") && obj.get("args").and_then(kind) == Some("Source");
        let rules = args
            .get("changes")
            .and_then(Value::arr)
            .is_some_and(|cs| !cs.is_empty() && cs.iter().all(|c| kind(c) == Some("Rule")));
        is_source && rules
    };
    let keyword = |mut a: &Value| {
        while kind(a) == Some("WithPresentation") {
            let Some(inner) = a.get("args").and_then(|x| x.get("ability")) else {
                break;
            };
            a = inner;
        }
        kind(a) == Some("Keyword") || own_rule(a)
    };
    let n = all.len();
    all.retain(|a| !keyword(a));
    (all.len() < n).then_some(())
}

/// The names of the wrong readings of every card, as [`crate::toggle`] knows them.
pub const WRONG: [&str; 4] = [
    "amounts-one-higher",
    "opponents-read-as-everyone",
    "counts-one-higher",
    "keywords-unread",
];

/// `v` as the wrong reading `name` has it; `None` when it has nothing to misread.
pub fn spoiled(name: &str, v: &Value) -> Option<Value> {
    let mut v = v.clone();
    let wrong = match WRONG.iter().position(|w| *w == name)? {
        0 => one_higher,
        1 => everyone,
        2 => more,
        // The list itself: a keyword an effect gives stays.
        _ => return wordless(&mut v).map(|()| v),
    };
    (walk(&mut v, wrong) > 0).then_some(v)
}

/// The face with its text read wrongly, when one of the wrong readings is on and the text has
/// what it misreads; `None` otherwise.
pub fn spoil(f: &FaceRec) -> Option<FaceRec> {
    let name = WRONG.into_iter().find(|n| crate::toggle::on(n))?;
    let mut card = f.card.clone();
    let abs = at(&mut card, "abilities")?;
    *abs = spoiled(name, abs)?;
    Some(FaceRec { card, ..f.clone() })
}
