//! Several prevention shields and several sources of damage at once (CR 615.7,
//! 616.1), against a solver that knows only the rules: every end the engine
//! reaches is one the rules allow, and it reaches all of them.
//!
//! The solver takes the damage as one simultaneous event. A step applies one
//! effect to it: a shield prevents as much of one source's damage as it can, or
//! its player spreads all it has left over the sources it applies to; another
//! effect changes one source's damage. It ends when nothing applies any more.
//! It has no order of rows, no declining and no amounts to list.

gx_alloc::install!();

use std::collections::BTreeSet;

use gx_compile::layout::types::CREATURE;
use gx_core::replace::{self, Chosen, DECLINE, Phase1, ReplError, Rows};
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, emit::shield_flag, facet};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;
use gx_view::derive::{PullCx, ReplBuf};
use gx_view::repl_index::{self, ReplDef, class, filter, flags, routine};

type St = n4::Store;
type Dv = n4::Derived;

/// Sources are cards 1 to 31: the card's bits are its colours, so shield `k`
/// applies to the sources of colour `k`.
const DOUBLER: u16 = 32;
const LESS_ONE: u16 = 33;
/// Colours the two other effects read.
const DOUBLED: u8 = 3;
const LESSENED: u8 = 4;
/// "The next time": a shield for one source (CR 615.8).
const ONCE: u16 = 0;
/// The damaged creature of [`World::warded`], with protection from colour [`COVERED`].
const WARDED: u16 = 34;
const COVERED: u8 = 2;
/// The routine of a shield for damage dealt to anything.
const ANY_DAMAGE: u16 = 16;

struct Book([ReplDef; 1], [ReplDef; 1]);

impl Book {
    fn new() -> Self {
        let def = |r: u16, f: u8, colour: u8| ReplDef {
            kind: K::DamageDealt,
            zq: 0,
            qualifier: 0,
            class: class::OTHER,
            flags: f,
            routine: r,
            affected: filter::YOU,
            source: filter::COLOUR_W + u16::from(colour),
        };
        Self(
            [def(routine::code(routine::MULTIPLY, 2), 0, DOUBLED)],
            [def(
                routine::code(routine::PREVENT, 1),
                flags::PREVENTION,
                LESSENED,
            )],
        )
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            colours: if card < DOUBLER { card as u8 } else { 0 },
            keywords: if card == WARDED { kw::PROTECTION } else { 0 },
            protection: u8::from(card == WARDED) << COVERED,
            power: 2,
            toughness: 2,
            ..Face::default()
        }
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        match card {
            DOUBLER => &self.0,
            LESS_ONE => &self.1,
            _ => &[],
        }
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn has_repl_routines(&self) -> bool {
        true
    }
    /// Shield `k` as an effect made it: damage by a source of colour `k & 7`, and
    /// from 8 on with a gain of life. [`ANY_DAMAGE`] is for all damage dealt to anything.
    fn repl_routine(&self, k: u16) -> Option<ReplDef> {
        if k == ANY_DAMAGE {
            return Some(ReplDef {
                routine: routine::code(routine::SHIELD, 0),
                flags: flags::PREVENTION,
                affected: filter::ANY,
                source: filter::ANY,
                ..self.0[0]
            });
        }
        Some(ReplDef {
            routine: routine::code(
                [routine::SHIELD, routine::SHIELD_GAIN][usize::from(k >> 3)],
                0,
            ),
            flags: flags::PREVENTION,
            affected: filter::SELF,
            source: filter::COLOUR_W + (k & 7),
            ..self.0[0]
        })
    }
}

/// Up to three shields (the amount, or [`ONCE`]) and up to three sources (the
/// damage, and the colours it has). The two other effects are always there and
/// apply to the sources of their colours.
#[derive(Clone, Debug)]
struct Board {
    shields: Vec<u16>,
    sources: Vec<(u32, u8)>,
    /// Bit `k`: the player of shield `k` gains the life it prevents (CR 615.5).
    gains: u8,
}

