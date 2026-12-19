//! Interaction template `repl-order-card`: `repl-order` played with real cards for its effects.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Real-card instances of
//! `repl-order` and `layer-order`". The lowered card only picks the card: one replacement member
//! of the family's kinds. The event, the number and whom the effect reaches are read from the
//! card's printed record, and the expected life is the `repl-order` fold over them, so a wrong
//! lowering fails a fact instead of being tested against itself.

use super::expand::{self, Bindings};
use super::face::{self, Corpus, Face, arr_at, at, int_at, str_at};
use super::interact::{Effect, combinations, fold, orders};
use super::{Case, Expansion};
use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::filter::{Filter, PlayerRef, PlayerSet, Relation};
use gx_front::ir::shield::DamageClass;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use std::collections::BTreeMap;

const TPL: &str = include_str!("../../templates/repl-order-card.tpl");
/// The event's amount before any effect applies.
const BASE: u32 = 2;
/// Starting life of every seat (`format duel`).
const LIFE: i64 = 20;
const LETTERS: [char; 2] = ['a', 'b'];

/// Whom a printed effect reaches, relative to its controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    You,
    Opponents,
    All,
}

/// What the printed record says one card does to an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Printed {
    /// Damage (else life gain).
    pub damage: bool,
    pub effect: Effect,
    /// Only a source its controller controls.
    pub yours: bool,
    pub to: To,
}

/// The shape class of a lowered card: its one replacement, a member of the family's kinds, and
/// that member's number, with plain filters (any source or the controller's, players all, you or
/// opponents, combat not required). A gated member (`OnYourTurn`, `When`) is no member.
pub fn class(l: &Lowered) -> Option<String> {
    let mut reps = l.card.abilities.iter().filter_map(|a| match a {
        Ability::Replacement(r) => Some(r),
        _ => None,
    });
    let (Some(r), None) = (reps.next(), reps.next()) else {
        return None;
    };
    let src = |s: &Filter| matches!(s, Filter::Any | Filter::Controller(Relation::You));
    let to = |p: &PlayerSet| {
        use PlayerSet::{All, One, Opponents};
        matches!(p, All | One(PlayerRef::You) | Opponents(PlayerRef::You))
    };
    let open = |k: &DamageClass| *k != DamageClass::Combat;
    Some(match r {
        Repl::GainLifePlus(n) => format!("gain-plus-{n}"),
        Repl::GainLifeTimes(n) => format!("gain-times-{n}"),
        Repl::DamageMultiply {
            sources,
            players,
            factor,
            ..
        } if src(sources) && to(players) => format!("damage-times-{factor}"),
        Repl::DamagePlus {
            sources,
            players,
            kind,
            amount,
            ..
        } if src(sources) && to(players) && open(kind) => format!("damage-plus-{amount}"),
        Repl::PreventDamageAmount {
            sources,
            players: Some(p),
            kind,
            amount,
            ..
        } if src(sources) && to(p) && open(kind) => format!("damage-prevent-{amount}"),
        _ => return None,
    })
}

/// `{"kind": "One", "args": {"kind": "AbilityController"}}`: the controller, "you".
fn is_you(v: &Value) -> bool {
    str_at(v, &["kind"]) == Some("One") && str_at(v, &["args", "kind"]) == Some("AbilityController")
}

/// A new amount over the event's: `Multiply` or `Add` of one constant and `EventAmount`.
fn amount(v: &Value) -> Option<Effect> {
    let [a, b] = arr_at(v, &["args"])? else {
        return None;
    };
    let event = |x: &Value| str_at(x, &["kind"]) == Some("EventAmount");
    let n = |x: &Value| (str_at(x, &["kind"]) == Some("Constant")).then(|| int_at(x, &["args"]))?;
    let n = if event(a) {
        n(b)
    } else if event(b) {
        n(a)
    } else {
        None
    };
    let n = u32::try_from(n?).ok().filter(|&n| n > 0)?;
    match str_at(v, &["kind"])? {
        "Multiply" => Some(Effect::Multiply(n)),
        "Add" => Some(Effect::Add(n)),
        _ => None,
    }
}

