//! Interaction template `damage-assign`: a blocked attacker's combat damage division.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The family reads no card. Expected facts come from [`range`], written from the rule over the
//! family's own parameters and never from the engine: a blocked attacker divides its damage
//! among its blockers as its controller chooses, the last blocker taking what is left (CR 510.1c,
//! pinned text, no damage assignment order); a trampler may put damage past its blockers only
//! while each has lethal, which counts damage already marked (702.19b), and one with deathtouch
//! needs 1 (702.2c). Each ask also states the whole range it offers, `offered amount LO..HI`. Blockers have power 0. Deterministic: fixed axes, no sample, no clock.

use super::expand::Bindings;
use super::face::Corpus;
use super::{Case, Expansion};

const TPL: &str = include_str!("../../templates/damage-assign.tpl");

/// A blocker: its toughness and the damage already marked on it.
#[derive(Clone, Copy)]
struct Guard {
    toughness: u32,
    marked: u32,
}

/// The attacker's keywords.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Kind {
    trample: bool,
    deathtouch: bool,
}

impl Kind {
    const ALL: [Kind; 4] = [
        Kind {
            trample: false,
            deathtouch: false,
        },
        Kind {
            trample: true,
            deathtouch: false,
        },
        Kind {
            trample: false,
            deathtouch: true,
        },
        Kind {
            trample: true,
            deathtouch: true,
        },
    ];

    fn word(self) -> &'static str {
        match (self.trample, self.deathtouch) {
            (false, false) => "plain",
            (true, false) => "trample",
            (false, true) => "deathtouch",
            (true, true) => "trample-deathtouch",
        }
    }

    fn keywords(self) -> &'static str {
        match (self.trample, self.deathtouch) {
            (false, false) => "",
            (true, false) => " keywords trample",
            (false, true) => " keywords deathtouch",
            (true, true) => " keywords trample deathtouch",
        }
    }
}

/// Damage that is lethal to `g` from this attacker (CR 702.2c, 120.6): what it has left, or 1.
pub fn lethal(g: (u32, u32), deathtouch: bool) -> u32 {
    if deathtouch {
        1
    } else {
        g.0.saturating_sub(g.1)
    }
}

/// The amounts blocker `i` of `n` may take with `left` to divide: `(lo, hi)`. Any amount for a
/// blocker that is not last; the last takes all that is left, unless the attacker tramples and
/// every earlier blocker has lethal (`open`), when it needs only its own lethal (CR 510.1c,
/// 702.19b).
pub fn range(left: u32, lethal: u32, last: bool, trample_open: bool) -> (u32, u32) {
    match (last, trample_open) {
        (true, false) => (left, left),
        (true, true) => (lethal.min(left), left),
        _ => (0, left),
    }
}

/// One division the seat answers: for each blocker its `(lo, hi)` and its amount, and the rest.
#[derive(Clone, Default)]
struct Walk {
    ranges: Vec<(u32, u32)>,
    amounts: Vec<u32>,
    player: u32,
}

/// Every division reached by answering each ask with its fewest or its most legal amount.
fn walks(power: u32, kind: Kind, guards: &[Guard]) -> Vec<Walk> {
    fn go(
        (power, kind, guards): (u32, Kind, &[Guard]),
        (left, open): (u32, bool),
        w: &Walk,
        out: &mut Vec<Walk>,
    ) {
        let i = w.amounts.len();
        let Some(g) = guards.get(i) else {
            let player = if kind.trample && open { left } else { 0 };
            out.push(Walk {
                player,
                ..w.clone()
            });
            return;
        };
        let l = lethal((g.toughness, g.marked), kind.deathtouch);
        let (lo, hi) = range(left, l, i + 1 == guards.len(), open);
        let ends: &[u32] = if lo == hi { &[lo] } else { &[lo, hi] };
        for &a in ends {
            let mut next = w.clone();
            next.ranges.push((lo, hi));
            next.amounts.push(a);
            go(
                (power, kind, guards),
                (left - a, open && a >= l),
                &next,
                out,
            );
        }
    }
    let mut out = Vec::new();
    go(
        (power, kind, guards),
        (power, kind.trample),
        &Walk::default(),
        &mut out,
    );
    out
}

/// One case: the attacker, its blockers, the table and one division.
struct Assign {
    power: u32,
    kind: Kind,
    guards: Vec<Guard>,
    seats: u8,
    walk: Walk,
}