/// What each shield has left and what each source deals.
type End = (Vec<u16>, Vec<u32>);

// ------------------------------------------------------------------ the rules

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct State {
    left: Vec<Option<u16>>,
    damage: Vec<u32>,
    /// The effects applied to each source's damage (CR 614.5).
    applied: Vec<u8>,
}

fn rules(b: &Board) -> BTreeSet<End> {
    rules_with(b, None)
}

/// [`rules`], with protection from the sources of colour `covered`: one more effect,
/// which prevents all of a source's damage (CR 616.1, 702.16e).
fn rules_with(b: &Board, covered: Option<u8>) -> BTreeSet<End> {
    let start = State {
        // `None`: a "next time" shield not used yet.
        left: b
            .shields
            .iter()
            .map(|&n| (n != ONCE).then_some(n))
            .collect(),
        damage: b.sources.iter().map(|s| s.0).collect(),
        applied: vec![0; b.sources.len()],
    };
    let (mut seen, mut ends, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![start]);
    while let Some(s) = todo.pop() {
        if !seen.insert(s.clone()) {
            continue;
        }
        let mut next = steps(b, &s);
        for (j, source) in b.sources.iter().enumerate() {
            if s.damage[j] != 0 && covered.is_some_and(|c| source.1 & (1 << c) != 0) {
                let mut t = s.clone();
                t.damage[j] = 0;
                next.push(t);
            }
        }
        if next.is_empty() {
            let left = s.left.iter().map(|l| l.unwrap_or(u16::MAX)).collect();
            ends.insert((left, s.damage));
        }
        todo.extend(next);
    }
    ends
}

fn steps(b: &Board, s: &State) -> Vec<State> {
    let mut out = Vec::new();
    let on = |j: usize, k: u8| {
        s.damage[j] != 0 && b.sources[j].1 & (1 << k) != 0 && s.applied[j] & (1 << k) == 0
    };
    let mut change = |j: usize, k: u8, n: u32, left: Option<Option<u16>>| {
        let mut t = s.clone();
        t.damage[j] = n;
        t.applied[j] |= 1 << k;
        if let Some(l) = left {
            t.left[usize::from(k)] = l;
        }
        out.push(t);
    };
    for j in 0..b.sources.len() {
        if on(j, DOUBLED) {
            change(j, DOUBLED, s.damage[j] * 2, None);
        }
        if on(j, LESSENED) {
            change(j, LESSENED, s.damage[j] - 1, None);
        }
        for (k, l) in s.left.iter().enumerate() {
            match l {
                _ if !on(j, k as u8) => {}
                None => change(j, k as u8, 0, Some(Some(0))),
                Some(0) => {}
                Some(l) => {
                    let n = s.damage[j].min(u32::from(*l));
                    change(j, k as u8, s.damage[j] - n, Some(Some(l - n as u16)));
                }
            }
        }
    }
    for (k, l) in s.left.iter().enumerate() {
        let Some(l @ 1..) = *l else { continue };
        let at: Vec<usize> = (0..b.sources.len()).filter(|&j| on(j, k as u8)).collect();
        if at.iter().map(|&j| s.damage[j]).sum::<u32>() >= u32::from(l) {
            spread(s, k, &at, u32::from(l), &mut out);
        }
    }
    out
}

/// Every way to prevent `n` of the damage of `at` with all that shield `k` has.
fn spread(s: &State, k: usize, at: &[usize], n: u32, out: &mut Vec<State>) {
    let Some((&j, rest)) = at.split_first() else {
        if n == 0 {
            let mut t = s.clone();
            t.left[k] = Some(0);
            out.push(t);
        }
        return;
    };
    for a in 0..=n.min(s.damage[j]) {
        let mut t = s.clone();
        t.damage[j] -= a;
        if a != 0 {
            t.applied[j] |= 1 << k;
        }
        spread(&t, k, rest, n - a, out);
    }
}

