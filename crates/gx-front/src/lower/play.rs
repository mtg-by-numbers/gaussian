//! `gx-front::lower::play`: oracle-grammar `Operation::PlayCards` lowered to
//! `gx-ir::play::PlayCards` (CR 608.2g, 118.9).
//!
//! Lowered: casting spells from a card set without paying their mana costs
//! (`action: CastSpell`, `actor: One(AbilityController)`, terms of `cost: Free`
//! and `into_exile` alone, `count: Exactly(Constant 1)` or `AnyNumber`
//! ([`ANY`]: one at a time, the caster's choice each time, CR 608.2g, 107.1c), `cards`
//! lowered by [`super::filter::set`], narrowed by the term `cast_filter`); and
//! playing the one card a hideaway hid (`action: Either`, [`hidden`]). Any
//! other arrangement refuses by shape.
//!
//! Schema 239 folded `PlayWith` into `PlayCards` and the `PlayPermissionWith`
//! rules into `PlayPermission`: [`plain_terms`] and [`bare`] answer for the
//! shapes that were the plain operation and the bare rule, so what read those
//! reads the same cards.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::and;
use super::lanes::m1_thisway::with;
use super::mana::field;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantPrice, KEPT, Pick, Share};
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_ir::play::PlayCards;
use gx_ir::value::Value as Num;

/// `PlayCards::count` for "any number of" them (CR 107.1c, 608.2g); the
/// compiler casts them with `CAST`'s any-number flag.
pub const ANY: u8 = u8::MAX;

/// The `cost` and `into_exile` of a `PlayCards` `a` whose `terms` name
/// nothing else and that has no `group`: every other term at its default
/// (null, false or empty). `None` is the operation that was `PlayWith`.
pub(crate) fn plain_terms(a: &Value) -> Option<(&Value, &Value)> {
    terms_beside(a, None)
}

/// [`plain_terms`] of an operation that may have the term `beside` too.
fn terms_beside<'a>(a: &'a Value, beside: Option<&str>) -> Option<(&'a Value, &'a Value)> {
    let terms = a.get("terms")?.obj()?;
    let inert = |v: &Value| {
        v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty)
    };
    let plain = null(a.get("group"))
        && terms.iter().all(|(k, v)| {
            k == "cost" || k == "into_exile" || k == "spend_as" || Some(&**k) == beside || inert(v)
        });
    let get = |k: &str| terms.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    plain.then(|| get("cost").zip(get("into_exile")))?
}

/// Credits every term of the `PlayCards` `a` once a lowering took its
/// [`plain_terms`]: `cost` and `into_exile` the caller tested, each other term
/// held at its default (no flash permission, no look, CR 608.2g).
pub(crate) fn read_terms(a: &Value) {
    let terms = a.get("terms").unwrap_or(&Value::Null);
    for (k, _) in terms.obj().unwrap_or(&[]) {
        // A lane may hand over a rewritten copy: `get` credits the member of the original.
        let _ = terms.get(k);
    }
}

/// Whether the `PlayerRule::PlayPermission` payload `p` carries no terms, no
/// cast effects and no counter payment: the rule that was the bare
/// `PlayPermission`.
pub(crate) fn bare(p: &Value) -> bool {
    ["terms", "cast_effects", "counter_payment"]
        .iter()
        .all(|k| null(p.get(k)))
}

/// Whether `PlayCards` `a` is the free play of the one card exiled with the source (CR 702.75a,
/// 607.2a, 305.3): the card a hideaway hid, a land or a spell.
pub(super) fn hidden(a: &Value) -> bool {
    let at = |k: &str| a.get(k).unwrap_or(&Value::Null);
    let (actor, cards) = (at("actor"), at("cards"));
    let q = args(args(cards));
    let one = at("count").get("Exactly");
    let free = |(cost, exile): (&Value, &Value)| {
        cost.str() == Some("Free") && exile == &Value::Bool(false)
    };
    plain_terms(a).is_some_and(free)
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
        && one.is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1))
        && kind(cards) == Some("One")
        && kind(args(cards)) == Some("Query")
        && q.get("index").and_then(Value::int) == Some(0)
        && q.get("objects").is_some_and(super::filter::is_linked)
}

