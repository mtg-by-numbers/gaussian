//! A generated search inside the payment of a spell or an ability (#6734, #6763, #6840, #6938, #6939):
//! every answer the engine lists there can still finish the payment, no answer that can is left
//! out, and a payment nothing can finish can be left (CR 601.2g, 601.2h, 602.2b, 605.3a, 118.3).
//!
//! `payable_search` asks whether a play is listed. This asks about each question after it: which
//! mana ability, which of its colours, which object to tap, sacrifice, discard or exile, which
//! creature or card helps to pay. From the start of a cast or an activation every answer is
//! played to the end, on small boards of invented cards.
//!
//! What an answer is worth comes from a player that knows only the rules ([`player`]):
//! it walks every position the payment can reach and marks those from which some way pays. The
//! engine is walked beside it, and the two positions are compared at every question. Found:
//!
//! - `DEAD`: listed, and no way of going on pays.
//! - `HIDDEN`: legal, some way of going on pays, and neither it nor its like is listed (or the
//!   engine took another answer without asking).
//! - `STUCK`: at a mana window from which nothing pays, no answer leaves the payment.
//! - `ENDLESS`: the same, and no run of answers ever leaves the payment. The worst kind: the game
//!   stands still.
//! - `UNDONE`: a payment some way still finishes is taken back by the engine.
//! - `FREE`: the engine finishes a payment that nothing pays.
//! - `DEAD play` and `UNLISTED play`: the priority list itself is wrong about the play. A play
//!   known as not listed stays that one finding when it is listed and wrong inside, so that a
//!   play the list gains brings no new rows with it.
//!
//! What the engine gets wrong today is in [`known`], by issue, and that list may only shrink: a row
//! that is not in it fails, and so does a row in it that is wrong no longer, or less often.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use gx_compile::layout::types as ty;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{self, Action};

#[path = "payment_window_search/attack.rs"]
mod attack;
#[path = "payment_window_search/budget.rs"]
mod budget;
#[path = "payment_window_search/engine.rs"]
mod engine;
#[path = "payment_window_search/falls.rs"]
mod falls;
#[path = "payment_window_search/given.rs"]
mod given;
#[path = "payment_window_search/exit.rs"]
mod exit;
#[path = "payment_window_search/known.rs"]
mod known;
#[path = "payment_window_search/life.rs"]
mod life;
#[path = "payment_window_search/plan.rs"]
mod plan;
#[path = "payment_window_search/after.rs"]
mod after;
#[path = "payment_window_search/player.rs"]
mod player;

use engine::{Object, Payment, Seen, Spot};
use player::{Ask, At, Bill, Move};

/// Mana by colour: black, red, green, colourless.
type Pool = [u8; 4];

/// What a mana ability costs besides `{T}` and mana.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cost {
    None,
    /// Sacrifice this.
    Itself,
    /// Sacrifice a permanent of this card type.
    Sacrifice(u16),
    /// Tap this many untapped creatures.
    Tap(u8),
    Discard,
    /// Exile a card from your graveyard.
    Exile,
    TwoLife,
}

/// The mana an ability adds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Made {
    /// This much of one colour.
    Of(Pool),
    /// The same, and the player loses 1 life.
    Hurts(Pool),
    /// As much as [`Made::Of`], spent on abilities only (CR 106.6).
    Bound(Pool),
    /// This many, each black, red or green as the player picks.
    Any(u8),
}

/// A mana ability: whether it has `{T}`, its generic mana, its other cost, and what it adds.
struct Act {
    tap: bool,
    pay: u8,
    cost: Cost,
    made: Made,
}
const fn act(tap: bool, cost: Cost, made: Pool) -> Act {
    Act {
        tap,
        pay: 0,
        cost,
        made: Made::Of(made),
    }
}

struct Card {
    name: &'static str,
    types: u16,
    acts: &'static [Act],
}
const fn card(name: &'static str, types: u16, acts: &'static [Act]) -> Card {
    Card { name, types, acts }
}
impl Card {
    /// The colours it has: black 1, red 2, green 4. Only [`TWINS`] have any.
    fn hues(&self) -> u8 {
        match self.name {
            "TWIN" => 1 | 4,
            "PAIR" => 1 | 2,
            _ => 0,
        }
    }
}

const CREATURE: Cost = Cost::Sacrifice(ty::CREATURE);
const ARTIFACT: Cost = Cost::Sacrifice(ty::ARTIFACT);
const NO: Pool = [0; 4];
const B: Pool = [1, 0, 0, 0];
const BB: Pool = [2, 0, 0, 0];
const R: Pool = [0, 1, 0, 0];
const RR: Pool = [0, 2, 0, 0];
const G: Pool = [0, 0, 1, 0];
const GGG: Pool = [0, 0, 3, 0];
const C: Pool = [0, 0, 0, 1];
const CC: Pool = [0, 0, 0, 2];

