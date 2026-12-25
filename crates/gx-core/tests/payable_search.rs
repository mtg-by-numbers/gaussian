//! A generated search over small boards of invented cards (#6704): the priority listing offers a
//! spell exactly when some order of mana abilities pays for it (CR 601.2g, 601.2h, 605.3a, 118.3).
//!
//! The answer comes from a player that knows nothing of the engine ([`reach_from`]): from the board it
//! activates every mana ability it can, in every order, and keeps each position it meets. The
//! listing is then asked about every pool met, and about one pip more, with the permanents in
//! every slot order and with flexible sources off and on. Both directions count: a spell that can
//! be paid and is not listed, and one that is listed and cannot be paid.
//!
//! What the listing gets wrong today is in [`known`], and that list may only shrink: a row that is
//! not in it fails, and so does a row in it that is wrong no longer (or wrong less often). Delete
//! such a row; add none.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};

use gx_compile::layout::types as ty;
use gx_state::mutant::limit::{self, Limit};

#[path = "payable_search/amounts.rs"]
mod amounts;
#[path = "payable_search/engine.rs"]
mod engine;
#[path = "payable_search/judge.rs"]
mod judge;
#[path = "payable_search/known.rs"]
mod known;
#[path = "payable_search/listed.rs"]
mod listed;

/// Mana by colour: black, red, green, colourless.
type Pool = [u8; 4];

/// What a mana ability costs besides `{T}`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cost {
    None,
    /// Sacrifice this.
    Itself,
    /// Sacrifice a permanent of this card type.
    Sacrifice(u16),
    /// Tap an untapped creature.
    TapCreature,
    Discard,
    /// Exile a card from your graveyard.
    ExileFromYard,
    TwoLife,
    /// Sacrifice a creature with toughness 1 or greater.
    SacrificeSound,
    /// Put a -0/-1 counter on this, once each turn.
    Counter,
    /// Nothing, and only while you control a creature with toughness 1 or greater.
    WhileSound,
    /// Sacrifice two creatures.
    SacrificeTwo,
    /// Tap two untapped creatures.
    TapTwo,
}

/// How much mana an ability adds, read when it resolves (CR 605.3b).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Amount {
    /// What it says.
    Printed,
    /// That for each creature its player controls.
    PerCreature,
    /// That, or twice as much with three or more creatures.
    WithThree,
    /// Two mana of different colours (CR 106.1b), whatever it says.
    Different,
    /// That for each card in its player's graveyard.
    PerDead,
}

/// A mana ability: whether it has `{T}`, its other cost, and the mana it adds (one colour); then the
/// generic mana it costs, and how much it adds.
#[derive(Clone, Copy)]
struct Act {
    tap: bool,
    cost: Cost,
    made: Pool,
    fee: u8,
    amount: Amount,
}
const fn act(tap: bool, cost: Cost, made: Pool) -> Act {
    Act { tap, cost, made, fee: 0, amount: Amount::Printed }
}
/// An ability with `{T}` that costs `fee` and adds `amount` of `made`.
const fn varies(fee: u8, amount: Amount, made: Pool) -> Act {
    Act { fee, amount, ..act(true, Cost::None, made) }
}

struct Card {
    name: &'static str,
    types: u16,
    acts: &'static [Act],
}
const fn card(name: &'static str, types: u16, acts: &'static [Act]) -> Card {
    Card { name, types, acts }
}

const CREATURE: Cost = Cost::Sacrifice(ty::CREATURE);
const ARTIFACT: Cost = Cost::Sacrifice(ty::ARTIFACT);
const B: Pool = [1, 0, 0, 0];
const BB: Pool = [2, 0, 0, 0];
const R: Pool = [0, 1, 0, 0];
const RR: Pool = [0, 2, 0, 0];
const G: Pool = [0, 0, 1, 0];
const GG: Pool = [0, 0, 2, 0];
const GGG: Pool = [0, 0, 3, 0];
const C: Pool = [0, 0, 0, 1];
const CC: Pool = [0, 0, 0, 2];

