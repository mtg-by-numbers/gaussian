//! How a proof case is played: the choices, the cost, the questions, and the scenario text.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::board::{Board, LOYALTY, Stock, X, board, facts, setup, simple};
use super::cost::Cost;
use super::shape::UNREAD;
use super::text::{self, Cond, Kind, Op, Target, Text};
use super::trigger::{self, Event};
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
    /// Something that makes an ability of a permanent trigger.
    Trigger(Event),
    /// A spell cast from its owner's graveyard for its flashback cost.
    Flashback,
    /// The activation of an ability that works in the hand (`true`) or in the graveyard, at this
    /// place in the card's activated abilities.
    Elsewhere(bool, usize),
    /// A permanent is played and stands there.
    Stands,
    /// Nothing: a keyword is shown by what its card may do.
    Keyword,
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
        let things = things.filter(|(k, x)| !blank(x) && !b.gone.contains(k));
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
        let mut legal = b.world.legal(t)?;
        // A card that went to a graveyard since the setup has no handle to choose it by.
        legal.retain(|p| !matches!(p, Pick::Thing(k) if b.gone.contains(k)));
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
#[derive(Clone)]
pub(super) struct Play<'a> {
    how: Opener,
    text: &'a Text,
    cost: Cost,
    /// The chosen modes, and whether more could have been chosen.
    form: (&'a [usize], bool),
    /// Whether a player pays when the text lets them.
    pub(super) wish: bool,
    /// The text as each wrong reading has it (`misread::WRONG`), where it has one.
    wrong: [Option<Text>; misread::WRONG.len()],
    /// The conditions that hold, or do not, as `wish` has it.
    pub(super) needs: Vec<Cond>,
    /// Whether the additional cost of a kicker was paid, for a card that has one.
    pub(super) kick: Option<bool>,
    /// What the card's other abilities make of it as it enters or stands there.
    pub(super) beside: Vec<Op>,
}

impl<'a> Play<'a> {
    pub(super) fn new(
        how: Opener,
        text: &'a Text,
        cost: Cost,
        wrong: [Option<Text>; misread::WRONG.len()],
    ) -> Play<'a> {
        Play {
            how,
            text,
            cost,
            form: (&[], false),
            wish: true,
            wrong,
            needs: Vec::new(),
            kick: None,
            beside: Vec::new(),
        }
    }
}

/// A case, and which of the wrong readings would change a fact it states, by the model.
pub struct Shown {
    pub case: Case,
    pub tells: [bool; misread::WRONG.len()],
    /// A wrong reading of this very text would change no fact it states: it does not prove the
    /// card.
    pub blind: bool,
    /// The wrong readings this text has.
    pub(super) need: [bool; misread::WRONG.len()],
}

/// Cases that show one text together: each wrong reading of it need only show in one of them.
pub(super) fn together(all: &mut [Shown]) {
    let unseen = |k: usize| all.iter().any(|s| s.need[k]) && !all.iter().any(|s| s.tells[k]);
    let blind = (0..misread::WRONG.len()).any(unseen);
    all.iter_mut().for_each(|s| s.blind = blind);
}

/// Whether the text `wrong` would be followed to other facts, questions or choices than the ones
/// of `end`, from the world `start` in which the choices of `t` are made.
fn differs(start: &World, t: &Text, wrong: &Text, end: &World) -> bool {
    if t.when != wrong.when {
        // It would not be put on the stack.
        let holds = |t: &Text| t.when.as_ref().and_then(|c| start.so(c));
        if holds(t) != holds(wrong) {
            return true;
        }
    }
    let choices = |t: &Text| -> Vec<_> { t.targets.iter().map(|t| start.legal(t)).collect() };
    let counts = |t: &Text| -> Vec<_> { t.targets.iter().map(|t| (t.min, t.max)).collect() };
    if choices(t) != choices(wrong) || counts(t) != counts(wrong) {
        return true;
    }
    let mut w = start.clone();
    let read = w.run(&wrong.ops).and_then(|()| w.settle());
    let seen = |w: &World| {
        let mut later = w.clone();
        let then = later.afterwards();
        (facts(w, w.you), w.asks.clone(), then, facts(&later, w.you))
    };
    read.is_some() && seen(&w) != seen(end)
}

