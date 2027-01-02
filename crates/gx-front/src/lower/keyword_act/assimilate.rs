//! `gx-front::lower::keyword_act::assimilate`: "assimilate" (CR 701.72), written out as the
//! instructions it stands for before the ability is lowered.
//!
//! | `KeywordAction::Assimilate { object }` by "you" | Written out | CR |
//! |---|---|---|
//! | the object a card (a target card, or each of a chosen or exiled set of cards) | a `Move` of it onto the battlefield under your control with a +1/+1 counter, whose arrival says it is a Borg artifact creature | 701.72b |
//! | the object a target permanent | you gain control of it and it is a Borg artifact creature, with no end; a +1/+1 counter on it | 701.72a |
//!
//! It loses its other creature types and keeps every other type (CR 701.72a, 205.1b). What the words
//! of the action mean is said here once; the readers of a move, a choice and an effect take it from
//! there. An object whose kind the ability does not say refuses `shape:assimilate object`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, Value, args, field, is_you, kind, shape};
use crate::lower::lanes::m1_thisway::with;
use gx_ir::ability::Ability;

/// What an assimilated object is.
const IS: &str = r#"[{"kind":"Subtypes","args":{"Replace":{"Creature":["Borg"]}}},
{"kind":"AddCardType","args":"Artifact"},{"kind":"AddCardType","args":"Creature"}]"#;

/// The node the JSON text `s` is, with each `$` of it the next of `parts`.
fn node(s: &str, parts: &[&Value]) -> Value {
    fn put(v: &mut Value, parts: &mut std::slice::Iter<'_, &Value>) {
        match v {
            Value::Str(s) if s == "$" => *v = parts.next().map_or(Value::Null, |x| (*x).clone()),
            Value::Arr(xs) => xs.iter_mut().for_each(|x| put(x, parts)),
            Value::Obj(m) => m.iter_mut().for_each(|(_, x)| put(x, parts)),
            _ => {}
        }
    }
    let mut v = crate::json::parse(s.as_bytes()).unwrap_or(Value::Null);
    put(&mut v, &mut parts.iter());
    v
}

/// The battlefield under your control, entered with `counters` and `states`.
fn under_you(counters: &str, states: &str) -> Value {
    node(
        &format!(
            r#"{{"Battlefield":{{"arrival":{{"controller":null,"counters":{counters},
"states":{states},"tapped":false}},"controller":{{"Player":{{"kind":"AbilityController"}}}}}}}}"#
        ),
        &[],
    )
}

/// The battlefield under your control, as an assimilated card enters it (CR 701.72b).
fn destination() -> Value {
    // Wrong engine (scenario mutant, CR 701.72b): it enters without the counter.
    let counters = if crate::toggle::on("assimilate-without-counter") {
        "[]"
    } else {
        r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}]]"#
    };
    // Wrong engine (scenario mutant, CR 701.72b): it is what its card says and nothing more.
    let states = if crate::toggle::on("assimilate-keeps-types") {
        "[]".to_owned()
    } else {
        format!(r#"[{{"Changes":{IS}}}]"#)
    };
    under_you(counters, &states)
}

/// The cards of `objects` assimilated by the instruction with result `result`.
fn cards(objects: &Value, result: &Value) -> Value {
    node(
        r#"{"kind":"Effect","args":{"operation":{"kind":"Move","args":{"destination":"$","objects":"$","qualifiers":[]}},"result":"$"}}"#,
        &[&destination(), objects, result],
    )
}