/// How many of [`CARDS`] the boards of [`pairs`] and [`deal`] are made of: those with a printed
/// amount and no mana in a cost.
const PLAIN: usize = 19;

/// The invented cards.
static CARDS: [Card; PLAIN + 7 + 7 + 7] = [
    card("PLINTH", ty::ARTIFACT, &[act(false, CREATURE, CC)]),
    card("CENSER", ty::ARTIFACT, &[act(false, CREATURE, B)]),
    card("MOSS", ty::CREATURE, &[act(true, Cost::None, G)]),
    card("HUSK", ty::CREATURE, &[]),
    card("SPIRE", ty::LAND, &[act(true, Cost::None, C), act(true, CREATURE, BB)]),
    card("WISP", ty::CREATURE, &[act(false, Cost::Itself, G)]),
    card("KILN", ty::CREATURE, &[act(true, ARTIFACT, RR)]),
    card("SEED", ty::ARTIFACT, &[act(true, Cost::Itself, GGG)]),
    card("LENS", ty::LAND, &[act(true, Cost::None, C)]),
    card("PEAT", ty::CREATURE, &[act(true, Cost::None, B)]),
    card("CAIRN", ty::LAND, &[act(true, ARTIFACT, BB)]),
    card("FEN", ty::LAND, &[act(false, CREATURE, G)]),
    card("DOLL", ty::ARTIFACT | ty::CREATURE, &[]),
    card("CHIT", ty::ARTIFACT, &[]),
    card("HAVEN", ty::LAND, &[act(true, Cost::TapCreature, BB)]),
    card("LOOM", ty::ARTIFACT, &[act(false, Cost::TapCreature, G)]),
    card("WITCH", ty::CREATURE, &[act(true, Cost::Discard, RR)]),
    card("TOMB", ty::LAND, &[act(true, Cost::ExileFromYard, RR)]),
    card("LEECH", ty::LAND, &[act(true, Cost::TwoLife, BB)]),
    card("GROVE", ty::LAND, &[varies(0, Amount::PerCreature, G)]),
    card("CISTERN", ty::LAND, &[varies(2, Amount::PerCreature, B)]),
    card("HEARTH", ty::CREATURE, &[varies(0, Amount::WithThree, G)]),
    card("FORGE", ty::LAND, &[varies(1, Amount::WithThree, BB)]),
    card("BRIAR", ty::CREATURE, &[act(false, Cost::Counter, G)]),
    card("SCALE", ty::ARTIFACT, &[act(false, Cost::SacrificeSound, B)]),
    card("VAULT", ty::LAND, &[Act { fee: 1, ..act(true, Cost::WhileSound, BB) }]),
    card("MAW", ty::CREATURE, &[act(false, CREATURE, R)]),
    card("PYRE", ty::LAND, &[act(true, CREATURE, R)]),
    card("CRYPT", ty::LAND, &[act(true, CREATURE, BB)]),
    card("GHOUL", ty::CREATURE, &[act(true, CREATURE, BB)]),
    card("ALTAR", ty::ARTIFACT, &[act(false, Cost::SacrificeTwo, GGG)]),
    card("POLLEN", ty::CREATURE, &[act(true, Cost::TapCreature, B)]),
    card("BRACE", ty::ARTIFACT, &[act(false, Cost::TapTwo, B)]),
    card("PRISM", ty::ARTIFACT, &[varies(0, Amount::Different, C)]),
    card("ORB", ty::ARTIFACT, &[varies(2, Amount::Different, C)]),
    card("BELLOWS", ty::LAND, &[act(false, ARTIFACT, R)]),
    card("FUSE", ty::ARTIFACT, &[Act { fee: 1, ..act(true, Cost::Itself, GG) }]),
    card("VIGIL", ty::LAND, &[varies(0, Amount::PerDead, G)]),
    card("IMP", ty::ARTIFACT, &[act(false, Cost::Discard, R)]),
    // "Whenever a player discards a card": it does nothing.
    card("EAR", ty::ENCHANTMENT, &[]),
];