// ----------------------------------------------------------------- the engine

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

/// The staged rows where the engine stopped.
#[derive(Clone)]
struct Batch(Vec<(Event, repl_index::Bits)>, u8, usize);

impl World {
    fn new(b: &Board) -> (Self, Vec<ObjRef>) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 0,
        };
        w.g.header.seat_fields[0] = 2;
        (w.g.seats[0].life, w.g.seats[1].life) = (99, 99);
        w.put(DOUBLER, 0);
        w.put(LESS_ONE, 0);
        let sources = b.sources.iter().map(|s| w.put(u16::from(s.1), 1)).collect();
        for (row, &n) in b.shields.iter().enumerate() {
            w.g.shields[row] = Shield {
                recipient: 0,
                // Another source each, so that no two are equal.
                source: row as u32 + 900,
                remaining: if n == ONCE { u16::MAX } else { n },
                rider: row as u16 | u16::from(b.gains >> row & 1) << 3,
                flags: shield_flag::BODY | if n == ONCE { shield_flag::ONCE } else { 0 },
                ..Shield::ZERO
            };
            w.g.shields_free[row / 32] &= !(1 << (row % 32));
        }
        EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
        (w, sources)
    }

    /// [`Self::new`] with plain shields that differ in their amount only.
    fn equal(b: &Board) -> (Self, Vec<ObjRef>) {
        let (mut w, sources) = Self::new(b);
        for sh in &mut w.g.shields[..b.shields.len()] {
            *sh = Shield {
                remaining: sh.remaining,
                ..Shield::ZERO
            };
        }
        (w, sources)
    }

    /// [`Self::new`] with the shields on a creature that has protection, and its damage.
    fn warded(b: &Board) -> (Self, Vec<ObjRef>, Batch) {
        let (mut w, sources) = Self::new(b);
        let to = w.put(WARDED, 0).to_u32();
        for sh in &mut w.g.shields[..b.shields.len()] {
            sh.recipient = to;
        }
        EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
        let mut start = batch(b, &sources);
        for (ev, _) in &mut start.0 {
            *ev = ev.with_b(to);
        }
        (w, sources, start)
    }

    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(seat);
        r
    }

    /// Goes on from `from` with an answer: the next stop, `None` when the answer
    /// is refused, or the finished rows.
    fn go(
        &mut self,
        from: &Batch,
        chosen: Option<Chosen>,
    ) -> Option<(Batch, Option<repl_index::Bits>)> {
        let mut ev = [Event::ZERO; replace::MAX_ROWS];
        let mut applied = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows::over(ReplBuf {
            ev: &mut ev,
            applied: &mut applied,
        });
        for (i, (e, a)) in from.0.iter().enumerate() {
            rows.push(*e).unwrap();
            rows.set_applied(i, *a).unwrap();
        }
        rows.result = from.1;
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        let out = replace::phase1(
            &mut *self.g,
            &mut *self.d,
            &mut pcx,
            &mut rows,
            from.2,
            chosen,
        );
        let stop = match out {
            Err(ReplError::NotCandidate(_)) => return None,
            other => other.unwrap(),
        };
        // As a `Replace` frame holds them: no applied set of a row before the open one.
        let open = match stop {
            Phase1::Choose { cursor, .. } => cursor,
            Phase1::Done | Phase1::Ahead { .. } => 0,
        };
        let set = |i| {
            if i < open {
                repl_index::EMPTY
            } else {
                rows.applied_of(i)
            }
        };
        let kept = (0..rows.n).map(|i| (rows.ev[i], set(i))).collect();
        Some(match stop {
            Phase1::Done => (Batch(kept, rows.result, rows.n), None),
            Phase1::Ahead { .. } => panic!("no token is created here"),
            Phase1::Choose { cursor, cand, .. } => (Batch(kept, rows.result, cursor), Some(cand)),
        })
    }
}