/// Whether the cast of `PlayCards` `a` is free (CR 118.9), else at its cost, whether the spell
/// is exiled instead of being put into a graveyard (CR 614.1a) if it is one of some, and whether
/// mana of any type may be spent to cast it (CR 609.4b); any other term is refused.
pub(super) fn terms(a: &Value) -> Result<(bool, Option<Filter>, bool), Refusal> {
    match priced(a, plain_terms(a))? {
        (GrantPrice::Instead(_), ..) => Err(shape("play cards cost")),
        (cost, into_exile, any_type) => Ok((cost == GrantPrice::Free, into_exile, any_type)),
    }
}

/// [`terms`] of the `cost` and `into_exile` of `plain`, those of `a`.
fn priced(
    a: &Value,
    plain: Option<(&Value, &Value)>,
) -> Result<(GrantPrice, Option<Filter>, bool), Refusal> {
    let Some((cost, into_exile)) = plain else {
        return Err(shape("play cards terms"));
    };
    let price = match cost.str() {
        Some("Free") => GrantPrice::Free,
        Some("Normal") => GrantPrice::Own,
        Some(_) => return Err(shape("play cards cost")),
        None => GrantPrice::Instead(Box::new(super::player_rule::permit::given_cost(cost)?)),
    };
    let spend = a.get("terms").and_then(|t| t.get("spend_as"));
    let any_mana_type = match spend.and_then(Value::str) {
        None if null(spend) => false,
        Some("AnyType") if price != GrantPrice::Free => true,
        _ => return Err(shape("play cards terms")),
    };
    if let Some(f) = a.get(EXILED) {
        return Ok((price, Some(super::filter::filter(f)?), any_mana_type));
    }
    match into_exile {
        Value::Bool(exiled) => Ok((price, exiled.then_some(Filter::Any), any_mana_type)),
        _ => Err(shape("play cards into exile")),
    }
}

/// The member of a `PlayCards` that [`of_copies`] adds: how many copies of each card.
const COPIES: &str = "copies";

/// The member of a `PlayCards` that [`of_copies`] adds: which of the spells it casts are exiled instead of
/// being put into a graveyard, where an instruction of its own says it (CR 614.1a).
const EXILED: &str = "exiled";

/// How many copies of each card of the `PlayCards` `a` are cast in place of the cards (CR 707.12);
/// `None` when the cards themselves are.
pub(super) fn times(a: &Value) -> Result<Option<gx_ir::value::Value>, Refusal> {
    a.get(COPIES).map(super::filter::number).transpose()
}

/// "Copy that card. You may cast the copy" (CR 707.12): the ability `a` lowered with each
/// `CopyCards` and the one cast of its copies joined into that `PlayCards`, over the cards copied,
/// whose [`COPIES`] member says how many of each. Nothing of the game can tell the copies made as
/// they are cast from copies made just before. `None` for an ability that copies no cards, or whose
/// copies something else reads too.
///
/// The instruction after a cast that has its spells of some kind exiled where they would go to a graveyard is
/// joined into it the same way ([`EXILED`]).
pub(super) fn of_copies(a: &Value) -> Option<Result<Ability, Refusal>> {
    let copy = joined(a)?;
    let since = crate::fields::mark();
    let mut lowered = super::ability::ability(&copy);
    if let Ok(ability) = &mut lowered {
        crate::fields::read_rewritten(since, a, &copy);
        read_joined(since, a, &copy);
        if joins_choose_one(a) {
            choose_one_copied(ability);
        }
    }
    Some(lowered)
}

/// The id of the card a "choose a card ... and copy it" copies.
const COPY_PICK_ID: u8 = KEPT + 61;

