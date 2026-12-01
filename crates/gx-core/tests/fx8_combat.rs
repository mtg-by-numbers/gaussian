//! Combat review fixes (docs/hld/10-combat.md; CR 506.4, 506.4c, 509.1b,
//! 509.1c, 702.111b; backlog B14): a menace attacker is never left with one
//! blocker, and an attacked planeswalker has its combatant row, so one that
//! stops being a planeswalker leaves combat and takes no damage. Every engine
//! call runs armed with zero allocations.

#![allow(dead_code)]

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{class, class_of};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const WALKER: u16 = 104;
const MENACER: u16 = 110;
/// An artifact whose static removes the planeswalker type from every
/// permanent (layer 4).
const ERASER: u16 = 120;

/// Invented cards, each a creature with one or two keywords (02 "Keyword bits").
struct Cards;

const ERASE: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            BEAR => (1 << 3, 2, 2, 0),
            MENACER => (1 << 3, 2, 2, kw::MENACE),
            WALKER => (1 << 11, 0, 0, 0),
            ERASER => (1, 0, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: card as u32,
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == ERASER { &ERASE } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 1 && i == 0).then_some(Part {
            layer: layer::L4,
            op: Op::RemoveTypes,
            arg: 1 << 11,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: 1 << 11,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    #[allow(dead_code)]
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    #[allow(dead_code)]
    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        // Set up as if it had been there since its controller's turn began
        // (CR 302.6): a creature that enters mid-turn is summoning sick.
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Logged rows of `kind` since row `from`.
    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }
}

impl W {
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
    }

    /// Passes (entry 0) until a decision of `kind`.
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    /// The decision's legal codes.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }
}

/// The first opponent of `a` in seat order: entry 0's target (targets are
/// offered in ascending seat order).
fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

impl W {
    /// Attack codes offered for `slot` at decision `d`.
    fn attacks_by(&mut self, d: &Decision, slot: u16) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == slot as u32)
            .count()
    }

    /// Declares `o` attacking seat `t` (entry index of that code), then DONE.
    fn attack(&mut self, o: ObjRef, t: u8) -> Outcome {
        let d = self.to(DecisionKind::DeclareAttackers);
        let codes = self.codes(&d);
        let want = codes
            .iter()
            .position(|&c| {
                class_of(c) == class::ATTACK
                    && (c & 0xFF_FFFF) == ((o.slot as u32) << 12 | t as u32)
            })
            .expect("attack offered");
        let o = self.apply(&d, want as u16);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let done = self.codes(&d).len() - 1;
        self.apply(&d, done as u16)
    }

    /// Passes until the combat table is empty again (511.3).
    fn finish(&mut self, o: Outcome) {
        let armed = gx_alloc::check::arm();
        let _ = self.until(o, |w, d| {
            d.kind != DecisionKind::DeclareBlockers && w.rows_in_combat() == 0
        });
        assert_eq!(armed.disarm(), 0);
    }

    /// Passes to the declare blockers decision and blocks with code `i`.
    fn block(&mut self, o: Outcome, i: u16) -> Outcome {
        let o = self.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        self.apply(&d, i)
    }

    fn sick(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }
}

impl W {
    /// Gives `o` `n` loyalty counters (CR 306.5b), so state-based actions keep it.
    fn loyalty(&mut self, o: ObjRef, n: u32) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(gx_view::sba_cand::counter::LOYALTY as u32 | n << 8);
        self.em(ev);
    }

    /// Declares each of `picks` (attacker, target) in turn, then DONE.
    fn attack_all(&mut self, picks: &[(ObjRef, u8)]) -> Outcome {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &(o, t) in picks {
            let want = self
                .codes(&d)
                .iter()
                .position(|&c| {
                    class_of(c) == class::ATTACK
                        && (c & 0xFF_FFFF) == ((o.slot as u32) << 12 | t as u32)
                })
                .expect("attack offered");
            let Outcome::Decision(n) = self.apply(&d, want as u16) else {
                panic!("no decision")
            };
            d = n;
        }
        let done = self.codes(&d).len() - 1;
        self.apply(&d, done as u16)
    }

    /// The `BLOCK` codes of decision `d` as (blocker slot, attacker row).
    fn blocks(&mut self, d: &Decision) -> Vec<(u32, u32)> {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::BLOCK)
            .map(|&c| ((c & 0xFF_FFFF) >> 12, c & 0xFFF))
            .collect()
    }

    fn blockers_decision(&mut self, o: Outcome) -> Decision {
        match self.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) {
            Outcome::Decision(d) => d,
            o => panic!("{o:?}"),
        }
    }
}