/// The damage before any answer.
fn batch(b: &Board, sources: &[ObjRef]) -> Batch {
    let rows = b.sources.iter().zip(sources).map(|(s, o)| {
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(o.to_u32())
            .with_b(0)
            .with_c(s.0);
        (ev, repl_index::EMPTY)
    });
    Batch(rows.collect(), 0, 0)
}

fn engine(b: &Board) -> BTreeSet<End> {
    let (w, sources) = World::new(b);
    let start = batch(b, &sources);
    reached(b, (w, sources, start))
}

fn reached(b: &Board, (mut w, sources, start): (World, Vec<ObjRef>, Batch)) -> BTreeSet<End> {
    let (mut ends, mut seen) = (BTreeSet::new(), BTreeSet::new());
    let mut todo = vec![w.go(&start, None).unwrap()];
    while let Some((at, cand)) = todo.pop() {
        let row = |(e, a): &(Event, repl_index::Bits)| (e.kind, e.a, e.b, e.c(), *a);
        if !seen.insert((at.2, at.0.iter().map(row).collect::<Vec<_>>())) {
            continue;
        }
        let Some(cand) = cand else {
            ends.insert(end(b, &sources, &at));
            continue;
        };
        let mut taken = 0;
        let mut m = cand;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            let i = u16::try_from(i).unwrap();
            let answers = (0..=8).map(|amount| Chosen { entry: i, amount });
            for c in answers.chain([Chosen {
                entry: DECLINE | i,
                amount: 0,
            }]) {
                let next = w.go(&at, Some(c));
                taken += usize::from(next.is_some());
                todo.extend(next);
            }
        }
        assert!(taken != 0, "no answer is accepted: {b:?}");
    }
    ends
}

fn end(b: &Board, sources: &[ObjRef], at: &Batch) -> End {
    let used = |k: usize| {
        let of = |r: &&(Event, _)| r.0.event_kind() == Some(K::ShieldUse) && r.0.c() == k as u32;
        at.0.iter()
            .filter(of)
            .map(|r| r.0.b)
            .fold(None, |n, b| Some(n.unwrap_or(0) + b))
    };
    // CR 615.5: each shield that gives life gives it once, for all it prevented.
    let life = |r: &(Event, _)| (r.0.event_kind() == Some(K::GainLife)).then_some(r.0.b);
    let mut lives: Vec<u32> = at.0.iter().filter_map(life).collect();
    let of = |k: &usize| b.gains >> k & 1 != 0;
    let gave = (0..b.shields.len()).filter(of).filter_map(used);
    let mut due: Vec<u32> = gave.filter(|&n| n != 0).collect();
    lives.sort_unstable();
    due.sort_unstable();
    assert_eq!(lives, due, "{b:?}");
    let left = b.shields.iter().enumerate().map(|(k, &n)| match used(k) {
        None if n == ONCE => u16::MAX,
        Some(_) if n == ONCE => 0,
        u => n - u.unwrap_or(0) as u16,
    });
    let damage = sources.iter().map(|o| {
        let of = |r: &&(Event, _)| r.0.event_kind() == Some(K::DamageDealt) && r.0.a == o.to_u32();
        at.0.iter().filter(of).map(|r| r.0.c()).sum()
    });
    (left.collect(), damage.collect())
}

/// The ends of `engine` the rules don't allow. `kept`: except those where a shield only keeps more
/// than it may, and applies to no damage that is dealt. A shield used in part on damage another
/// shield then prevented is not remembered at a question on a later row.
fn extra<'a>(
    b: &Board,
    (rules, engine): (&'a BTreeSet<End>, &'a BTreeSet<End>),
    kept: bool,
) -> Vec<&'a End> {
    let dealt = |(left, damage): &End| {
        let met = |k: usize| {
            let on = |(s, n): (&(u32, u8), &u32)| *n != 0 && s.1 & (1 << k) != 0;
            left[k] != 0 && b.sources.iter().zip(damage).any(on)
        };
        (0..left.len()).any(met)
    };
    let ends = engine.difference(rules);
    ends.filter(|e| !kept || dealt(e)).collect()
}

