//! Choices, costs, prompts, and scenario generation for proof cases.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod post;

use super::board::{Board, LOYALTY, Stock, X, board, facts, setup, simple, token_abilities};
use super::cost::{Cost, Part};
use super::shape::UNREAD;
use super::text::{self, Cond, Kind, Op, Target, Text};
use super::trigger::{self, Event};
use super::world::{Ask, Facts, Pick, Prompt, Tape, Thing, World, Zone};
use crate::template::expand::Bindings;
use crate::template::face::{Face, Sym};
use crate::template::{Case, case_name};
use gx_front::json::Value;
use gx_front::lower::misread;
use std::collections::{BTreeMap, BTreeSet};

const TPL: &str = include_str!("../../templates/proof.tpl");

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opener {
    Spell,
    Enters,
    Activated(usize),
    Mana,
    Trigger(Event),
    Flashback,
    Elsewhere(bool, usize),
    Stands,
    Keyword,
}

fn shown(b: &Board, t: &Target, legal: &[Pick]) -> Vec<String> {
    let tag = |p| {
        if legal.contains(&p) {
            "offered"
        } else {
            "not-offered"
        }
    };
    let mut see = vec![format!("decision p{} choose", b.c)];
    if matches!(t.kind, Kind::Player(_) | Kind::Any) {
        see.extend((1..=4).map(|s| format!("{} choose p{s}", tag(Pick::Seat(s)))));
    }
    if t.kind != Kind::Player(super::text::Who::All) {
        let live = |(k, x): &(usize, &Thing)| {
            x.zone != Zone::Stack && x.card != Facts::default() && !b.gone.contains(k)
        };
        let it = b.world.things.iter().enumerate().filter(live);
        see.extend(it.map(|(k, x)| format!("{} target @{}", tag(Pick::Thing(k)), x.tag)));
    }
    see
}

fn choose(b: &mut Board, stock: &Stock<'_>, i: usize, words: &[Target]) -> Option<String> {
    let c = b.c;
    for t in words {
        b.stock_up(stock, t)?;
    }
    let mut out = String::new();
    for t in words {
        let mut legal = b.world.legal(t)?;
        legal.retain(|p| !matches!(p, Pick::Thing(k) if b.gone.contains(k)));
        let used = b.world.picks.concat();
        let n = usize::try_from(t.max).ok()?.min(legal.len());
        (n as i64 >= t.min && n > 0).then_some(())?;
        // `expand::seats(i)` has period 12 (4 * 3), so step by 12 to keep seats fixed.
        let mut order: Vec<Pick> = (0..legal.len())
            .map(|k| legal[(k + i / 12) % legal.len()])
            .collect();
        order.sort_by_key(|p| (used.contains(p), *p == Pick::Thing(b.world.this)));
        let picks: Vec<Pick> = order.into_iter().take(n).collect();
        out.push_str(&format!(
            "\n\n[expect]\n{}\n\n[actions]",
            shown(b, t, &legal).join("\n")
        ));
        for p in &picks {
            let who = match p {
                Pick::Seat(s) => format!("p{s}"),
                Pick::Thing(k) => format!("@{}", b.world.things[*k].tag),
            };
            out.push_str(&format!("\np{c} choose target {who}"));
        }
        if (n as i64) < t.max {
            out.push_str(&format!("\np{c} choose done"));
        }
        b.world.picks.push(picks);
    }
    Some(out)
}

#[derive(Clone)]
pub(super) struct Play<'a> {
    pub(super) how: Opener,
    pub(super) text: &'a Text,
    pub(super) cost: Cost,
    pub(super) form: (&'a [usize], bool),
    pub(super) wish: bool,
    pub(super) wrong: [Option<Text>; misread::WRONG.len()],
    pub(super) needs: Vec<Cond>,
    pub(super) kick: Option<bool>,
    pub(super) beside: Vec<Op>,
    pub(super) bits: u64,
    pub(super) one_sided: bool,
}

