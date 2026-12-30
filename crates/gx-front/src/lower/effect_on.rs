//! `gx-front::lower::effect_on`: `EffectOn`, what an instruction makes true of the card it moved
//! to exile (CR 702.62a, 702.170d).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `EffectOn { subject, effects: [ExiledCardEffect / AddAbility or AddAbilityIfItDoesntHaveIt of the mechanic BasicSuspend] }` | `Effect::ExiledGains(cards, Suspend)` | 702.62a, 702.62b |
//! | `If { not HasKeywordFamily(Suspend) of the card, then: that EffectOn }` | the same: a card that has suspend gains nothing | 702.62a |
//! | that `EffectOn` after one "may" or more, each with its exile; "those that lack suspend" of a union of them | the same, inside each "may": a card nobody exiled gains nothing | 608.2c, 702.62a |
//! | time counters by "its mana value", the exiled card's | `Expr::Sum(ManaValue, Moved(i))` | 202.3, 122.1 |
//! | `EffectOn { subject: EachSpell(type, Cast by you), effects: [SpellEffect / CantBeCountered], until: EndOfTurn }` | `Effect::TurnRule(Rule::SpellsCantBeCountered(type, false))` | 101.2, 611.2c |
//! | `EffectOn { subject: EachSpell(cast by you, or from your hand), effects: [SpellEffect / Cascade], until: EndOfTurn }` | a delayed trigger on each such cast of the turn | 702.85a, 603.7b |
//! | `EffectOn { subject: you, effects: [FuturePlayerEffect / the next spell of a filter as though it had flash] }`, or `EffectOn { subject: NextSpell(your next of a filter this turn), effects: [SpellEffect / MayCastAsThoughItHadFlash] }` | `Effect::TurnRule(Rule::NextSpellFlash(filter))` | 601.3e, 611.2a |
//! | `EffectOn { subject: NextSpell(your next of a filter), effects: [SpellEffect / DecreaseManaCostX] }` | `Effect::SeatAbility` of a `CostMod`, `next_spell` | 601.2f, 611.2a |
//! | `EffectOn { subject: Objects, effects: [SpellOrPermanentEffect / SetColor], until }` | the continuous effect that sets the colours | 105.3, 611.2c |
//! | `EffectOn { subject: Objects, effects: [PermanentRule / AttacksEachCombatIfAble], until }` | the continuous effect of `Rule::MustAttack`; until the end of its controller's next combat phase: `Rule::MustAttackThatCombat` | 508.1d, 611.2a |
//! | `EffectOn { subject: Objects, effects: [PhasedOutEffect / TapAsPhasesIn], until: WhileOnBattlefield(Source) }` | `KeywordAct::PhaseOutUntilLeaves`, tapped as they phase in | 610.4 |
//! | `EffectOn { subject, effects: [ExiledCardEffect / IsPlotted] }` | `Effect::ExiledGains(cards, Plotted)` | 702.170d |
//! | the same with `IsForetold` | `Effect::ExiledGains(cards, Foretold)` | 702.143d |
//! | what a spell does as it resolves: goes to exile instead | `Effect::MakePrinted` of `Repl::AsResolves` ([`resolves`]) | 608.2n, 614.1a |
//! | a look of the controller at the cards alone, in that form (`player_rule::looked::alone`) | `Effect::ExiledGains(cards, Look)` | 406.3 |
//!
//! `cards` is what the exile of the same body put into exile: `InZone(Exile, Transition(After, r))`,
//! for a card a replacement sent elsewhere is no exiled card (CR 400.7, 614.6). The release names
//! it as the transition or as its first result, and writes the time counters as the arrival's or as
//! an instruction of their own; [`ability`] writes the one form the shared readers take (a move, the
//! counters, the effect) and lowers that copy. Any other subject, effect or duration refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(super) mod resolves;

use super::ability::ability as lower;
use super::lanes::m1_thisway::{exiles, with};
use super::{Refusal, args, kind, null, shape};
use crate::fields;
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, ExiledGain};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::rule::Rule;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("args".into(), a),
        ("kind".into(), Value::Str(k.into())),
    ])
}