/// The invented cards: those of `payable_search`, then sources that tap one or two others, of
/// several colours, of restricted mana, and that cost mana.
static CARDS: [Card; DRAWN + 10] = [
    card("PLINTH", ty::ARTIFACT, &[act(false, CREATURE, CC)]),
    card("CENSER", ty::ARTIFACT, &[act(false, CREATURE, B)]),
    card("MOSS", ty::CREATURE, &[act(true, Cost::None, G)]),
    card("HUSK", ty::CREATURE, &[]),
    card(
        "SPIRE",
        ty::LAND,
        &[act(true, Cost::None, C), act(true, CREATURE, BB)],
    ),
    card("WISP", ty::CREATURE, &[act(false, Cost::Itself, G)]),
    card("KILN", ty::CREATURE, &[act(true, ARTIFACT, RR)]),
    card("SEED", ty::ARTIFACT, &[act(true, Cost::Itself, GGG)]),
    card("LENS", ty::LAND, &[act(true, Cost::None, C)]),
    card("PEAT", ty::CREATURE, &[act(true, Cost::None, B)]),
    card("CAIRN", ty::LAND, &[act(true, ARTIFACT, BB)]),
    card("FEN", ty::LAND, &[act(false, CREATURE, G)]),
    card("DOLL", ty::ARTIFACT | ty::CREATURE, &[]),
    card("HAVEN", ty::LAND, &[act(true, Cost::Tap(1), BB)]),
    card("LOOM", ty::ARTIFACT, &[act(false, Cost::Tap(1), G)]),
    card("WITCH", ty::CREATURE, &[act(true, Cost::Discard, RR)]),
    card("TOMB", ty::LAND, &[act(true, Cost::Exile, RR)]),
    card("LEECH", ty::LAND, &[act(true, Cost::TwoLife, BB)]),
    card(
        "BEACON",
        ty::CREATURE,
        &[
            act(true, Cost::Tap(1), B),
            act(true, Cost::Tap(1), R),
            act(true, Cost::Tap(1), G),
        ],
    ),
    card("CHOIR", ty::LAND, &[act(true, Cost::Tap(2), RR)]),
    card(
        "PRISM",
        ty::LAND,
        &[
            act(true, Cost::None, B),
            act(true, Cost::None, R),
            act(true, Cost::None, G),
        ],
    ),
    card(
        "BLOOM",
        ty::ARTIFACT,
        &[Act {
            tap: false,
            pay: 0,
            cost: Cost::Itself,
            made: Made::Any(2),
        }],
    ),
    card(
        "VAULT",
        ty::LAND,
        &[Act {
            tap: true,
            pay: 0,
            cost: Cost::Exile,
            made: Made::Any(2),
        }],
    ),
    card(
        "NOVICE",
        ty::CREATURE,
        &[Act {
            tap: true,
            pay: 0,
            cost: Cost::None,
            made: Made::Bound(RR),
        }],
    ),
    card(
        "SLUICE",
        ty::LAND,
        &[Act {
            tap: true,
            pay: 1,
            cost: Cost::None,
            made: Made::Of(BB),
        }],
    ),
    card(
        "SIEVE",
        ty::ARTIFACT,
        &[Act {
            tap: false,
            pay: 1,
            cost: Cost::None,
            made: Made::Of(G),
        }],
    ),
    card("GROVE", ty::LAND, &[act(true, Cost::None, G)]),
    card("TWIN", ty::CREATURE, &[]),
    card("PAIR", ty::CREATURE, &[]),
    // One mana of any colour, a row for each, and two in any combination, each for {1}.
    card(
        "KEY",
        ty::ARTIFACT,
        &[
            paid(Cost::None, Made::Of(B)),
            paid(Cost::None, Made::Of(R)),
            paid(Cost::None, Made::Of(G)),
        ],
    ),
    card("COMBO", ty::LAND, &[paid(Cost::None, Made::Any(2))]),
    // Each for {1} and 2 life, or {1} and a creature to tap.
    card("TITHE", ty::LAND, &[paid(Cost::TwoLife, Made::Any(1))]),
    card("LEVY", ty::LAND, &[paid(Cost::Tap(1), Made::Any(2))]),
    // They also take 1 life, which is no cost.
    card("BRIAR", ty::CREATURE, &[hurts(G)]),
    card("THORN", ty::LAND, &[hurts(B)]),
    // The source of [`Mode::Given`].
    card("GIFT", ty::CREATURE, &[Act { tap: true, pay: 0, cost: Cost::None, made: Made::Any(1) }]),
    card("GOLEM", ty::ARTIFACT | ty::CREATURE, &[Act { tap: false, pay: 1, cost: Cost::None, made: Made::Of(G) }]),
];
/// "{1}, {T}, `cost`: Add `made`."
const fn paid(cost: Cost, made: Made) -> Act {
    Act {
        tap: true,
        pay: 1,
        cost,
        made,
    }
}
/// "{T}: Add `made`. You lose 1 life."
const fn hurts(made: Pool) -> Act {
    Act {
        tap: true,
        pay: 0,
        cost: Cost::None,
        made: Made::Hurts(made),
    }
}
/// The cards [`search`] draws from: all but [`TWINS`] and those of [`plan`] and [`given`].
const DRAWN: usize = 27;
/// Creatures of two colours, each of which can help to pay a pip of either.
const TWINS: [&str; 2] = ["TWIN", "PAIR"];

