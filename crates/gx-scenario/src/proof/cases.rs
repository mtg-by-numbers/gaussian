//! How a proof case is played: the choices, the cost, the questions, and the scenario text.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::board::{Board, LOYALTY, Stock, X, board, facts, setup, simple};
use super::cost::Cost;
use super::shape::UNREAD;
use super::text::{self, Kind, Target, Text};
use super::world::{Ask, Facts, Pick, Thing, World, Zone};
use crate::template::expand::Bindings;
use crate::template::face::{Face, Sym};
use crate::template::{Case, case_name};
use gx_front::json::Value;
use gx_front::lower::misread;
use std::collections::{BTreeMap, BTreeSet};

const TPL: &str = include_str!("../../templates/proof.tpl");

/// How the ability comes to be on the stack.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opener {
    Spell,
    Enters,
    /// The activation of the ability the engine lists at this place.
    Activated(usize),
    /// The activation of a mana ability.
    Mana,
}

/// What the engine must offer for a target word, and what not: players and objects.
fn shown(b: &Board, t: &Target, legal: &[Pick]) -> Vec<String> {
    let word = |p: Pick| {
        if legal.contains(&p) {
            "offered"
        } else {
            "not-offered"
        }
    };
    let mut see = vec![format!("decision p{} choose", b.c)];
    if matches!(t.kind, Kind::Player(_) | Kind::Any) {
        see.extend((1..=4).map(|s| format!("{} choose p{s}", word(Pick::Seat(s)))));
    }
    if t.kind != Kind::Player(super::text::Who::All) {
        // A blank card of a hand or library is no candidate of any word read here.
        let blank = |x: &Thing| x.zone == Zone::Stack || x.card == Facts::default();
        let things = b.world.things.iter().enumerate();
        let things = things.filter(|(_, x)| !blank(x));
        see.extend(things.map(|(k, x)| format!("{} target @{}", word(Pick::Thing(k)), x.tag)));
    }
    see
}

/// The choices of each target word, checked against the rules' own list as the engine asks.
fn choose(b: &mut Board, stock: &Stock<'_>, i: usize, words: &[Target]) -> Option<String> {
    let c = b.c;
    // Every word is stocked first: the cards must be there before the ability is on the stack.
    for t in words {
        b.stock_up(stock, t)?;
    }
    let mut out = String::new();
    for t in words {
        let legal = b.world.legal(t)?;
        let used: Vec<Pick> = b.world.picks.concat();
        let n = usize::try_from(t.max).ok()?.min(legal.len());
        (n as i64 >= t.min && n > 0).then_some(())?;
        // The source comes last: what an ability does to another object says more.
        let mut order: Vec<Pick> = (0..legal.len())
            .map(|k| legal[(k + i / 4) % legal.len()])
            .collect();
        order.sort_by_key(|p| (used.contains(p), *p == Pick::Thing(b.world.this)));
        let picks: Vec<Pick> = order.into_iter().take(n).collect();
        let see = shown(b, t, &legal);
        out.push_str(&format!("\n\n[expect]\n{}\n\n[actions]", see.join("\n")));
        for p in &picks {
            out.push_str(&match p {
                Pick::Seat(s) => format!("\np{c} choose target p{s}"),
                Pick::Thing(k) => format!("\np{c} choose target @{}", b.world.things[*k].tag),
            });
        }
        b.world.picks.push(picks);
    }
    Some(out)
}

/// How one case is played.
pub(super) struct Play<'a> {
    how: Opener,
    text: &'a Text,
    cost: Cost,
    /// The chosen modes, and whether more could have been chosen.
    form: (&'a [usize], bool),
    /// The text as each wrong reading has it (`misread::WRONG`), where it has one.
    wrong: [Option<Text>; 2],
}

/// A case, and which of the wrong readings would change a fact it states, by the model.
pub struct Shown {
    pub case: Case,
    pub tells: [bool; 2],
    /// A wrong reading of this very text would change no fact it states: it does not prove the
    /// card.
    pub blind: bool,
}

/// Whether the text `wrong` would be followed to other facts, questions or choices than the ones
/// of `end`, from the world `start` in which the choices of `t` are made.
fn differs(start: &World, t: &Text, wrong: &Text, end: &World) -> bool {
    let choices = |t: &Text| -> Vec<_> { t.targets.iter().map(|t| start.legal(t)).collect() };
    if choices(t) != choices(wrong) {
        return true;
    }
    let mut w = start.clone();
    let read = w.run(&wrong.ops).and_then(|()| w.settle());
    let seen = |w: &World| (facts(w, w.you), w.asks.clone());
    read.is_some() && seen(&w) != seen(end)
}

/// The words that start the case: the cast or the activation, with what is announced.
fn opening(p: &Play<'_>, c: usize, x: bool) -> String {
    let mut out = match p.how {
        Opener::Spell | Opener::Enters => format!("[actions]\np{c} cast @s"),
        Opener::Mana => String::new(),
        Opener::Activated(n) => format!("[actions]\np{c} activate @s ability {n}"),
    };
    for m in p.form.0 {
        out.push_str(&format!(" mode {m}"));
    }
    if p.form.1 {
        out.push_str(" mode done");
    }
    if x {
        out.push_str(&format!(" x {X}"));
    }
    // The half that pays each hybrid symbol is announced first (CR 601.2b): the one in the pool.
    let halves = p.cost.mana.iter().filter(|s| matches!(s, Sym::Hybrid(..)));
    halves.for_each(|_| out.push_str(&format!("\np{c} choose 0")));
    out
}

