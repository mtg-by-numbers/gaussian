//! One exalted or flanking trigger per instance of the keyword (CR 113.2c,
//! 702.83a, 702.25b, 122.1b): the printed one plus each layer-6 grant and each
//! exalted counter that reaches the permanent, replayed in timestamp order so
//! a later "loses all abilities" clears the earlier ones (CR 113.10b, 613.7c).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step, turn};
use gx_core::legal::{class, code};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;

const SQUIRE: u16 = 1; // 2/2 printed exalted
const LANCER: u16 = 2; // 2/2 printed flanking
const BRUTE: u16 = 3; // 4/4 vanilla
const FILLER: u16 = 4;
const GRANT_EXALTED: u16 = 10; // your creatures have exalted
const GRANT_FLANKING: u16 = 11; // your creatures have flanking
const STRIP: u16 = 12; // creatures lose all abilities

const S_EX: [Static; 1] = [Static {
    routine: GRANT_EXALTED,
    parts: 1,
    zones: 0,
}];
const S_FL: [Static; 1] = [Static {
    routine: GRANT_FLANKING,
    parts: 1,
    zones: 0,
}];
const S_STRIP: [Static; 1] = [Static {
    routine: STRIP,
    parts: 1,
    zones: 0,
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            SQUIRE => (CREATURE, 2, 2, kw::EXALTED),
            LANCER => (CREATURE, 2, 2, kw::FLANKING),
            BRUTE => (CREATURE, 4, 4, 0),
            FILLER => (CREATURE, 1, 1, 0),
            _ => (ENCHANTMENT, 0, 0, 0),
        };
        Face {
            name: u32::from(card),
            types,
            power,
            toughness,
            keywords,
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            GRANT_EXALTED => &S_EX,
            GRANT_FLANKING => &S_FL,
            STRIP => &S_STRIP,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (op, arg, ctl) = match (routine, i) {
            (GRANT_EXALTED, 0) => (Op::AddKeywords, kw::EXALTED, Rel::You),
            (GRANT_FLANKING, 0) => (Op::AddKeywords, kw::FLANKING, Rel::You),
            (STRIP, 0) => (Op::RemoveAll, 0, Rel::Any),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L6,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl,
                other: false,
                attached: false,
            },
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
        };
        for s in 0..2 {
            for _ in 0..3 {
                w.put(FILLER, s, zone::library(usize::from(s)));
            }
        }
        w
    }

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let obj = emit::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[usize::from(obj.slot)].status &= !zone::status::SICK;
        obj
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(4))
    }

    /// `n` exalted keyword counters on `obj` (CR 122.1b).
    fn exalted_counters(&mut self, obj: ObjRef, n: u32) {
        let id = u32::from(gx_state::event::counter::KEYWORD_FROM) + kw::EXALTED.trailing_zeros();
        let ev = Event::new(K::AddCounters, 0)
            .with_a(obj.to_u32())
            .with_c(id | n << 8);
        emit::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        match step::<Full, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap()
        {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn start_at(&mut self, st: u8) -> Decision {
        self.g.turn_plan.active = 0;
        self.g.turn_plan.turn_no = 1;
        self.g.turn_plan.cursor = st;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<Full, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        turn::enter(&mut cx, st).unwrap();
        self.step()
    }

    /// Orders any pending triggers (the first legal code each time) until
    /// the next priority.
    fn settle(&mut self, mut d: Decision) -> Decision {
        while d.kind == DecisionKind::TriggerOrder {
            let want = self.codes(&d)[0];
            d = self.act(&d, want);
        }
        d
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..usize::from(d.count))
            .map(|i| {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &Book, &mut *self.x);
                let mut log = ();
                let mut cx = Ctx::<Full, (), St, StoreRng>::new(
                    &mut *self.g,
                    &mut *self.d,
                    &mut log,
                    &mut env,
                );
                let f = cx.frame(d.frame).unwrap();
                gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
            })
            .collect()
    }

    fn act(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let idx = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        match apply::<Full, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut env,
            d.tag,
            idx as u16,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn stats(&mut self, o: ObjRef) -> (i32, i32) {
        chars::pull(&*self.g, &mut *self.d, &Book, &mut *self.x).unwrap();
        let v = Buffer::view(&*self.d);
        let s = usize::from(o.slot);
        (
            chars::power(&v, s).unwrap().into(),
            chars::toughness(&v, s).unwrap().into(),
        )
    }

    /// Attacks alone with `a`; returns the stack depth at the next priority.
    fn attack_alone(&mut self, a: ObjRef) -> (Decision, usize) {
        let d = self.start_at(step_id::BEGIN_COMBAT);
        let d = self.act(&d, code(class::PASS, 0));
        let d = self.act(&d, code(class::PASS, 0));
        assert_eq!(d.kind, DecisionKind::DeclareAttackers);
        let d = self.act(&d, code(class::ATTACK, (u32::from(a.slot) << 12) | 1));
        let d = self.settle(d);
        assert_eq!(d.kind, DecisionKind::Priority);
        let n = self.stack_len();
        (d, n)
    }

    /// Passes to the blockers step, blocks `attacker`'s attack with `b`;
    /// returns the stack depth after the declaration.
    fn attack_and_block(&mut self, a: ObjRef, b: ObjRef) -> (Decision, usize) {
        let (d, _) = self.attack_alone(a);
        let d = self.act(&d, code(class::PASS, 0));
        let d = self.act(&d, code(class::PASS, 0));
        assert_eq!(d.kind, DecisionKind::DeclareBlockers);
        let d = self.act(&d, code(class::BLOCK, u32::from(b.slot) << 12));
        let d = self.settle(d);
        assert_eq!(d.kind, DecisionKind::Priority);
        let n = self.stack_len();
        (d, n)
    }

    /// Each stack object's `stack_source`.
    fn stack_sources(&mut self) -> Vec<u32> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .iter()
            .map(|&s| r.slots[usize::from(s)].stack_source)
            .collect()
    }

    fn resolve_all(&mut self, mut d: Decision) {
        for _ in 0..8 {
            if self.stack_len() == 0 {
                return;
            }
            d = self.act(&d, code(class::PASS, 0));
            let _ = d.kind;
        }
    }
}

