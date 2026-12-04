//! The `hbot` ability stage (HB4): every A-rule checked on the main-phase
//! priority decisions of the four fixed game decks, with the expectation
//! computed here from the seat view and the printed card facts, apart from the
//! policy. The census prints with `--nocapture`.
//!
//! The check re-reads the frame's own order (`Hbot::priority`: land, cast,
//! ability, pass): a decision is one the ability stage answers only when the
//! seat is the active seat in its own main phase with an empty stack, with no
//! land and no cast listed, and with no cast abandoned this turn.
//!
//! Three shapes are pinned at zero, each with the reason the guard rests on,
//! so the day one becomes reachable the failure names it:
//!
//! - A1's carrier shape: an attach with no creature of the seat's on the
//!   battlefield. The engine lists an activation only when its targets are
//!   legal, so an equip with no legal target is never offered; the rule
//!   keeps the test for a target that names any creature (CR 701.3a).
//! - A6: the engine lists an activation only for a permanent the answering
//!   seat controls (`gx_view::act_sets`), and the printed facts carry no
//!   turn-skip rider, so no candidate is another seat's permanent.
//! - A7: no compiled card face prints a loyalty ability (the front end
//!   refuses `CostPart::Loyalty`), so no candidate is a planeswalker. The
//!   bands themselves are covered by the unit test in `hbot::ability`.

gx_alloc::install!();

#[path = "hbot/harness.rs"]
mod harness;

use gx_compile::layout::types::{CREATURE, PLANESWALKER};
use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::facts::FaceFacts;
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};
use gx_view::sba_cand::counter::LOYALTY;
use harness::{N, link_fixture, play};

/// The four fixed decks beside the test: the game decks with three self-grant
/// creatures (A1's redundant grant needs a source whose keyword set grows
/// after its own activation) and a free equip, so every reachable A rule has
/// real decisions.
const FIXED_DECKS: &str = include_str!("fixtures/ability_decks.tsv");

/// The most activations one source may make in one turn (A5).
const MAX_ACTIVATIONS: u8 = 4;

/// The most sources the check's turn table holds (A5).
const SOURCES: usize = 16;

/// The hand cards the frame's priority fill keeps (`board::HAND_CARDS`).
const HAND_CARDS: u32 = 16;

/// The battlefield mana producers the frame's priority fill keeps
/// (`board::PRODUCERS`).
const PRODUCERS: u32 = 64;

/// The battlefield ability sources the frame's priority fill keeps
/// (`board::SOURCES`).
const BOARD_SOURCES: u32 = 32;

/// The ordinary ability's band (A2): a cheaper mana cost ranks higher.
const ORDINARY: i32 = 1000;

/// A7's bands (CR 606.2, 606.4, 606.6): an ultimate outranks a plus, a plus a
/// zero, a zero the other minuses, and a minus that would kill the walker is
/// below every ordinary ability.
const ULTIMATE: i32 = 1900;
const PLUS: i32 = 1200;
const ZERO: i32 = 1150;
const MINUS: i32 = 1100;
const KILLS_WALKER: i32 = 900;

/// The rule that decided one decision, for the census.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// A1: an attach with no creature of the seat's to attach to was
    /// declined.
    AttachEmpty,
    /// A1: an attach whose source already sits on a creature the seat
    /// controls was declined.
    AttachSitting,
    /// A1: a keyword grant this same source already gained from this ability
    /// was declined.
    GrantNoOp,
    /// A2: the winner's mana cost beat the runner-up's.
    Cheaper,
    /// A3: the winner tied the runner-up and won on the lower index.
    Index,
    /// A4: nothing ranked as worth taking, so the pass answered.
    Pass,
    /// A5: a source had spent its four activations.
    Budget,
    /// A7: a loyalty ability won.
    Loyalty,
}

/// One source of this turn's activation table, as the check counts it.
#[derive(Clone, Copy, Default)]
struct Cell {
    at: u16,
    count: u8,
    ability: u8,
    keywords: u64,
}