/// What is paid for: a spell with only its mana, with convoke, with delve, or with "as an
/// additional cost, sacrifice a creature"; or an ability that also taps an untapped creature, or
/// under automatic payment one of the last card of the board that sacrifices that card.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Plain,
    Convoke,
    Delve,
    Sacrifice,
    Relic,
    /// A spell with "as an additional cost, pay 2 life": of [`after`] and [`life`] alone.
    Life,
    Given,
    /// [`Self::Given`] without automatic payment: of [`exit`] alone.
    ByHand,
    /// As [`Self::Given`], for {T} and the sacrifice of a creature: of [`exit`] alone.
    Chosen,
}
impl Mode {
    /// Restricted mana pays for an ability.
    fn ability(self) -> bool {
        matches!(self, Mode::Relic) || self.gives()
    }
    /// The ability is one of the last card of the board and can give that card up.
    fn gives(self) -> bool {
        matches!(self, Mode::Given | Mode::ByHand | Mode::Chosen)
    }
}
const MODES: [Mode; 5] = [
    Mode::Plain,
    Mode::Convoke,
    Mode::Delve,
    Mode::Sacrifice,
    Mode::Relic,
];

/// Life for one [`Cost::TwoLife`].
const LIFE: u8 = 3;

/// What a board has besides its permanents: other cards in hand, cards in the graveyard, and the
/// mana already in the pool, unrestricted and for abilities only.
struct Start {
    name: &'static str,
    hand: u8,
    yard: u8,
    free: Pool,
    bound: Pool,
}
static STARTS: [Start; 3] = [
    Start {
        name: "",
        hand: 1,
        yard: 1,
        free: NO,
        bound: NO,
    },
    Start {
        name: "+B",
        hand: 0,
        yard: 2,
        free: B,
        bound: NO,
    },
    Start {
        name: "+r",
        hand: 1,
        yard: 0,
        free: NO,
        bound: R,
    },
];

/// Black, red, green and generic pips.
type Pips = (u8, u8, u8, u8);

/// One wrong answer: what is wrong, at which question, and how to get there.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Finding {
    board: String,
    kind: &'static str,
    question: &'static str,
    cost: String,
    path: String,
    answer: String,
}

/// The engine at a question, and the player beside it.
struct Node {
    spot: Spot,
    at: At,
    ask: Ask,
    path: Vec<String>,
}

/// The questions of one payment by number: which lead to which, and which lead out of it.
#[derive(Default)]
struct Met {
    ids: BTreeMap<String, usize>,
    from: Vec<Vec<usize>>,
    out: BTreeSet<usize>,
    /// The windows that cannot pay and list no way to leave.
    shut: Vec<(usize, Vec<String>, (String, bool))>,
    at: usize,
}

/// One payment, walked by the engine and the player together.
struct Walk<'a> {
    bill: Bill<'a>,
    play: Payment,
    ends: BTreeMap<(At, Ask), bool>,
    board: String,
    cost: Pips,
    found: Vec<Finding>,
    /// Questions met and answers played.
    asked: u64,
    /// Where a finding is made: the position without the order of its mana, and what was played.
    here: String,
    /// Whether that position was met before with its mana in another order.
    again: bool,
    /// The positions met so far, and what was found at each.
    told: BTreeSet<String>,
}