/// The permanent `object` assimilated (CR 701.72a).
fn permanent(object: &Value, result: &Value) -> Vec<Value> {
    let mine = r#"{"kind":"SetController","args":{"kind":"AbilityController"}},"#;
    let is = IS.trim_start_matches('[');
    let changes = node(&format!("[{mine}{is}"), &[]);
    let effect = node(
        r#"{"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":"$"}},"changes":"$","duration":"Indefinite","evaluation":"Snapshot","source":{"kind":"Source"}}},"result":"$"}}"#,
        &[object, &changes, result],
    );
    let counter = node(
        r#"{"kind":"Effect","args":{"operation":{"kind":"PutCounters","args":{"placements":[{"amount":{"kind":"Constant","args":1},"kind":{"PowerToughness":[1,1]},"recipients":{"kind":"Objects","args":{"kind":"One","args":"$"}}}]}},"result":"$"}}"#,
        &[object, result],
    );
    vec![effect, counter]
}

/// Whether `is` holds for a node in `v`, and the first such node.
fn find<'a>(v: &'a Value, is: &dyn Fn(&Value) -> bool) -> Option<&'a Value> {
    if is(v) {
        return Some(v);
    }
    match v {
        Value::Obj(m) => m.iter().find_map(|(_, x)| find(x, is)),
        Value::Arr(xs) => xs.iter().find_map(|x| find(x, is)),
        _ => None,
    }
}

/// The arguments of an instruction that assimilates, with its `Assimilate`.
fn assimilates(x: &Value) -> Option<(&Value, &Value)> {
    let op = field(args(x), "operation");
    if kind(x) != Some("Effect") || kind(op) != Some("Keyword") {
        return None;
    }
    Some((args(op), field(args(op), "action").get("Assimilate")?))
}

/// The ability being written out: the whole of it, and the targets of the part one is in.
struct In<'a> {
    whole: &'a Value,
    targets: &'a Value,
}

