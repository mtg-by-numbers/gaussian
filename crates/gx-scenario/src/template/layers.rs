//! Interaction template `layer-order`: several continuous effects on one creature.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The family reads no card. An expected fact comes from [`eval`], a reference evaluator
//! written from CR 613 over the family's own parameters, never from the engine: the layers
//! apply in order (613.1d to 613.1f, then 613.4b to 613.4d), and within one layer or sublayer
//! by timestamp (613.7), which here is the arrival order (613.7a for a static's source,
//! 613.7b for a resolved spell's effect). No effect here depends on another (613.8).
//! Deterministic: fixed axes, a sample by FNV-1a, no clock, no random source.

use super::expand::{Bindings, fnv1a};
use super::face::Corpus;
use super::interact::{combinations, orders};
use super::{Case, Expansion};

const TPL: &str = include_str!("../../templates/layer-order.tpl");

/// Card type bits of the facts.
pub const ARTIFACT: u8 = 1;
pub const CREATURE: u8 = 2;
pub const ENCHANTMENT: u8 = 4;
/// Keyword bits of the facts.
pub const FLYING: u8 = 1;
pub const VIGILANCE: u8 = 2;
/// Colour bits, in W U B R G order.
pub const BLUE: u8 = 2;
pub const RED: u8 = 8;
pub const GREEN: u8 = 16;

/// The characteristics the facts read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chars {
    pub power: i16,
    pub toughness: i16,
    pub types: u8,
    pub keywords: u8,
    pub colours: u8,
}

/// The subject as printed: a green 2/2 artifact creature with vigilance.
pub const PRINTED: Chars = Chars {
    power: 2,
    toughness: 2,
    types: ARTIFACT | CREATURE,
    keywords: VIGILANCE,
    colours: GREEN,
};

/// What one effect changes, with the layer or sublayer it applies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Layer 4: add card types (CR 613.1d, 205.1b).
    AddType(u8),
    /// Layer 4: the card types become these (CR 613.1d, 205.1a).
    SetType(u8),
    /// Layer 5: the colours become these (CR 613.1e, 105.3).
    SetColour(u8),
    /// Layer 5: add colours (CR 613.1e).
    AddColour(u8),
    /// Layer 6: gain keywords (CR 613.1f).
    Grant(u8),
    /// Layer 6: lose every ability (CR 613.1f, 113.10).
    LoseAll,
    /// Layer 6: lose these keywords (CR 613.1f).
    Lose(u8),
    /// Sublayer 7b: power and toughness become these (CR 613.4b).
    SetPt(i16, i16),
    /// Sublayer 7c: add to power and toughness (CR 613.4c).
    Pump(i16, i16),
    /// Sublayer 7c: this many +1/+1 counters (CR 613.4c).
    Counters(i16),
    /// Sublayer 7d: switch power and toughness (CR 613.4d).
    Switch,
}

impl Part {
    /// Its place in the order of layers and sublayers (CR 613.1, 613.4).
    fn layer(self) -> u8 {
        match self {
            Part::AddType(_) | Part::SetType(_) => 4,
            Part::SetColour(_) | Part::AddColour(_) => 5,
            Part::Grant(_) | Part::LoseAll | Part::Lose(_) => 6,
            Part::SetPt(..) => 7,
            Part::Pump(..) | Part::Counters(_) => 8,
            Part::Switch => 9,
        }
    }

    fn apply(self, c: &mut Chars) {
        match self {
            Part::AddType(t) => c.types |= t,
            Part::SetType(t) => c.types = t,
            Part::SetColour(k) => c.colours = k,
            Part::AddColour(k) => c.colours |= k,
            Part::Grant(k) => c.keywords |= k,
            Part::LoseAll => c.keywords = 0,
            Part::Lose(k) => c.keywords &= !k,
            Part::SetPt(p, t) => (c.power, c.toughness) = (p, t),
            Part::Pump(p, t) => (c.power, c.toughness) = (c.power + p, c.toughness + t),
            Part::Counters(n) => (c.power, c.toughness) = (c.power + n, c.toughness + n),
            Part::Switch => (c.power, c.toughness) = (c.toughness, c.power),
        }
    }
}

/// The characteristics of `printed` under `arrived`, given in arrival (timestamp) order: each
/// layer and sublayer in turn, and within one the effects by timestamp (CR 613.1, 613.4, 613.7).
pub fn eval(printed: Chars, arrived: &[Part]) -> Chars {
    let mut c = printed;
    for layer in 4..=9 {
        for p in arrived.iter().filter(|p| p.layer() == layer) {
            p.apply(&mut c);
        }
    }
    c
}

/// How an effect arrives: its source enters the battlefield, its spell resolves, or an
/// operation puts counters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Src {
    Static,
    Spell,
    Counters,
}

/// One effect of the family: a tag for names, the part, how it arrives, and its def words.
struct Eff {
    tag: &'static str,
    part: Part,
    src: Src,
    words: &'static str,
}