impl Walk<'_> {
    fn find(
        &mut self,
        kind: &'static str,
        (ask, m): (Ask, Option<Move>),
        path: &[String],
        more: &str,
    ) {
        let (b, r, g, n) = self.cost;
        let finding = Finding {
            board: self.board.clone(),
            kind,
            question: self.bill.question(ask, m),
            cost: format!("{b}{r}{g}{n}"),
            path: path.join(", "),
            answer: m.map(|m| self.bill.say(m)).unwrap_or_default() + more,
        };
        // Wrong in the same way in each order of the mana is one finding.
        let what = (kind, &finding.question, &finding.answer);
        let new = self.told.insert(format!("{} {what:?}", self.here));
        if new || !self.again {
            self.found.push(finding);
        }
    }

    /// The moves the engine lists at `spot`, each with the place of its answer.
    fn listed(&mut self, spot: &mut Spot) -> Vec<(Move, usize)> {
        let codes = self.play.list(spot);
        let mut out: Vec<(Move, usize)> = vec![];
        for (i, &code) in codes.iter().enumerate() {
            let m = match operand::decode(code) {
                Action::Mana { slot, ability } => {
                    Move::Ability(self.play.place(slot).unwrap(), ability)
                }
                Action::Done => Move::Done,
                Action::Abandon => Move::Leave,
                Action::Choose { .. } if spot.asked.topic == Topic::Mana => Move::Help,
                Action::Choose { n } if n < operand::OBJECT_BASE => Move::Colour(n as u8),
                Action::Choose { n } => match self.play.object(spot, n - operand::OBJECT_BASE) {
                    Object::Permanent(p) => Move::Permanent(p),
                    Object::Hand | Object::Yard => Move::Card,
                },
                a => panic!("{}: {a:?}", self.board),
            };
            if out.iter().all(|o| o.0 != m) {
                out.push((m, i));
            }
        }
        out
    }

    /// The player's position where the engine now asks: `at` and `ask`, or what follows from them
    /// by answers the engine gave itself. `None` when the engine is back at priority.
    fn settle(&mut self, mut spot: Spot, at: At, ask: Ask, path: Vec<String>) -> Option<Node> {
        // The engine may pay in another way once this player cannot pay in its own.
        if self.bill.fixed && !self.ends[&(at, ask)] {
            return None;
        }
        let over = spot.asked.kind == DecisionKind::Priority;
        // CR 104.3b, 800.4a: who pays the last life has paid, and leaves the game with the spell.
        let last = self.bill.mode == Mode::Life && at.life == 2;
        let paid = over && (self.play.committed(&spot) || last && self.play.seen(&spot).life == 0);
        if over && !paid {
            if self.ends[&(at, ask)] {
                self.find("UNDONE", (ask, None), &path, "");
            }
            return None;
        }
        let colours = !over
            && spot.asked.topic != Topic::Mana
            && matches!(self.listed(&mut spot)[..], [(Move::Colour(_), _), ..]);
        let fits = |ask: Ask| match ask {
            Ask::Paid => over,
            _ if over => false,
            Ask::Window => spot.asked.topic == Topic::Mana,
            _ if spot.asked.topic == Topic::Mana => false,
            Ask::Colour(..) => colours,
            Ask::Unit(..) => false,
            _ => !colours,
        };
        let seen = self.play.seen(&spot);
        // The mana is spent before the rest of the cost is asked for.
        let same = |s: At, q: Ask| {
            let pool = |p: Pool, now: Pool| if q == Ask::Leg { now } else { p };
            over || seen
                == Seen {
                    tapped: s.tapped & !s.gone,
                    gone: s.gone,
                    hand: s.hand,
                    yard: s.yard,
                    life: s.life,
                    free: pool(s.free, seen.free),
                    bound: pool(s.bound, seen.bound),
                }
        };
        let mut open = VecDeque::from([(at, ask, vec![])]);
        while let Some((s, q, steps)) = open.pop_front() {
            if fits(q) && same(s, q) {
                for (s, q, m) in steps {
                    self.taken(s, q, m, &path);
                }
                return (!over).then_some(Node {
                    spot,
                    at: s,
                    ask: q,
                    path,
                });
            }
            for (m, s2, q2) in self.bill.moves(s, q) {
                if q != Ask::Window || m == Move::Done {
                    open.push_back((s2, q2, [&steps[..], &[(s, q, m)]].concat()));
                }
            }
        }
        assert!(
            over,
            "{} {:?}: the player lost the engine after {path:?} at {at:?} {ask:?}: {seen:?} {:?}",
            self.board, self.cost, spot.asked
        );
        self.find("FREE", (ask, None), &path, "");
        None
    }

    /// The engine took `m` without asking. Which mana pays an ability's cost is never asked, so
    /// there only a choice that loses the payment counts.
    fn taken(&mut self, at: At, ask: Ask, m: Move, path: &[String]) {
        let moves = self.bill.moves(at, ask);
        let good = |s: &At, q: &Ask| self.ends[&(*s, *q)];
        let lost = moves.iter().any(|(x, s, q)| *x == m && !good(s, q));
        let other = moves
            .iter()
            .find(|(x, s, q)| good(s, q) && !self.bill.alike(at, ask, *x, m))
            .map(|(x, ..)| *x);
        if let Some(x) = other.filter(|_| lost || !matches!(ask, Ask::Unit(..) | Ask::Window)) {
            let took = format!(" (took {})", self.bill.say(m));
            self.find("HIDDEN", (ask, Some(x)), path, &took);
        }
    }

    /// Compares what is listed at `node` with what is legal and pays, and plays each answer.
    fn visit(&mut self, mut node: Node, from: Option<usize>, met: &mut Met) -> Vec<Node> {
        let list = self.listed(&mut node.spot);
        let (at, ask) = (node.at, node.ask);
        // A question nobody can answer stands still for good (#7083).
        assert!(
            !list.is_empty(),
            "{} {:?}: {ask:?} has no answer after {:?}",
            self.board,
            self.cost,
            node.path
        );
        // The same mana made in another order is another position.
        let pool = self.play.pool(&node.spot);
        let (id, new) = (met.ids.len(), format!("{at:?}{ask:?}{pool:?}{list:?}"));
        let id = *met.ids.entry(new).or_insert(id);
        if id < met.from.len() {
            met.from[id].extend(from);
            return vec![];
        }
        met.from.push(from.into_iter().collect());
        self.asked += 1;
        let here = format!("{at:?}{ask:?}{list:?}");
        self.again = !self.told.insert(here.clone());
        self.here.clone_from(&here);
        let legal = self.bill.moves(at, ask);
        let alive = self.ends[&(at, ask)];
        let next = |m: Move| legal.iter().find(|x| x.0 == m).map(|x| (x.1, x.2));
        if alive {
            for &(m, _) in list.iter().filter(|x| x.0 != Move::Leave) {
                if !next(m).is_some_and(|k| self.ends[&k]) {
                    self.find("DEAD", (ask, Some(m)), &node.path, "");
                }
            }
            for &(m, s, q) in &legal {
                let like = |&(x, _): &(Move, usize)| self.bill.alike(at, ask, x, m);
                if self.ends[&(s, q)] && !list.iter().any(like) {
                    self.find("HIDDEN", (ask, Some(m)), &node.path, "");
                }
            }
        } else if ask == Ask::Window && list.iter().all(|x| x.0 != Move::Leave) {
            met.shut.push((id, node.path.clone(), (here.clone(), self.again)));
        }
        let mut out = vec![];
        met.at = id;
        for (m, i) in list {
            let spot = self.play.answer(&node.spot, i);
            if m == Move::Leave {
                assert!(spot.asked.kind == DecisionKind::Priority && !self.play.committed(&spot));
                met.out.insert(id);
            } else if let Some((s, q)) = next(m) {
                let path = [&node.path[..], &[self.bill.say(m)]].concat();
                self.here = format!("{here}{m:?}");
                let node = self.settle(spot, s, q, path);
                if node.is_none() {
                    met.out.insert(id);
                }
                out.extend(node);
            }
        }
        out
    }
}

