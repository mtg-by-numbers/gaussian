//! Interaction template `layer-order-card`: `layer-order` played with real cards for its effects.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Real-card instances of
//! `repl-order` and `layer-order`". The lowered card only picks the card: one static ability
//! over a set of objects whose changes are of the family's kinds. What each change does, its
//! numbers and whom it reaches are read from the card's printed record, and the expected
//! characteristics are [`layers::eval`] over them, so a wrong lowering fails a fact instead of
//! being tested against itself.

use super::expand::{self, Bindings, fnv1a};
use super::face::{Ab, Corpus, Face, arr_at, at, int_at, str_at};
use super::interact::combinations;
use super::layers::{self, CREATURE, Chars, Part};
use super::{Case, Expansion};
use gx_front::ir::ability::Ability;
use gx_front::ir::cda::CdaChange;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::statics::Scope;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use std::collections::BTreeMap;

const TPL: &str = include_str!("../../templates/layer-order-card.tpl");
const LETTERS: [char; 2] = ['a', 'b'];

/// The keywords, as scenario words, that a printed static may grant or take away and that a
/// source may have: none of them does anything as a card moves to the battlefield.
const QUIET: [&str; 21] = [
    "flying",
    "reach",
    "first-strike",
    "double-strike",
    "deathtouch",
    "lifelink",
    "trample",
    "vigilance",
    "haste",
    "menace",
    "defender",
    "indestructible",
    "hexproof",
    "shroud",
    "flash",
    "infect",
    "wither",
    "fear",
    "intimidate",
    "shadow",
    "skulk",
];

/// The scenario word of a printed keyword name (`DoubleStrike` is `double-strike`), if quiet.
pub fn word(name: &str) -> Option<String> {
    let mut w = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            w.push('-');
        }
        w.push(ch.to_ascii_lowercase());
    }
    QUIET.contains(&w.as_str()).then_some(w)
}

/// One printed change, with keywords as scenario words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Eff {
    /// Sublayer 7c: add to power and toughness.
    Pump(i16, i16),
    /// Sublayer 7b: base power and toughness become these.
    SetPt(i16, i16),
    /// Layer 6: gains the keyword.
    Grant(String),
    /// Layer 6: loses the keyword.
    Lose(String),
    /// Layer 6: loses every ability.
    LoseAll,
    /// Layer 5: colour bits in W U B R G order, set (`true`) or added.
    Colour(bool, u8),
}

/// Whom a printed static reaches among creatures, relative to its controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    All,
    You,
    Opponents,
}

/// What the printed record says one card's static does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printed {
    pub effs: Vec<Eff>,
    pub reach: Reach,
    /// "Other": never its own source.
    pub other: bool,
}

/// The shape class of a lowered card: its one static ability, over a set of objects and with no
/// condition, and each change of it of the family's kinds with fixed numbers.
pub fn class(l: &Lowered) -> Option<String> {
    let mut st = l.card.abilities.iter().filter_map(|a| match a {
        Ability::Static(s) => Some(s),
        _ => None,
    });
    let (Some(s), None) = (st.next(), st.next()) else {
        return None;
    };
    if s.cond.is_some() || !matches!(s.scope, Scope::Objects(_)) {
        return None;
    }
    let one = |c: &Change| {
        Some(match c {
            Change::Pump {
                power: Amount::Fixed(p),
                toughness: Amount::Fixed(t),
            } => format!("pump{p:+}{t:+}"),
            Change::GrantKeyword(k) => format!("grant-{k:?}"),
            Change::LoseKeyword(k) => format!("lose-{k:?}"),
            Change::Cda(c) if !c.cda => match &c.change {
                CdaChange::SetBasePt(p, t) => format!("set-{p}-{t}"),
                CdaChange::LoseAllAbilities => "lose-all".into(),
                CdaChange::Colors { mode, colours } => format!("colour-{mode:?}-{colours:?}"),
                _ => return None,
            },
            _ => return None,
        })
    };
    let parts: Vec<String> = s.changes.iter().map(one).collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("+"))
}

/// A constant of the change's `args`.
fn constant(c: &Value, k: &str) -> Option<i16> {
    let x = at(c, &["args", k])?;
    (str_at(x, &["kind"]) == Some("Constant")).then_some(())?;
    i16::try_from(int_at(x, &["args"])?).ok()
}