/// What the one effect of an `EffectOn` gives a card in exile.
fn gain(a: &Value) -> Option<ExiledGain> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term") || field(t, "family").str() != Some("ExiledCardEffect") {
        return None;
    }
    match (field(t, "form").str()?, field(t, "operands").arr()?) {
        ("IsPlotted", []) => Some(ExiledGain::Plotted),
        ("IsForetold", []) => Some(ExiledGain::Foretold),
        // CR 406.3: the form of a look alone (`player_rule::looked::alone`).
        ("IsLookedAt", []) => Some(ExiledGain::Look),
        ("AddAbility" | "AddAbilityIfItDoesntHaveIt", [x]) => {
            let m = args(args(x));
            let suspend = kind(x) == Some("Ability")
                && kind(args(x)) == Some("Mechanic")
                && field(m, "mechanic").str() == Some("BasicSuspend")
                && ["amount", "cost", "filter"].iter().all(|k| null(m.get(k)));
            suspend.then_some(ExiledGain::Suspend)
        }
        _ => None,
    }
}

/// `EffectOn` (CR 702.62a, 702.170d).
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    let one = shield(a).or_else(|| cascades(a)).or_else(|| next_flash(a));
    let one = one.or_else(|| resolves::effect(a));
    let one = one
        .or_else(|| super::costred::next_spell_x(a))
        .or_else(|| spell_rider(a))
        .or_else(|| super::costred::each_spell_less(a))
        .or_else(|| phased_tapped(a));
    if let Some(e) = one.or_else(|| lasting(a)) {
        return e;
    }
    let gain = gain(a).ok_or_else(|| shape("effect on an object"))?;
    if !null(a.get("until")) {
        return Err(shape("effect on an object duration"));
    }
    let subject = field(a, "subject");
    let Some(objects) = subject.get("Objects") else {
        return Err(shape("effect on an object subject"));
    };
    match super::filter::set(objects)? {
        // CR 118.3, 400.7j: a card exiled to pay a cost is the card it became there.
        cards @ (ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::One(ObjRef::Paid(..))) => {
            Ok(Effect::ExiledGains(cards, gain))
        }
        _ => Err(shape("effect on an object subject")),
    }
}

/// `EffectOn` on `One(EventSubject)` giving a spell an entry counter or a keyword for a stated
/// duration (CR 614.1c, 400.7a, 611.2a), or `None`.
fn spell_rider(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term") || field(t, "family").str() != Some("SpellEffect") {
        return None;
    }
    let objs = field(a, "subject").get("Objects")?;
    if kind(objs) != Some("One")
        || kind(args(objs)) != Some("EventSubject")
        || !null(a.get("until"))
    {
        return None;
    }
    match (field(t, "form").str()?, field(t, "operands").arr()?) {
        ("EntersWithACounter", [c]) => Some(super::counter::object_kind(c).map(|k| {
            Effect::SpellEntersWith(ObjRef::EventSubject, k, gx_ir::value::Value::Fixed(1))
        })),
        ("AddAbilityUntil", [ab, dur])
            if kind(ab) == Some("Ability")
                && kind(args(ab)) == Some("Keyword")
                && kind(dur) == Some("Duration") =>
        {
            let n = kind(args(args(ab))).unwrap_or("?");
            let Some(k) = gx_ir::keyword::Keyword::of(n) else {
                return Some(Err(format!("Keyword::{n}")));
            };
            let kw = match super::statics::grantable(k) {
                Ok(k) => k,
                Err(e) => return Some(Err(e)),
            };
            let Some(duration) = super::effects::clock(args(dur)) else {
                return Some(Err(shape("effect on an object duration")));
            };
            Some(Ok(Effect::Continuous(gx_ir::continuous::Continuous {
                on: gx_ir::effect::Recipient::Objects(ObjSet::One(ObjRef::EventSubject)),
                changes: vec![Change::GrantKeyword(kw)],
                duration,
            })))
        }
        _ => None,
    }
}

/// Expands any `EffectOn` with multiple `effects` in `ins` into one `EffectOn` per effect.
pub(super) fn split_effects(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len());
    let mut changed = false;
    for x in ins {
        if let Some(es) = multi_effect_on(x) {
            changed = true;
            out.extend(es);
        } else {
            out.push(x.clone());
        }
    }
    changed.then_some(out)
}