/// The payment of `cost` on a board, walked to the end.
fn walk<'a>(cards: &'a [usize], start: &'a Start, mode: Mode, cost: Pips) -> Walk<'a> {
    let fixed = false;
    walk_as(Bill { cards, mode, fixed }, start, cost)
}

/// [`walk`] beside the player `bill`.
fn walk_as<'a>(bill: Bill<'a>, start: &'a Start, cost: Pips) -> Walk<'a> {
    let (cards, mode) = (bill.cards, bill.mode);
    let at = first(start, cost);
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    let board = format!("{mode:?} {}{}", names.join(" "), start.name);
    let (mut play, mut spot) = Payment::new(cards, cost, mode, start);
    let i = play.list(&mut spot).iter().position(|&c| {
        matches!(
            operand::decode(c),
            Action::Cast { .. } | Action::Activate { .. }
        )
    });
    let ends = bill.finishes(at);
    let mut w = Walk {
        bill,
        play,
        ends,
        board,
        cost,
        found: vec![],
        asked: 0,
        here: String::new(),
        again: false,
        told: BTreeSet::new(),
    };
    let Some(i) = i else {
        if w.ends[&(at, Ask::Window)] {
            w.find("UNLISTED", (Ask::Paid, None), &[], "");
        }
        return w;
    };
    let spot = w.play.answer(&spot, i);
    if !w.ends[&(at, Ask::Window)] {
        w.find("DEAD", (Ask::Paid, None), &[], "");
    }
    let mut met = Met::default();
    let node = w.settle(spot, at, Ask::Window, vec![]);
    let mut open: VecDeque<_> = node.into_iter().map(|n| (n, None)).collect();
    while let Some((node, from)) = open.pop_front() {
        let next = w.visit(node, from, &mut met);
        open.extend(next.into_iter().map(|n| (n, Some(met.at))));
    }
    let mut out: Vec<usize> = met.out.iter().copied().collect();
    while let Some(id) = out.pop() {
        out.extend(met.from[id].iter().copied().filter(|&f| met.out.insert(f)));
    }
    for (id, path, place) in met.shut {
        (w.here, w.again) = place;
        let kind = if met.out.contains(&id) {
            "STUCK"
        } else {
            "ENDLESS"
        };
        w.find(kind, (Ask::Window, None), &path, "");
    }
    w
}

fn first(start: &Start, (b, r, g, due): Pips) -> At {
    let (free, bound) = (start.free, start.bound);
    At {
        tapped: 0,
        held: 0,
        gone: 0,
        hand: start.hand,
        yard: start.yard,
        life: LIFE,
        free,
        bound,
        due,
        pips: [b, r, g],
    }
}