#[derive(Clone)]
pub struct Shown {
    pub case: Case,
    /// Alternative legal prompt or shuffle-tape sequences (CR 608.2d, 609.3, 701.24b).
    pub also: Vec<Case>,
    /// Additional check that must also pass on the real engine (e.g. sorcery timing, CR 602.5d).
    pub extra: Option<Case>,
    pub tells: [bool; misread::WRONG.len()],
    pub blind: bool,
    pub(super) need: [bool; misread::WRONG.len()],
    pub abilities: u64,
    pub one_sided: bool,
    pub unclaimed: Vec<&'static str>,
}

impl Shown {
    pub(super) fn of(case: Case, (tells, need): ([bool; 4], [bool; 4]), abilities: u64) -> Shown {
        Shown {
            case,
            also: Vec::new(),
            extra: None,
            tells,
            blind: need.iter().zip(tells).any(|(n, t)| *n && !t),
            need,
            abilities,
            one_sided: false,
            unclaimed: Vec::new(),
        }
    }
}

pub(super) fn together(all: &mut [Shown]) {
    let blind = (0..misread::WRONG.len())
        .any(|k| all.iter().any(|s| s.need[k]) && !all.iter().any(|s| s.tells[k]));
    all.iter_mut().for_each(|s| s.blind = blind);
}

fn differs(start: &World, t: &Text, wrong: &Text, end: &World) -> bool {
    if t.when != wrong.when
        && t.when.as_ref().and_then(|c| start.so(c))
            != wrong.when.as_ref().and_then(|c| start.so(c))
    {
        return true;
    }
    let choices = |t: &Text| -> Vec<_> { t.targets.iter().map(|t| start.legal(t)).collect() };
    let counts = |t: &Text| -> Vec<_> { t.targets.iter().map(|t| (t.min, t.max)).collect() };
    if choices(t) != choices(wrong) || counts(t) != counts(wrong) {
        return true;
    }
    let mut w = start.clone();
    let seen = |w: &World| {
        let mut later = w.clone();
        (
            facts(w, w.you),
            w.asks.clone(),
            later.afterwards(),
            facts(&later, w.you),
        )
    };
    w.run(&wrong.ops).and_then(|()| w.settle()).is_some() && seen(&w) != seen(end)
}

fn opening(p: &Play<'_>, c: usize, x: bool, land: bool) -> String {
    let mut out = match p.how {
        Opener::Spell | Opener::Enters => format!("[actions]\np{c} cast @s"),
        Opener::Stands => format!("[actions]\np{c} {} @s", if land { "play" } else { "cast" }),
        Opener::Flashback => format!("[actions]\np{c} cast @s as flashback"),
        Opener::Elsewhere(_, n) | Opener::Activated(n) => {
            format!("[actions]\np{c} activate @s ability {n}")
        }
        _ => String::new(),
    };
    if matches!(p.how, Opener::Spell | Opener::Flashback) {
        for m in p.form.0 {
            out.push_str(&format!(" mode {m}"));
        }
        if p.form.1 {
            out.push_str(" mode done");
        }
    } else if matches!(p.how, Opener::Activated(_) | Opener::Elsewhere(..)) {
        for m in p.form.0 {
            out.push_str(&format!("\np{c} choose {m}"));
        }
        if p.form.1 {
            out.push_str(&format!("\np{c} choose done"));
        }
    }
    if x {
        out.push_str(&format!(" x {X}"));
    }
    if p.kick == Some(true) {
        out.push_str(" kick 1");
    }
    for _ in p.cost.mana.iter().filter(|s| matches!(s, Sym::Hybrid(..))) {
        out.push_str(&format!("\np{c} choose 0"));
    }
    out
}