/// If `x` is an `Effect(EffectOn)` with more than one entry in `effects`, returns one instruction per effect.
fn multi_effect_on(x: &Value) -> Option<Vec<Value>> {
    let op = args(x)
        .get("operation")
        .filter(|_| kind(x) == Some("Effect"))?;
    let a = (kind(op) == Some("EffectOn")).then(|| args(op))?;
    let es = a
        .get("effects")
        .and_then(Value::arr)
        .filter(|es| es.len() > 1)?;
    let one = |e: &Value| {
        let one_a = with(a, "effects", Value::Arr(vec![e.clone()]));
        node(
            "Effect",
            with(args(x), "operation", node("EffectOn", one_a)),
        )
    };
    Some(es.iter().map(one).collect())
}

/// "[Objects] phase out until this leaves the battlefield. Tap them as they phase in this way" (CR 610.4),
/// or `None`.
fn phased_tapped(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Vocabulary")
        || field(t, "family").str() != Some("PhasedOutEffect")
        || field(t, "form").str() != Some("TapAsPhasesIn")
    {
        return None;
    }
    let objects = field(a, "subject").get("Objects")?;
    if !super::effects::while_source(field(a, "until")) {
        return Some(Err(shape("effect on an object duration")));
    }
    let tap = !crate::toggle::on("phased-in-this-way-untapped");
    Some(super::filter::set(objects).map(|s| super::keyword_act::phase_out_until(s, tap)))
}

/// "Spells you cast this turn have cascade" (CR 611.2c, 702.85a), or `None`: the keyword triggers as each
/// is cast, so it is a trigger on every such cast of the turn, one for each time this is done.
fn cascades(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term")
        || field(t, "form").str() != Some("Cascade")
        || field(t, "family").str() != Some("SpellEffect")
    {
        return None;
    }
    let each = field(a, "subject").get("EachSpell")?;
    if field(a, "until").str() != Some("EndOfTurn") {
        return Some(Err(shape("effect on an object duration")));
    }
    Some(super::mech::kw3::cast_grant::cascade_this_turn(each))
}

/// The controller's next spell of a kind may be cast as though it had flash (CR 601.3e, 611.2a),
/// with optional riders (can't be countered, enters with a +1/+1 counter), or resolves into its
/// owner's hand instead of graveyard when cast from hand (CR 608.2n, 614.1a), or `None`.
fn next_flash(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = (kind(term) == Some("Term")).then(|| args(term))?;
    let said = (field(t, "family").str()?, field(t, "form").str()?);
    let subject = field(a, "subject");
    let (who, spells, rule) = match said {
        // CR 701.18b: a land of that kind is a card played too and uses the permission up, which the
        // rule of the next spell does not see.
        ("FuturePlayerEffect", "NextCardPlayedThisCanCanBePlayedAsThoughItHadFlash") => {
            return Some(Err(shape("next card played with flash")));
        }
        ("FuturePlayerEffect", "MayCastTheirNextSpellThisTurnAsThoughItHadFlash") => {
            let [f] = field(t, "operands").arr()? else {
                return None;
            };
            let p = subject.get("Players").filter(|p| kind(p) == Some("One"));
            (
                p.map(args),
                (kind(f) == Some("Filter")).then_some(args(f)),
                (false, false, false),
            )
        }
        ("FuturePlayerEffect", "MayCastTheirNextSpellThisTurnAsThoughItHadFlashWithEffects") => {
            let [f, list] = field(t, "operands").arr()? else {
                return None;
            };
            let riders = (kind(list) == Some("List")).then(|| args(list).arr())??;
            let Some((unc, plus)) = next_riders(riders) else {
                return Some(Err(shape("effect on an object")));
            };
            let p = subject.get("Players").filter(|p| kind(p) == Some("One"));
            (
                p.map(args),
                (kind(f) == Some("Filter")).then_some(args(f)),
                (unc, plus, false),
            )
        }
        ("SpellEffect", "MayCastAsThoughItHadFlash") => {
            let n = subject.get("NextSpell")?;
            let turn = matches!(n.get("this_turn"), Some(Value::Bool(true)));
            let anywhere = turn && null(n.get("from"));
            (
                n.get("caster"),
                n.get("spells").filter(|_| anywhere),
                (false, false, false),
            )
        }
        ("SpellEffect", "ResolvesIntoHandInsteadOfGraveyard") => {
            let n = subject.get("NextSpell")?;
            let turn = matches!(n.get("this_turn"), Some(Value::Bool(true)));
            let from_hand = turn && field(n, "from").str() == Some("Hand");
            (
                n.get("caster"),
                n.get("spells").filter(|_| from_hand),
                (false, false, true),
            )
        }
        _ => return None,
    };
    let yours = who.and_then(kind) == Some("AbilityController");
    let Some(spells) = spells.filter(|_| yours && null(a.get("until"))) else {
        return Some(Err(shape("effect on an object subject")));
    };
    Some(super::filter::filter(spells).map(|filter| {
        let (uncounterable, plus_one, from_hand_to_hand) = rule;
        if !uncounterable && !plus_one && !from_hand_to_hand {
            Effect::TurnRule(Rule::NextSpellFlash(filter))
        } else {
            Effect::TurnRule(Rule::NextSpell {
                filter,
                flash: !from_hand_to_hand,
                uncounterable,
                plus_one,
                from_hand_to_hand,
            })
        }
    }))
}