/// The spell: only its mana, or with convoke, or with "as an additional cost, sacrifice a creature".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Plain,
    Convoke,
    Sacrifice,
    /// From the graveyard for this cost (CR 702.34a), and with a creature to sacrifice besides.
    Flashback,
    FlashbackSacrifice,
    /// From the graveyard for this cost and two other cards there, exiled (CR 702.138a).
    Escape,
    /// The second half of a split card (CR 709.3).
    Half,
    /// For this cost and the tap of an untapped artifact, rather than a mana cost nobody can pay
    /// (CR 118.9).
    Alternative,
}

/// What each board has besides its permanents: one other card in hand, one card in the graveyard,
/// and life for one [`Cost::TwoLife`].
const HAND: u8 = 1;
const YARD: u8 = 1;
const LIFE: u8 = 3;

/// A position of the player: a bit for each permanent tapped and gone, and the rest it has.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct At {
    tapped: u8,
    gone: u8,
    /// The permanents whose [`Cost::Counter`] was paid.
    marked: u8,
    hand: u8,
    yard: u8,
    life: u8,
    pool: Pool,
}

/// Every position after one activation of `a` by permanent `p`.
fn activate(cards: &[usize], at: At, p: usize, a: &Act) -> Vec<At> {
    let (mut s, me) = (at, 1u8 << p);
    if at.gone & me != 0 || a.tap && at.tapped & me != 0 {
        return vec![];
    }
    if a.tap {
        s.tapped |= me;
    }
    if a.fee > 0 {
        // Its mana is paid first, in every way (CR 605.3a).
        let free = Act { fee: 0, ..*a };
        let ways = spend(at.pool, a.fee).into_iter();
        return ways.flat_map(|pool| activate(cards, At { pool, ..at }, p, &free)).collect();
    }
    let creature = |&q: &usize| CARDS[cards[q]].types & ty::CREATURE != 0 && at.gone & 1 << q == 0;
    let creatures = (0..cards.len()).filter(creature).count() as u8;
    let times = match a.amount {
        Amount::Printed => 1,
        Amount::PerCreature => creatures,
        Amount::PerDead => at.yard,
        Amount::WithThree => 1 + u8::from(creatures >= 3),
        Amount::Different => {
            // White and blue pay only generic pips here, as the last place of a pool does.
            let sets = (0..5usize).flat_map(|i| (i + 1..5).map(move |j| [i, j]));
            let add = |two: [usize; 2]| {
                let mut s = s;
                two.iter().for_each(|&k| s.pool[k.min(3)] += 1);
                s
            };
            return sets.map(add).collect();
        }
    };
    (0..4).for_each(|k| s.pool[k] += times * a.made[k]);
    let of = |t: u16| {
        (0..cards.len()).filter(move |&q| at.gone & 1 << q == 0 && CARDS[cards[q]].types & t != 0)
    };
    let lose = |q: usize| At { gone: s.gone | 1 << q, yard: s.yard + 1, ..s };
    let idle = |q: &usize| s.tapped & 1 << q == 0;
    let two = |from: Vec<usize>| {
        let sets = 0..1u8 << cards.len();
        let all = from.iter().fold(0u8, |m, q| m | 1 << q);
        sets.filter(move |m| m.count_ones() == 2 && m & !all == 0)
    };
    match a.cost {
        Cost::None => vec![s],
        Cost::Itself => vec![lose(p)],
        Cost::Sacrifice(t) => of(t).map(lose).collect(),
        Cost::SacrificeSound => {
            of(ty::CREATURE).filter(|q| s.marked & 1 << q == 0).map(lose).collect()
        }
        Cost::TapCreature => of(ty::CREATURE)
            .filter(|q| s.tapped & 1 << q == 0)
            .map(|q| At { tapped: s.tapped | 1 << q, ..s })
            .collect(),
        Cost::SacrificeTwo => two(of(ty::CREATURE).collect())
            .map(|m| At { gone: s.gone | m, yard: s.yard + 2, ..s })
            .collect(),
        Cost::TapTwo => two(of(ty::CREATURE).filter(idle).collect())
            .map(|m| At { tapped: s.tapped | m, ..s })
            .collect(),
        Cost::Discard if s.hand > 0 => vec![At { hand: s.hand - 1, yard: s.yard + 1, ..s }],
        Cost::ExileFromYard if s.yard > 0 => vec![At { yard: s.yard - 1, ..s }],
        Cost::Counter if s.marked & me == 0 => vec![At { marked: s.marked | me, ..s }],
        Cost::WhileSound if of(ty::CREATURE).any(|q| s.marked & 1 << q == 0) => vec![s],
        Cost::TwoLife if s.life >= 2 => vec![At { life: s.life - 2, ..s }],
        _ => vec![],
    }
}