fn compare(b: &Board) {
    let (rules, engine) = (rules(b), engine(b));
    let lost: Vec<_> = rules.difference(&engine).collect();
    let extra: Vec<_> = engine.difference(&rules).collect();
    assert!(
        lost.is_empty() && extra.is_empty(),
        "{b:?}\n lost {lost:?}\n extra {extra:?}"
    );
}

/// The `n`-th board of a fixed sequence, over the first `colours` colours.
fn drawn(n: u64, colours: u8, once: bool) -> Board {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5851_F42D_4C95_7F2D;
    let mut next = |below: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) % below
    };
    let shields = (0..1 + next(3))
        .map(|_| {
            if once && next(3) == 0 {
                ONCE
            } else {
                1 + next(3) as u16
            }
        })
        .collect();
    let sources = (0..1 + next(3))
        .map(|_| (1 + next(3) as u32, next(1 << colours) as u8))
        .collect();
    Board {
        shields,
        sources,
        gains: 0,
    }
}

/// Every board of two shields of 1 or 2 and two sources of 1 or 2, each shield
/// for any of the sources.
#[test]
fn two_shields_and_two_sources() {
    for n in 0..256u16 {
        let bit = |i: u16| n >> i & 1;
        compare(&Board {
            shields: vec![1 + bit(0), 1 + bit(1)],
            sources: vec![
                (1 + u32::from(bit(2)), (n >> 4 & 3) as u8),
                (1 + u32::from(bit(3)), (n >> 6 & 3) as u8),
            ],
            gains: 0,
        });
    }
}

#[test]
fn three_shields_and_three_sources() {
    (0..400).for_each(|n| compare(&drawn(n, 3, false)));
}

/// With shields for the next time one source deals damage (CR 615.8).
#[test]
fn shields_for_one_use_beside_shields_of_an_amount() {
    (0..400).for_each(|n| compare(&drawn(n, 3, true)));
}

/// With an effect that doubles and one that prevents 1 on some sources: they
/// apply before or after each shield, as the player chooses (CR 616.1).
#[test]
fn shields_beside_effects_that_change_the_amount() {
    for b in (0..150).map(|n| drawn(n, 5, false)) {
        let (rules, engine) = (rules(&b), engine(&b));
        assert!(rules.is_subset(&engine), "{b:?}");
        let extra = extra(&b, (&rules, &engine), true);
        assert!(extra.is_empty(), "{b:?}\n extra {extra:?}");
    }
}

/// The board of the report: one shield applies to both sources, the other only
/// to the second. Either the first source's damage is prevented and the second's,
/// or the wide shield is used on the second source and the narrow one is left.
#[test]
fn a_shield_that_applies_to_one_source_only() {
    let b = Board {
        shields: vec![1, 1],
        sources: vec![(1, 0b01), (1, 0b11)],
        gains: 0,
    };
    let ends = BTreeSet::from([(vec![0, 0], vec![0, 0]), (vec![0, 1], vec![1, 0])]);
    assert_eq!((rules(&b), engine(&b)), (ends.clone(), ends));
}

/// Thirty sources and one shield for the next time one deals damage: each of
/// them can be the one, so it can be passed over for all but the last.
#[test]
fn a_shield_for_one_of_thirty_sources() {
    let b = Board {
        shields: vec![ONCE],
        sources: vec![(1, 1); 30],
        gains: 0,
    };
    assert_eq!(engine(&b), rules(&b));
    assert_eq!(engine(&b).len(), 30);
}