/// Costs worth asking about: each pool the sources can make that no other holds, a coloured pip
/// of it made generic, and one pip less; with what help can add to it.
fn costs(cards: &[usize], start: &Start, mode: Mode) -> Vec<Pips> {
    let bill = Bill {
        cards,
        mode: Mode::Plain,
        fixed: false,
    };
    let all: BTreeSet<Pool> = bill
        .finishes(first(start, (0, 0, 0, 0)))
        .keys()
        .map(|&(at, _)| {
            std::array::from_fn(|k| at.free[k] + if mode.ability() { at.bound[k] } else { 0 })
        })
        .collect();
    let top = |p: &&Pool| !all.iter().any(|q| q != *p && (0..4).all(|k| q[k] >= p[k]));
    let mut out = BTreeSet::new();
    for &[b, r, g, n] in all.iter().filter(top) {
        out.insert((b, r, g, n));
        for (c, d) in [((1, 0, 0), b), ((0, 1, 0), r), ((0, 0, 1), g)] {
            if d > 0 {
                out.insert((b - c.0, r - c.1, g - c.2, n + 1));
                out.insert((b - c.0, r - c.1, g - c.2, n));
            }
        }
    }
    if matches!(mode, Mode::Convoke | Mode::Delve) {
        out = out.iter().map(|&(b, r, g, n)| (b, r, g, n + 1)).collect();
    }
    out.remove(&(0, 0, 0, 0));
    out.into_iter().collect()
}

/// Draws from `n` things, by a seed.
struct Draw(u64);
impl Draw {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize % n
    }
}

/// `n` payments: each a board of one card of each of `from` in some order, one of [`STARTS`], one
/// of [`MODES`], and one of its [`costs`], which some way pays or the engine lists.
fn search(n: usize, seed: u64, from: &[&[&str]]) -> (Vec<Finding>, u64) {
    let (mut draw, mut found, mut asked, mut done) = (Draw(seed), vec![], 0, BTreeSet::new());
    while done.len() < n {
        let mut cards: Vec<usize> = vec![];
        for names in from {
            let c = match names {
                [] => draw.next(DRAWN),
                names => at(names[draw.next(names.len())]),
            };
            cards.insert(draw.next(cards.len() + 1), c);
        }
        let (start, mode) = (draw.next(STARTS.len()), MODES[draw.next(MODES.len())]);
        let costs = costs(&cards, &STARTS[start], mode);
        if costs.is_empty() {
            continue;
        }
        let cost = costs[draw.next(costs.len())];
        if done.insert((cards.clone(), start, mode as u8, cost)) {
            let w = walk(&cards, &STARTS[start], mode, cost);
            asked += w.asked;
            found.extend(w.found);
        }
    }
    (found, asked)
}

fn at(name: &str) -> usize {
    CARDS.iter().position(|c| c.name == name).unwrap()
}

/// The findings as [`known`] writes them: by what is wrong and at which question, each payment
/// with how often.
fn rows(found: &[Finding]) -> BTreeMap<String, BTreeMap<String, u32>> {
    let mut out = BTreeMap::<String, BTreeMap<String, u32>>::new();
    for f in found {
        let row = out.entry(format!("{} {}", f.kind, f.question)).or_default();
        *row.entry(format!("{} {}", f.board, f.cost)).or_default() += 1;
    }
    out
}

/// Fails unless `found` is exactly `known`: names each new wrong answer with the way to it, and
/// each row that is wrong no longer or less often.
fn hold(found: &[Finding], known: &[(u32, &str, &str)]) {
    let later: BTreeSet<String> = known
        .iter()
        .filter(|k| k.1 == "UNLISTED play")
        .flat_map(|k| k.2.split(", "))
        .map(|r| r.rsplit_once('*').unwrap().0.trim().to_owned())
        .collect();
    let play = |f: &Finding| format!("{} {}", f.board, f.cost);
    let mut found = found.to_vec();
    for f in found.iter_mut().filter(|f| later.contains(&play(f))) {
        // Listed by now, and wrong inside: as known as it was.
        (f.kind, f.question, f.path, f.answer) = ("UNLISTED", "play", String::new(), String::new());
    }
    found.sort();
    found.dedup();
    let (mut got, mut text) = (rows(&found), String::new());
    for &(issue, what, list) in known {
        let mut now = got.remove(what).unwrap_or_default();
        for row in list.split(", ") {
            let (play, n) = row.trim().rsplit_once('*').unwrap();
            let is = now.get(play).copied().unwrap_or(0);
            if n.parse() == Ok(is) {
                now.remove(play);
            } else if n.parse::<u32>().unwrap() > is {
                now.remove(play);
                text += &format!("\n#{issue} {what}: {row} is now {is}: delete or lower it");
            }
        }
        got.insert(what.to_owned(), now);
    }
    for f in &found {
        let what = format!("{} {}", f.kind, f.question);
        if got[&what].contains_key(&play(f)) {
            let to = if f.path.is_empty() {
                "the start"
            } else {
                &f.path
            };
            text += &format!("\nNEW {what}: {} after {to}: {}", play(f), f.answer);
        }
    }
    if std::env::var_os("GX_WINDOW_ROWS").is_some() {
        for (what, r) in rows(&found) {
            let r: Vec<_> = r.iter().map(|(p, n)| format!("{p}*{n}")).collect();
            println!("ROWS {what}: {}", r.join(", "));
        }
    }
    assert!(
        text.is_empty(),
        "the known list may only shrink; a row is `payment*times`.{text}"
    );
}