/// One printed change of the family's kinds, or `None`.
fn eff(c: &Value) -> Option<Eff> {
    let args = c.get("args");
    Some(match str_at(c, &["kind"])? {
        "Pump" => Eff::Pump(constant(c, "power")?, constant(c, "toughness")?),
        "SetBasePowerToughness" => Eff::SetPt(constant(c, "power")?, constant(c, "toughness")?),
        // A bare keyword: no parameter.
        "GrantKeyword" if args?.get("args").is_none() => {
            Eff::Grant(word(str_at(args?, &["kind"])?)?)
        }
        "LosesAbility" => {
            let t = args?;
            let bare = str_at(t, &["kind"]) == Some("Term")
                && str_at(t, &["args", "family"]) == Some("CheckHasable")
                && arr_at(t, &["args", "operands"])?.is_empty();
            bare.then_some(())?;
            Eff::Lose(word(str_at(t, &["args", "form"])?)?)
        }
        "RemoveAllAbilities" => Eff::LoseAll,
        "Colors" => {
            let set = match str_at(c, &["args", "mode"])? {
                "Set" => true,
                "Add" => false,
                _ => return None,
            };
            let names = ["White", "Blue", "Black", "Red", "Green"];
            let mut bits = 0u8;
            for k in arr_at(c, &["args", "colors"])? {
                bits |= 1 << names.iter().position(|n| Some(*n) == k.str())?;
            }
            Eff::Colour(set, bits)
        }
        _ => return None,
    })
}

/// Whom the static's objects are: creatures on the battlefield, all, its controller's or its
/// controller's opponents', and maybe not its own source; anything else is refused.
fn reach(o: &Value) -> Option<(Reach, bool)> {
    let zone = str_at(o, &["kind"]) == Some("Zone")
        && str_at(o, &["args", "kind"]) == Some("Permanent")
        && str_at(o, &["args", "scope", "Shared"]) == Some("Battlefield");
    zone.then_some(())?;
    let f = at(o, &["args", "filter"])?;
    let creature = |x: &Value| {
        str_at(x, &["kind"]) == Some("CardType") && str_at(x, &["args"]) == Some("Creature")
    };
    if creature(f) {
        return Some((Reach::All, false));
    }
    (str_at(f, &["kind"]) == Some("AllOf")).then_some(())?;
    let (mut to, mut other, mut seen) = (Reach::All, false, false);
    for x in arr_at(f, &["args"])? {
        let by = |k: &str| str_at(x, &["args", "kind"]) == Some(k);
        let ctl = str_at(x, &["args", "args", "kind"]) == Some("AbilityController");
        match str_at(x, &["kind"])? {
            "CardType" if creature(x) => seen = true,
            "ControlledBy" if ctl && by("One") => to = Reach::You,
            "ControlledBy" if ctl && by("OpponentsOf") => to = Reach::Opponents,
            "Not" if by("SameObject") && str_at(x, &["args", "args", "kind"]) == Some("Source") => {
                other = true;
            }
            _ => return None,
        }
    }
    seen.then_some((to, other))
}

/// Reads the printed record: exactly one static ability, with no condition, over creatures on
/// the battlefield, each change of the family's kinds; besides it only quiet keywords and activated
/// abilities (nothing that acts as the card moves: a mechanic may make a token as it enters, so
/// one is refused). `None` when the record says something this reader does not know: the card is
/// refused and counted.
pub fn printed(f: &Face) -> Option<Printed> {
    let quiet = |a: &Ab| match a.kind.as_str() {
        "Static" | "Activated" => true,
        "Keyword" => a.keyword().and_then(word).is_some(),
        _ => false,
    };
    if !f.abilities.iter().all(quiet) {
        return None;
    }
    let mut st = f.abilities.iter().filter(|a| a.kind == "Static");
    let (Some(s), None) = (st.next(), st.next()) else {
        return None;
    };
    let v = &s.value;
    (str_at(v, &["kind"]) == Some("Ordinary")).then_some(())?;
    let (reach, other) = reach(at(v, &["affected", "Objects"])?)?;
    let effs: Vec<Eff> = arr_at(v, &["changes"])?
        .iter()
        .map(eff)
        .collect::<Option<_>>()?;
    // A creature that loses all abilities loses its own static too (CR 613.1f): not modelled.
    let own_loss = f.is("Creature") && effs.contains(&Eff::LoseAll);
    (!effs.is_empty() && !own_loss).then_some(Printed { effs, reach, other })
}

/// The subject: a creature card and nothing else, whose one printed ability is flying, with a
/// fixed size of at least 3/3.
fn subject(f: &Face) -> bool {
    f.types == ["Creature"]
        && f.abilities.len() == 1
        && f.has_keyword("Flying")
        && f.size.is_some_and(|(p, t)| p >= 3 && t >= 3)
}