/// CR 113.2c, 702.83a: printed plus a granted exalted each trigger.
#[test]
fn printed_plus_granted_exalted_pends_two() {
    let mut w = World::new();
    let sq = w.bf(SQUIRE, 0);
    w.bf(GRANT_EXALTED, 0);
    let (d, n) = w.attack_alone(sq);
    assert_eq!(n, 2, "printed + granted exalted");
    w.resolve_all(d);
    assert_eq!(w.stats(sq), (4, 4));
}

/// No grant anywhere: one trigger per exalted permanent, as before.
#[test]
fn lone_printed_exalted_pends_one() {
    let mut w = World::new();
    let sq = w.bf(SQUIRE, 0);
    let (_, n) = w.attack_alone(sq);
    assert_eq!(n, 1);
}

/// CR 113.10b, 613.7: a later "loses all abilities" clears the earlier grant.
#[test]
fn later_remove_all_clears_exalted() {
    let mut w = World::new();
    let sq = w.bf(SQUIRE, 0);
    w.bf(GRANT_EXALTED, 0);
    w.bf(STRIP, 1);
    let (_, n) = w.attack_alone(sq);
    assert_eq!(n, 0);
}

/// A grant stamped after the removal applies: one trigger.
#[test]
fn grant_after_remove_all_pends_one() {
    let mut w = World::new();
    let sq = w.bf(SQUIRE, 0);
    w.bf(STRIP, 1);
    w.bf(GRANT_EXALTED, 0);
    let (_, n) = w.attack_alone(sq);
    assert_eq!(n, 1);
}