/// Sources that tap other creatures, and creatures of every kind for them to tap.
const TAPPERS: &[&str] = &["HAVEN", "LOOM", "BEACON", "CHOIR"];
const TAPPED: &[&str] = &[
    "MOSS", "HUSK", "PEAT", "WITCH", "NOVICE", "DOLL", "WISP", "BEACON",
];

/// CR 601.2g, 601.2h, 602.2b, 605.3a, 118.3: any two sources.
#[test]
fn two_sources_offer_what_pays() {
    let (found, asked) = search(500, 1, &[&[], &[]]);
    assert!(asked > 1_500, "{asked}");
    hold(&found, known::TWO);
}

/// The same (#6734): a source that taps others, among three creatures.
#[test]
fn a_source_that_taps_others_offers_what_pays() {
    let (found, asked) = search(200, 2, &[TAPPERS, TAPPED, TAPPED, TAPPED]);
    assert!(asked > 1_500, "{asked}");
    hold(&found, known::TAPS);
}

/// The same: any three sources, and the smallest board met whose payment never ended (#6763):
/// nothing pays it, and no run of answers left it.
#[test]
fn three_sources_offer_what_pays() {
    let (mut found, asked) = search(300, 3, &[&[], &[], &[]]);
    let endless = ["CENSER", "HUSK", "SIEVE"].map(at);
    found.extend(walk(&endless, &STARTS[2], Mode::Relic, (0, 0, 2, 0)).found);
    assert!(asked > 1_500, "{asked}");
    hold(&found, known::THREE);
}

/// CR 601.2g, 605.3a, 702.51a (#6952): a source given up for mana is listed while a creature
/// whose mana ability could tap only it convokes for the rest.
#[test]
fn a_source_given_up_is_listed_while_the_creature_that_could_tap_it_convokes() {
    let boards: [(&[&str], _); 4] = [
        (&["WISP", "BEACON"], (0, 0, 1, 1)),
        (&["WISP", "WISP", "BEACON"], (0, 0, 2, 1)),
        (&["BEACON", "WISP", "NOVICE", "BEACON"], (1, 0, 1, 1)),
        // Nothing to mistake: the other creature makes no mana.
        (&["WISP", "HUSK"], (0, 0, 1, 1)),
    ];
    for (cards, cost) in boards {
        let at: Vec<_> = cards.iter().map(|c| at(c)).collect();
        let found = walk(&at, &STARTS[0], Mode::Convoke, cost).found;
        let hidden: Vec<_> = found.iter().filter(|f| f.kind == "HIDDEN").collect();
        assert!(hidden.is_empty(), "{cards:?}: {hidden:?}");
    }
    // A creature the source's own cost taps does not convoke beside it.
    let taken = ["SPIRE", "BEACON", "WISP", "BEACON"].map(at);
    let found = walk(&taken, &STARTS[0], Mode::Convoke, (0, 0, 1, 3)).found;
    let after = "help, WISP@2, done";
    let dead = |f: &&Finding| f.path == after && f.question == "tapping-source";
    assert_eq!(found.iter().find(dead), None);
}

/// CR 601.2g, 605.3a, 702.51a, 702.66a (#6953): the mana a mana ability's own cost takes leaves the
/// rest payable when convoke or delve pays a part of it.
#[test]
fn an_abilitys_own_cost_leaves_what_convoke_and_delve_do_not_pay() {
    let boards: [(&[&str], usize, _, _); 3] = [
        (&["SIEVE", "MOSS"], 1, Mode::Delve, (1, 0, 0, 2)),
        (&["SLUICE", "MOSS"], 1, Mode::Delve, (3, 0, 0, 1)),
        (
            &["LENS", "NOVICE", "SLUICE"],
            2,
            Mode::Convoke,
            (1, 0, 0, 3),
        ),
    ];
    for (cards, start, mode, cost) in boards {
        let at: Vec<_> = cards.iter().map(|c| at(c)).collect();
        let found = walk(&at, &STARTS[start], mode, cost).found;
        let hidden: Vec<_> = found.iter().filter(|f| f.kind == "HIDDEN").collect();
        assert!(hidden.is_empty(), "{cards:?}: {hidden:?}");
    }
}