/// What can be left of `pool` once `n` mana of any type is paid.
fn spend(pool: Pool, n: u8) -> Vec<Pool> {
    let mut left = BTreeSet::from([pool]);
    for _ in 0..n {
        let one = |p: Pool| {
            (0..4).filter(move |&k| p[k] > 0).map(move |k| {
                let mut p = p;
                p[k] -= 1;
                p
            })
        };
        left = left.into_iter().flat_map(one).collect();
    }
    left.into_iter().collect()
}

/// The untouched board.
fn start() -> At {
    At { tapped: 0, gone: 0, marked: 0, hand: HAND, yard: YARD, life: LIFE, pool: [0; 4] }
}

/// Every position some order of activations reaches from `start` (CR 605.3a).
fn reach_from(cards: &[usize], start: At) -> BTreeSet<At> {
    let (mut seen, mut open) = (BTreeSet::from([start]), vec![start]);
    while let Some(at) = open.pop() {
        for (p, &c) in cards.iter().enumerate() {
            for s in CARDS[c].acts.iter().flat_map(|a| activate(cards, at, p, a)) {
                if seen.insert(s) {
                    open.push(s);
                }
            }
        }
    }
    seen
}

/// Black, red, green and generic pips.
type Pips = (u8, u8, u8, u8);

/// The pools the spell can be paid from: each with the generic pips convoke adds, and for the
/// sacrifice only where a creature is left (tapped or not, CR 701.21a) after the mana (CR 601.2h).
fn pools(cards: &[usize], mode: Mode) -> BTreeSet<(Pool, u8)> {
    pools_from(cards, start(), mode)
}

/// [`pools`] from the position `start` on.
fn pools_from(cards: &[usize], start: At, mode: Mode) -> BTreeSet<(Pool, u8)> {
    let left = |at: &At, no: u8| {
        let live = |&q: &usize| CARDS[cards[q]].types & ty::CREATURE != 0 && no & 1 << q == 0;
        debug_assert!(no & at.gone == at.gone);
        (0..cards.len()).filter(live).count() as u8
    };
    let all = reach_from(cards, start);
    let way = |at: &At| match mode {
        Mode::Plain | Mode::Flashback | Mode::Half => Some((at.pool, 0)),
        Mode::Escape => (at.yard >= 2).then_some((at.pool, 0)),
        Mode::Convoke => Some((at.pool, left(at, at.gone | at.tapped))),
        Mode::Alternative => {
            let idle = |&q: &usize| (at.gone | at.tapped) >> q & 1 == 0;
            let artifact = |&q: &usize| CARDS[cards[q]].types & ty::ARTIFACT != 0;
            let some = (0..cards.len()).filter(idle).any(|q| artifact(&q));
            some.then_some((at.pool, 0))
        }
        Mode::Sacrifice | Mode::FlashbackSacrifice => (left(at, at.gone) > 0).then_some((at.pool, 0)),
    };
    all.iter().filter_map(way).collect()
}

fn payable(pools: &BTreeSet<(Pool, u8)>, (b, r, g, n): Pips) -> bool {
    pools.iter().any(|&(p, more)| {
        p[0] >= b && p[1] >= r && p[2] >= g && engine::total(p) + more >= b + r + g + n
    })
}