/// The `await` lines that name the tokens the case makes.
fn awaits(w: &World) -> Option<Vec<String>> {
    let made = w.things.iter().filter(|t| t.token);
    made.map(|t| {
        // A token is named by its size and a subtype, or by the subtype alone.
        let kind = (t.card.subtypes.iter())
            .find(|x| simple(x))
            .map_or("", String::as_str);
        let size = t.card.size.map(|(p, q)| format!("{p}/{q} "));
        let name = format!("{}{kind}", size.unwrap_or_default());
        let name = name.trim_end();
        (!name.is_empty()).then(|| format!("await @{} \"{name}\"", t.tag))
    })
    .collect()
}

/// Pays the parts of a cost that are not mana (CR 601.2h, 602.2b).
pub(super) fn pay(w: &mut World, cost: &Cost) -> Option<()> {
    w.things[0].tapped |= cost.tap;
    w.life[w.you] -= cost.life;
    if let Some(c) = w.things[0].counters.iter_mut().find(|c| c.0 == "loyalty") {
        c.1 += cost.loyalty;
        (c.1 > 0).then_some(())?;
    }
    if cost.sacrifice {
        (!w.picks.concat().contains(&Pick::Thing(0))).then_some(())?;
        w.put(0, Zone::Yard)?;
    }
    Some(())
}

/// The setup of a case: the board as it is before the card is played, and the mana for it.
fn before_it(b: &Board, f: &Face, how: Opener, mut costs: Vec<Sym>) -> Option<String> {
    let mut start = Board {
        world: b.world.clone(),
        ids: BTreeMap::new(),
        c: b.c,
        first: Vec::new(),
    };
    if !matches!(how, Opener::Activated(_)) {
        start.world.things[0].zone = Zone::Hand;
    }
    if !b.first.is_empty() {
        let quick = f.is("Instant") || matches!(how, Opener::Activated(_));
        quick.then_some(())?;
        costs.extend(b.first.iter().cloned());
    }
    setup(&start, &costs)
}

/// The actions of a case: the opening, the choices of targets, and the answers it asks for.
fn actions(b: &Board, p: &Play<'_>, x: bool, choices: &str) -> Option<String> {
    let (c, how, t) = (b.c, p.how, p.text);
    let mut body = opening(p, c, x);
    if !b.first.is_empty() {
        // A countered spell only: one that stays would resolve after this one.
        (!b.world.things.iter().any(|t| t.zone == Zone::Stack)).then_some(())?;
        body = body.replacen("\n", &format!("\np{c} cast @v\n"), 1);
    }
    let round = format!("\n{}", crate::template::pass_round(c));
    if how == Opener::Enters && !t.targets.is_empty() {
        body.push_str(&round);
    }
    body.push_str(choices);
    if b.world.asks.is_empty() {
        body.push_str(&format!("\np{c} pass-to p{c} empty"));
    } else {
        if how == Opener::Enters && t.targets.is_empty() {
            body.push_str(&round);
        }
        body.push_str(&round);
        body.push_str(&asked(&b.world.asks));
    }
    Some(body)
}