/// Riders on a next-spell-with-flash effect: `(can't be countered, enters with a +1/+1 counter)`.
fn next_riders(riders: &[Value]) -> Option<(bool, bool)> {
    let (mut unc, mut plus) = (false, false);
    for r in riders {
        let t = (kind(r) == Some("Term")).then(|| args(r))?;
        if field(t, "family").str() != Some("SpellEffect") {
            return None;
        }
        match (field(t, "form").str()?, field(t, "operands").arr()?) {
            ("CantBeCountered", []) => unc = true,
            ("EntersWithACounter", [c])
                if super::counter::object_kind(c).ok() == Some(gx_ir::effect::Counter::PlusOne) =>
            {
                plus = true;
            }
            _ => return None,
        }
    }
    (unc || plus).then_some((unc, plus))
}

/// What an object is or must do for a stated time, written as the continuous effect it is (CR 611.2,
/// 611.2c): "becomes white until end of turn", "attacks each combat if able until ...". `None` for an
/// `EffectOn` of anything else.
fn lasting(a: &Value) -> Option<Result<Effect, Refusal>> {
    let objects = field(a, "subject").get("Objects")?;
    let changes: Option<Vec<Value>> = field(a, "effects").arr()?.iter().map(state).collect();
    let made = Value::Obj(vec![
        (
            "affected".into(),
            Value::Obj(vec![("Objects".into(), objects.clone())]),
        ),
        ("changes".into(), Value::Arr(changes?)),
        ("duration".into(), field(a, "until").clone()),
        ("evaluation".into(), Value::Str("Snapshot".into())),
        ("source".into(), node("Source", Value::Null)),
    ]);
    let since = fields::mark();
    let e = super::effects::effect(&made).and_then(during);
    if e.is_ok() {
        let of = field(&made, "affected").get("Objects");
        for (x, y) in [(Some(objects), of), (a.get("until"), made.get("duration"))] {
            if let (Some(x), Some(y)) = (x, y) {
                fields::read_rewritten(since, x, y);
            }
        }
    }
    Some(e)
}

/// An effect that lasts until its target's controller's next combat phase ends is one for that phase alone:
/// the creature attacks "during its controller's next combat phase", not in one that comes before (CR
/// 611.2a). Only a requirement to attack is read so.
fn during(e: Effect) -> Result<Effect, Refusal> {
    let Effect::Continuous(mut c) = e else {
        return Ok(e);
    };
    if c.duration == Duration::EndOfItsNextCombat {
        let one = Change::Rule(Box::new(Rule::MustAttack));
        if c.changes != [one] {
            return Err("Duration::UntilNext".into());
        }
        c.changes = vec![Change::Rule(Box::new(Rule::MustAttackThatCombat))];
    }
    Ok(Effect::Continuous(c))
}