impl<'a> In<'a> {
    /// The object of `a`, assimilated by you, when nothing else is said of it.
    fn object(a: &'a Value, act: &'a Value) -> Result<&'a Value, Refusal> {
        let keys = super::super::statics::check_keys;
        if keys(a, &["action", "actor"]).is_err() || keys(act, &["object"]).is_err() {
            return Err(shape("assimilate"));
        }
        if !is_you(field(a, "actor")) {
            return Err(shape("assimilate actor"));
        }
        Ok(field(act, "object"))
    }

    /// Whether target `object` of this part is a card, or `None` when it is no target.
    fn target_is_card(&self, object: &Value) -> Option<bool> {
        let slot = (kind(object) == Some("Target")).then(|| field(args(object), "slot").int())?;
        let is = |t: &&Value| field(t, "slot").int() == slot;
        let of = self.targets.arr()?.iter().find(is)?;
        match field(field(field(of, "kind"), "Object"), "kind").str()? {
            "Card" => Some(true),
            "Permanent" => Some(false),
            _ => None,
        }
    }

    /// Whether the objects of a loop are cards outside the battlefield.
    fn are_cards(&self, set: &Value) -> bool {
        let a = args(set);
        match kind(set) {
            Some("InZone") => field(a, "zone").str().is_some_and(|z| z != "Battlefield"),
            Some("Zone") => field(a, "kind").str() == Some("Card"),
            Some("Selected") => find(self.whole, &|v| chooses(v) == a.int() && a.int().is_some())
                .is_some_and(|c| {
                    self.are_cards(field(args(field(args(c), "operation")), "objects"))
                }),
            _ => false,
        }
    }

    /// Instruction `x` written out, when it is one that assimilates or a loop of nothing else.
    fn instruction(&self, x: &'a Value) -> Option<Result<Vec<Value>, Refusal>> {
        let refuse = || Err(shape("assimilate object"));
        if let Some((a, act)) = assimilates(x) {
            let object = match Self::object(a, act) {
                Ok(o) => o,
                Err(e) => return Some(Err(e)),
            };
            let result = field(args(x), "result");
            return Some(match self.target_is_card(object) {
                Some(true) => {
                    let one = node(r#"{"kind":"One","args":"$"}"#, &[object]);
                    Ok(vec![cards(&one, result)])
                }
                Some(false) => Ok(permanent(object, result)),
                None => refuse(),
            });
        }
        let a = args(x);
        let [body] = field(field(a, "body"), "instructions").arr()? else {
            return None;
        };
        let (act, of) = assimilates(body).filter(|_| kind(x) == Some("ForEachObject"))?;
        Some((|| {
            let one = Self::object(act, of)?;
            let set = field(a, "objects");
            if kind(one) != Some("Bound")
                || args(one).int() != field(a, "binding").int()
                || !self.are_cards(set)
            {
                return refuse();
            }
            Ok(vec![cards(set, field(args(body), "result"))])
        })())
    }

    /// `v` with every such instruction in it written out; `None` when it has none.
    fn out(&self, v: &'a Value) -> Result<Option<Value>, Refusal> {
        match v {
            Value::Obj(m) => {
                let own = v.get("announcement").and_then(|a| a.get("targets"));
                let part = In {
                    whole: self.whole,
                    targets: own.unwrap_or(self.targets),
                };
                let mut new: Option<Vec<(String, Value)>> = None;
                for (i, (_, x)) in m.iter().enumerate() {
                    if let Some(y) = part.out(x)?
                        && let Some(at) = new.get_or_insert_with(|| m.clone()).get_mut(i)
                    {
                        at.1 = y;
                    }
                }
                Ok(new.map(Value::Obj).map(|v| self.offered(v)))
            }
            Value::Arr(xs) => {
                let (mut new, mut changed) = (Vec::new(), false);
                for x in xs {
                    match self.instruction(x) {
                        Some(r) => {
                            new.extend(r?);
                            changed = true;
                        }
                        None => match self.out(x)? {
                            Some(y) => {
                                new.push(y);
                                changed = true;
                            }
                            None => new.push(self.offered(x.clone())),
                        },
                    }
                }
                Ok(changed.then_some(Value::Arr(new)))
            }
            _ => Ok(None),
        }
    }

    /// Choice `x` of what is assimilated later, whose constraint names the plain put, with the put
    /// as it is written out (CR 608.2d): the same cards can go there.
    fn offered(&self, x: Value) -> Value {
        let Some(r) = chooses(&x) else {
            return x;
        };
        let later = |v: &Value| {
            kind(v) == Some("ForEachObject")
                && kind(field(args(v), "objects")) == Some("Selected")
                && args(field(args(v), "objects")).int() == Some(r)
                && find(v, &|n| assimilates(n).is_some()).is_some()
        };
        let a = args(&x).clone();
        let op = field(&a, "operation");
        let Some([one]) = field(args(op), "constraints").arr() else {
            return x;
        };
        let put = one.get("CanMoveTo").and_then(|to| to.get("destination"));
        if put != Some(&under_you("[]", "[]")) || find(self.whole, &later).is_none() {
            return x;
        }
        let limit = node(r#"[{"CanMoveTo":{"destination":"$"}}]"#, &[&destination()]);
        let op = with(op, "args", with(args(op), "constraints", limit));
        with(&x, "args", with(&a, "operation", op))
    }
}

/// The result of an instruction that chooses objects.
fn chooses(x: &Value) -> Option<i64> {
    let chooses = kind(field(args(x), "operation")) == Some("ChooseObjects");
    chooses.then(|| field(args(x), "result").int())?
}

/// Ability `a` lowered with what it assimilates written out; `None` for one that assimilates nothing.
pub(in crate::lower) fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    find(a, &|v| v.get("Assimilate").is_some())?;
    let all = In {
        whole: a,
        targets: &Value::Null,
    };
    Some(all.out(a).and_then(|new| {
        let copy = new.ok_or_else(|| shape("assimilate"))?;
        let since = crate::fields::mark();
        let out = crate::lower::ability::ability(&copy)?;
        credit(since, a, &copy);
        Ok(out)
    }))
}

/// Credits the members of `old` that `new`, which has it written out, was read by.
fn credit(since: crate::fields::Mark, old: &Value, new: &Value) {
    crate::fields::read_rewritten(since, old, new);
}