/// The costs asked about: every pool of `cards` whatever the spell takes, each with the convoke
/// pips it can add, and each of these with one pip more.
fn costs(cards: &[usize], mode: Mode) -> Vec<Pips> {
    let mut out = vec![];
    let mut from = pools(cards, Mode::Plain);
    from.extend(pools(cards, mode));
    for (p, more) in from {
        for (b, r, g, n) in [(0, 0, 0, 0), (0, 0, 0, 1), (1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0)] {
            out.push((p[0] + b, p[1] + r, p[2] + g, p[3] + more + n));
        }
    }
    out.sort_unstable();
    out.dedup();
    out.retain(|&c| c != (0, 0, 0, 0));
    out
}

/// Every slot order of `cards`, once each.
fn orders(cards: &[usize]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![vec![]];
    for &c in cards {
        let at = |o: Vec<usize>| (0..=o.len()).map(move |i| [&o[..i], &[c], &o[i..]].concat());
        out = out.into_iter().flat_map(at).collect();
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// How often each question is answered wrongly, by board and then by cost; the cost with `!` is
/// listed and cannot be paid, without it can be paid and is not listed.
type Wrong = BTreeMap<String, BTreeMap<String, u32>>;

/// Every board of two of [`CARDS`], the same card twice included.
fn pairs() -> Vec<Vec<usize>> {
    let n = PLAIN;
    (0..n).flat_map(|a| (a..n).map(move |b| vec![a, b])).collect()
}

/// `boards` different boards of `min` to `max` cards, dealt by `seed`.
fn deal(boards: usize, seed: u64, (min, max): (u64, u64)) -> Vec<Vec<usize>> {
    let mut s = seed;
    let mut next = |n: u64| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 8) % n
    };
    let mut out: Vec<Vec<usize>> = vec![];
    while out.len() < boards {
        let n = min + next(max - min + 1);
        let mut cards: Vec<_> = (0..n).map(|_| next(PLAIN as u64) as usize).collect();
        cards.sort_unstable();
        if !out.contains(&cards) {
            out.push(cards);
        }
    }
    out
}

/// Asks about each board for every [`Mode`]: what is answered wrongly, and how many questions
/// were put.
fn search(boards: &[Vec<usize>]) -> (Wrong, u64) {
    let table = engine::Table::new(LIFE.into());
    let (mut wrong, mut asked) = (Wrong::new(), 0);
    for cards in boards {
        for mode in [Mode::Plain, Mode::Convoke, Mode::Sacrifice] {
            asked += board(&table, (cards, cards), mode, &mut wrong);
        }
    }
    (wrong, asked)
}

/// Asks the listing about `cards` and the player about `told`, the same board but in the test of
/// the search itself; the number of questions put.
fn board(
    table: &engine::Table,
    (cards, told): (&[usize], &[usize]),
    mode: Mode,
    wrong: &mut Wrong,
) -> u64 {
    let (ways, orders, mut asked) = (pools(told, mode), orders(cards), 0);
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    for cost in costs(told, mode) {
        let want = payable(&ways, cost);
        for flex in [false, true] {
            for order in &orders {
                asked += 1;
                if table.listed(order, cost, (mode, flex), (HAND, YARD)) != want {
                    let (no, (b, r, g, n)) = (if want { "" } else { "!" }, cost);
                    let row = wrong.entry(format!("{mode:?} {}", names.join(" "))).or_default();
                    *row.entry(format!("{no}{b}{r}{g}{n}")).or_default() += 1;
                }
            }
        }
    }
    asked
}

/// `wrong` as [`known`] writes it: a board, and its costs each with how often.
fn rows(wrong: &Wrong) -> BTreeMap<String, String> {
    let line = |r: &BTreeMap<String, u32>| {
        r.iter().map(|(c, n)| format!("{c}*{n}")).collect::<Vec<_>>().join(" ")
    };
    wrong.iter().map(|(b, r)| (b.clone(), line(r))).collect()
}