/// Reads the printed record: exactly one replacement, working on the battlefield, and besides it
/// only keywords, activated abilities and casting mechanics (nothing else that moves life). `None`
/// when the record says something this reader does not know: the card is refused and counted.
pub fn printed(f: &Face) -> Option<Printed> {
    let quiet = |k: &str| matches!(k, "Replacement" | "Keyword" | "Activated" | "Mechanic");
    let mut reps = f.abilities.iter().filter(|a| a.kind == "Replacement");
    let (Some(r), None) = (reps.next(), reps.next()) else {
        return None;
    };
    if !f.abilities.iter().all(|a| quiet(&a.kind)) {
        return None;
    }
    let v = &r.value;
    (str_at(v, &["active"]) == Some("Battlefield")).then_some(())?;
    let ops: Vec<&Value> = arr_at(v, &["body", "instructions"])?
        .iter()
        .map(|i| at(i, &["args", "operation"]))
        .collect::<Option<_>>()?;
    match at(v, &["event", "Player"]) {
        Some(ev) => gain(ev, &ops),
        None => damage(at(v, &["event", "Damage"])?, &ops),
    }
}

/// A life gain: the event is cancelled and the controller gains a new amount instead.
fn gain(ev: &Value, ops: &[&Value]) -> Option<Printed> {
    let [cancel, gain] = ops else {
        return None;
    };
    let ok = str_at(ev, &["event"]) == Some("GainLife")
        && is_you(ev.get("players")?)
        && str_at(cancel, &["args", "change"]) == Some("Cancel")
        && str_at(gain, &["kind"]) == Some("GainLife")
        && is_you(at(gain, &["args", "players"])?);
    let effect = amount(at(gain, &["args", "amount"])?)?;
    ok.then_some(Printed {
        damage: false,
        effect,
        yours: false,
        to: To::You,
    })
}

/// Whom a damage event's recipients reach among players, relative to the controller.
fn players_to(rec: &Value) -> Option<To> {
    let players = rec
        .get("Players")
        .or_else(|| at(rec, &["ObjectsAndPlayers", "players"]))?;
    let opp = str_at(players, &["args", "kind"]) == Some("AbilityController");
    match str_at(players, &["kind"])? {
        "All" => Some(To::All),
        "One" if is_you(players) => Some(To::You),
        "OpponentsOf" if opp => Some(To::Opponents),
        _ => None,
    }
}

/// A damage change: a new amount over the event's, or a prevention of up to a constant.
fn damage(ev: &Value, ops: &[&Value]) -> Option<Printed> {
    let open = matches!(str_at(ev, &["kind"]), Some("Any" | "Noncombat"))
        && str_at(ev, &["source_kind"]) == Some("Any");
    let src = ev.get("sources")?;
    let yours = match str_at(src, &["kind"])? {
        "Any" => false,
        "ControlledBy" if is_you(src.get("args")?) => true,
        _ => return None,
    };
    let to = players_to(ev.get("recipients")?)?;
    let [op] = ops else { return None };
    let change = at(op, &["args", "change"])?;
    let effect = match change.get("SetAmount") {
        Some(e) => amount(e)?,
        None => {
            let up = at(change, &["PreventDamage", "UpTo"])?;
            (str_at(up, &["kind"]) == Some("Constant")).then_some(())?;
            Effect::Prevent(u32::try_from(int_at(up, &["args"])?).ok()?)
        }
    };
    // The event's source is the active seat's, its recipient another seat: a source of yours
    // that only reaches you never meets it.
    let fits = open && !(yours && to == To::You);
    fits.then_some(Printed {
        damage: true,
        effect,
        yours,
        to,
    })
}