/// Whether the joined instruction copies cards of a shared set that the same ability just made
/// ("exile ten cards; choose an instant or sorcery card exiled this way and copy it"): the cast
/// copies one chosen card, not every card of the set (CR 707.10, 608.2d).
fn joins_choose_one(a: &Value) -> bool {
    let mut found = false;
    fn visit(v: &Value, found: &mut bool) {
        if kind(v) == Some("CopyCards")
            && args(v).get("objects").is_some_and(|o| {
                kind(o) == Some("Zone")
                    && args(o)
                        .get("scope")
                        .and_then(|sc| sc.get("Shared"))
                        .and_then(Value::str)
                        == Some("Exile")
                    && args(o)
                        .get("filter")
                        .is_some_and(|f| any_node(f, &|n| kind(n) == Some("InSet")))
            })
        {
            *found = true;
        }
        match v {
            Value::Obj(m) => m.iter().for_each(|(_, x)| visit(x, found)),
            Value::Arr(xs) => xs.iter().for_each(|x| visit(x, found)),
            _ => {}
        }
    }
    visit(a, &mut found);
    found
}

/// Replaces in `ability`'s effect lists a cast of copies of a moved set with a pick of one card of
/// that set followed by the cast of that card's copies (CR 608.2d, 707.10). The pick is outside
/// the "you may" that guards the cast: the choice is not optional, only the casting is.
fn choose_one_copied(ability: &mut Ability) {
    fn pick_of(p: &mut PlayCards) -> Option<Effect> {
        if p.copies.is_none() || !matches!(p.set, ObjSet::MovedWhere(k, _) if k < KEPT) {
            return None;
        }
        let pick = Effect::Pick(Box::new(Pick {
            by: p.by,
            from: p.set.clone(),
            also: Vec::new(),
            share: Share::Apart,
            whole: None,
            n: Some(Num::Fixed(1)),
            up_to: false,
            at_random: false,
            rule: None,
            keep: COPY_PICK_ID,
            rest: None,
            each: None,
            pile: false,
            votes: false,
        }));
        p.set = ObjSet::Moved(COPY_PICK_ID);
        Some(pick)
    }
    fn walk(effects: &mut Vec<Effect>) {
        let mut out = Vec::with_capacity(effects.len());
        for mut e in effects.drain(..) {
            if let Effect::If {
                then, otherwise, ..
            } = &mut e
            {
                walk(then);
                walk(otherwise);
                out.push(e);
                continue;
            }
            let hoist = match &mut e {
                Effect::PlayCards(p) => pick_of(p),
                Effect::May(v) | Effect::MayOnceEachTurn(v) | Effect::MayBy(_, v) => {
                    let mut pick = None;
                    for step in v.iter_mut() {
                        if let Effect::PlayCards(p) = step {
                            pick = pick_of(p);
                        }
                    }
                    pick
                }
                _ => None,
            };
            if let Some(pick) = hoist {
                out.push(pick);
            }
            out.push(e);
        }
        *effects = out;
    }
    match ability {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => walk(&mut b.effects),
        _ => {}
    }
}

/// Whether instruction `x` makes copies of cards.
fn copies_cards(x: &Value) -> bool {
    kind(x) == Some("Effect") && kind(field(args(x), "operation")) == Some("CopyCards")
}

/// Whether instruction `x` replaces where a spell goes from the stack.
fn moves_spells(x: &Value) -> bool {
    let op = field(args(x), "operation");
    let moves = field(args(op), "event").get("ZoneChange");
    kind(x) == Some("Effect")
        && kind(op) == Some("CreateReplacement")
        && moves.is_some_and(|z| field(z, "from").str() == Some("Stack"))
}