/// Fails unless `wrong` is exactly `known`, naming what is new and what is wrong no longer.
fn hold(wrong: &Wrong, known: &[(&str, &str)]) {
    let got = rows(wrong);
    let known: BTreeMap<String, String> =
        known.iter().map(|&(b, r)| (b.to_owned(), r.to_owned())).collect();
    let diff = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| {
        let only = a.iter().filter(|&(k, v)| b.get(k) != Some(v));
        only.map(|(k, v)| format!("\n    (\"{k}\", \"{v}\"),")).collect::<String>()
    };
    let (new, old) = (diff(&got, &known), diff(&known, &got));
    assert!(
        new.is_empty() && old.is_empty(),
        "wrong answers, `cost*times`, `!` for listed and not payable.\nFound, not in the known \
         list as written:{new}\nIn the known list, not found as written (it may only \
         shrink):{old}"
    );
}

/// CR 601.2g, 601.2h, 605.3a, 118.3, 119.4 (#6704): any two sources, as they pay.
#[test]
fn every_pair_of_sources_is_listed_as_it_pays() {
    let (wrong, asked) = search(&pairs());
    assert!(asked > 20_000, "{asked}");
    hold(&wrong, known::PAIRS);
}

/// CR 601.2g, 601.2h, 605.3a, 118.3, 119.4 (#6704): three sources, a seeded slice of the boards.
#[test]
fn three_sources_are_listed_as_they_pay() {
    let (wrong, asked) = search(&deal(60, 2, (3, 3)));
    assert!(asked > 20_000, "{asked}");
    hold(&wrong, known::THREES);
}

/// Boards on which a count of the mana that gives each permanent to one cost, in slot order, misses a
/// payment (#6653; the last two #6588): the spell, and the permanents.
const CONTESTED: &[(Mode, &[&str])] = &[
    // A land that must leave its own sacrifice ability unused.
    (Mode::Plain, &["SPIRE", "PLINTH", "HUSK", "HUSK"]),
    // Two outlets read before the land whose cost needs the one creature.
    (Mode::Plain, &["SPIRE", "PLINTH", "CENSER", "HUSK"]),
    // An outlet that is a creature: it can give itself up, or be given up.
    (Mode::Plain, &["PLINTH", "MAW", "HUSK"]),
    // Three outlets of different mana.
    (Mode::Plain, &["PLINTH", "CENSER", "FEN", "HUSK"]),
    (Mode::Plain, &["PLINTH", "CENSER", "PYRE", "HUSK", "HUSK"]),
    // A cost of two creatures beside a cost of one.
    (Mode::Plain, &["PLINTH", "ALTAR", "HUSK", "HUSK"]),
    // Two sources that each need a creature the outlet reads first.
    (Mode::Plain, &["PLINTH", "CRYPT", "CRYPT", "HUSK", "HUSK"]),
    (Mode::Plain, &["PLINTH", "GHOUL", "GHOUL"]),
    // A cost that taps two creatures, both counted for their own mana.
    (Mode::Plain, &["BRACE", "MOSS", "MOSS"]),
    // A creature tapped for another one's mana, or for its own, does not convoke too.
    (Mode::Convoke, &["POLLEN", "MOSS"]),
];

/// CR 601.2g, 601.2h, 605.3a, 118.3, 702.51a (#6653, #6588): each of [`CONTESTED`] is listed exactly
/// as it pays, in every slot order.
#[test]
fn sources_that_want_the_same_creature_are_listed_as_they_pay() {
    let at = |n: &&str| CARDS.iter().position(|c| c.name == *n).unwrap();
    let (table, mut wrong, mut asked) = (engine::Table::new(LIFE.into()), Wrong::new(), 0);
    for (mode, names) in CONTESTED {
        let cards: Vec<usize> = names.iter().map(at).collect();
        asked += board(&table, (&cards, &cards), *mode, &mut wrong);
    }
    assert!(asked > 5_000, "{asked}");
    hold(&wrong, &[]);
}