/// The part `e` is in [`layers::eval`], with `bit` the keyword bit of a scenario word.
fn part(e: &Eff, bit: impl Fn(&str) -> u8) -> Part {
    match e {
        Eff::Pump(p, t) => Part::Pump(*p, *t),
        Eff::SetPt(p, t) => Part::SetPt(*p, *t),
        Eff::Grant(w) => Part::Grant(bit(w)),
        Eff::Lose(w) => Part::Lose(bit(w)),
        Eff::LoseAll => Part::LoseAll,
        Eff::Colour(true, k) => Part::SetColour(*k),
        Eff::Colour(false, k) => Part::AddColour(*k),
    }
}

/// The seat of a card: its opponent's when it reaches only opponents' creatures, else the
/// subject's (seat 1).
fn seat(p: &Printed) -> usize {
    if p.reach == Reach::Opponents { 2 } else { 1 }
}

/// Whether card `i`'s static reaches object `o` (0 the subject, `1 + j` card `j`) at seat `sat`.
fn covers(cards: &[&(&Face, Printed)], i: usize, o: usize, sat: usize) -> bool {
    let p = &cards[i].1;
    let to = match p.reach {
        Reach::All => true,
        Reach::You => sat == seat(p),
        Reach::Opponents => sat != seat(p),
    };
    to && !(p.other && o == i + 1)
}

/// The subject's characteristics once both cards are in, by [`layers::eval`] over the printed
/// changes in arrival order; `bit` gives a keyword's bit. `None` when a creature would have
/// toughness below 1 after an arrival (it would die, CR 704.5f).
fn settle(s: &Face, cards: [&(&Face, Printed); 2], bit: &dyn Fn(&str) -> u8) -> Option<Chars> {
    let (sp, st) = s.size?;
    let colours = s
        .colours
        .iter()
        .fold(0u8, |b, c| b | "WUBRG".find(*c).map_or(0, |i| 1 << i));
    let subject = Chars {
        power: i16::try_from(sp).ok()?,
        toughness: i16::try_from(st).ok()?,
        types: CREATURE,
        keywords: s
            .keywords
            .iter()
            .filter_map(|k| word(k))
            .fold(0, |b, w| b | bit(&w)),
        colours,
    };
    // The objects: the subject at seat 1, then each card that is a creature, with its printed size.
    let mut objs = vec![(0, 1, subject)];
    for (j, (f, p)) in cards.iter().enumerate() {
        if let (true, Some((pw, tg))) = (f.is("Creature"), f.size) {
            let c = Chars {
                power: i16::try_from(pw).ok()?,
                toughness: i16::try_from(tg).ok()?,
                ..subject
            };
            objs.push((j + 1, seat(p), c));
        }
    }
    // Card `i`'s static is gone when it is a creature that a card here before `k` strips of all
    // abilities (CR 613.1f: its effects never reach the later layers).
    let live = |i: usize, k: usize| {
        let creature = cards[i].0.is("Creature");
        !(0..k).any(|j| {
            j != i
                && creature
                && cards[j].1.effs.contains(&Eff::LoseAll)
                && covers(&cards, j, i + 1, seat(&cards[i].1))
        })
    };
    let after = |o: usize, sat: usize, c: Chars, k: usize| {
        let parts: Vec<Part> = (0..k)
            .filter(|&i| live(i, k) && covers(&cards, i, o, sat))
            .flat_map(|i| cards[i].1.effs.iter().map(|e| part(e, bit)))
            .collect();
        layers::eval(c, &parts)
    };
    for k in 1..=2 {
        let present = objs.iter().filter(|(o, ..)| *o <= k);
        if present
            .into_iter()
            .any(|&(o, sat, c)| after(o, sat, c, k).toughness < 1)
        {
            return None;
        }
    }
    Some(after(0, 1, subject, 2))
}

/// The facts of `end` on the subject: its size, each keyword of `words` and its colours.
fn facts(end: Chars, words: &[String], bit: &dyn Fn(&str) -> u8) -> Vec<String> {
    let mut facts = vec![
        format!("power @s {}", end.power),
        format!("toughness @s {}", end.toughness),
    ];
    for w in words {
        let has = end.keywords & bit(w) != 0;
        let verb = if has { "has-keyword" } else { "not-keyword" };
        facts.push(format!("{verb} @s {w}"));
    }
    let letters: Vec<&str> = ["W", "U", "B", "R", "G"]
        .iter()
        .enumerate()
        .filter(|(i, _)| end.colours & (1 << i) != 0)
        .map(|(_, w)| *w)
        .collect();
    facts.push(if letters.is_empty() {
        "colourless @s".into()
    } else {
        format!("colour @s {}", letters.join(" "))
    });
    facts
}