/// Whether instruction `x` is an optional `PayCost` whose single action copies cards by you
/// (`"You may copy ..."`), returning its payment result id, the result id of the copies and the
/// `CopyCards` arguments.
fn may_copy_cards(x: &Value) -> Option<(i64, i64, &Value)> {
    let a = args(x);
    let op = field(a, "operation");
    if kind(x) != Some("Effect") || kind(op) != Some("PayCost") {
        return None;
    }
    let pa = args(op);
    if pa.get("optional") != Some(&Value::Bool(true))
        || kind(field(pa, "player")) != Some("AbilityController")
    {
        return None;
    }
    let [part] = field(field(pa, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    if kind(field(act, "player")) != Some("AbilityController") {
        return None;
    }
    let [inner] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    if !copies_cards(inner) {
        return None;
    }
    let made = args(inner);
    let (copy, n) = (args(field(made, "operation")), field(made, "result").int()?);
    let who = field(copy, "actor");
    if kind(who) != Some("One") || kind(args(who)) != Some("AbilityController") {
        return None;
    }
    Some((field(a, "result").int()?, n, copy))
}

/// Whether [`join`] may take instruction `x` out of its list.
fn joins(x: &Value) -> bool {
    copies_cards(x) || may_copy_cards(x).is_some() || moves_spells(x)
}

/// `v` with the first instruction list in it that copies cards, or says where a spell it casts goes, joined
/// ([`join`]).
fn joined(v: &Value) -> Option<Value> {
    match v {
        Value::Arr(xs) if xs.iter().any(joins) => join(xs).map(Value::Arr),
        Value::Arr(xs) => {
            let (i, new) = xs
                .iter()
                .enumerate()
                .find_map(|(i, x)| Some((i, joined(x)?)))?;
            let mut out = xs.clone();
            *out.get_mut(i)? = new;
            Some(Value::Arr(out))
        }
        Value::Obj(m) => {
            let (i, new) = m
                .iter()
                .enumerate()
                .find_map(|(i, (_, x))| Some((i, joined(x)?)))?;
            let mut out = m.clone();
            out.get_mut(i)?.1 = new;
            Some(Value::Obj(out))
        }
        _ => None,
    }
}

/// Credits the members of the list that [`joined`] made one shorter in `old`, as read in `new`.
fn read_joined(since: crate::fields::Mark, old: &Value, new: &Value) {
    match (old, new) {
        (Value::Arr(o), Value::Arr(n)) if o.len() == n.len() + 1 => {
            let j = o.iter().position(joins).unwrap_or(0);
            for (i, x) in o.iter().enumerate() {
                match n.get(i - usize::from(i > j)) {
                    Some(y) if i != j => crate::fields::read_rewritten(since, x, y),
                    _ => crate::fields::read(x),
                }
            }
        }
        (Value::Arr(o), Value::Arr(n)) => {
            o.iter().zip(n).for_each(|(x, y)| read_joined(since, x, y));
        }
        (Value::Obj(o), Value::Obj(n)) => {
            o.iter()
                .zip(n)
                .for_each(|(x, y)| read_joined(since, &x.1, &y.1));
        }
        _ => {}
    }
}

/// The instructions `ins` without their first `CopyCards` by "you", when the only reader of its
/// copies is a cast in the instruction after it.
fn join(ins: &[Value]) -> Option<Vec<Value>> {
    let j = ins.iter().position(joins)?;
    if moves_spells(ins.get(j)?) {
        return exile_joined(ins, j);
    }
    if let Some((r, n, copy)) = may_copy_cards(ins.get(j)?) {
        // No instruction but the cast may read the copies: they are not made on their own.
        return may_copy_joined(ins, j, r, copy)
            .filter(|out| !out.iter().any(|x| reads_copies(x, n)));
    }
    let made = args(ins.get(j)?);
    let (copy, n) = (args(field(made, "operation")), field(made, "result").int()?);
    let who = field(copy, "actor");
    if kind(who) != Some("One") || kind(args(who)) != Some("AbilityController") {
        return None;
    }
    let mut left = 0;
    let mut out = ins.to_vec();
    out.remove(j);
    let cast = out.get_mut(j)?;
    *cast = cast_of(cast, n, copy, &mut left);
    (left == 1 && !out.iter().any(|x| reads_copies(x, n))).then_some(out)
}

/// Whether something in `x` reads the copies that result `n` made.
fn reads_copies(x: &Value, n: i64) -> bool {
    any_node(x, &|v| {
        kind(v) == Some("Copies") && args(v).int() == Some(n)
    })
}

/// The instructions `ins` with an optional `PayCost(CopyCards)` at `j` and its following
/// `If(PaymentChosen(r), Optional(PlayCards(Earlier(CopiedSpell))))` joined into one optional
/// `PlayCards` over the linked exiled card(s) with `COPIES` set (CR 707.12, 608.2g).
fn may_copy_joined(ins: &[Value], j: usize, r: i64, copy: &Value) -> Option<Vec<Value>> {
    let branch = ins.get(j + 1)?;
    if kind(branch) != Some("If") {
        return None;
    }
    let ba = args(branch);
    let cond = field(ba, "condition");
    if kind(cond) != Some("PaymentChosen")
        || args(cond).int() != Some(r)
        || !field(field(ba, "otherwise"), "instructions")
            .arr()
            .is_some_and(<[_]>::is_empty)
    {
        return None;
    }
    let [opt] = field(field(ba, "then"), "instructions").arr()? else {
        return None;
    };
    if kind(opt) != Some("Optional")
        || kind(field(args(opt), "decider")) != Some("AbilityController")
    {
        return None;
    }
    let [cast] = field(field(args(opt), "body"), "instructions").arr()? else {
        return None;
    };
    let op = field(args(cast), "operation");
    if kind(cast) != Some("Effect") || kind(op) != Some("PlayCards") {
        return None;
    }
    let cards = field(args(op), "cards");
    if kind(cards) != Some("Earlier")
        || !null(args(cards).get("by"))
        || field(args(cards), "what").str() != Some("CopiedSpell")
    {
        return None;
    }
    let raw = field(copy, "objects");
    let linked = if kind(raw) == Some("One")
        && kind(args(raw)) == Some("Query")
        && args(args(raw)).get("index").and_then(Value::int) == Some(0)
    {
        field(args(args(raw)), "objects")
    } else {
        raw
    };
    if !super::filter::is_linked(linked) {
        return None;
    }
    let mut pa = with(args(op), "cards", linked.clone());
    // Wrong lowering (scenario mutant, CR 707.12): casts the exiled card itself instead of a copy.
    if !crate::toggle::on("copy-exiled-card-casts-original") {
        pa = with(&pa, COPIES, field(copy, "times").clone());
    }
    let new_cast = with(
        cast,
        "args",
        with(args(cast), "operation", with(op, "args", pa)),
    );
    let new_body = with(
        field(args(opt), "body"),
        "instructions",
        Value::Arr(vec![new_cast]),
    );
    let new_opt = with(opt, "args", with(args(opt), "body", new_body));
    let mut out = ins.to_vec();
    out.remove(j);
    *out.get_mut(j)? = new_opt;
    Some(out)
}

/// The instructions `ins` without `ins[j]`, which has the spell that the cast before it casts exiled instead of
/// being put into a graveyard, if it is one of some: that cast has them as its [`EXILED`].
fn exile_joined(ins: &[Value], j: usize) -> Option<Vec<Value>> {
    let inst = ins.get(j)?;
    let repl = (kind(inst) == Some("Effect"))
        .then(|| field(args(inst), "operation"))
        .filter(|o| kind(o) == Some("CreateReplacement"))?;
    let a = args(repl);
    let z = field(a, "event").get("ZoneChange")?;
    let [to] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let to_op = (kind(to) == Some("Effect"))
        .then(|| field(args(to), "operation"))
        .filter(|o| kind(o) == Some("ModifyEvent"))?;
    let exile = field(args(to_op), "change").get("SetDestination");
    // Neither the replacement nor the move it changes is named by what follows.
    let named = |x: &Value| {
        let n = field(args(x), "result").int();
        n.is_none_or(|n| ins.iter().any(|y| super::player_rule::top::mentions(y, n)))
    };
    if named(ins.get(j)?) || named(to) {
        return None;
    }
    let lasting = field(a, "duration").str() == Some("Indefinite")
        && field(a, "limit").str() == Some("UntilExpired")
        && field(z, "to").str() == Some("Graveyard")
        && exile.and_then(Value::str) == Some("Exile");
    let mut out = ins.to_vec();
    out.remove(j);
    let cast = out.get_mut(j.checked_sub(1)?)?;
    let (step, n) = (args(cast), field(args(cast), "result").int()?);
    let op = field(step, "operation");
    let of = field(z, "objects");
    let all = args(of).arr().filter(|_| kind(of) == Some("AllOf"))?;
    let those = |f: &Value| {
        let set = args(args(f));
        kind(f) == Some("InSet")
            && kind(args(f)) == Some("Transition")
            && field(set, "phase").str() == Some("After")
            && field(set, "result").int() == Some(n)
    };
    let rest: Vec<Value> = all.iter().filter(|f| !those(f)).cloned().collect();
    if !lasting
        || kind(op) != Some("PlayCards")
        || field(args(op), "action").str() != Some("CastSpell")
        || rest.len() + 1 != all.len()
    {
        return None;
    }
    let op = with(
        op,
        "args",
        with(args(op), EXILED, with(of, "args", Value::Arr(rest))),
    );
    *cast = with(cast, "args", with(step, "operation", op));
    Some(out)
}

/// Whether `is` holds for `v` or a node in it.
fn any_node(v: &Value, is: &dyn Fn(&Value) -> bool) -> bool {
    is(v)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| any_node(x, is)),
            Value::Arr(xs) => xs.iter().any(|x| any_node(x, is)),
            _ => false,
        }
}