/// The words that start the case: the cast or the activation, with what is announced.
fn opening(p: &Play<'_>, c: usize, x: bool, land: bool) -> String {
    let mut out = match p.how {
        Opener::Spell | Opener::Enters => format!("[actions]\np{c} cast @s"),
        Opener::Stands if land => format!("[actions]\np{c} play @s"),
        Opener::Stands => format!("[actions]\np{c} cast @s"),
        Opener::Flashback => format!("[actions]\np{c} cast @s as flashback"),
        Opener::Elsewhere(_, n) => format!("[actions]\np{c} activate @s ability {n}"),
        Opener::Mana | Opener::Trigger(_) | Opener::Keyword => String::new(),
        Opener::Activated(n) => format!("[actions]\np{c} activate @s ability {n}"),
    };
    if p.how != Opener::Enters {
        for m in p.form.0 {
            out.push_str(&format!(" mode {m}"));
        }
        if p.form.1 {
            out.push_str(" mode done");
        }
    }
    if x {
        out.push_str(&format!(" x {X}"));
    }
    // The additional cost of kicker is announced with the spell (CR 601.2b, 702.33a).
    if p.kick == Some(true) {
        out.push_str(" kick 1");
    }
    // The half that pays each hybrid symbol is announced first (CR 601.2b): the one in the pool.
    let halves = p.cost.mana.iter().filter(|s| matches!(s, Sym::Hybrid(..)));
    halves.for_each(|_| out.push_str(&format!("\np{c} choose 0")));
    out
}

/// The `await` lines that name the tokens the case makes.
fn awaits(w: &World) -> Option<Vec<String>> {
    let made: Vec<&Thing> = w.things.iter().filter(|t| t.token).collect();
    let name = |t: &Thing| {
        // A token is named by its size and a subtype, or by the subtype alone.
        let kind = (t.card.subtypes.iter())
            .find(|x| simple(x))
            .map_or("", String::as_str);
        let size = t.card.size.map(|(p, q)| format!("{p}/{q} "));
        let name = format!("{}{kind}", size.unwrap_or_default());
        let name = name.trim_end();
        (!name.is_empty()).then(|| name.to_string())
    };
    let line = |t: &&Thing| {
        // Two kinds of token with one name cannot be told apart.
        let same = |x: &&Thing| x.card == t.card || name(x) != name(t);
        made.iter().all(same).then_some(())?;
        Some(format!("await @{} \"{}\"", t.tag, name(t)?))
    };
    made.iter().map(line).collect()
}

/// The setup of a case: the board as it is before the card is played, and the mana for it.
fn before_it(b: &Board, f: &Face, how: Opener, mut costs: Vec<Sym>) -> Option<String> {
    let mut start = Board {
        world: b.world.clone(),
        ids: BTreeMap::new(),
        c: b.c,
        first: Vec::new(),
        gone: Vec::new(),
    };
    start.world.rewind();
    if !matches!(how, Opener::Activated(_)) {
        start.world.things[0].zone = match how {
            Opener::Flashback | Opener::Elsewhere(false, _) => Zone::Yard,
            _ => Zone::Hand,
        };
    }
    if !b.first.is_empty() {
        let quick = f.is("Instant") || matches!(how, Opener::Activated(_) | Opener::Elsewhere(..));
        quick.then_some(())?;
        costs.extend(b.first.iter().cloned());
    }
    setup(&start, &costs)
}

/// The actions of a case: the opening, the choices of targets, and the answers it asks for.
fn actions(b: &Board, p: &Play<'_>, x: bool, choices: &str) -> Option<String> {
    let (c, how, t) = (b.c, p.how, p.text);
    let land = b.world.things[0].card.is("Land");
    let mut body = opening(p, c, x, land);
    if !b.first.is_empty() {
        // A countered spell only: one that stays would resolve after this one.
        (!b.world.things.iter().any(|t| t.zone == Zone::Stack)).then_some(())?;
        body = body.replacen("\n", &format!("\np{c} cast @v\n"), 1);
    }
    for (line, _) in b.world.more.prior.iter().rev() {
        body = body.replacen("[actions]\n", &format!("[actions]\n{line}\n"), 1);
    }
    let round = format!("\n{}", crate::template::pass_round(c));
    // Modes and targets are chosen as the trigger is put on the stack (CR 603.3c, 603.3d).
    let asks = !t.targets.is_empty() || !p.form.0.is_empty();
    if how == Opener::Enters && asks {
        body.push_str(&round);
        for m in p.form.0 {
            body.push_str(&format!("\np{c} choose {m}"));
        }
        if p.form.1 {
            body.push_str(&format!("\np{c} choose done"));
        }
    }
    body.push_str(choices);
    if b.world.asks.is_empty() {
        body.push_str(&format!("\np{c} pass-to p{c} empty"));
    } else {
        if how == Opener::Enters && !asks {
            body.push_str(&round);
        }
        body.push_str(&round);
        body.push_str(&asked(&b.world.asks));
    }
    Some(body)
}