/// The check's own per-turn activation table (A5, A1): built from the answers
/// it saw, never from the policy's memory.
struct Table {
    turn: u32,
    used: usize,
    /// A source found no cell: nothing more is activated this turn (A5).
    full: bool,
    cells: [Cell; SOURCES],
}

impl Table {
    fn new() -> Table {
        Table {
            turn: u32::MAX,
            used: 0,
            full: false,
            cells: [Cell::default(); SOURCES],
        }
    }

    fn turn(&mut self, turn: u32) {
        if self.turn != turn {
            self.turn = turn;
            self.used = 0;
            self.full = false;
            self.cells = [Cell::default(); SOURCES];
        }
    }

    fn cell(&self, at: u16) -> Option<&Cell> {
        self.cells[..self.used].iter().find(|c| c.at == at)
    }

    fn count(&self, at: u16) -> u8 {
        self.cell(at).map_or(0, |c| c.count)
    }

    /// A1: source `at` gained a keyword since it last activated this ability.
    fn granted(&self, at: u16, ability: u8, keywords: u64) -> bool {
        self.cell(at)
            .is_some_and(|c| c.ability == ability && keywords & !c.keywords != 0)
    }

    /// Counts one activation of ability `ability` of source `at`.
    fn note(&mut self, at: u16, ability: u8, keywords: u64) {
        let i = match self.cells[..self.used].iter().position(|c| c.at == at) {
            Some(i) => i,
            None => {
                if self.used >= SOURCES {
                    self.full = true;
                    return;
                }
                let i = self.used;
                self.cells[i] = Cell {
                    at,
                    count: 0,
                    ability,
                    keywords,
                };
                self.used += 1;
                i
            }
        };
        self.cells[i].count = self.cells[i].count.saturating_add(1);
        self.cells[i].ability = ability;
        self.cells[i].keywords = keywords;
    }
}

/// Everything the check reads about one battlefield permanent.
struct Row {
    at: u16,
    controller: u8,
    types: u16,
    keywords: u64,
    loyalty: u32,
    attached: Option<u16>,
    facts: FaceFacts,
}

/// The board the check reads: one walk over the view, as the policy's fill
/// does, with the creature census rule A1 reads.
struct Census {
    rows: Vec<Row>,
    own: Vec<u16>,
    /// Known hand cards, battlefield mana producers and ability sources: the
    /// three tables the frame's fill keeps, for the overflow it answers with
    /// `heuristic-v0` instead.
    hand: u32,
    producers: u32,
    sources: u32,
}

impl Census {
    fn of(v: &SeatView<'_>, p: &Pending<'_>) -> Census {
        let mut c = Census {
            rows: Vec::new(),
            own: Vec::new(),
            hand: 0,
            producers: 0,
            sources: 0,
        };
        for o in v.objects() {
            if o.place == Place::Hand && o.known {
                c.hand += 1;
                continue;
            }
            if o.place != Place::Battlefield {
                continue;
            }
            if o.types & CREATURE != 0 && o.controller == 0 {
                c.own.push(o.at);
            }
            let Some(ff) = v.facts_of(&o, p) else {
                continue;
            };
            if ff.abilities[..usize::from(ff.n_abilities)]
                .iter()
                .any(|a| !a.mana)
            {
                c.sources += 1;
            }
            if ff.produces != 0 || ff.produces_any {
                c.producers += 1;
            }
            c.rows.push(Row {
                at: o.at,
                controller: o.controller,
                types: o.types,
                keywords: o.keywords,
                loyalty: o
                    .counters
                    .iter()
                    .find(|k| k.0 == LOYALTY)
                    .map_or(0, |k| k.1),
                attached: o.attached,
                facts: *ff,
            });
        }
        c
    }

    /// A frame table filled up: `heuristic-v0` answers the decision instead
    /// (`Board::priority`).
    fn overflow(&self) -> bool {
        self.hand > HAND_CARDS || self.producers > PRODUCERS || self.sources > BOARD_SOURCES
    }

    fn row(&self, at: u16) -> Option<&Row> {
        self.rows.iter().find(|r| r.at == at)
    }

