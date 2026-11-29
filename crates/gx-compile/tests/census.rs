//! The pipeline census as a ratchet: every Commander-legal pool card of the
//! pinned release is lowered (`gx-front::lower`) and compiled
//! (`gx-compile::layout`); a card the front end refuses counts under its
//! missing kinds, one it lowers but the compiler or the engine cannot take
//! under the compile refusal (`engine:` or `compile:` kinds). The counts
//! and the top refusing kinds are pinned in `census.counts` (counts and
//! kind names only): the lowered and compiled counts may only rise, and a
//! change to either or to the top rows fails until the file is re-pinned
//! with `GX_CENSUS_PIN=1`. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::census::Census;
use gx_front::{lower, ogram};

/// Top refusing kinds pinned.
const TOP: usize = 20;

const PINNED: &str = include_str!("census.counts");

fn pinned(key: &str) -> Option<usize> {
    PINNED.lines().find_map(|l| {
        let mut w = l.split('\t');
        (w.next() == Some(key))
            .then(|| w.next()?.parse().ok())
            .flatten()
    })
}

fn render(cards: usize, lowered: usize, compiled: usize, c: &Census) -> String {
    let mut s = format!("cards\t{cards}\nlowered\t{lowered}\ncompiled\t{compiled}\n");
    for (name, n) in c.top(TOP) {
        s.push_str(&format!("top\t{name}\t{n}\n"));
    }
    s
}

/// The newest family a compiled card needs (counts only, not pinned).
fn family(l: &lower::Lowered, r: &gx_compile::layout::Row) -> &'static str {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::effect::Effect;
    let spell = l.card.abilities.iter().find_map(|a| match a {
        Ability::Spell(b) => Some(b),
        _ => None,
    });
    let simple = |e: &Effect| {
        matches!(
            e,
            Effect::Damage { .. }
                | Effect::Draw(..)
                | Effect::GainLife(..)
                | Effect::LoseLife(..)
                | Effect::Destroy(_)
        )
    };
    use gx_prog::op::{Instr, Opcode};
    let ops = r
        .ops
        .iter()
        .chain(r.abilities.iter().flat_map(|a| a.ops.iter()))
        .chain(r.triggers.iter().flat_map(|t| t.ops.iter()));
    let mut has = [false; 3];
    for op in ops {
        match Instr::decode(*op).map(|i| i.op) {
            Ok(Opcode::ForEachObj) => has[0] = true,
            Ok(Opcode::ForEachSeat) => has[1] = true,
            Ok(Opcode::Count | Opcode::Get) => has[2] = true,
            _ => {}
        }
    }
    let kinds = |k: &[&str]| k.iter().any(|k| l.kinds.contains(*k));
    if !r.statics.is_empty() {
        "static ability"
    } else if kinds(&["ObjectFilter::Subtype", "Filter::Subtype"]) {
        "subtype filter"
    } else if format!("{:?}", l.card.abilities).contains("Not(SameObject(Source))") {
        "another, or the source itself"
    } else if r
        .targets
        .iter()
        .chain(r.abilities.iter().flat_map(|a| a.targets.iter()))
        .chain(r.triggers.iter().flat_map(|t| t.targets.iter()))
        .any(|t| t.players && !t.filter.is_any())
    {
        "player or filtered object target"
    } else if r.triggers.iter().any(|t| !t.targets.is_empty()) {
        "trigger with targets"
    } else if r.abilities.iter().any(|a| !a.legs.is_empty()) {
        "cost part past mana"
    } else if r.abilities.iter().any(|a| !a.targets.is_empty()) {
        "activated ability with targets"
    } else if has[0] {
        "each object of a set"
    } else if has[1] {
        "each player or opponent"
    } else if has[2] {
        "count, controller or owner"
    } else if r.abilities.iter().any(|a| a.sorcery) {
        "sorcery-speed activation"
    } else if !r.triggers.is_empty() {
        "triggered ability"
    } else if r.abilities.iter().any(|a| !a.mana) {
        "activated ability on the stack"
    } else if r.abilities.iter().any(|a| a.cost != [0; 8]) {
        "mana ability with a mana cost"
    } else if r.targets.iter().any(|t| !t.filter.is_any()) {
        "filtered target"
    } else if spell.is_some_and(|b| b.effects.len() > 1) {
        "several effects"
    } else if spell.is_some_and(|b| !b.effects.iter().all(simple)) || r.x {
        "new effect or X"
    } else if l.kinds.contains("Ability::WithPresentation") {
        "presentation label"
    } else {
        "proof-of-concept shapes"
    }
}

#[test]
fn census_ratchet() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (front, cards) = lower::census(&rel).expect("the faces decode");
    // The pipeline census: the front end's refusals, then the compiler's.
    let mut c = Census::default();
    for (k, n) in &front.refusing {
        c.refusing.insert(k.clone(), *n);
    }
    let mut compiled = 0;
    let mut families = std::collections::BTreeMap::<&str, usize>::new();
    let st = gx_compile::filter::Subtypes::default();
    for l in &cards {
        match gx_compile::layout::compile(&l.card, &st) {
            Ok(r) => {
                compiled += 1;
                *families.entry(family(l, &r)).or_default() += 1;
            }
            Err(k) => *c.refusing.entry(k).or_default() += 1,
        }
    }
    for (f, n) in &families {
        println!("census: family {f}\t{n}");
    }
    let now = render(front.cards, front.lowerable, compiled, &c);
    print!("census:\n{now}");
    let mut sole: Vec<_> = front.sole.iter().collect();
    sole.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, n) in sole.into_iter().take(TOP) {
        println!("census: sole {k}\t{n}");
    }
    for (k, n) in c
        .refusing
        .iter()
        .filter(|(k, _)| k.starts_with("engine:") || k.starts_with("compile:"))
    {
        println!("census: compile {k}\t{n}");
    }
    if std::env::var_os("GX_CENSUS_PIN").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/census.counts");
        std::fs::write(path, &now).expect("write the pin");
        return;
    }
    let (lo, co) = (
        pinned("lowered").unwrap_or(0),
        pinned("compiled").unwrap_or(0),
    );
    assert!(
        front.lowerable >= lo && compiled >= co,
        "the census fell: lowered {} (pin {lo}), compiled {compiled} (pin {co})",
        front.lowerable
    );
    assert_eq!(
        now, PINNED,
        "the census moved: re-pin with GX_CENSUS_PIN=1 (counts may only rise)"
    );
}