impl Assign {
    fn name(&self) -> String {
        let g: Vec<String> = self
            .guards
            .iter()
            .map(|g| format!("{}m{}", g.toughness, g.marked))
            .collect();
        let a: Vec<String> = self.walk.amounts.iter().map(u32::to_string).collect();
        format!(
            "tpl-damage-assign-{}-p{}-b{}-a{}-s{}",
            self.kind.word(),
            self.power,
            g.join("-"),
            a.join("-"),
            self.seats
        )
    }

    /// Whether blocker `i` died: it took its lethal (CR 704.5g, 704.5h).
    fn dies(&self, i: usize) -> bool {
        let g = self.guards[i];
        self.walk.amounts[i] >= lethal((g.toughness, g.marked), self.kind.deathtouch)
            && self.walk.amounts[i] > 0
    }

    /// Every seat passes once, the active seat first.
    fn passes(&self) -> String {
        (1..=self.seats)
            .map(|s| format!("p{s} pass"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn case(&self) -> Case {
        let n = self.guards.len();
        let mut def = vec![format!(
            "def \"Gen Charger\" creature {}/9{}",
            self.power,
            self.kind.keywords()
        )];
        let mut setup = vec!["card p1 battlefield \"Gen Charger\" as @att".to_string()];
        for (i, g) in self.guards.iter().enumerate() {
            let mark = if g.marked > 0 {
                format!(" damage {}", g.marked)
            } else {
                String::new()
            };
            def.push(format!(
                "def \"Gen Guard {}\" creature 0/{}",
                i + 1,
                g.toughness
            ));
            setup.push(format!(
                "card p2 battlefield \"Gen Guard {}\" as @b{}{mark}",
                i + 1,
                i + 1
            ));
        }
        setup.extend((1..=self.seats).map(|s| format!("card p{s} library \"Filler Card\" x 5")));
        let mut actions = vec![self.passes(), "p1 attack @att p2".into(), self.passes()];
        actions.extend((1..=n).map(|i| format!("p2 block @b{i} @att")));
        actions.push(self.passes());
        let mut text = actions.join("\n");
        for (i, &(lo, hi)) in self.walk.ranges.iter().enumerate() {
            if lo == hi {
                continue;
            }
            text += &format!(
                "\n\n[expect]\ndecision p1 choose damage\noffered amount {lo}..{hi}\n\n[actions]\n"
            );
            text += &format!("p1 choose {}", self.walk.amounts[i]);
        }
        text += "\np1 pass-to p1 main2";
        let mut facts = vec![format!("life p2 {}", 20 - self.walk.player)];
        for (i, g) in self.guards.iter().enumerate() {
            if self.dies(i) {
                facts.push(format!("zone @b{} graveyard", i + 1));
            } else {
                facts.push(format!("zone @b{} battlefield", i + 1));
                facts.push(format!(
                    "damage @b{} {}",
                    i + 1,
                    g.marked + self.walk.amounts[i]
                ));
            }
        }
        let b = Bindings::from([
            ("name", self.name()),
            ("cites", "510.1c 702.19b 702.2c".into()),
            ("source", "510.1c".into()),
            ("seats", self.seats.to_string()),
            ("def", def.join("\n")),
            ("setup", setup.join("\n")),
            ("actions", text),
            ("facts", facts.join("\n")),
        ]);
        Case::new("damage-assign", &b, TPL)
    }
}

/// The blocker rows crossed: one, and two, with damage already marked on the first.
const GUARDS: [&[(u32, u32)]; 5] = [
    &[(3, 0)],
    &[(3, 2)],
    &[(2, 0), (3, 0)],
    &[(3, 2), (1, 0)],
    &[(1, 0), (4, 3)],
];

/// Every case, in a fixed order: each keyword set, power 1, 3 and 5, each blocker row, two seats
/// and four, and each division the asks allow. No sample: the family is under `expand::CAP`.
pub fn cases() -> Vec<Case> {
    let rows = Kind::ALL
        .iter()
        .flat_map(|&k| [1, 3, 5].map(move |p| (k, p)))
        .flat_map(|(k, p)| GUARDS.iter().map(move |r| (k, p, *r)));
    let mut out = Vec::new();
    for (kind, power, row) in rows {
        let guards: Vec<Guard> = row
            .iter()
            .map(|&(toughness, marked)| Guard { toughness, marked })
            .collect();
        for walk in walks(power, kind, &guards) {
            out.extend([2, 4].map(|seats| {
                Assign {
                    power,
                    kind,
                    guards: guards.clone(),
                    seats,
                    walk: walk.clone(),
                }
                .case()
            }));
        }
    }
    out
}

/// The `damage-assign` expander: it reads no card, so it ignores the corpus.
pub fn expand_damage_assign(_: &Corpus) -> Expansion {
    Expansion {
        cases: cases(),
        unsupported: 0,
    }
}