/// One case, and the subject's characteristics at its end: the subject and two cards arriving in
/// `cards` order. `None` when [`settle`] refuses it or the keywords do not fit.
fn case(s: &Face, cards: [&(&Face, Printed); 2]) -> Option<(Case, Chars)> {
    let mut words: Vec<String> = s.keywords.iter().filter_map(|k| word(k)).collect();
    for e in cards.iter().flat_map(|(_, p)| &p.effs) {
        if let Eff::Grant(w) | Eff::Lose(w) = e {
            words.push(w.clone());
        }
    }
    words.sort_unstable();
    words.dedup();
    (words.len() <= 8).then_some(())?;
    let bit = |w: &str| words.iter().position(|x| x == w).map_or(0, |i| 1u8 << i);
    let end = settle(s, cards, &bit)?;
    let facts = facts(end, &words, &bit);
    let mut defs = vec![format!("def \"Gen Card S\" oracle {}", s.oracle_id)];
    let (mut hand, mut acts) = (Vec::new(), Vec::new());
    for (i, (f, p)) in cards.iter().enumerate() {
        let (name, h) = (
            format!("Gen Card {}", LETTERS[i].to_ascii_uppercase()),
            LETTERS[i],
        );
        defs.push(format!("def \"{name}\" oracle {}", f.oracle_id));
        hand.push(format!("card p{} hand \"{name}\" as @{h}", seat(p)));
        // An op, not a cast: the card arrives with no spell or trigger on the stack.
        acts.push(format!("p1 op MOVE @{h} battlefield"));
    }
    let head = |f: &Face| f.oracle_id.get(..8).unwrap_or(&f.oracle_id).to_string();
    let b = Bindings::from([
        (
            "name",
            format!(
                "tpl-layer-order-card-{}-{}",
                head(cards[0].0),
                head(cards[1].0)
            ),
        ),
        ("defs", defs.join("\n")),
        ("hand", hand.join("\n")),
        ("arrivals", acts.join("\n")),
        ("facts", facts.join("\n")),
    ]);
    Some((Case::new("layer-order-card", &b, TPL), end))
}

/// The `layer-order-card` expander. Cards whose printed record has a static ability are lowered
/// alone and classed by [`class`]; `expand::pick` keeps 3 per class that compile and whose
/// printed record [`printed`] reads. The subject is the first supported face in Oracle-id order
/// that [`subject`] accepts. Each pair of kept cards arrives in pick order, and in the other order
/// too when the two orders end differently (a timestamp decides, CR 613.7). Ranked: those pairs
/// first, then pairs with a change beyond a pump or a keyword grant, then the rest, each rank in
/// FNV-1a order of the case name; the first `expand::CAP` cases are kept.
pub fn expand_layer_order_card(corpus: &Corpus) -> Expansion {
    let classes: BTreeMap<&str, String> = corpus
        .faces
        .iter()
        .filter(|f| f.abilities.iter().any(|a| a.kind == "Static"))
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
    let Some(s) = corpus.first(subject) else {
        return Expansion::default();
    };
    let cards: Vec<(&Face, Printed)> = p
        .faces
        .iter()
        .filter_map(|f| Some((*f, printed(f)?)))
        .collect();
    let plain = |p: &Printed| {
        p.effs
            .iter()
            .all(|e| matches!(e, Eff::Pump(..) | Eff::Grant(_)))
    };
    let mut ranked = Vec::new();
    for ij in combinations(cards.len(), 2) {
        let (a, b) = (&cards[ij[0]], &cards[ij[1]]);
        let Some((ab, end)) = case(s, [a, b]) else {
            continue;
        };
        let rank = match case(s, [b, a]) {
            Some((ba, other)) if other != end => {
                ranked.push((0, ba));
                0
            }
            _ if plain(&a.1) && plain(&b.1) => 2,
            _ => 1,
        };
        ranked.push((rank, ab));
    }
    ranked.sort_by_key(|(r, c)| (*r, fnv1a(&c.name)));
    let mut cases: Vec<Case> = ranked.into_iter().map(|(_, c)| c).collect();
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: p.unsupported,
    }
}