/// Places the source on the board for `how` before targets are chosen.
fn place_source(b: &mut Board, f: &Face, how: Opener, has_targets: bool) {
    // An Aura chooses its host while it is a spell (CR 303.4a).
    let spell =
        matches!(how, Opener::Spell | Opener::Flashback) || how == Opener::Stands && has_targets;
    if !matches!(how, Opener::Elsewhere(..)) {
        b.world.things[0].zone = if spell { Zone::Stack } else { Zone::Field };
        if matches!(how, Opener::Enters | Opener::Stands) && !spell {
            b.world.things[0].sick = true;
        }
    }
    if f.is("Planeswalker") {
        b.world.things[0].counters = vec![("loyalty".into(), LOYALTY)];
    }
}

/// Prepares the board up to target selection and mana funding for `p`.
fn prepare(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<(Board, Vec<Sym>, bool)> {
    let mut b = board(stock, i, f);
    let (how, t) = (p.how, p.text);
    let mut costs = p.cost.mana.clone();
    let x = costs.contains(&Sym::X);
    if x {
        b.world.x = X;
    }
    costs.retain(|s| *s != Sym::Generic(0));
    if let Opener::Elsewhere(hand, _) = how {
        b.world.things[0].zone = if hand { Zone::Hand } else { Zone::Yard };
    }
    b.dress(stock, t, &p.cost)?;
    let quick = f.is("Instant") && matches!(how, Opener::Spell | Opener::Flashback)
        || matches!(how, Opener::Activated(_) | Opener::Elsewhere(..));
    if quick {
        b.brawl(t, &p.cost, matches!(how, Opener::Activated(_)))?;
        if b.world.more.brawl.is_some() {
            costs.clear();
        }
    }
    b.world.more.wish = p.wish;
    b.world.more.kicked = p.kick == Some(true);
    for n in &p.needs {
        b.hold(stock, n, p.wish)?;
    }
    place_source(&mut b, f, how, !t.targets.is_empty());
    Some((b, costs, x))
}

fn fund_brawl_purse(b: &mut Board) -> Option<()> {
    if b.world.more.brawl.is_some()
        && let Some((s, have)) = b.world.more.purse.clone()
    {
        let lines = super::board::brawl::adds(s, &have)?;
        if !lines.is_empty()
            && let Some((prior, _)) = b.world.more.prior.last_mut()
        {
            prior.push('\n');
            prior.push_str(&lines.join("\n"));
        }
    }
    Some(())
}

fn pay_and_stand(b: &mut Board, p: &Play<'_>) -> Option<()> {
    let holds = p.text.when.as_ref().map_or(Some(true), |w| b.world.so(w));
    (holds == Some(true)).then_some(())?;
    b.world.pay(b.c, &p.cost)?;
    if p.how == Opener::Stands {
        b.world.things[0].zone = Zone::Field;
        b.world.things[0].sick = true;
        // A permanent spell with a condition shows both answers.
        let so = |n: &Cond| b.world.so(n) == Some(p.wish);
        p.needs.iter().all(so).then_some(())?;
    }
    Some(())
}

fn finish_zone(b: &mut Board, f: &Face, how: Opener, triggered: bool) -> Option<()> {
    match how {
        Opener::Spell => b.world.things[0].zone = Zone::Yard,
        // CR 702.34a.
        Opener::Flashback => b.world.things[0].zone = Zone::Exile,
        Opener::Elsewhere(..) => {}
        _ => {
            // Another ability of the card may watch it leave: only a source that stays is read.
            let stays = b.world.things[0].zone == Zone::Field || f.abilities.len() == 1;
            (stays || triggered).then_some(())?;
        }
    }
    Some(())
}

fn case_label(p: &Play<'_>) -> String {
    let mut label: Vec<String> = p.form.0.iter().map(ToString::to_string).collect();
    match p.how {
        Opener::Activated(n) => label.insert(0, format!("a{n}")),
        Opener::Flashback => label.push("flashback".into()),
        Opener::Elsewhere(hand, n) => {
            label.push(format!("{}-{n}", if hand { "hand" } else { "graveyard" }));
        }
        _ => {}
    }
    if p.kick == Some(true) {
        label.push("kicked".into());
    }
    if !p.needs.is_empty() && !p.wish {
        label.push("otherwise".into());
    }
    if pays(p.text) && !p.wish {
        label.push("unpaid".into());
    }
    label.join("-")
}

/// The case of `f` played by `p`.
pub(super) fn case(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<Shown> {
    let (mut b, costs, x) = prepare(stock, i, f, p)?;
    let (c, how, t) = (b.c, p.how, p.text);
    let happened = match how {
        Opener::Trigger(e) => Some(trigger::happen(&mut b, stock, f, e)?),
        _ => None,
    };
    let mut choices = choose(&mut b, stock, i, &t.targets)?;
    b.fund(t)?;
    fund_brawl_purse(&mut b)?;
    let setup = match &happened {
        // What came before the event is not written there.
        Some(h) => b.world.more.prior.is_empty().then(|| h.setup(&b))??,
        None => before_it(&b, f, how, costs)?,
    };
    // It can be activated, or it triggers, only then (CR 602.5b, 603.4).
    pay_and_stand(&mut b, p)?;
    // The choices a cost asks for come after the targets (CR 601.2h, 602.2b).
    choices.push_str(&asked(&std::mem::take(&mut b.world.asks)));
    b.world.run(&p.beside)?;
    let before = facts(&b.world, c);
    let ready = b.world.clone();
    b.world.run(&t.ops)?;
    b.world.settle()?;
    let tells =
        (p.wrong.each_ref()).map(|w| (w.as_ref()).is_some_and(|w| differs(&ready, t, w, &b.world)));
    // A text that changes nothing here and leaves nothing behind proves nothing: no case.
    let waits = !b.world.more.shields.is_empty();
    let either = !p.needs.is_empty() || p.kick.is_some();
    (waits || either || facts(&b.world, c) != before).then_some(())?;
    finish_zone(&mut b, f, how, happened.is_some())?;
    let mut body = match &happened {
        Some(h) => h.actions(&b, &choices),
        None => actions(&b, p, x, &choices)?,
    };
    if waits {
        // What it left behind shows when something happens (CR 611.2c, 614.1, 615.1).
        let first = facts(&b.world, c);
        let then = b.world.afterwards()?;
        body.push_str(&format!(
            "\n\n[expect]\n{first}\n\n[actions]\n{}",
            then.join("\n")
        ));
    }
    let tape = b.world.more.tape.clone();
    let setup = [vec![setup], awaits(&b.world)?, tape].concat().join("\n");
    let case = bind(f, how, &case_label(p), &b, setup, body)?;
    let need = p.wrong.each_ref().map(Option::is_some);
    let blind = need.iter().zip(tells).any(|(n, t)| *n && !t);
    Some(Shown {
        case,
        tells,
        blind,
        need,
    })
}

impl Opener {
    /// The template's name, and the rules its cases cite.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Opener::Flashback => ("proof-spell", "702.34a 608.2c 601.2c"),
            Opener::Elsewhere(..) => ("proof-activated", "602.2a 602.2b 113.6 608.2c"),
            Opener::Spell => ("proof-spell", "608.2c 601.2c 608.2n"),
            Opener::Enters => ("proof-enters", "603.6a 603.3d 608.2c 608.3a"),
            Opener::Activated(_) => ("proof-activated", "602.2a 602.2b 608.2c"),
            Opener::Mana => ("proof-mana", "605.3b 605.1a 106.1b"),
            Opener::Trigger(_) => ("proof-triggers", "603.2 603.3d 608.2c"),
            Opener::Stands => ("proof-stands", "604.1 611.3a 614.12"),
            Opener::Keyword => ("proof-keywords", "702.1 508.1 509.1b 510.1"),
        }
    }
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
    let turn = match how {
        Opener::Trigger(e) => e.turn(b.c),
        _ => match b.world.more.brawl {
            Some(a) => format!("turn p{a} begin-combat\npriority p{a}"),
            None => format!("turn p{0} main1\npriority p{0}", b.c),
        },
    };
    let facts = facts(&b.world, b.c);
    written(f, how, label, &b.ids, (setup, turn), body, facts)
}

