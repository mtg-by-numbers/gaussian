//! Interaction template `repl-order`: several replacement or prevention effects on one event.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The family reads no card: its axes are its own parameters, and an expected fact is the
//! fold of the effects in the picked order, written here from the rule and never from the
//! engine. Deterministic: fixed axes, the size-3 sample by FNV-1a, no clock, no random source.

use super::expand::{Bindings, fnv1a};
use super::face::Corpus;
use super::{Case, Expansion};

const TPL: &str = include_str!("../../templates/repl-order.tpl");
/// The event's amount before any effect applies.
const BASE: u32 = 2;
/// Starting life of every seat (`format duel`).
const LIFE: i64 = 20;
const LETTERS: [char; 3] = ['a', 'b', 'c'];

/// What one effect does to the amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Multiply(u32),
    Add(u32),
    Prevent(u32),
}

/// The amount after `order` applies (CR 616.1f, 614.5: each effect once, in the picked order).
/// An amount of 0 is no event any more, so no later effect applies (CR 614.7; 120.8 for damage).
pub fn fold(amount: u32, order: &[Effect]) -> u32 {
    order.iter().fold(amount, |x, e| match (x, *e) {
        (0, _) => 0,
        (x, Effect::Multiply(n)) => x * n,
        (x, Effect::Add(n)) => x + n,
        (x, Effect::Prevent(n)) => x.saturating_sub(n),
    })
}

/// The event kind: the word of the def line, the DSL action and the sign on life.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gain,
    Lose,
    Damage,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Gain, Kind::Lose, Kind::Damage];

    fn word(self) -> &'static str {
        match self {
            Kind::Gain => "gain-life",
            Kind::Lose => "lose-life",
            Kind::Damage => "damage",
        }
    }

    /// The effects crossed for this kind; only damage can be prevented (CR 615.1).
    fn effects(self) -> Vec<Effect> {
        use Effect::{Add, Multiply, Prevent};
        match self {
            Kind::Damage => vec![Multiply(2), Add(1), Add(2), Prevent(1), Prevent(2)],
            _ => vec![Multiply(2), Multiply(3), Add(1), Add(2)],
        }
    }

    /// The seat's life after an event of `amount`.
    fn life(self, amount: u32) -> i64 {
        match self {
            Kind::Gain => LIFE + i64::from(amount),
            _ => LIFE - i64::from(amount),
        }
    }
}

/// Who controls an effect: the affected seat, an opponent of it, or the first the affected seat
/// and the rest an opponent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Placing {
    Own,
    Opp,
    Mix,
}

impl Placing {
    fn word(self) -> &'static str {
        match self {
            Placing::Own => "own",
            Placing::Opp => "opp",
            Placing::Mix => "mix",
        }
    }
}

fn spell(e: Effect) -> String {
    match e {
        Effect::Multiply(n) => format!("multiply {n}"),
        Effect::Add(n) => format!("add {n}"),
        Effect::Prevent(n) => format!("prevent {n}"),
    }
}

/// The index sets of size `k` out of `n`, in lexicographic order.
pub(super) fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new()];
    for _ in 0..k {
        let mut next = Vec::new();
        for p in &out {
            for i in p.last().map_or(0, |l| l + 1)..n {
                next.push([p.clone(), vec![i]].concat());
            }
        }
        out = next;
    }
    out
}

/// Every order of `0..n`, in lexicographic order.
pub(super) fn orders(n: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new()];
    for _ in 0..n {
        let mut next = Vec::new();
        for p in &out {
            for i in (0..n).filter(|i| !p.contains(i)) {
                next.push([p.clone(), vec![i]].concat());
            }
        }
        out = next;
    }
    out
}

/// One group of the family: effects, who controls them and the table; every pick order is a case.
struct Group {
    kind: Kind,
    effs: Vec<Effect>,
    placing: Placing,
    seats: usize,
    affected: usize,
}

impl Group {
    /// The group's key; the size-3 sample is the groups whose hash is 2 mod 3.
    fn key(&self) -> String {
        let tag: Vec<String> = self
            .effs
            .iter()
            .map(|e| spell(*e).replace(' ', ""))
            .collect();
        format!(
            "{}-{}-{}-s{}",
            self.kind.word(),
            tag.join("-"),
            self.placing.word(),
            self.seats
        )
    }

    /// The seat that controls the effect at `i` when it is not the affected one.
    fn opponent(&self) -> usize {
        if self.affected == 1 { 2 } else { 1 }
    }

    fn own(&self, i: usize) -> bool {
        match self.placing {
            Placing::Own => true,
            Placing::Opp => false,
            Placing::Mix => i == 0,
        }
    }