/// The effects crossed: each layer and sublayer the card-table words reach, with statics and
/// spells' effects in the same layer so the two timestamp sources meet. No order of any of them
/// leaves the subject with toughness below 1, so it never dies on the way (CR 704.5f).
const EFFECTS: [Eff; 11] = [
    Eff {
        tag: "set13",
        part: Part::SetPt(1, 3),
        src: Src::Static,
        words: "enchantment set-pt 1/3 your-creatures",
    },
    Eff {
        tag: "set51",
        part: Part::SetPt(5, 1),
        src: Src::Spell,
        words: "instant cost {0} target creature set-pt 5/1 target eot",
    },
    Eff {
        tag: "pump",
        part: Part::Pump(2, 1),
        src: Src::Static,
        words: "enchantment static pump +2/+1 your-creatures",
    },
    Eff {
        tag: "ctr",
        part: Part::Counters(2),
        src: Src::Counters,
        words: "",
    },
    Eff {
        tag: "swap",
        part: Part::Switch,
        src: Src::Static,
        words: "enchantment switch-pt your-creatures",
    },
    Eff {
        tag: "ench",
        part: Part::AddType(ENCHANTMENT),
        src: Src::Static,
        words: "enchantment add-type enchantment your-creatures",
    },
    Eff {
        tag: "cre",
        part: Part::SetType(CREATURE),
        src: Src::Spell,
        words: "instant cost {0} target creature set-type creature target eot",
    },
    Eff {
        tag: "grant",
        part: Part::Grant(FLYING),
        src: Src::Spell,
        words: "instant cost {0} target creature effect grant flying target eot",
    },
    Eff {
        tag: "lose",
        part: Part::LoseAll,
        src: Src::Static,
        words: "enchantment lose-abilities your-creatures",
    },
    Eff {
        tag: "red",
        part: Part::SetColour(RED),
        src: Src::Static,
        words: "enchantment colour-set R your-creatures",
    },
    Eff {
        tag: "blue",
        part: Part::AddColour(BLUE),
        src: Src::Spell,
        words: "instant cost {0} target creature colour-add U target eot",
    },
];

/// The power and toughness effects: every case of these alone is taken.
const PT: usize = 5;

/// The facts of `c` on the subject.
fn facts(c: Chars) -> Vec<String> {
    let mut out = vec![
        format!("power @golem {}", c.power),
        format!("toughness @golem {}", c.toughness),
    ];
    for (bit, w) in [
        (ARTIFACT, "artifact"),
        (CREATURE, "creature"),
        (ENCHANTMENT, "enchantment"),
    ] {
        out.push(format!(
            "{} @golem {w}",
            if c.types & bit != 0 {
                "has-type"
            } else {
                "not-type"
            }
        ));
    }
    for (bit, w) in [(FLYING, "flying"), (VIGILANCE, "vigilance")] {
        out.push(format!(
            "{} @golem {w}",
            if c.keywords & bit != 0 {
                "has-keyword"
            } else {
                "not-keyword"
            }
        ));
    }
    let colours: Vec<&str> = ["W", "U", "B", "R", "G"]
        .iter()
        .enumerate()
        .filter(|(i, _)| c.colours & (1 << i) != 0)
        .map(|(_, w)| *w)
        .collect();
    out.push(if colours.is_empty() {
        "colourless @golem".to_string()
    } else {
        format!("colour @golem {}", colours.join(" "))
    });
    out
}

/// The scenario name: the effects' tags in arrival order.
fn name(arrival: &[usize]) -> String {
    let tags: Vec<&str> = arrival.iter().map(|&i| EFFECTS[i].tag).collect();
    format!("tpl-layer-order-{}", tags.join("-"))
}

/// The case of the effects `EFFECTS[i]` for `i` in `arrival`, arriving in that order.
fn case(arrival: &[usize]) -> Case {
    let (mut defs, mut hand, mut acts) = (Vec::new(), Vec::new(), Vec::new());
    for &i in arrival {
        let e = &EFFECTS[i];
        let name = format!("Gen Layer {}", e.tag);
        if e.src != Src::Counters {
            defs.push(format!("def \"{name}\" {}", e.words));
            hand.push(format!("card p1 hand \"{name}\" as @{}", e.tag));
        }
        match e.src {
            Src::Static => acts.push(format!("p1 op MOVE @{} battlefield", e.tag)),
            Src::Spell => acts.extend([
                format!("p1 cast @{} target @golem", e.tag),
                "p1 pass".into(),
                "p2 pass".into(),
            ]),
            Src::Counters => acts.push("p1 op ADD_COUNTERS @golem +1/+1 2".into()),
        }
    }
    let parts: Vec<Part> = arrival.iter().map(|&i| EFFECTS[i].part).collect();
    let b = Bindings::from([
        ("name", name(arrival)),
        ("defs", defs.join("\n")),
        ("hand", hand.join("\n")),
        ("arrivals", acts.join("\n")),
        ("facts", facts(eval(PRINTED, &parts)).join("\n")),
    ]);
    Case::new("layer-order", &b, TPL)
}

/// Every case of the family, in a fixed order: for 2, 3 and 4 effects, each set of them, each
/// arrival order. Taken: every case of two effects, every case of power and toughness effects
/// alone (where sublayers and timestamps meet), and of the rest the cases whose name's FNV-1a
/// hash is 0 mod 64, which holds the family under `expand::CAP`.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for size in [2, 3, 4] {
        for set in combinations(EFFECTS.len(), size) {
            let pt = set.iter().all(|&i| i < PT);
            for order in orders(size) {
                let arrival: Vec<usize> = order.iter().map(|&k| set[k]).collect();
                if size == 2 || pt || fnv1a(&name(&arrival)).is_multiple_of(64) {
                    out.push(case(&arrival));
                }
            }
        }
    }
    out
}

/// The `layer-order` expander: it reads no card, so it ignores the corpus.
pub fn expand_layer_order(_: &Corpus) -> Expansion {
    Expansion {
        cases: cases(),
        unsupported: 0,
    }
}