    /// A1: the attachment sits on a creature the seat controls.
    fn bearer_own(&self, r: &Row) -> bool {
        r.attached.is_some_and(|at| self.own.contains(&at))
    }
}

/// What one candidate's rank came to.
#[derive(Clone, Copy)]
enum Verdict {
    /// It ranks; the band is the score.
    Ranked(i32),
    /// A1: the attach has no creature of the seat's to land on.
    AttachEmpty,
    /// A1: the attach already sits on a creature of the seat's.
    AttachSitting,
    /// A1: the grant already landed.
    Grant,
    /// A5: the source's budget is spent.
    Budget,
    /// CR 605.1a: a mana ability, which the engine pays.
    Mana,
    /// A6: the source is another seat's permanent.
    Foreign,
}

/// A7: the rank of one loyalty ability (CR 606.2, 606.4, 606.6).
fn loyalty_rank(r: &Row, loyalty: i8) -> i32 {
    if loyalty < 0 && u32::from(loyalty.unsigned_abs()) >= r.loyalty {
        return KILLS_WALKER;
    }
    if loyalty > 0 {
        return PLUS + i32::from(loyalty);
    }
    if loyalty == 0 {
        return ZERO;
    }
    let ultimate = r.facts.abilities[..usize::from(r.facts.n_abilities)]
        .iter()
        .map(|a| a.loyalty)
        .min()
        .unwrap_or(0);
    if loyalty == ultimate {
        ULTIMATE
    } else {
        MINUS + i32::from(loyalty)
    }
}

/// One candidate's verdict, as the rules rank it.
fn verdict(c: &Census, r: &Row, ability: u8, t: &Table) -> Verdict {
    if ability >= r.facts.n_abilities {
        return Verdict::Mana;
    }
    let ab = r.facts.abilities[usize::from(ability)];
    if ab.mana {
        return Verdict::Mana;
    }
    if r.controller != 0 {
        return Verdict::Foreign;
    }
    if ab.attach && c.own.is_empty() {
        return Verdict::AttachEmpty;
    }
    if ab.attach && c.bearer_own(r) {
        return Verdict::AttachSitting;
    }
    if ab.grant && t.granted(r.at, ability, r.keywords) {
        return Verdict::Grant;
    }
    if t.full || t.count(r.at) >= MAX_ACTIVATIONS {
        return Verdict::Budget;
    }
    if r.types & PLANESWALKER != 0 {
        return Verdict::Ranked(loyalty_rank(r, ab.loyalty));
    }
    Verdict::Ranked(ORDINARY - i32::from(ab.cost))
}

/// One listed activation.
#[derive(Clone, Copy)]
struct Candidate {
    index: usize,
    at: u16,
    ability: u8,
}

/// The activation candidates of `p`, in listed order.
fn candidates(v: &SeatView<'_>, p: &Pending<'_>) -> Option<Vec<Candidate>> {
    let o = v.options(p).ok()?;
    let mut list = Vec::new();
    for i in 0..o.len() {
        let a = o.get(i)?;
        if a.class != class::ACTIVATE {
            continue;
        }
        if let Named::Object(at) = a.subject {
            list.push(Candidate {
                index: i,
                at,
                ability: a.ability,
            });
        }
    }
    Some(list)
}

/// What the check expects one ability decision to answer.
struct Want {
    index: usize,
    rule: Rule,
    seen: Vec<Rule>,
    foreign: u32,
    /// The best candidate's source finds no cell in a full table: the pass
    /// answers and nothing more is activated this turn (A5).
    spill: bool,
}