/// CR 122.1b, 113.2c: printed exalted plus one exalted counter.
#[test]
fn printed_plus_exalted_counter_pends_two() {
    let mut w = World::new();
    let sq = w.bf(SQUIRE, 0);
    w.exalted_counters(sq, 1);
    let (d, n) = w.attack_alone(sq);
    assert_eq!(n, 2);
    w.resolve_all(d);
    assert_eq!(w.stats(sq), (4, 4));
}

/// CR 702.25b: printed plus granted flanking, blocked by a non-flanker.
#[test]
fn printed_plus_granted_flanking_pends_two() {
    let mut w = World::new();
    let l = w.bf(LANCER, 0);
    w.bf(GRANT_FLANKING, 0);
    let b = w.bf(BRUTE, 1);
    let (_, n) = w.attack_and_block(l, b);
    assert_eq!(n, 2, "two flanking triggers");
    assert_eq!(w.stats(b), (4, 4), "not yet resolved");
}

/// CR 702.25b: the two triggers resolve to -2/-2.
#[test]
fn two_flanking_instances_give_minus_two() {
    let mut w = World::new();
    let l = w.bf(LANCER, 0);
    w.bf(GRANT_FLANKING, 0);
    let b = w.bf(BRUTE, 1);
    let (d, _) = w.attack_and_block(l, b);
    w.resolve_all(d);
    assert_eq!(w.stats(b), (2, 2));
}

/// CR 702.25a: a blocker that has granted flanking draws no flanking trigger.
#[test]
fn flanking_blocker_draws_no_trigger() {
    let mut w = World::new();
    let l = w.bf(LANCER, 0);
    w.bf(GRANT_FLANKING, 1);
    let b = w.bf(BRUTE, 1);
    let (_, n) = w.attack_and_block(l, b);
    assert_eq!(n, 0);
}

/// No grant: a lone flanker still pends one trigger.
#[test]
fn lone_printed_flanking_pends_one() {
    let mut w = World::new();
    let l = w.bf(LANCER, 0);
    let b = w.bf(BRUTE, 1);
    assert_eq!(w.attack_and_block(l, b).1, 1);
}

/// CR 113.7, 603.3a, 702.83a (#3819): the exalted trigger's source is the
/// permanent with exalted, and it pumps the lone attacker. On `origin/main`
/// its `stack_source` was the attacker.
#[test]
fn exalted_trigger_source_is_the_exalted_permanent() {
    let mut w = World::new();
    let br = w.bf(BRUTE, 0);
    let sq = [w.bf(SQUIRE, 0), w.bf(SQUIRE, 0)];
    // Summoning sick, so the brute is the only creature that can attack.
    for o in sq {
        w.g.slots[usize::from(o.slot)].status |= zone::status::SICK;
    }
    let (d, n) = w.attack_alone(br);
    assert_eq!(n, 2, "one trigger per exalted permanent");
    let mut src = w.stack_sources();
    let mut want = vec![sq[0].to_u32(), sq[1].to_u32()];
    src.sort_unstable();
    want.sort_unstable();
    assert_eq!(src, want);
    w.resolve_all(d);
    assert_eq!(w.stats(br), (6, 6), "the attacker gets +1/+1 twice");
    assert_eq!(w.stats(sq[0]), (2, 2), "the source is unchanged");
}

/// CR 113.7, 603.3a, 702.25a (#3819): the flanking trigger's source is the
/// attacker with flanking, and it shrinks the blocker. On `origin/main` its
/// `stack_source` was the blocker.
#[test]
fn flanking_trigger_source_is_the_flanker() {
    let mut w = World::new();
    let l = w.bf(LANCER, 0);
    let b = w.bf(BRUTE, 1);
    let (d, n) = w.attack_and_block(l, b);
    assert_eq!(n, 1);
    assert_eq!(w.stack_sources(), vec![l.to_u32()]);
    w.resolve_all(d);
    assert_eq!(w.stats(b), (3, 3), "the blocker gets -1/-1");
}