/// The seat that controls a card: the affected seat when the effect reaches its controller and
/// asks nothing of the source, else seat 1, which controls the source and is an opponent.
fn controller(p: &Printed, affected: usize) -> usize {
    match p.to {
        To::You => affected,
        To::All if !p.yours => affected,
        _ => 1,
    }
}

/// A real instant whose one spell ability deals a fixed amount of preventable damage to any one
/// target, read from its printed record: the damage event's source. Its amount and its mana.
pub fn dart(f: &Face) -> Option<(u32, String)> {
    let [sp] = f.abilities.as_slice() else {
        return None;
    };
    let one = |v: &Value| {
        str_at(v, &["Exactly", "kind"]) == Some("Constant")
            && int_at(v, &["Exactly", "args"]) == Some(1)
    };
    let [t] = arr_at(&sp.value, &["announcement", "targets"])? else {
        return None;
    };
    let [ins] = arr_at(&sp.value, &["body", "instructions"])? else {
        return None;
    };
    let op = at(ins, &["args", "operation"])?;
    let d = op.get("args")?;
    let ok = f.types == ["Instant"]
        && sp.kind == "Spell"
        && at(&sp.value, &["announcement", "modes"])?.is_null()
        && one(t.get("count")?)
        && str_at(t, &["kind"]) == Some("DamageRecipient")
        && str_at(t, &["filter", "kind"]) == Some("Any")
        && t.get("players")?.is_null()
        && str_at(op, &["kind"]) == Some("DealDamage")
        && str_at(d, &["amount", "kind"]) == Some("Constant")
        && str_at(d, &["recipients", "kind"]) == Some("Targets")
        && str_at(d, &["source", "kind"]) == Some("Source")
        && d.get("preventable")? == &Value::Bool(true)
        && d.get("rider")?.is_null()
        && arr_at(d, &["additional"])?.is_empty();
    let n = u32::try_from(int_at(d, &["amount", "args"])?)
        .ok()
        .filter(|&n| n > 0)?;
    let mana = expand::mana(&f.cost, 0).filter(|_| face::plain_syms(&f.cost, false))?;
    ok.then_some((n, mana))
}

/// The damage event's source: the first supported [`dart`] in Oracle-id order.
type Dart<'a> = (&'a Face, u32, String);