/// Two limits of the walk are counted when a board goes past them, and not on the last board within
/// (#6653): the eight permanents it lets choose otherwise, each a creature that another cost could tap
/// (`Tried`), and the four sources given up for mana of which it notes what took them (`Sackers`).
#[test]
fn the_walk_counts_the_limits_it_meets() {
    let at = |n: &str| CARDS.iter().position(|c| c.name == n).unwrap();
    let table = engine::Table::new(LIFE.into());
    let hits = |first: &str, (other, n): (&str, usize), cost: Pips, l: Limit| {
        let mut cards = vec![at(first)];
        cards.resize(1 + n, at(other));
        limit::take();
        assert!(!table.listed(&cards, cost, (Mode::Plain, false), (HAND, YARD)), "{first} {n}");
        limit::take()[l as usize]
    };
    // Two black for one and more creatures than there are: nothing pays.
    let tried = |n| hits("BRACE", ("MOSS", n), (9, 0, 9, 0), Limit::Tried);
    assert_eq!(tried(8), 0);
    assert!(tried(9) > 0);
    let sackers = |n| hits("BELLOWS", ("FUSE", n), (0, 9, 9, 0), Limit::Sackers);
    assert_eq!(sackers(4), 0);
    assert!(sackers(5) > 0);
}

/// CR 118.9, 601.2g, 601.2h (#6407): an alternative cost that taps an artifact, on every pair and some
/// larger boards. The artifact tapped can have a mana ability with no `{T}`, and none taps it again.
#[test]
fn a_cost_that_taps_an_artifact_is_listed_as_it_pays() {
    let (table, mut wrong, mut asked) = (engine::Table::new(LIFE.into()), Wrong::new(), 0);
    for cards in pairs().iter().chain(&deal(60, 2, (3, 3))) {
        asked += board(&table, (cards, cards), Mode::Alternative, &mut wrong);
    }
    assert!(asked > 10_000, "{asked}");
    hold(&wrong, &[]);
}

/// The known lists hold no spell that is listed and cannot be paid, so here the player is told of
/// one creature fewer than the board has: the search reports what the listing then offers and the
/// player cannot pay, one creature being the mana or the spell's own sacrifice (CR 601.2h, 118.3).
#[test]
fn a_spell_listed_and_not_payable_is_found() {
    let at = |n: &str| CARDS.iter().position(|c| c.name == n).unwrap();
    let (outlet, creature) = (at("PLINTH"), at("HUSK"));
    let (cards, told) = ([outlet, creature, creature], [outlet, creature]);
    let (table, mut wrong) = (engine::Table::new(LIFE.into()), Wrong::new());
    board(&table, (&cards, &cards), Mode::Sacrifice, &mut wrong);
    assert_eq!(rows(&wrong), BTreeMap::new());
    board(&table, (&cards, &told), Mode::Sacrifice, &mut wrong);
    assert_eq!(rows(&wrong)["Sacrifice PLINTH HUSK HUSK"], "!0001*6 !0002*6");
}

/// The larger search: boards of three and four cards, its wrong answers held to their number by
/// spell and direction. With `GX_PAY_BOARDS`, `GX_PAY_SEED`, `GX_PAY_MIN` or `GX_PAY_MAX` (cards on
/// a board) set it holds nothing and prints each row.
#[test]
#[ignore = "minutes"]
fn a_larger_search() {
    let var = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    let set = ["GX_PAY_BOARDS", "GX_PAY_SEED", "GX_PAY_MIN", "GX_PAY_MAX"].map(var);
    let [boards, seed, min, max] = [0, 1, 2, 3].map(|i| set[i].unwrap_or([200, 3, 3, 4][i]));
    let (wrong, asked) = search(&deal(boards as usize, seed, (min, max)));
    let mut sums = BTreeMap::<(&str, &str), u32>::new();
    for (board, r) in &wrong {
        let mode = board.split(' ').next().unwrap();
        for (cost, n) in r {
            let way = if cost.starts_with('!') { "not payable" } else { "not listed" };
            *sums.entry((mode, way)).or_default() += n;
        }
    }
    let sums: Vec<_> = sums.iter().map(|(&(m, w), &n)| (m, w, n)).collect();
    println!("{asked} questions; wrong: {sums:?}");
    if set.iter().any(Option::is_some) {
        rows(&wrong).iter().for_each(|(b, r)| println!("{b}: {r}"));
    } else {
        assert_eq!(sums, known::LARGER);
    }
}