/// The check's answer for the ability stage on `p`.
fn want(v: &SeatView<'_>, p: &Pending<'_>, t: &Table, c: &Census) -> Option<Want> {
    let list = candidates(v, p)?;
    let mut seen = Vec::new();
    let mut foreign = 0;
    let mut best: Option<(i32, usize)> = None;
    let mut ranks: Vec<i32> = Vec::new();
    for k in &list {
        let Some(r) = c.row(k.at) else {
            continue;
        };
        match verdict(c, r, k.ability, t) {
            Verdict::Ranked(rank) => {
                ranks.push(rank);
                if best.is_none_or(|(x, _)| rank > x) {
                    best = Some((rank, k.index));
                }
            }
            Verdict::AttachEmpty => seen.push(Rule::AttachEmpty),
            Verdict::AttachSitting => seen.push(Rule::AttachSitting),
            Verdict::Grant => seen.push(Rule::GrantNoOp),
            Verdict::Budget => seen.push(Rule::Budget),
            Verdict::Foreign => foreign += 1,
            Verdict::Mana => {}
        }
    }
    let Some((best_rank, index)) = best else {
        // A4: nothing ranks, so the pass answers.
        return Some(Want {
            index: first(p, class::PASS)?,
            rule: Rule::Pass,
            seen,
            foreign,
            spill: false,
        });
    };
    // A5: the best candidate's source is not counted and the table holds no
    // cell for it, so the pass answers (the next candidate is not tried) and
    // nothing more is activated this turn.
    let new_source = list
        .iter()
        .find(|k| k.index == index)
        .is_some_and(|k| t.cell(k.at).is_none() && t.used >= SOURCES);
    if new_source {
        seen.push(Rule::Budget);
        return Some(Want {
            index: first(p, class::PASS)?,
            rule: Rule::Pass,
            seen,
            foreign,
            spill: true,
        });
    }
    let ties = ranks.iter().filter(|&&x| x == best_rank).count();
    let loyalty = list
        .iter()
        .find(|k| k.index == index)
        .and_then(|k| c.row(k.at))
        .is_some_and(|r| r.types & PLANESWALKER != 0);
    Some(Want {
        index,
        rule: if loyalty {
            Rule::Loyalty
        } else if ties > 1 {
            Rule::Index
        } else {
            Rule::Cheaper
        },
        seen,
        foreign,
        spill: false,
    })
}

/// The first listed code of class `c`.
fn first(p: &Pending<'_>, c: u8) -> Option<usize> {
    p.codes.iter().position(|&x| class_of(x) == c)
}

/// The code at listing position `i`.
fn code_at(p: &Pending<'_>, i: usize) -> u32 {
    p.codes.get(i).copied().unwrap_or(0)
}

/// Whether the frame's ability stage answers `p`, in the frame's own order
/// (`Hbot::priority`: land, cast, ability, pass).
fn stage_answers(v: &SeatView<'_>, p: &Pending<'_>, no_cast: u32) -> bool {
    if v.stack_len() != 0 || v.active() != 0 || no_cast == v.turn() {
        return false;
    }
    let step = v.step();
    if step != stepid::MAIN1 && step != stepid::MAIN2 {
        return false;
    }
    let Ok(o) = v.options(p) else {
        return false;
    };
    // The land drop: a listed play-land naming a listed object.
    let land = (0..o.len()).any(|i| {
        o.get(i).is_some_and(|a| {
            matches!(decode(code_at(p, i)), Action::PlayLand { .. })
                && matches!(a.subject, Named::Object(_))
        })
    });
    if land {
        return false;
    }
    // The cast: a listed cast naming a listed object.
    let cast = (0..o.len()).any(|i| {
        o.get(i).is_some_and(|a| {
            a.class == class::CAST
                && matches!(a.subject, Named::Object(at)
                    if v.objects().nth(usize::from(at)).is_some())
        })
    });
    if cast {
        return false;
    }
    p.codes.iter().any(|&c| class_of(c) == class::ACTIVATE)
}

/// How many decisions each rule decided.
#[derive(Debug, Default)]
struct Counts {
    attach: u32,
    sitting: u32,
    grant: u32,
    cheaper: u32,
    index: u32,
    pass: u32,
    budget: u32,
    loyalty: u32,
    foreign: u32,
    taken: u32,
    /// Decisions the frame answered with `heuristic-v0` because a board table
    /// filled up (`Board::overflow`).
    skipped: u32,
}