/// The case of `f` played by `p`.
fn case(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<Shown> {
    let mut b = board(stock, i, f);
    let (c, how, t) = (b.c, p.how, p.text);
    let mut costs = p.cost.mana.clone();
    let x = costs.contains(&Sym::X);
    if x {
        b.world.x = X;
    }
    costs.retain(|s| *s != Sym::Generic(0));
    // The board as it is when the ability asks for its targets.
    b.world.things[0].zone = if how == Opener::Spell {
        Zone::Stack
    } else {
        Zone::Field
    };
    if f.is("Planeswalker") {
        b.world.things[0].counters = vec![("loyalty".into(), LOYALTY)];
    }
    let choices = choose(&mut b, stock, i, &t.targets)?;
    let setup = before_it(&b, f, how, costs)?;
    pay(&mut b.world, &p.cost)?;
    let before = facts(&b.world, c);
    let ready = b.world.clone();
    b.world.run(&t.ops)?;
    b.world.settle()?;
    let tells =
        (p.wrong.each_ref()).map(|w| (w.as_ref()).is_some_and(|w| differs(&ready, t, w, &b.world)));
    // A text that changes nothing here proves nothing: no case.
    (facts(&b.world, c) != before).then_some(())?;
    if how == Opener::Spell {
        b.world.things[0].zone = Zone::Yard;
    } else {
        // Another ability of the card may watch it leave: only a source that stays is read.
        (b.world.things[0].zone == Zone::Field || f.abilities.len() == 1).then_some(())?;
    }
    let body = actions(&b, p, x, &choices)?;
    let mut label: Vec<String> = p.form.0.iter().map(ToString::to_string).collect();
    if let Opener::Activated(n) = how {
        label.insert(0, format!("a{n}"));
    }
    let setup = [vec![setup], awaits(&b.world)?].concat().join("\n");
    let case = bind(f, how, &label.join("-"), &b, setup, body)?;
    let blind = p.wrong.iter().zip(tells).any(|(w, t)| w.is_some() && !t);
    Some(Shown { case, tells, blind })
}

/// The scenario of a finished case.
pub(super) fn bind(
    f: &Face,
    how: Opener,
    label: &str,
    b: &Board,
    setup: String,
    body: String,
) -> Option<Case> {
    let (name, cites) = match how {
        Opener::Spell => ("proof-spell", "608.2c 601.2c 608.2n"),
        Opener::Enters => ("proof-enters", "603.6a 603.3d 608.2c 608.3a"),
        Opener::Activated(_) => ("proof-activated", "602.2a 602.2b 608.2c"),
        Opener::Mana => ("proof-mana", "605.3b 605.1a 106.1b"),
    };
    let defs: Vec<String> = (b.ids.iter())
        .map(|(h, id)| format!("def \"@{h}\" oracle {id}"))
        .collect();
    let bind = Bindings::from([
        ("name", case_name(name, f, label)),
        ("kind", name.into()),
        ("cites", cites.into()),
        ("first", cites.split(' ').next()?.into()),
        ("defs", defs.join("\n")),
        ("setup", setup),
        ("c", b.c.to_string()),
        ("body", body),
        ("facts", facts(&b.world, b.c)),
    ]);
    Some(Case::new(name, &bind, TPL))
}

/// Why a card whose text is read has no case.
const BLANK: &str = "the board gives it no choice or no effect, or the model does not follow it";

/// The questions of a resolution and their answers.
fn asked(asks: &[Ask]) -> String {
    let mut out = String::new();
    for a in asks {
        let s = a.seat;
        out.push_str(&format!("\n\n[expect]\ndecision p{s} choose"));
        for (w, v) in [("offered", &a.offered), ("not-offered", &a.not)] {
            v.iter()
                .for_each(|x| out.push_str(&format!("\n{w} choose {x}")));
        }
        out.push_str("\n\n[actions]");
        a.answers
            .iter()
            .for_each(|x| out.push_str(&format!("\np{s} choose {x}")));
    }
    out
}

/// The texts an ability has, each with its chosen modes; and whether more modes could be chosen.
type Texts = (Vec<(Vec<usize>, Text)>, bool);

/// The texts of an ability: one, or one for each mode in turn with the modes after it, each with
/// its modes; and whether more modes could be chosen.
fn texts(v: &Value) -> Option<Texts> {
    if let Some(t) = text::text(v) {
        return Some((vec![(Vec::new(), t)], false));
    }
    let m = text::modes(v)?;
    let n = m.each.len();
    let sets: BTreeSet<Vec<usize>> = (0..n)
        .map(|k| {
            let mut set: Vec<usize> = (0..m.min).map(|j| (k + j) % n).collect();
            set.sort_unstable();
            set
        })
        .collect();
    let made = sets.into_iter().map(|set| {
        // The chosen modes are followed in the order they are written (CR 608.2c, 700.2).
        let mut t = Text::default();
        for k in &set {
            let one = m.each[*k].shifted(t.targets.len())?;
            t.targets.extend(one.targets);
            t.ops.extend(one.ops);
        }
        Some((set, t))
    });
    Some((made.collect::<Option<_>>()?, m.more))
}

/// How many ways to choose the targets are tried for one that would show a wrong reading.
const TRIES: usize = 8;

/// The cases of an ability: one, or one for each mode.
pub(super) fn every(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    how: Opener,
    cost: &Cost,
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    let modal = |r: &Texts| r.0.iter().any(|x| !x.0.is_empty());
    let read = texts(v).filter(|r| how == Opener::Spell || !modal(r));
    let (all, more) = read.ok_or(UNREAD)?;
    let wrong = misread::WRONG.map(|name| texts(&misread::spoiled(name, v)?));
    let made = all.iter().enumerate().map(|(k, (form, text))| {
        let of = |w: &Option<Texts>| {
            let t = w.as_ref()?.0.get(k)?.1.clone();
            (t != *text).then_some(t)
        };
        let play = Play {
            how,
            text,
            cost: cost.clone(),
            form: (form, more),
            wrong: wrong.each_ref().map(of),
        };
        let want = play.wrong.iter().flatten().count();
        let mut best: Option<Shown> = None;
        for turn in 0..TRIES {
            let told = |s: &Shown| s.tells.iter().filter(|b| **b).count();
            if best.as_ref().is_some_and(|b| told(b) == want) {
                break;
            }
            // The same seats, and the next object as the first choice.
            let next = case(stock, i + 4 * turn, f, &play);
            if next.as_ref().map(told) > best.as_ref().map(told) {
                best = next;
            }
        }
        best
    });
    // Every mode or none: a card is not proved by the modes that can be read.
    made.collect::<Option<_>>().ok_or(BLANK)
}