/// What is asked: nothing where the shields cover all of the damage and it does
/// not matter which does what, a decline only where some damage then stays.
#[test]
fn equal_shields_that_cover_the_damage_ask_nothing() {
    let asked = |shields: Vec<u16>, sources: Vec<(u32, u8)>| {
        let b = Board {
            shields,
            sources,
            gains: 0,
        };
        let (mut w, sources) = World::equal(&b);
        w.go(&batch(&b, &sources), None).unwrap().1.is_some()
    };
    assert!(!asked(vec![1, 1], vec![(1, 1), (1, 1)]));
    assert!(asked(vec![1, 1], vec![(1, 1), (2, 1)]));
    assert!(asked(vec![1, 2], vec![(1, 1), (2, 1)]));
}

/// Shields with a further effect (CR 615.5) are used by the same rule: the life
/// gained stands among the uses and hides none of them.
#[test]
fn shields_that_gain_life() {
    for n in 0..400 {
        let gains = 1 + (n % 7) as u8;
        compare(&Board {
            gains,
            ..drawn(n, 3, false)
        });
    }
    let sources = vec![(2, 0b110), (1, 0b011)];
    let b = Board {
        shields: vec![1, 2, 2],
        sources,
        gains: 0b100,
    };
    compare(&b);
    assert!(!engine(&b).contains(&(vec![0, 1, 1], vec![0, 0])));
}

/// Whether the first of the player's sources asks for an answer, with `far` other
/// creatures that each have a shield of 1 and are dealt 1 damage at the same time.
fn asks(b: &Board, far: u32) -> bool {
    let (mut w, sources) = World::new(b);
    let mut start = batch(b, &sources);
    for k in 0..far {
        let to = w.put(0, 0);
        let row = b.shields.len() + k as usize;
        w.g.shields[row] = Shield {
            recipient: to.to_u32(),
            remaining: 1,
            ..Shield::ZERO
        };
        w.g.shields_free[row / 32] &= !(1 << (row % 32));
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(sources[0].to_u32())
            .with_b(to.to_u32())
            .with_c(1);
        start.0.push((ev, repl_index::EMPTY));
    }
    EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
    let (at, cand) = w.go(&start, None).unwrap();
    at.2 == 0 && cand.is_some()
}

/// Shields of other creatures damaged at the same time have no part in the choice,
/// however many there are (a game holds 40 shields).
#[test]
fn shields_that_are_not_linked_are_left_out() {
    let b = Board {
        shields: vec![1],
        sources: vec![(1, 1), (1, 1)],
        gains: 0,
    };
    assert!([0, 15, 16, 31, 32, 39].iter().all(|&far| asks(&b, far)));
}

/// Up to 32 kinds of later damage are weighed. Past that nothing is passed over:
/// the shield that applies does so for all it can, unasked. Here each source is a
/// kind of its own, up to the number of "next time" shields that apply to it.
#[test]
fn more_kinds_of_damage_than_are_weighed() {
    let board = |kinds: usize| Board {
        shields: vec![ONCE; 5],
        sources: [(1, 1)]
            .into_iter()
            .chain(
                (1..32u8)
                    .rev()
                    .flat_map(|m| (0..m.count_ones()).map(move |_| (1, m)))
                    .take(kinds),
            )
            .collect(),
        gains: 0,
    };
    assert!(asks(&board(32), 0));
    assert!(!asks(&board(33), 0));
}