impl Counts {
    fn see(&mut self, r: Rule) {
        match r {
            Rule::AttachEmpty => self.attach += 1,
            Rule::AttachSitting => self.sitting += 1,
            Rule::GrantNoOp => self.grant += 1,
            Rule::Cheaper => self.cheaper += 1,
            Rule::Index => self.index += 1,
            Rule::Pass => self.pass += 1,
            Rule::Budget => self.budget += 1,
            Rule::Loyalty => self.loyalty += 1,
        }
    }

    /// The census as bits, one per rule seen.
    fn bits(&self) -> u32 {
        [
            (Rule::AttachEmpty, 1),
            (Rule::AttachSitting, 2),
            (Rule::GrantNoOp, 4),
            (Rule::Cheaper, 8),
            (Rule::Index, 16),
            (Rule::Pass, 32),
            (Rule::Budget, 64),
            (Rule::Loyalty, 128),
        ]
        .into_iter()
        .map(|(r, bit)| if self.count(r) > 0 { bit } else { 0 })
        .fold(0, |a, b| a | b)
    }

    fn count(&self, r: Rule) -> u32 {
        match r {
            Rule::AttachEmpty => self.attach,
            Rule::AttachSitting => self.sitting,
            Rule::GrantNoOp => self.grant,
            Rule::Cheaper => self.cheaper,
            Rule::Index => self.index,
            Rule::Pass => self.pass,
            Rule::Budget => self.budget,
            Rule::Loyalty => self.loyalty,
        }
    }
}

/// The rule census over seeds 1 to 20.
fn scan() -> Counts {
    let c = link_fixture(FIXED_DECKS);
    let mut counts = Counts::default();
    for seed in 1..=20u64 {
        let mut pols: [gx_policy::Hbot; N] = core::array::from_fn(|_| gx_policy::Hbot::new());
        let mut t = Table::new();
        let mut no_cast = [0u32; N];
        // Every activation each seat made this seed, by (turn, seat, source),
        // so the game itself proves no source passes the budget.
        let mut made: Vec<(u32, u8, u16, u8)> = Vec::new();
        play(&c, seed, true, &mut pols, &mut |v, p, i| {
            let seat = usize::from(v.seat());
            t.turn(v.turn());
            if p.kind == DecisionKind::Choose
                && p.topic == Topic::Mana
                && decode(code_at(p, usize::from(i))) == Action::Abandon
            {
                // CR 601.2h: the frame casts nothing more this turn.
                no_cast[seat] = v.turn();
            }
            if p.kind != DecisionKind::Priority || !stage_answers(v, p, no_cast[seat]) {
                return;
            }
            let census = Census::of(v, p);
            if census.overflow() {
                // The frame's fill overflowed, so `heuristic-v0` answers and
                // the ability stage never runs (`Board::overflow`).
                counts.skipped += 1;
                return;
            }
            let Some(w) = want(v, p, &t, &census) else {
                return;
            };
            if usize::from(i) != w.index {
                // One line per listed candidate, so a mismatch names its facts.
                for k in candidates(v, p).unwrap_or_default() {
                    let r = census.row(k.at);
                    println!(
                        "  listed {} at {} ability {} facts {:?} verdict {:?} count {} own {:?}",
                        k.index,
                        k.at,
                        k.ability,
                        r.map(|r| (r.controller, r.types, r.facts.n_abilities, r.attached)),
                        r.map(|r| match verdict(&census, r, k.ability, &t) {
                            Verdict::Ranked(x) => format!("ranked {x}"),
                            Verdict::AttachEmpty => "attach-empty".into(),
                            Verdict::AttachSitting => "attach-sitting".into(),
                            Verdict::Grant => "grant".into(),
                            Verdict::Budget => "budget".into(),
                            Verdict::Mana => "mana".into(),
                            Verdict::Foreign => "foreign".into(),
                        }),
                        t.count(k.at),
                        census.own,
                    );
                }
                for cell in &t.cells[..t.used] {
                    println!(
                        "  the check's table: source {} count {} ability {}",
                        cell.at, cell.count, cell.ability
                    );
                }
            }
            assert_eq!(
                usize::from(i),
                w.index,
                "seed {seed} seat {seat} turn {}: the rules say {} ({:?}), hbot answered {i}",
                v.turn(),
                w.index,
                w.rule
            );
            counts.see(w.rule);
            for r in &w.seen {
                counts.see(*r);
            }
            counts.foreign += w.foreign;
            if w.spill {
                t.full = true;
            }
            if w.rule == Rule::Pass {
                return;
            }
            let Some(k) = candidates(v, p).and_then(|l| l.into_iter().find(|k| k.index == w.index))
            else {
                return;
            };
            counts.taken += 1;
            match made
                .iter_mut()
                .find(|e| e.0 == v.turn() && e.1 == v.seat() && e.2 == k.at)
            {
                Some(e) => e.3 += 1,
                None => made.push((v.turn(), v.seat(), k.at, 1)),
            }
            let keywords = census.row(k.at).map_or(0, |r| r.keywords);
            t.note(k.at, k.ability, keywords);
        });
        if let Some(e) = made.iter().find(|e| e.3 > MAX_ACTIVATIONS) {
            panic!(
                "seed {seed} seat {} turn {}: source {} activated {} times in one turn",
                e.1, e.0, e.2, e.3
            );
        }
    }
    counts
}