/// The scenario with these definitions, setup and turn, actions and facts.
pub(super) fn written(
    f: &Face,
    how: Opener,
    label: &str,
    ids: &BTreeMap<String, String>,
    (setup, turn): (String, String),
    body: String,
    facts: String,
) -> Option<Case> {
    let (name, cites) = how.names();
    let defs: Vec<String> = (ids.iter())
        .map(|(h, id)| format!("def \"@{h}\" oracle {id}"))
        .collect();
    let bind = Bindings::from([
        ("name", case_name(name, f, label)),
        ("kind", name.into()),
        ("cites", cites.into()),
        ("first", cites.split(' ').next()?.into()),
        ("defs", defs.join("\n")),
        ("setup", setup),
        ("turn", turn),
        ("body", body),
        ("facts", facts),
    ]);
    Some(Case::new(name, &bind, TPL))
}

/// Why a card whose text is read has no case.
pub(super) const BLANK: &str =
    "the board gives it no choice or no effect, or the model does not follow it";

/// The questions of a resolution and their answers.
pub(super) fn asked(asks: &[Ask]) -> String {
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

/// Whether a text lets a player pay or not: such a card has a case for either answer.
fn pays(t: &Text) -> bool {
    let all = text::wanted(&t.ops);
    all.iter().any(|o| matches!(o, Op::Pay(_, _, true)))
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

/// The case of `p` that shows the most wrong readings of its text, of a few ways to choose.
fn best(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<Shown> {
    let want = p.wrong.iter().flatten().count();
    let told = |s: &Shown| s.tells.iter().filter(|b| **b).count();
    let tries = if p.text.targets.is_empty() { 1 } else { TRIES };
    let mut best: Option<Shown> = None;
    for turn in 0..tries {
        if best.as_ref().is_some_and(|b| told(b) == want) {
            break;
        }
        // The same seats, and the next object as the first choice.
        let next = case(stock, i + 4 * turn, f, p);
        if next.as_ref().map(told) > best.as_ref().map(told) {
            best = next;
        }
    }
    best
}

/// The cases of an ability: one, or one for each mode.
pub(super) fn every(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    how: Opener,
    cost: &Cost,
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    every_beside(stock, i, f, how, (cost, &[], None), v)
}

/// The same for a card whose other abilities changed it before.
pub(super) fn every_beside(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    how: Opener,
    (cost, beside, kick): (&Cost, &[Op], Option<bool>),
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    let modal = |r: &Texts| r.0.iter().any(|x| !x.0.is_empty());
    let read = texts(v)
        .filter(|r| matches!(how, Opener::Spell | Opener::Flashback | Opener::Enters) || !modal(r));
    let (all, more) = read.ok_or(UNREAD)?;
    let wrong = misread::WRONG.map(|name| texts(&misread::spoiled(name, v)?));
    let answers = |t: &Text| {
        if pays(t) {
            vec![true, false]
        } else {
            vec![true]
        }
    };
    let nothing = Text::default();
    let made = all.iter().enumerate().map(|(k, (form, text))| {
        let of = |w: &Option<Texts>| {
            let t = w.as_ref()?.0.get(k)?.1.clone();
            (t != *text).then_some(t)
        };
        let mut play = Play {
            cost: cost.clone(),
            form: (form, more),
            kick,
            beside: beside.to_vec(),
            ..Play::new(how, text, Cost::default(), wrong.each_ref().map(of))
        };
        if kick == Some(false) && text.when == Some(Cond::Kicked) {
            // It does not trigger at all (CR 603.4): only what is printed enters.
            play.form = (&[], false);
            (play.text, play.wrong) = (&nothing, Default::default());
        }
        let both = answers(play.text).into_iter();
        let one = |wish| {
            best(
                stock,
                i,
                f,
                &Play {
                    wish,
                    ..play.clone()
                },
            )
        };
        let mut shown: Vec<Shown> = both.map(one).collect::<Option<_>>()?;
        together(&mut shown);
        Some(shown)
    });
    // Every mode or none: a card is not proved by the modes that can be read.
    let made: Option<Vec<Vec<Shown>>> = made.collect();
    Ok(made.ok_or(BLANK)?.into_iter().flatten().collect())
}

/// The cases of a permanent or a spell, each with its kicker cost paid and not, when it has one
/// (CR 702.33a).
pub(super) fn kicked(
    kicker: Option<&Cost>,
    cost: &Cost,
    play: impl Fn(&Cost, Option<bool>) -> Result<Vec<Shown>, &'static str>,
) -> Result<Vec<Shown>, &'static str> {
    let Some(more) = kicker else {
        return play(cost, None);
    };
    let mut plain = play(cost, Some(false))?;
    let mut with = play(&cost.clone().plus(more), Some(true))?;
    if plain.len() == with.len() {
        // Mode by mode: what one of the two cannot show, the other does.
        for (a, b) in plain.iter_mut().zip(&mut with) {
            let unseen = |k: usize| (a.need[k] || b.need[k]) && !a.tells[k] && !b.tells[k];
            let blind = (0..misread::WRONG.len()).any(unseen);
            (a.blind, b.blind) = (blind, blind);
        }
    }
    plain.extend(with);
    Ok(plain)
}