/// One case: two cards on one event, picked in `pick` order by the affected seat. A damage case
/// is `dart`'s damage to the affected seat; a life case is a gain of `BASE`.
fn case(
    pair: [&(&Face, Printed); 2],
    dart: Option<&Dart>,
    pick: &[usize],
    seats: usize,
    affected: usize,
) -> Option<Case> {
    let damage = pair[0].1.damage;
    let (mut defs, mut setup) = (Vec::new(), Vec::new());
    for (i, (f, p)) in pair.iter().enumerate() {
        let name = format!("Gen Card {}", LETTERS[i].to_ascii_uppercase());
        defs.push(format!("def \"{name}\" oracle {}", f.oracle_id));
        let who = controller(p, affected);
        setup.push(format!(
            "card p{who} battlefield \"{name}\" as @{}",
            LETTERS[i]
        ));
    }
    let (base, action) = if damage {
        // A spell, not an op: a resolving spell restarts after the pick through its frame.
        let (f, n, mana) = dart?;
        defs.push(format!("def \"Gen Dart\" oracle {}", f.oracle_id));
        setup.push("card p1 hand \"Gen Dart\" as @dart".into());
        setup.push(format!("mana p1 {mana}"));
        let mut a = vec![format!("p1 cast @dart target p{affected}")];
        // A round of passes from every seat resolves the top object (CR 117.4, 608.1): the spell
        // and one trigger for each card on the field that fires on casting a noncreature spell
        // (CR 603.2, 702.108a), counted from the printed keywords.
        let rounds = 1 + pair
            .iter()
            .filter(|(f, _)| f.has_keyword("Prowess"))
            .count();
        for _ in 0..rounds {
            a.extend((1..=seats).map(|s| format!("p{s} pass")));
        }
        (*n, a.join("\n"))
    } else {
        (BASE, format!("p1 op GAIN_LIFE p{affected} {BASE}"))
    };
    // Two effects wait and the amount is not 0: one pick is asked (CR 616.1).
    let picks = format!(
        "\n\n[expect]\ndecision p{affected} choose\n\n[actions]\np{affected} choose @{}",
        LETTERS[pick[0]]
    );
    let order: Vec<Effect> = pick.iter().map(|&i| pair[i].1.effect).collect();
    let x = fold(base, &order);
    let life = if damage {
        LIFE - i64::from(x)
    } else {
        LIFE + i64::from(x)
    };
    let mut facts = vec![format!("life p{affected} {life}")];
    facts.extend(
        (1..=seats)
            .filter(|&s| s != affected)
            .map(|s| format!("life p{s} {LIFE}")),
    );
    let head = |f: &Face| f.oracle_id.get(..8).unwrap_or(&f.oracle_id).to_string();
    let kind = if damage { "damage" } else { "gain-life" };
    let name = format!(
        "tpl-repl-order-card-{kind}-{}-{}-s{seats}-pick-{}",
        head(pair[0].0),
        head(pair[1].0),
        pick.iter().map(|&i| LETTERS[i]).collect::<String>()
    );
    let libs: Vec<String> = (1..=seats)
        .map(|s| format!("card p{s} library \"Filler Card\" x 8"))
        .collect();
    let b = Bindings::from([
        ("name", name),
        ("seats", seats.to_string()),
        ("kind", kind.into()),
        ("defs", defs.join("\n")),
        ("setup", setup.join("\n")),
        ("libs", libs.join("\n")),
        ("action", action),
        ("picks", picks),
        ("facts", facts.join("\n")),
    ]);
    Some(Case::new("repl-order-card", &b, TPL))
}

/// The `repl-order-card` expander. Cards whose printed record has a replacement are lowered
/// alone and classed by [`class`]; `expand::pick` keeps 3 per class that compile and whose
/// printed record [`printed`] reads. Each pair of kept cards of one event kind, in pick order,
/// is a group; each group is played at two seats (the affected seat 2) and four (seat 3), in
/// both pick orders. The first `expand::CAP` cases are kept.
pub fn expand_repl_order_card(corpus: &Corpus) -> Expansion {
    let classes: BTreeMap<&str, String> = corpus
        .faces
        .iter()
        .filter(|f| f.abilities.iter().any(|a| a.kind == "Replacement"))
        .filter_map(|f| Some((f.oracle_id.as_str(), class(&corpus.lowered(&f.oracle_id)?)?)))
        .collect();
    let p = expand::pick(
        corpus
            .faces
            .iter()
            .filter(|f| classes.contains_key(f.oracle_id.as_str())),
        |f| classes[f.oracle_id.as_str()].clone(),
        |f| printed(f).is_some() && corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let dart = corpus
        .faces
        .iter()
        .filter_map(|f| dart(f).map(|(n, m)| (f, n, m)))
        .find(|(f, ..)| corpus.supported(&f.oracle_id));
    let mut cases = Vec::new();
    for damage in [false, true] {
        let cards: Vec<(&Face, Printed)> = p
            .faces
            .iter()
            .filter_map(|f| Some((*f, printed(f)?)))
            .filter(|(_, p)| p.damage == damage)
            .collect();
        for ij in combinations(cards.len(), 2) {
            let pair = [&cards[ij[0]], &cards[ij[1]]];
            for (seats, affected) in [(2, 2), (4, 3)] {
                let made = orders(2).into_iter();
                cases.extend(made.filter_map(|o| case(pair, dart.as_ref(), &o, seats, affected)));
            }
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: p.unsupported,
    }
}