/// The change of a continuous effect that the effect `v` of an `EffectOn` is, or `None`.
fn state(v: &Value) -> Option<Value> {
    let a = args(v);
    let word = |s: &str| Value::Str(s.into());
    match (field(a, "family").str()?, field(a, "form").str()?) {
        // CR 105.3, 613.1e: it is of those colours and no other.
        ("SpellOrPermanentEffect", "SetColor") if kind(v) == Some("Term") => {
            let [list] = field(a, "operands").arr()? else {
                return None;
            };
            let l = args(list);
            let list = kind(list) == Some("Term")
                && field(l, "family").str() == Some("SettableColor")
                && field(l, "form").str() == Some("SimpleColorList");
            if !list {
                return None;
            }
            let colour = |c: &Value| {
                (kind(c) == Some("Vocabulary")
                    && field(args(c), "family").str() == Some("SimpleColor"))
                .then(|| field(args(c), "form").clone())
            };
            let colours: Option<Vec<_>> = field(l, "operands").arr()?.iter().map(colour).collect();
            Some(node(
                "Colors",
                Value::Obj(vec![
                    ("colors".into(), Value::Arr(colours?)),
                    ("mode".into(), word("Set")),
                ]),
            ))
        }
        // CR 508.1d.
        ("PermanentRule", "AttacksEachCombatIfAble") if kind(v) == Some("Vocabulary") => {
            let one = node("Constant", Value::Int(1));
            let combat = Value::Obj(vec![
                (
                    "action".into(),
                    Value::Obj(vec![("Attack".into(), word("Any"))]),
                ),
                ("amount".into(), Value::Obj(vec![("AtLeast".into(), one)])),
            ]);
            let rule = Value::Obj(vec![("RequireCombat".into(), combat)]);
            Some(node("Rule", rule))
        }
        _ => None,
    }
}

/// "Spells of a kind you cast this turn can't be countered" (CR 101.2, 611.2c): the rule it gives for
/// the turn, or `None` for an `EffectOn` of anything else.
fn shield(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [term] = field(a, "effects").arr()? else {
        return None;
    };
    let t = args(term);
    if kind(term) != Some("Term")
        || field(t, "form").str() != Some("CantBeCountered")
        || field(t, "family").str() != Some("SpellEffect")
    {
        return None;
    }
    let each = field(a, "subject").get("EachSpell")?;
    if field(a, "until").str() != Some("EndOfTurn") || kind(each) != Some("AllOf") {
        return Some(Err(shape("effect on an object duration")));
    }
    // Your own casts alone: exactly one term says so, and the rest say which spells.
    let (cast, rest): (Vec<&Value>, Vec<&Value>) = args(each)
        .arr()?
        .iter()
        .partition(|f| kind(f) == Some("Cast"));
    let yours = matches!(cast.as_slice(), [c] if null(args(c).get("from"))
        && args(c).get("by").and_then(kind) == Some("One")
        && args(c).get("by").map(args).and_then(kind) == Some("AbilityController"));
    let [spells] = rest.as_slice() else {
        return Some(Err(shape("effect on an object subject")));
    };
    if !yours {
        return Some(Err(shape("effect on an object subject")));
    }
    Some(
        super::filter::filter(spells)
            .map(|f| Effect::TurnRule(Rule::SpellsCantBeCountered(f, false))),
    )
}

/// The operation of an instruction.
fn operation(i: &Value) -> Option<&Value> {
    (kind(i) == Some("Effect")).then(|| field(args(i), "operation"))
}

/// `i`, the `EffectOn` it is, or the one a test for no suspend guards, with that test.
fn gives(i: &Value) -> Option<(&Value, Option<&Value>)> {
    let bare = |i: &'_ Value| {
        operation(i).is_some_and(|op| kind(op) == Some("EffectOn") && gain(args(op)).is_some())
    };
    if bare(i) {
        return Some((i, None));
    }
    let a = args(i);
    let [one] = a.get("then")?.get("instructions")?.arr()? else {
        return None;
    };
    let c = field(a, "condition");
    let not = field(args(c), "filter");
    let lacks = kind(i) == Some("If")
        && null(
            field(a, "otherwise")
                .get("instructions")
                .filter(|v| v.arr() != Some(&[])),
        )
        && kind(c) == Some("ObjectMatches")
        && kind(not) == Some("Not")
        && kind(args(not)) == Some("HasKeywordFamily")
        && args(args(not)).str() == Some("Suspend");
    (lacks && bare(one)).then(|| (one, Some(field(args(c), "object"))))
}