fn awaits(w: &World) -> Option<Vec<String>> {
    let made: Vec<&Thing> = w.things.iter().filter(|t| t.token).collect();
    let name = |t: &Thing| {
        let kind = t
            .card
            .subtypes
            .iter()
            .find(|x| simple(x))
            .map_or("", String::as_str);
        let size = t
            .card
            .size
            .map(|(p, q)| format!("{p}/{q} "))
            .unwrap_or_default();
        let full = format!("{size}{kind}");
        let trimmed = full.trim_end();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    made.iter()
        .map(|t| {
            made.iter()
                .all(|x| x.card == t.card || name(x) != name(t))
                .then_some(())?;
            Some(format!("await @{} \"{}\"", t.tag, name(t)?))
        })
        .collect()
}

fn before_it(b: &Board, f: &Face, how: Opener, mut costs: Vec<Sym>) -> Option<String> {
    let mut world = b.world.clone();
    world.rewind();
    if !matches!(how, Opener::Activated(_)) {
        world.things[0].zone = match how {
            Opener::Flashback | Opener::Elsewhere(false, _) => Zone::Yard,
            _ => Zone::Hand,
        };
    }
    if !b.first.is_empty() {
        let quick = f.is("Instant") || matches!(how, Opener::Activated(_) | Opener::Elsewhere(..));
        quick.then_some(())?;
        costs.extend(b.first.iter().cloned());
    }
    setup(&world, &costs)
}

fn actions(b: &Board, p: &Play<'_>, x: bool, choices: &str, asks: &[Ask]) -> Option<String> {
    let (c, how, t) = (b.c, p.how, p.text);
    let mut body = opening(p, c, x, b.world.things[0].card.is("Land"));
    if !b.first.is_empty() {
        (!b.world.things.iter().any(|t| t.zone == Zone::Stack)).then_some(())?;
        body = body.replacen("\n", &format!("\np{c} cast @v\n"), 1);
    }
    for (line, _) in b.world.more.prior.iter().rev() {
        body = body.replacen("[actions]\n", &format!("[actions]\n{line}\n"), 1);
    }
    let round = format!("\n{}", crate::template::pass_round(c));
    let has_pick = !t.targets.is_empty() || !p.form.0.is_empty();
    if how == Opener::Enters && has_pick {
        body.push_str(&round);
        p.form
            .0
            .iter()
            .for_each(|m| body.push_str(&format!("\np{c} choose {m}")));
        if p.form.1 {
            body.push_str(&format!("\np{c} choose done"));
        }
    }
    body.push_str(choices);
    if asks.is_empty() {
        body.push_str(&format!("\np{c} pass-to p{c} empty"));
    } else {
        if how == Opener::Enters && !has_pick {
            body.push_str(&round);
        }
        body.push_str(&round);
        body.push_str(&asked(asks));
    }
    Some(body)
}

fn set_start_zone(b: &mut Board, f: &Face, p: &Play<'_>) {
    let spell = matches!(p.how, Opener::Spell | Opener::Flashback)
        || p.how == Opener::Stands && !p.text.targets.is_empty();
    if !matches!(p.how, Opener::Elsewhere(..)) {
        b.world.things[0].zone = if spell { Zone::Stack } else { Zone::Field };
        b.world.things[0].sick = matches!(p.how, Opener::Enters | Opener::Stands) && !spell;
    }
    if f.is("Planeswalker") {
        b.world.things[0].counters = vec![("loyalty".into(), LOYALTY)];
    }
}

fn prepare(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<(Board, Vec<Sym>, bool)> {
    let mut b = board(stock, i, f);
    let (how, t) = (p.how, p.text);
    let mut costs = p.cost.mana.clone();
    // CR 601.2b: an X that only the object to be sacrificed reads is announced too.
    let x = costs.contains(&Sym::X)
        || p.cost
            .parts
            .iter()
            .any(|c| matches!(c, Part::Sacrifice(_, f) if f.reads_x()));
    b.world.x = if x { X } else { 0 };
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
    (b.world.more.wish, b.world.more.kicked) = (p.wish, p.kick == Some(true));
    p.needs.iter().try_for_each(|n| b.hold(stock, n, p.wish))?;
    set_start_zone(&mut b, f, p);
    Some((b, costs, x))
}

fn pay_and_stand(b: &mut Board, p: &Play<'_>) -> Option<()> {
    let holds = p.text.when.as_ref().map_or(Some(true), |w| b.world.so(w));
    (holds == Some(true)).then_some(())?;
    b.world.pay(b.c, &p.cost)?;
    if p.how == Opener::Stands {
        (b.world.things[0].zone, b.world.things[0].sick) = (Zone::Field, true);
        p.needs
            .iter()
            .all(|n| b.world.so(n) == Some(p.wish))
            .then_some(())?;
    }
    Some(())
}

fn has_may_pay(ops: &[Op]) -> bool {
    text::wanted(ops)
        .iter()
        .any(|o| matches!(o, Op::Pay(_, _, true)))
}

fn case_label(p: &Play<'_>) -> String {
    let mut label: Vec<String> = p.form.0.iter().map(ToString::to_string).collect();
    match p.how {
        Opener::Activated(n) => label.insert(0, format!("a{n}")),
        Opener::Flashback => label.push("flashback".into()),
        Opener::Elsewhere(h, n) => {
            label.push(format!("{}-{n}", if h { "hand" } else { "graveyard" }))
        }
        _ => {}
    }
    for (on, w) in [
        (p.kick == Some(true), "kicked"),
        (!p.needs.is_empty() && !p.wish, "otherwise"),
        (!p.wish && has_may_pay(&p.text.ops), "unpaid"),
    ] {
        if on {
            label.push(w.into());
        }
    }
    label.join("-")
}

fn expand_either<I, T: Clone>(
    items: &[I],
    split: impl Fn(&I) -> (Vec<T>, Option<Vec<T>>),
) -> Option<Vec<Vec<T>>> {
    let mut out = vec![Vec::new()];
    for item in items {
        let (a, b) = split(item);
        if let Some(b) = b {
            (out.len() <= 4).then_some(())?;
            out = out
                .into_iter()
                .flat_map(|v| [[v.clone(), a.clone()].concat(), [v, b.clone()].concat()])
                .collect();
        } else {
            out.iter_mut().for_each(|v| v.extend(a.iter().cloned()));
        }
    }
    Some(out)
}

fn expand_prompts(prompts: &[Prompt]) -> Option<Vec<Vec<Ask>>> {
    expand_either(prompts, |p| match p {
        Prompt::One(a) => (vec![a.clone()], None),
        Prompt::Either(a, b) => (a.clone(), (a != b).then(|| b.clone())),
    })
}

fn build_variants(
    f: &Face,
    p: &Play<'_>,
    b: &Board,
    happened: Option<&trigger::Happened>,
    (setup, turn, choices, tail, x): (&str, &str, &str, &str, bool),
    ask_paths: &[Vec<Ask>],
    extra_fact: Option<&str>,
) -> Option<(Case, Vec<Case>)> {
    let tapes = expand_either(&b.world.more.tape, |t| match t {
        Tape::One(s) => (vec![s.clone()], None),
        Tape::Either(a, b) => (vec![a.clone()], Some(vec![b.clone()])),
    })?;
    let (wait_lines, label) = (awaits(&b.world)?, case_label(p));
    let mut final_facts = facts(&b.world, b.c);
    if let Some(ef) = extra_fact {
        final_facts.push_str(&format!("\n{ef}"));
    }
    final_facts.push_str(&token_abilities(&b.world, b.c));
    let mut cases = Vec::new();
    for asks in ask_paths {
        let mut body = match happened {
            Some(h) => h.actions(b, p.form, choices, asks),
            None => actions(b, p, x, choices, asks)?,
        };
        body.push_str(tail);
        for tape in &tapes {
            let full = [vec![setup.into()], wait_lines.clone(), tape.clone()]
                .concat()
                .join("\n");
            let c = written(
                f,
                p.how,
                &label,
                &b.ids,
                (full, turn.into()),
                body.clone(),
                final_facts.clone(),
            )?;
            cases.push(c);
        }
    }
    let mut it = cases.into_iter();
    Some((it.next()?, it.collect()))
}

fn brawl_purse(b: &mut Board) -> Option<()> {
    if b.world.more.brawl.is_some()
        && let Some((s, have)) = b.world.more.purse.as_ref()
        && let Some((prior, _)) = b.world.more.prior.last_mut()
    {
        for l in super::board::brawl::adds(*s, have)? {
            prior.push_str(&format!("\n{l}"));
        }
    }
    Some(())
}

pub(super) fn case(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<Shown> {
    let (mut b, costs, x) = prepare(stock, i, f, p)?;
    let (c, how, t) = (b.c, p.how, p.text);
    b.world.more.unclaimed = t.unclaimed.clone();
    let happened = match how {
        Opener::Trigger(e) => Some(trigger::happen(&mut b, stock, f, e)?),
        _ => None,
    };
    let mut choices = choose(&mut b, stock, i, &t.targets)?;
    b.fund(t)?;
    // CR 106.4: mana given before a trigger's event is gone by the step it comes in, so no board pays with it.
    let stays = happened.is_none() || b.world.more.brawl.is_some() || b.world.more.purse.is_none();
    stays.then_some(())?;
    brawl_purse(&mut b)?;
    let setup = match &happened {
        Some(h) => b.world.more.prior.is_empty().then(|| h.setup(&b))??,
        None => before_it(&b, f, how, costs)?,
    };
    let turn = match (how, b.world.more.brawl) {
        (Opener::Trigger(e), _) => e.turn(c),
        (_, Some(a)) => format!("turn p{a} begin-combat\npriority p{a}"),
        _ => format!("turn p{c} main1\npriority p{c}"),
    };
    let extra = post::check_sorcery(&mut b, f, p, &setup);
    pay_and_stand(&mut b, p)?;
    let [cost_asks] = &expand_prompts(&std::mem::take(&mut b.world.asks))?[..] else {
        return None;
    };
    choices.push_str(&asked(cost_asks));
    b.world.run(&p.beside)?;
    let (before, ready) = (facts(&b.world, c), b.world.clone());
    post::check_nots(&mut b, &ready, t);
    b.world.run(&t.ops)?;
    b.world.settle()?;
    let tells = p
        .wrong
        .each_ref()
        .map(|w| w.as_ref().is_some_and(|w| differs(&ready, t, w, &b.world)));
    let waits = !b.world.more.shields.is_empty();
    (waits || !p.needs.is_empty() || p.kick.is_some() || facts(&b.world, c) != before)
        .then_some(())?;
    match how {
        Opener::Spell => b.world.things[0].zone = Zone::Yard,
        Opener::Flashback => b.world.things[0].zone = Zone::Exile,
        Opener::Elsewhere(..) => {}
        _ => {
            (b.world.things[0].zone == Zone::Field || f.abilities.len() == 1 || happened.is_some())
                .then_some(())?
        }
    }
    let ask_paths = expand_prompts(&b.world.asks)?;
    let (tail, extra_fact) = post::post_steps(&mut b, f, p, waits)?;
    let (case, also) = build_variants(
        f,
        p,
        &b,
        happened.as_ref(),
        (&setup, &turn, &choices, &tail, x),
        &ask_paths,
        extra_fact.as_deref(),
    )?;
    let mut s = Shown::of(
        case,
        (tells, p.wrong.each_ref().map(Option::is_some)),
        p.bits,
    );
    (s.also, s.extra, s.unclaimed) = (also, extra, b.world.more.unclaimed);
    s.one_sided = p.one_sided || (p.needs.is_empty() && t.scan().one_sided);
    Some(s)
}

impl Opener {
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
    let defs: Vec<_> = ids
        .iter()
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

pub(super) const BLANK: &str =
    "the board gives it no choice or no effect, or the model does not follow it";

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

type Texts = (Vec<(Vec<usize>, Text)>, bool);

fn texts(v: &Value) -> Option<Texts> {
    if let Some(t) = text::text(v) {
        return Some((vec![(Vec::new(), t)], false));
    }
    let m = text::modes(v)?;
    let n = m.each.len();
    let sets: BTreeSet<Vec<usize>> = (0..n)
        .map(|k| {
            let mut s: Vec<_> = (0..m.min).map(|j| (k + j) % n).collect();
            s.sort_unstable();
            s
        })
        .collect();
    let made = sets.into_iter().map(|set| {
        let mut t = Text::default();
        for k in &set {
            let one = m.each[*k].shifted(t.targets.len())?;
            t.targets.extend(one.targets);
            t.ops.extend(one.ops);
            t.unclaimed.extend(one.unclaimed);
        }
        t.unclaimed.sort_unstable();
        t.unclaimed.dedup();
        Some((set, t))
    });
    Some((made.collect::<Option<_>>()?, m.more))
}

const TRIES: usize = 8;

fn best(stock: &Stock<'_>, i: usize, f: &Face, p: &Play<'_>) -> Option<Shown> {
    let want = p.wrong.iter().flatten().count();
    let told = |s: &Shown| s.tells.iter().filter(|b| **b).count();
    let tries = if p.text.targets.is_empty() { 1 } else { TRIES };
    let mut best: Option<Shown> = None;
    for turn in 0..tries {
        if best.as_ref().is_some_and(|b| told(b) == want) {
            break;
        }
        let next = case(stock, i + 12 * turn, f, p);
        if next.as_ref().map(told) > best.as_ref().map(told) {
            best = next;
        }
    }
    best
}

pub(super) fn every_beside(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    how: Opener,
    (cost, beside, kick): (&Cost, &[Op], Option<bool>),
    (bits, one_sided): (u64, bool),
    v: &Value,
) -> Result<Vec<Shown>, &'static str> {
    let (all, more) = texts(v).ok_or(UNREAD)?;
    let wrong = misread::WRONG.map(|name| texts(&misread::spoiled(name, v)?));
    let nothing = Text::default();
    let made: Option<Vec<Vec<Shown>>> = all
        .iter()
        .enumerate()
        .map(|(k, (form, text))| {
            let of = |w: &Option<Texts>| {
                w.as_ref()?
                    .0
                    .get(k)
                    .map(|x| x.1.clone())
                    .filter(|t| t != text)
            };
            let plain_unkick = kick == Some(false) && text.when == Some(Cond::Kicked);
            let (form, text, wr) = if plain_unkick {
                ((&[][..], false), &nothing, Default::default())
            } else {
                ((form.as_slice(), more), text, wrong.each_ref().map(of))
            };
            let both: &[bool] = if has_may_pay(&text.ops) {
                &[true, false]
            } else {
                &[true]
            };
            let mut shown: Vec<Shown> = both
                .iter()
                .map(|&wish| {
                    best(
                        stock,
                        i,
                        f,
                        &Play {
                            how,
                            text,
                            cost: cost.clone(),
                            form,
                            wish,
                            wrong: wr.clone(),
                            needs: Vec::new(),
                            kick,
                            beside: beside.to_vec(),
                            bits,
                            one_sided,
                        },
                    )
                })
                .collect::<Option<_>>()?;
            together(&mut shown);
            Some(shown)
        })
        .collect();
    Ok(made.ok_or(BLANK)?.into_iter().flatten().collect())
}

pub(super) fn kicked(
    kicker: Option<&Cost>,
    cost: &Cost,
    play: impl Fn(&Cost, Option<bool>) -> Result<Vec<Shown>, &'static str>,
) -> Result<Vec<Shown>, &'static str> {
    let Some(more) = kicker else {
        return play(cost, None);
    };
    let (mut plain, mut with) = (
        play(cost, Some(false))?,
        play(&cost.clone().plus(more), Some(true))?,
    );
    if plain.len() == with.len() {
        for (a, b) in plain.iter_mut().zip(&mut with) {
            let blind = (0..misread::WRONG.len())
                .any(|k| (a.need[k] || b.need[k]) && !a.tells[k] && !b.tells[k]);
            (a.blind, b.blind) = (blind, blind);
        }
    }
    plain.extend(with);
    Ok(plain)
}