#[test]
fn the_same_seed_gives_the_same_answers_and_nothing_allocates() {
    // `play` arms the allocator around every answer, the ability stage's own
    // included.
    let c = link_fixture(FIXED_DECKS);
    let mut a: [gx_policy::Hbot; N] = core::array::from_fn(|_| gx_policy::Hbot::new());
    let first = play(&c, 5, true, &mut a, &mut |_, _, _| {});
    let again = play(&c, 5, true, &mut a, &mut |_, _, _| {});
    let mut fresh: [gx_policy::Hbot; N] = core::array::from_fn(|_| gx_policy::Hbot::new());
    let other = play(&c, 5, true, &mut fresh, &mut |_, _, _| {});
    assert_eq!(first, again, "reset clears the memory");
    assert_eq!(first, other, "same seed, same answers");
}

#[test]
fn every_ability_rule_holds_on_real_decisions() {
    let c = scan();
    println!(
        "ability rule census over seeds 1-20 (a decline counts each candidate it declined, \
         the rest once per decision): A1 attach-empty {}, A1 attach-sitting {}, \
         A1 grant {}, A2 cheaper {}, A3 index {}, A4 pass {}, A5 budget {}, A7 loyalty {} \
         (bits {:#04x}); {} activations, {} foreign-source candidates, {} decision(s) left \
         to `heuristic-v0` by a full board table",
        c.attach,
        c.sitting,
        c.grant,
        c.cheaper,
        c.index,
        c.pass,
        c.budget,
        c.loyalty,
        c.bits(),
        c.taken,
        c.foreign,
        c.skipped
    );
    assert!(
        c.sitting > 0,
        "A1 never declined an attach already on a creature"
    );
    assert!(
        c.attach == 0,
        "A1's no-carrier shape is reachable: the engine listed an equip with no creature of the \
         seat's to attach to, so the A1 carrier census has to be read as gorge reads it"
    );
    assert!(c.grant > 0, "A1 never declined a redundant keyword grant");
    assert!(c.cheaper > 0, "A2 never ranked a cheaper ability first");
    assert!(c.index > 0, "A3 never broke a tie on the index");
    assert!(c.pass > 0, "A4 never passed with nothing worth taking");
    assert!(c.budget > 0, "A5 never declined a spent source");
    assert!(
        c.foreign == 0,
        "A6 is reachable: {} activation candidate(s) name another seat's permanent, so the \
         turn-skip rider has to be read before this rule can be ported",
        c.foreign
    );
    assert!(
        c.loyalty == 0,
        "A7 is reachable: no compiled card face printed a loyalty ability when this test was \
         written, so the bands are unexercised in play (the unit test covers them)"
    );
    assert!(c.taken > 0, "no activation was ever taken");
}