/// The result id of the move whose card `v` names: `Transition(After, r)`, alone or the one
/// object of `One`, or its first `Result` or `Query`.
pub(super) fn moved(v: &Value) -> Option<&Value> {
    let a = args(v);
    match kind(v)? {
        "One" => moved(a),
        "Query" if field(a, "index").int() == Some(0) => moved(field(a, "objects")),
        "Transition" if field(a, "phase").str() == Some("After") => a.get("result"),
        "Result" if field(a, "phase").str() == Some("After") => {
            (field(a, "index").int() == Some(0)).then(|| a.get("result"))?
        }
        _ => None,
    }
}

/// `Transition(After, r)`: what the move `r` made.
fn transition(r: &Value) -> Value {
    let t = Value::Obj(vec![
        ("phase".into(), Value::Str("After".into())),
        ("result".into(), r.clone()),
    ]);
    node("Transition", t)
}

/// `InZone(Exile, Transition(After, r))`.
pub(super) fn in_exile(r: &Value) -> Value {
    let a = Value::Obj(vec![
        ("objects".into(), transition(r)),
        ("zone".into(), Value::Str("Exile".into())),
    ]);
    node("InZone", a)
}

/// The body `ins` with its exile, counters and effects in the one form, each instruction with the
/// one it is written from; `None` when it is in that form or gives no card anything. The effects stand
/// last: nothing else of the body reads what the card gained (CR 608.2c).
fn plain(ins: &[Value]) -> Option<Vec<(Value, &Value)>> {
    if let Some(v) = nested(ins) {
        return Some(v);
    }
    let mut ids: Vec<&Value> = Vec::new();
    let (mut out, mut last) = (Vec::new(), Vec::new());
    for i in ins {
        let Some((one, test)) = gives(i) else {
            continue;
        };
        let op = operation(one)?;
        let subject = field(args(op), "subject").get("Objects")?;
        let whose = moved(subject);
        // The guard must ask about the card that gains it.
        let same = |o| match whose {
            Some(r) => moved(o) == Some(r),
            None => kind(subject) == Some("One") && args(subject) == o,
        };
        if !test.is_none_or(same) {
            return None;
        }
        let Some(r) = whose else {
            last.push((one.clone(), one));
            continue;
        };
        ids.push(r);
        let subject = Value::Obj(vec![("Objects".into(), in_exile(r))]);
        let op = with(op, "args", with(args(op), "subject", subject));
        last.push((with(one, "args", with(args(one), "operation", op)), one));
    }
    if last.is_empty() {
        return None;
    }
    for i in ins.iter().filter(|i| gives(i).is_none()) {
        let Some((op, r, held)) = exile(i).filter(|(_, r, _)| ids.contains(r)) else {
            out.push((counters(i, &ids).unwrap_or_else(|| i.clone()), i));
            continue;
        };
        let to = field(field(args(op), "destination"), "Exile");
        let bare = with(field(to, "arrival"), "counters", Value::Arr(Vec::new()));
        let to = Value::Obj(vec![("Exile".into(), with(to, "arrival", bare))]);
        let op = with(op, "args", with(args(op), "destination", to));
        out.push((with(i, "args", with(args(i), "operation", op)), i));
        for h in held {
            let Some([k, n]) = h.arr() else {
                return None;
            };
            out.push((put(k, &its_number(n, r), r), i));
        }
    }
    out.append(&mut last);
    // A body in the one form already is the copy being lowered.
    let same = out.len() == ins.len() && out.iter().zip(ins).all(|((c, _), i)| c == i);
    (!same).then_some(out)
}