/// `n` boards with a cast with convoke that the player pays in some way: one or two of [`TWINS`]
/// (up to three with `many`) among sources of one colour, of any colour and that cost mana, and
/// up to two pips a colour. What is found beside that player, and the questions met.
fn twins(n: usize, seed: u64, (fixed, many): (bool, bool)) -> (Vec<Finding>, u64) {
    let sources = [
        "PRISM", "GROVE", "PEAT", "LENS", "SPIRE", "SLUICE", "SIEVE", "HUSK",
    ];
    let (mut draw, mut found, mut done, mut asked) = (Draw(seed), vec![], BTreeSet::new(), 0);
    while done.len() < n {
        let mut cards: Vec<usize> = (0..1 + usize::from(many) + draw.next(2))
            .map(|_| at(TWINS[draw.next(2)]))
            .collect();
        for _ in 0..1 + draw.next(3) {
            cards.insert(
                draw.next(cards.len() + 1),
                at(sources[draw.next(sources.len())]),
            );
        }
        let start = draw.next(2);
        let mut pips = || draw.next(3) as u8;
        let cost = (pips(), pips(), pips(), pips() / 2);
        let mode = Mode::Convoke;
        let bill = Bill {
            cards: &cards,
            mode,
            fixed,
        };
        let from = first(&STARTS[start], cost);
        if cost == (0, 0, 0, 0) || !bill.finishes(from)[&(from, Ask::Window)] {
            continue;
        }
        if done.insert((cards.clone(), start, cost)) {
            let w = walk_as(bill, &STARTS[start], cost);
            (found, asked) = ([found, w.found].concat(), asked + w.asked);
        }
    }
    (found, asked)
}

/// CR 601.2g, 601.2h, 702.51a (#7012): a creature of two colours tapped to help pays the pip that
/// the pool, the sources and the other creatures leave, so no pick takes the cast back.
#[test]
fn two_coloured_creatures_finish_what_they_help_to_pay() {
    let (found, _) = twins(120, 5, (false, false));
    let undone = |f: &&Finding| (f.kind, f.question) == ("UNDONE", "convoke");
    let undone: Vec<_> = found.iter().filter(undone).collect();
    assert!(undone.is_empty(), "{undone:?}");
}

/// CR 601.2g, 601.2h, 702.51a (#7012): whatever a caster can finish whose creatures pay as many
/// coloured pips as they can, the engine still lists and finishes: mana may come after the tap.
#[test]
fn what_the_most_coloured_pips_pay_is_never_lost() {
    let (mut lost, mut met) = (vec![], 0);
    for (many, n) in [(false, 40), (true, 12)] {
        let (found, asked) = twins(n, 7, (true, many));
        let is = |f: &Finding| matches!(f.kind, "HIDDEN" | "UNDONE");
        lost.extend(found.into_iter().filter(is));
        met += asked;
    }
    assert!(met > 1_000, "{met}");
    assert!(lost.is_empty(), "{} {lost:?}", lost.len());
}

/// CR 702.66a, 601.2g, 601.2h, 605.3a (#7038): a creature given up for mana is a card to delve, also
/// when the graveyard is empty as a colour is chosen. A source exiles the graveyard's last card for
/// two mana of any colours; two others can take the same creature, one for {C}{C} and one for {B}.
/// At every cost of up to one coloured pip.
#[test]
fn a_colour_is_listed_while_delve_can_exile_what_is_given_up_for_mana() {
    let (cards, mut hidden, mut asked) = (["VAULT", "PLINTH", "CENSER", "HUSK"].map(at), vec![], 0);
    for cost in costs(&cards, &STARTS[0], Mode::Delve) {
        if cost.0 + cost.1 + cost.2 <= 1 {
            let w = walk(&cards, &STARTS[0], Mode::Delve, cost);
            asked += w.asked;
            hidden.extend(w.found.into_iter().filter(|f| f.kind == "HIDDEN"));
        }
    }
    assert!(asked > 100, "{asked}");
    assert!(hidden.is_empty(), "{}: {:?}", hidden.len(), hidden.first());
}

/// CR 601.2g, 605.3a: the same mana made in another order is walked on from too. {B}, {G} and {C}
/// from three sources: none yet, three ways to begin and two to go on from each. With the last mana
/// the pool pays and nothing more is asked.
#[test]
fn mana_made_in_another_order_is_another_position() {
    let cards = ["PEAT", "GROVE", "LENS"].map(at);
    let w = walk(&cards, &STARTS[0], Mode::Plain, (1, 0, 1, 1));
    assert!(w.found.is_empty(), "{:?}", w.found.first());
    assert_eq!(w.asked, 1 + 3 + 6);
}

/// The larger search, which holds nothing: prints each finding, the smallest board first. Set
/// `GX_WINDOW_N`, `GX_WINDOW_SEED` and `GX_WINDOW_CARDS` (cards on a board).
#[test]
#[ignore = "minutes"]
fn a_larger_search() {
    let var = |k: &str, no: u64| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(no)
    };
    let any: Vec<&[&str]> = vec![&[]; var("GX_WINDOW_CARDS", 3) as usize];
    let (mut found, asked) = search(
        var("GX_WINDOW_N", 5000) as usize,
        var("GX_WINDOW_SEED", 9),
        &any,
    );
    found.sort_by_key(|f| (f.kind, f.question, f.board.len() + f.path.len()));
    for f in &found {
        println!(
            "{} {}: {} {} | {} | {}",
            f.kind, f.question, f.board, f.cost, f.path, f.answer
        );
    }
    let sums: Vec<_> = rows(&found)
        .into_iter()
        .map(|(k, r)| (k, r.len(), r.values().sum::<u32>()))
        .collect();
    println!("{asked} questions; what is wrong, payments, times: {sums:?}");
}