    fn case(&self, pick: &[usize]) -> Case {
        let (kind, affected) = (self.kind, self.affected);
        let (mut defs, mut setup) = (Vec::new(), Vec::new());
        for (i, e) in self.effs.iter().enumerate() {
            let (who, rel) = if self.own(i) {
                (affected, "controller")
            } else {
                (self.opponent(), "opponent")
            };
            let name = format!("Gen {} {} {rel}", kind.word(), spell(*e)).replace('-', " ");
            defs.push(format!(
                "def \"{name}\" artifact replacement {} {} affected={rel}",
                kind.word(),
                spell(*e)
            ));
            setup.push(format!(
                "card p{who} battlefield \"{name}\" as @{}",
                LETTERS[i]
            ));
        }
        let mut action = Vec::new();
        if kind == Kind::Damage {
            defs.insert(0, format!("def \"Gen Dart\" instant cost {{1}} target any does \"DEAL_DAMAGE ctx.self, r0, #{BASE}; RET\""));
            defs.insert(1, "def \"Gen Spring\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {G}".into());
            setup.push("card p1 battlefield \"Gen Spring\" as @spring".into());
            setup.push("card p1 hand \"Gen Dart\" as @dart".into());
            action.push("p1 activate @spring".to_string());
            action.push(format!("p1 cast @dart target p{affected}"));
            action.extend((1..=self.seats).map(|s| format!("p{s} pass")));
        } else {
            let op = if kind == Kind::Gain {
                "GAIN_LIFE"
            } else {
                "LOSE_LIFE"
            };
            action.push(format!("p1 op {op} p{affected} {BASE}"));
        }
        // A pick is asked while two or more effects wait and the amount is not 0 (CR 616.1, 614.7).
        let (mut x, mut picks) = (BASE, String::new());
        for (step, &i) in pick.iter().enumerate() {
            if pick.len() - step >= 2 && x != 0 {
                picks += &format!(
                    "\n\n[expect]\ndecision p{affected} choose\n\n[actions]\np{affected} choose @{}",
                    LETTERS[i]
                );
            }
            x = fold(x, &[self.effs[i]]);
        }
        let order: Vec<Effect> = pick.iter().map(|&i| self.effs[i]).collect();
        let life = kind.life(fold(BASE, &order));
        let mut facts = vec![format!("life p{affected} {life}")];
        facts.extend(
            (1..=self.seats)
                .filter(|&s| s != affected)
                .map(|s| format!("life p{s} {LIFE}")),
        );
        let name = format!(
            "tpl-repl-order-{}-pick-{}",
            self.key(),
            pick.iter().map(|&i| LETTERS[i]).collect::<String>()
        );
        let libs: Vec<String> = (1..=self.seats)
            .map(|s| format!("card p{s} library \"Filler Card\" x 8"))
            .collect();
        let b = Bindings::from([
            ("name", name),
            ("seats", self.seats.to_string()),
            ("kind", kind.word().into()),
            ("defs", defs.join("\n")),
            ("setup", setup.join("\n")),
            ("libs", libs.join("\n")),
            ("action", action.join("\n")),
            ("picks", picks),
            ("facts", facts.join("\n")),
        ]);
        Case::new("repl-order", &b, TPL)
    }
}

/// Every case of the family, in a fixed order: for each kind, each effect set of size 2 and 3,
/// each placing, two seats (the affected seat is 2) and four (the affected seat is 3, not the
/// active one), every pick order. For size 2 every group; for size 3 a third of the groups,
/// by FNV-1a of the group key (2 mod 3), which holds the family under `expand::CAP`.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for kind in Kind::ALL {
        for size in [2, 3] {
            for g in groups(kind, size) {
                // The size-3 sample: a third of the groups, by the hash of the key.
                if size == 2 || fnv1a(&g.key()) % 3 == 2 {
                    out.extend(orders(size).iter().map(|p| g.case(p)));
                }
            }
        }
    }
    out
}

/// The groups of `kind` with `size` effects: each effect set, each placing, each table.
fn groups(kind: Kind, size: usize) -> Vec<Group> {
    let all = kind.effects();
    let tables = [(2, 2), (4, 3)];
    let placings = [Placing::Own, Placing::Opp, Placing::Mix];
    let mut out = Vec::new();
    for combo in combinations(all.len(), size) {
        let effs: Vec<Effect> = combo.iter().map(|&i| all[i]).collect();
        for (placing, (seats, affected)) in placings.iter().flat_map(|p| tables.map(|t| (*p, t))) {
            out.push(Group {
                kind,
                effs: effs.clone(),
                placing,
                seats,
                affected,
            });
        }
    }
    out
}

/// The `repl-order` expander: it reads no card, so it ignores the corpus.
pub fn expand_repl_order(_: &Corpus) -> Expansion {
    Expansion {
        cases: cases(),
        unsupported: 0,
    }
}