/// `v` with each cast of the copies of result `n` made a cast over the cards of the `CopyCards`
/// arguments `copy`; `hits` counts them.
fn cast_of(v: &Value, n: i64, copy: &Value, hits: &mut usize) -> Value {
    if kind(v) == Some("PlayCards") {
        let cards = field(args(v), "cards");
        if kind(cards) == Some("Copies") && args(cards).int() == Some(n) {
            *hits += 1;
            crate::fields::read(cards);
            let over = with(args(v), "cards", field(copy, "objects").clone());
            return with(v, "args", with(&over, COPIES, field(copy, "times").clone()));
        }
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), cast_of(x, n, copy, hits)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| cast_of(x, n, copy, hits)).collect()),
        _ => v.clone(),
    }
}

/// The cards of `set` whose spell passes `f`: a permission that names a kind of spell is a test of
/// the cards it may be cast from, which the compiler asks of the face cast (CR 601.3e).
/// Returns `(set, spell_filter)`: sets that cannot carry a filter (`One`, `Top`) keep `f` in `spell_filter`.
pub(super) fn whose_spell(set: ObjSet, f: Filter) -> Result<(ObjSet, Option<Filter>), Refusal> {
    Ok(match set {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => (
            ObjSet::Zone {
                zone,
                players,
                filter: and(filter, f),
            },
            None,
        ),
        ObjSet::Moved(k) => (ObjSet::MovedWhere(k, Box::new(f)), None),
        ObjSet::MovedWhere(k, g) => (ObjSet::MovedWhere(k, Box::new(and(*g, f))), None),
        ObjSet::One(_) | ObjSet::Top(_) => (set, Some(f)),
        _ => return Err(shape("play cards terms")),
    })
}