/// `ins` with what the exiled cards gain inside the "may" that exiles each (CR 608.2c): a card nobody chose to
/// exile gains nothing, and no instruction between the two reads what a card gained. `None` when some
/// exile is no part of a "may".
fn nested(ins: &[Value]) -> Option<Vec<(Value, &Value)>> {
    let at = ins.iter().position(|i| gives(i).is_some())?;
    let (one, None) = gives(&ins[at])? else {
        return None;
    };
    let op = operation(one)?;
    let mut ids = made_there(field(args(op), "subject").get("Objects")?)?;
    let mut out = Vec::new();
    for (k, i) in ins.iter().enumerate().filter(|(k, _)| *k != at) {
        let body = field(args(i), "body");
        let steps = field(body, "instructions").arr().unwrap_or(&[]);
        let its = |r: &&Value| steps.iter().any(|x| exile(x).is_some_and(|e| e.1 == *r));
        let Some(r) = ids
            .iter()
            .position(its)
            .filter(|_| k < at && kind(i) == Some("Optional"))
        else {
            out.push((i.clone(), i));
            continue;
        };
        let subject = Value::Obj(vec![("Objects".into(), transition(ids.remove(r)))]);
        let op = with(op, "args", with(args(op), "subject", subject));
        let mut all = steps.to_vec();
        all.push(with(one, "args", with(args(one), "operation", op)));
        let all = plain(&all)?.into_iter().map(|(new, _)| new).collect();
        let body = with(body, "instructions", Value::Arr(all));
        out.push((with(i, "args", with(args(i), "body", body)), i));
    }
    ids.is_empty().then_some(out)
}

/// The results of the moves whose cards `v` names: one, or those in exile that have no suspend.
fn made_there(v: &Value) -> Option<Vec<&Value>> {
    if let Some(r) = moved(v) {
        return Some(vec![r]);
    }
    let there = field(args(v), "objects");
    let not = field(args(v), "filter");
    let lack = kind(v) == Some("Matching")
        && kind(not) == Some("Not")
        && kind(args(not)) == Some("HasKeywordFamily")
        && args(args(not)).str() == Some("Suspend")
        && kind(there) == Some("InZone")
        && field(args(there), "zone").str() == Some("Exile");
    let all = field(args(there), "objects");
    (args(all)
        .arr()
        .filter(|_| lack && kind(all) == Some("Union"))?
        .iter())
    .map(moved)
    .collect()
}

/// The number `n` of counters on the card the move `r` exiled: "its mana value" is that card's.
fn its_number(n: &Value, r: &Value) -> Value {
    let a = args(n);
    let of = field(a, "measure").get("Of");
    let its = kind(n) == Some("Earlier")
        && field(a, "what").str() == Some("It")
        && ["by", "filter", "result"].iter().all(|k| null(a.get(k)));
    let Some(of) = of.filter(|_| its) else {
        return n.clone();
    };
    // Wrong lowering (scenario mutant): one counter, whatever the card.
    if crate::toggle::on("mana-value-counters-read-one") {
        return node("Constant", Value::Int(1));
    }
    let total = Value::Obj(vec![("Total".into(), of.clone())]);
    let a = with(&with(a, "measure", total), "result", r.clone());
    node("Earlier", with(&a, "what", Value::Str("Exiled".into())))
}

/// The move to exile `i` is, its result and the counters its card arrives with.
fn exile(i: &Value) -> Option<(&Value, &Value, &[Value])> {
    let op = operation(i).filter(|op| kind(op) == Some("Move"))?;
    let to = field(field(args(op), "destination"), "Exile");
    let held = field(field(to, "arrival"), "counters").arr()?;
    // The result is read of such a move only: any other body's stays its own reader's.
    exiles(args(op)).then(|| (op, field(args(i), "result"), held))
}

/// The instruction that puts `n` counters of the kind `k` on the card the move `r` exiled.
fn put(k: &Value, n: &Value, r: &Value) -> Value {
    let one = Value::Obj(vec![
        ("amount".into(), n.clone()),
        ("kind".into(), k.clone()),
        ("recipients".into(), node("Objects", in_exile(r))),
        ("selection".into(), Value::Null),
    ]);
    let a = Value::Obj(vec![("placements".into(), Value::Arr(vec![one]))]);
    let i = Value::Obj(vec![
        ("operation".into(), node("PutCounters", a)),
        ("result".into(), Value::Int(i64::from(u32::MAX))),
    ]);
    node("Effect", i)
}