/// CR 509.1b, 509.1c, 702.111b: a menace attacker is offered no first block
/// from a seat with one possible blocker for it, while the same creature may
/// still block the other attacker (B-F29). Before the fix the lone creature
/// was offered the menace attacker too.
#[test]
fn a_lone_possible_blocker_is_not_offered_a_menace_attacker() {
    let mut w = W::new(21);
    let a = w.active();
    let def = next(a);
    let menace = w.create(MENACER, a, 0);
    let plain = w.create(BEAR, a, 0);
    let c = w.create(BEAR, def, 0);
    let o = w.attack_all(&[(menace, def), (plain, def)]);
    let armed = gx_alloc::check::arm();
    let d = w.blockers_decision(o);
    assert_eq!(armed.disarm(), 0);
    let blocks = w.blocks(&d);
    assert_eq!(blocks, vec![(c.slot as u32, 1)], "only the plain attacker");
    let codes = w.codes(&d);
    assert_eq!(class_of(codes[codes.len() - 1]), class::DONE);
}

/// CR 702.111b: with two possible blockers, the first block on a menace
/// attacker owes a second on it; only the other creature is offered, and
/// no `DONE` until it blocks (B-F29). The owed branch of `run` is never
/// reached with no option (it is an error there).
#[test]
fn the_first_menace_block_owes_the_second_blocker() {
    let mut w = W::new(22);
    let a = w.active();
    let def = next(a);
    let menace = w.create(MENACER, a, 0);
    let b1 = w.create(BEAR, def, 0);
    let b2 = w.create(BEAR, def, 0);
    let o = w.attack_all(&[(menace, def)]);
    let d = w.blockers_decision(o);
    let first = w.blocks(&d);
    assert_eq!(first, vec![(b1.slot as u32, 0), (b2.slot as u32, 0)]);
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, 0);
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(w.blocks(&d), vec![(b2.slot as u32, 0)]);
    assert!(
        w.codes(&d).iter().all(|&c| class_of(c) == class::BLOCK),
        "no DONE while owed"
    );
    let o = w.apply(&d, 0);
    let from = w.log.n;
    w.finish(o);
    assert_eq!(w.rows(from, K::DeclareBlocker).count(), 0);
}

/// The seat's attacked planeswalker, the attacker's target code and the
/// combat row of the planeswalker.
fn walker_rows(w: &W, walker: ObjRef) -> usize {
    let n = u16::from_le_bytes([w.g.combat[4], w.g.combat[5]]) as usize;
    (0..n)
        .filter(|&i| {
            let c = &w.g.combatants[i];
            c.obj == walker.to_u32() && c.flags & 3 == 3
        })
        .count()
}

/// CR 506.4, 508.1b: attacking a planeswalker writes its `ATTACKED` row;
/// CR 506.4c: if it stops being a planeswalker before damage, the combat
/// check removes it from combat and the unblocked attacker deals no damage to
/// it or to its controller (B-F16 d). Before the fix no row was written, the
/// check never saw the object, and it was dealt damage.
#[test]
fn an_attacked_planeswalker_that_stops_being_one_takes_no_damage() {
    let mut w = W::new(23);
    let a = w.active();
    let def = next(a);
    let bear = w.create(BEAR, a, 0);
    let walker = w.create(WALKER, def, 0);
    w.loyalty(walker, 3);
    let d = w.to(DecisionKind::DeclareAttackers);
    let want = w
        .codes(&d)
        .iter()
        .position(|&c| {
            class_of(c) == class::ATTACK
                && (c & 0xFF_FFFF) >> 12 == bear.slot as u32
                && (c & 0xFFF)
                    == (gx_core::control::combat::TARGET_OBJ + walker.slot as u32) & 0xFFF
        })
        .unwrap_or_else(|| panic!("no walker target: {:x?} {}", w.codes(&d), walker.slot));
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(d) = w.apply(&d, want as u16) else {
        panic!("no decision")
    };
    assert_eq!(armed.disarm(), 0);
    let done = w.codes(&d).len() - 1;
    let o = w.apply(&d, done as u16);
    assert_eq!(walker_rows(&w, walker), 1, "one ATTACKED row");
    let life = w.life(def as usize);
    let from = w.log.n;
    w.create(ERASER, a, 0);
    w.finish(o);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 0, "no damage dealt");
    assert_eq!(w.life(def as usize), life);
    assert!(w.rows(from, K::RemoveFromCombat).count() > 0);
}

/// CR 506.4, 508.1b: while it stays a planeswalker the attacked object is
/// dealt the damage (the row changes nothing else).
#[test]
fn an_attacked_planeswalker_is_still_dealt_damage() {
    let mut w = W::new(24);
    let a = w.active();
    let def = next(a);
    let bear = w.create(BEAR, a, 0);
    let walker = w.create(WALKER, def, 0);
    w.loyalty(walker, 3);
    let d = w.to(DecisionKind::DeclareAttackers);
    let want = w
        .codes(&d)
        .iter()
        .position(|&c| {
            class_of(c) == class::ATTACK
                && (c & 0xFF_FFFF) >> 12 == bear.slot as u32
                && (c & 0xFFF)
                    == (gx_core::control::combat::TARGET_OBJ + walker.slot as u32) & 0xFFF
        })
        .unwrap();
    let Outcome::Decision(d) = w.apply(&d, want as u16) else {
        panic!("no decision")
    };
    let done = w.codes(&d).len() - 1;
    let o = w.apply(&d, done as u16);
    let from = w.log.n;
    w.finish(o);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 1);
    assert_eq!(w.life(def as usize), 20);
}