/// Peels a `Matching { filter, objects }` around `cards` when `cast_filter` is not set:
/// the one shared reader for "cast it if it's a [filter] spell" (CR 601.3e, 608.2g).
pub(super) fn peel_matching<'a>(
    cards: &'a Value,
    cast_filter: Option<&'a Value>,
) -> (&'a Value, Option<&'a Value>) {
    if cast_filter.is_none()
        && kind(cards) == Some("Matching")
        && let Some(inner) = args(cards).get("objects")
        && let Some(f) = args(cards).get("filter")
    {
        // Wrong lowering (scenario mutant, CR 601.3e): drops the spell filter on Matching.
        if crate::toggle::on("play-matching-drops-filter") {
            crate::fields::consume(f, "CR 601.3e: wrong lowering drops Matching spell filter");
            return (inner, None);
        }
        return (inner, Some(f));
    }
    (cards, cast_filter)
}

/// Lowers the arguments of one `Operation::PlayCards` (CR 608.2g, 118.9).
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    let plays = match a.get("action").and_then(Value::str) {
        Some("CastSpell") => false,
        Some("Either") if hidden(a) => {
            read_terms(a);
            return Ok(Effect::PlayHidden { link: 0 });
        }
        Some("Either") => true,
        _ => return Err(shape("play cards action")),
    };
    let actor = a.get("actor").unwrap_or(&Value::Null);
    let by = (kind(actor) == Some("One"))
        .then(|| super::filter::player_ref(args(actor)).ok())
        .flatten()
        .ok_or_else(|| shape("play cards actor"))?;
    let (price, into_exile, any_mana_type) = priced(a, terms_beside(a, Some("cast_filter")))?;
    let free = price == GrantPrice::Free;
    let count = a.get("count").unwrap_or(&Value::Null);
    let any = count.str() == Some("AnyNumber");
    let up_to = count
        .get("UpTo")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int().filter(|n| (1..=4).contains(n)));
    if !any
        && up_to.is_none()
        && (count.is_null() || super::ability::count_one(count).ok() != Some(1))
    {
        return Err(shape("play cards count"));
    }
    let asked = a
        .get("terms")
        .and_then(|t| t.get("cast_filter"))
        .filter(|f| !null(Some(f)));
    let (cards_node, asked) = peel_matching(a.get("cards").unwrap_or(&Value::Null), asked);
    let set = cards_set(cards_node)?;
    let copies = times(a)?;
    // "You may play one of them": one of the cards exiled with the source, for nothing (CR 607.2a, 305.2).
    let one = !any && up_to.is_none_or(|n| n == 1) && by == gx_ir::filter::PlayerRef::You;
    let exiled = matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Exile,
            ..
        }
    );
    if plays && !(one && exiled && free && copies.is_none() && into_exile.is_none()) {
        return Err(shape("play cards action"));
    }
    let (set, spell_filter) = match asked {
        // The set of a cast of copies is the cards that are copied, all of them.
        Some(_) if copies.is_some() => return Err(shape("play copies terms")),
        Some(f) => whose_spell(set, super::filter::filter(f)?)?,
        None => (set, None),
    };
    let set = match set {
        // CR 903.3: "your commander" in the command zone, whose set names no owner.
        ObjSet::Zone {
            zone: Zone::Command,
            ..
        } => whose_spell(set, Filter::Owner(Relation::You))?.0,
        set => set,
    };
    read_terms(a);
    let eff = Effect::PlayCards(Box::new(PlayCards {
        set,
        copies,
        by,
        free,
        instead: match price {
            GrantPrice::Instead(c) => Some(*c),
            _ => None,
        },
        count: if any { ANY } else { up_to.unwrap_or(1) as u8 },
        into_exile,
        plays,
        any_mana_type,
        spell_filter,
    }));
    Ok(if up_to.is_some() {
        Effect::May(vec![eff])
    } else {
        eff
    })
}

/// The set of cards a `PlayCards` acts on: the shared set lowering, or a single
/// discarded card still in a graveyard (`One(Query(InZone(One(Discarded), Graveyard)))`,
/// CR 701.9a, 701.9c).
fn cards_set(cards: &Value) -> Result<ObjSet, Refusal> {
    match super::filter::set(cards) {
        Ok(s) => Ok(s),
        Err(e) => match super::filter::one_still_in(cards) {
            Some((one, "Graveyard"))
                if matches!(
                    super::filter::obj_ref(args(one)),
                    Ok(gx_ir::filter::ObjRef::EventSubject)
                ) =>
            {
                Ok(ObjSet::EventGroupWhere(Box::new(Filter::Zone(
                    Zone::Graveyard,
                ))))
            }
            _ => Err(e),
        },
    }
}