/// Two sources each deal 1 damage to the same creatures, each with a shield of 1, and one more
/// shield of 1 is for any of them. For the first damage each of its two shields can be used or
/// passed over, however many creatures there are: damage to one creature is one kind, whichever
/// source deals it (a game holds 40 shields).
#[test]
fn two_sources_that_damage_the_same_creatures() {
    for creatures in [2, 15, 16, 17, 31] {
        let b = Board {
            shields: vec![1],
            sources: vec![(1, 0), (1, 0)],
            gains: 0,
        };
        let (mut w, sources) = World::new(&b);
        w.g.shields[0].rider = ANY_DAMAGE;
        let to: Vec<_> = (0..creatures).map(|_| w.put(0, 0).to_u32()).collect();
        for (row, &recipient) in to.iter().enumerate().map(|(k, o)| (k + 1, o)) {
            w.g.shields[row] = Shield {
                recipient,
                remaining: 1,
                ..Shield::ZERO
            };
            w.g.shields_free[row / 32] &= !(1 << (row % 32));
        }
        EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
        let mut start = Batch(Vec::new(), 0, 0);
        for s in &sources {
            for &o in &to {
                let ev = Event::new(K::DamageDealt, 0)
                    .with_a(s.to_u32())
                    .with_b(o)
                    .with_c(1);
                start.0.push((ev, repl_index::EMPTY));
            }
        }
        let (at, cand) = w.go(&start, None).unwrap();
        let cand = cand.expect("a choice");
        assert_eq!((at.2, repl_index::count(&cand)), (0, 2), "{creatures}");
        let mut m = cand;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            for (entry, amount) in [(i as u16, 1), (DECLINE | i as u16, 0)] {
                let answer = Chosen { entry, amount };
                assert!(w.go(&at, Some(answer)).is_some(), "{creatures}: {entry}");
            }
        }
    }
}

/// Shields beside protection: no other end than the rules allow, also at a question that is
/// asked after damage a shield was passed over for (CR 615.7, 616.1, 702.16e).
#[test]
fn shields_beside_protection() {
    for n in 0..600 {
        let b = Board {
            gains: (n % 8) as u8,
            ..drawn(n, 3, n % 2 == 0)
        };
        let rules = rules_with(&b, Some(COVERED));
        let engine = reached(&b, World::warded(&b));
        let extra = extra(&b, (&rules, &engine), b.shields.len() > 1);
        assert!(extra.is_empty(), "{b:?}\n extra {extra:?}");
        // One shield that does something with the damage: every end the rules allow is reached.
        if b.shields.len() == 1 && b.gains & 1 != 0 {
            assert_eq!(rules, engine, "{b:?}");
        }
    }
}

/// A shield for 3 that gains life, 2 damage that protection covers and 2 that it does not:
/// the shield prevents 2, 1 or none of the covered damage (CR 615.7, 616.1).
#[test]
fn a_shield_is_split_beside_protection() {
    let b = Board {
        shields: vec![3],
        sources: vec![(2, 0b101), (2, 0b001)],
        gains: 1,
    };
    let ends = BTreeSet::from([
        (vec![0], vec![0, 1]),
        (vec![0], vec![0, 0]),
        (vec![1], vec![0, 0]),
    ]);
    assert_eq!(rules_with(&b, Some(COVERED)), ends);
    assert_eq!(reached(&b, World::warded(&b)), ends);
    // 0 is all it can, as it was before the parts were listed.
    let (mut w, sources, start) = World::warded(&b);
    let (at, cand) = w.go(&start, None).unwrap();
    let all = Chosen {
        entry: repl_index::first(&cand.unwrap()).unwrap() as u16,
        amount: 0,
    };
    let (done, _) = w.go(&at, Some(all)).unwrap();
    assert_eq!(end(&b, &sources, &done), (vec![0], vec![0, 1]));
    // Without a further effect a part changes nothing, and is no answer.
    let plain = Board { gains: 0, ..b };
    let (mut w, _, start) = World::warded(&plain);
    let (at, _) = w.go(&start, None).unwrap();
    assert!(w.go(&at, Some(Chosen { amount: 1, ..all })).is_none());
    assert!(w.go(&at, Some(all)).is_some());
}