/// `i` with its counters on the exiled card, when it puts them on what one of the moves `ids` made.
fn counters(i: &Value, ids: &[&Value]) -> Option<Value> {
    let op = operation(i).filter(|op| kind(op) == Some("PutCounters"))?;
    let [p] = field(args(op), "placements").arr()? else {
        return None;
    };
    let on = field(p, "recipients");
    let r = moved(args(on)).filter(|r| kind(on) == Some("Objects") && ids.contains(r))?;
    let p = with(p, "recipients", node("Objects", in_exile(r)));
    let op = with(
        op,
        "args",
        with(args(op), "placements", Value::Arr(vec![p])),
    );
    Some(with(i, "args", with(args(i), "operation", op)))
}

/// An ability whose body exiles a card and gives it something there, lowered from a copy in the
/// one form ([`plain`]).
pub fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        return ability(field(x, "ability"));
    }
    let body = x.get("body")?;
    let ins = body.get("instructions")?.arr()?;
    let looked = super::player_rule::looked::alone(a, ins);
    let said = looked.as_deref().unwrap_or(ins);
    // A look in the form is all there may be to say.
    let as_said = || said.iter().map(|i| (i.clone(), i)).collect();
    let form = plain(said).or_else(|| looked.is_some().then(as_said))?;
    let (new, from): (Vec<Value>, Vec<&Value>) = form.into_iter().unzip();
    let body = with(body, "instructions", Value::Arr(new));
    let copy = with(a, "args", with(x, "body", body));
    let since = fields::mark();
    let r = lower(&copy);
    fields::read_rewritten(since, a, &copy);
    let new = field(field(args(&copy), "body"), "instructions");
    for (i, c) in from.iter().zip(new.arr().unwrap_or(&[])) {
        fields::read_rewritten(since, i, c);
    }
    if looked.is_some() {
        let own = |c: &Value| said.iter().position(|i| std::ptr::eq(i, c));
        for (i, c) in from.iter().zip(new.arr().unwrap_or(&[])) {
            if let Some(i) = own(i).and_then(|k| ins.get(k)) {
                fields::read_rewritten(since, i, c);
            }
        }
    }
    if r.is_ok() {
        ins.iter().for_each(credit);
        for (i, _) in ins.iter().zip(said).filter(|(i, c)| i != c) {
            fields::consume(
                i,
                "CR 406.3: the cards the move exiled, for as long as they stay",
            );
        }
    }
    Some(r)
}

/// Credits the members of `i` that the one form says another way.
fn credit(i: &Value) {
    const WHY: &str = "CR 702.62a: the card in exile, its counters and the test of what it has";
    if kind(i) == Some("Optional") {
        let steps = field(field(args(i), "body"), "instructions").arr();
        steps.unwrap_or(&[]).iter().for_each(credit);
        return;
    }
    if let Some((one, test)) = gives(i) {
        if test.is_some() {
            for k in ["condition", "otherwise"] {
                fields::consume(field(args(i), k), WHY);
            }
        }
        let op = field(args(one), "operation");
        fields::consume(field(args(op), "subject"), WHY);
    } else if let Some((_, _, held)) = exile(i) {
        held.iter().for_each(|h| fields::consume(h, WHY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn set_color_effect(operand_kind: &str) -> Value {
        let s = format!(
            r#"{{"subject":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
                "effects":[{{"kind":"Term","args":{{"family":"SpellOrPermanentEffect","form":"SetColor",
                "operands":[{{"kind":"Term","args":{{"family":"SettableColor","form":"SimpleColorList",
                "operands":[{{"kind":"{operand_kind}","args":{{"family":"SimpleColor","form":"White"}}}}]}}}}]}}}}],
                "until":"EndOfTurn"}}"#
        );
        parse(s.as_bytes()).expect("valid json")
    }

    #[test]
    fn set_color_refuses_unknown_operand_kind() {
        assert!(effect(&set_color_effect("Vocabulary")).is_ok());
        assert!(effect(&set_color_effect("NoSuchKind")).is_err());
    }
}