/// A shield that moves the next 3 damage to its controller (CR 614.9) is split in the same way:
/// 1 of the damage that protection covers and both of the other are moved.
#[test]
fn a_redirect_is_split_beside_protection() {
    let b = Board {
        shields: vec![3],
        sources: vec![(2, 0b101), (2, 0b001)],
        gains: 0,
    };
    let (mut w, _, start) = World::warded(&b);
    let to = w.g.shields[0].recipient;
    w.g.shields[0] = Shield {
        recipient: to,
        remaining: 3,
        rider: repl_index::permanent::damage_to(repl_index::permanent::DAMAGE_TO_CONTROLLER),
        ..Shield::ZERO
    };
    EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
    let (at, cand) = w.go(&start, None).unwrap();
    let part = Chosen {
        entry: repl_index::first(&cand.unwrap()).unwrap() as u16,
        amount: 1,
    };
    let (done, more) = w.go(&at, Some(part)).unwrap();
    assert!(more.is_none());
    let dealt = |to: u32| {
        let of = |r: &&(Event, _)| r.0.event_kind() == Some(K::DamageDealt) && r.0.b == to;
        done.0.iter().filter(of).map(|r| r.0.c()).sum::<u32>()
    };
    assert_eq!((dealt(to), dealt(0)), (0, 3));
}

/// A shield that moves the next `n` damage to the creature it is on, 2 damage protection does not
/// cover and 2 that it does. Moved damage has met the shield (CR 614.5) and holds nothing against it:
/// the shield may be passed over for the other 2. Damage it left where it was does (CR 615.7).
#[test]
fn moved_damage_does_not_hold_the_shield_to_more() {
    for (n, amount, passes) in [(4, 0, true), (3, 1, false)] {
        let b = Board {
            shields: vec![n],
            sources: vec![(2, 0b001), (2, 0b101)],
            gains: 0,
        };
        let (mut w, _, start) = World::warded(&b);
        let to = w.g.shields[0].recipient;
        w.g.shields[0] = Shield {
            recipient: to,
            source: to,
            remaining: n,
            rider: repl_index::permanent::damage_to(repl_index::permanent::DAMAGE_TO_SOURCE),
            ..Shield::ZERO
        };
        EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
        let (mut at, mut cand) = w.go(&start, None).unwrap();
        let entry = repl_index::first(&cand.unwrap()).unwrap() as u16;
        if at.2 == 0 {
            (at, cand) = w.go(&at, Some(Chosen { entry, amount })).unwrap();
        }
        assert!(cand.is_some() && at.2 != 0, "{n}: the covered damage is asked about");
        let pass = Chosen {
            entry: DECLINE | entry,
            amount: 0,
        };
        assert_eq!(w.go(&at, Some(pass)).is_some(), passes, "{n}");
        assert!(w.go(&at, Some(Chosen { entry, amount: 0 })).is_some(), "{n}");
    }
}

/// A shield for 3 that gains life, used on two sources: one gain of 3 behind the damage (CR 615.5).
/// A batch saved by a build that staged the life of the first source at once has it before the open
/// row; the rest is then a gain of its own, and none is lost.
#[test]
fn the_life_of_one_shield_is_one_gain() {
    let b = Board {
        shields: vec![3],
        sources: vec![(2, 0b001), (2, 0b001)],
        gains: 1,
    };
    let (mut w, sources) = World::new(&b);
    let (at, cand) = w.go(&batch(&b, &sources), None).unwrap();
    let entry = repl_index::first(&cand.unwrap()).unwrap() as u16;
    let both = Chosen { entry, amount: 2 };
    let gains = |of: &Batch| -> Vec<u32> {
        let rows = of.0.iter().map(|r| r.0);
        let life = rows.filter(|r| r.event_kind() == Some(K::GainLife));
        life.map(|r| r.b).collect()
    };
    let (done, more) = w.go(&at, Some(both)).unwrap();
    assert!(more.is_none());
    assert_eq!(gains(&done), [3]);
    // The same batch with the first source done and its life staged behind the use.
    let ev = |i: usize| at.0[i].0;
    let used = Event::new(K::ShieldUse, 0).with_a(ev(0).a).with_b(2);
    let life = Event::gain_life(0, 0, 2, 0);
    let rows = [used, life, ev(1)].map(|e| (e, repl_index::EMPTY)).to_vec();
    let (done, more) = w.go(&Batch(rows, at.1, 2), None).unwrap();
    assert!(more.is_none());
    assert_eq!(gains(&done), [2, 1]);
}
