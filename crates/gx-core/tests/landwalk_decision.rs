//! Landwalk block-decision pinning tests (CR 702.14c, 509.1b, 613.1f, 702.111b).
//!
//! Pins the exact offered-blocks list for a four-seat combat with two
//! landwalkers of different basic land types and three blockers across:
//! (a) defender controls both matching lands,
//! (b) defender controls no matching land (none, or only another seat's / nonmatching land),
//! (c) defender controls one of the two basic land types,
//! plus layer-6 ability loss (`RemoveAll`, CR 613.1f) and menace+landwalk (CR 702.111b).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::cell::Cell;

use gx_compile::layout::types::{CREATURE, LAND};
use gx_core::act;
use gx_core::control::combat::operand;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::chars::kw;
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const SWAMP_WALKER: u16 = 101;
const MOUNTAIN_WALKER: u16 = 102;
const BEAR: u16 = 103;
const BOG: u16 = 104;
const CRAG: u16 = 105;
const ATOLL: u16 = 106;
const MENACE_WALKER: u16 = 107;

const SUB_ISLAND: u16 = 1;
const SUB_SWAMP: u16 = 2;
const SUB_MOUNTAIN: u16 = 3;

const REMOVE_ALL: u16 = 900;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        match card {
            SWAMP_WALKER => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
                f.keywords = kw::LANDWALK;
                f.landwalk = 1 << 2; // Swamp
            }
            MOUNTAIN_WALKER => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
                f.keywords = kw::LANDWALK;
                f.landwalk = 1 << 3; // Mountain
            }
            BEAR => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
            }
            BOG | CRAG | ATOLL => {
                f.types = LAND;
            }
            MENACE_WALKER => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
                f.keywords = kw::LANDWALK | kw::MENACE;
                f.landwalk = 1 << 2; // Swamp
            }
            _ => return Face::default(),
        }
        f
    }

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        let mut s = [0u16; SUBTYPE_CELLS];
        s[0] = match card {
            BOG => SUB_SWAMP,
            CRAG => SUB_MOUNTAIN,
            ATOLL => SUB_ISLAND,
            _ => 0,
        };
        s
    }

    fn has_landwalk(&self) -> bool {
        true
    }

    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0, SUB_ISLAND, SUB_SWAMP, SUB_MOUNTAIN, 0]
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == REMOVE_ALL && part == 0 {
            Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            })
        } else {
            None
        }
    }
}

static PROG: Cards = Cards;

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
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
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
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 32];
        let n = usize::from(d.count);
        assert!(n <= buf.len());
        let armed = gx_alloc::check::arm();
        for (i, dst) in buf[..n].iter_mut().enumerate() {
            *dst = self.code(d, i as u16);
        }
        assert_eq!(armed.disarm(), 0, "legal::nth allocated");
        buf[..n].to_vec()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    /// Strip all abilities from `o` until end of turn via `CeAdd` (CR 613.1f).
    fn add_effect(&mut self, o: ObjRef, routine: u16, ctl: u8) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free effect record");
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let res = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &payload,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        res.unwrap();
    }

    /// Declares every attacker in `attackers` against `def`, then finishes the
    /// attack declaration and advances to either `DeclareBlockers` or the next
    /// combat step's `Priority` if no blocker can legally block.
    fn attack_all(&mut self, attackers: &[ObjRef], def: u8) -> Outcome {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &att in attackers {
            let want = code(class::ATTACK, operand(att.slot, u32::from(def)));
            let idx = self
                .codes(&d)
                .iter()
                .position(|&c| c == want)
                .expect("expected attack option") as u16;
            let Outcome::Decision(next_d) = self.apply(&d, idx) else {
                panic!("expected next DeclareAttackers decision");
            };
            d = next_d;
        }
        // Finish DeclareAttackers if still posing (e.g., if more attackers existed).
        let o = if d.kind == DecisionKind::DeclareAttackers {
            let done_code = code(class::DONE, 0);
            let idx = self
                .codes(&d)
                .iter()
                .position(|&c| c == done_code)
                .expect("expected DONE") as u16;
            self.apply(&d, idx)
        } else {
            Outcome::Decision(d)
        };
        // Pass priority in DeclareAttackers step until DeclareBlockers or combat damage.
        let armed = gx_alloc::check::arm();
        let o = self.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.rows_in_combat() == 0
        });
        assert_eq!(armed.disarm(), 0);
        o
    }
}

fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

fn block_code(slot: u16, row: u32) -> u32 {
    code(class::BLOCK, operand(slot, row))
}

fn done_code() -> u32 {
    code(class::DONE, 0)
}

/// CR 702.14c, 509.1b (case a): defender controls both a Swamp and a Mountain;
/// neither the swampwalker (row 0) nor the mountainwalker (row 1) can be
/// blocked by any of the three blockers.
#[test]
fn landwalk_defender_holds_matching_lands_offers_no_blocks() {
    let mut w = W::new(11);
    let a = w.active();
    let def = next(a);
    let sw = w.create(SWAMP_WALKER, a);
    let mw = w.create(MOUNTAIN_WALKER, a);
    let _b0 = w.create(BEAR, def);
    let _b1 = w.create(BEAR, def);
    let _b2 = w.create(BEAR, def);
    let _bog = w.create(BOG, def);
    let _crag = w.create(CRAG, def);

    let o = w.attack_all(&[sw, mw], def);
    // With zero legal blocks, DeclareBlockers skips straight through combat damage.
    assert!(
        !matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers),
        "expected no DeclareBlockers decision when both landwalkers are unblockable"
    );
    assert_eq!(w.rows_in_combat(), 0);
    assert_eq!(w.life(def as usize), 16, "both 2/2 landwalkers deal damage");
}

/// CR 702.14c, 509.1b (case a with a third vanilla attacker): defender controls
/// both a Swamp and a Mountain, so only the vanilla attacker (row 2) is offered
/// for the three blockers; rows 0 and 1 are absent.
#[test]
fn landwalk_defender_holds_matching_lands_blocks_only_vanilla() {
    let mut w = W::new(13);
    let a = w.active();
    let def = next(a);
    let sw = w.create(SWAMP_WALKER, a);
    let mw = w.create(MOUNTAIN_WALKER, a);
    let van = w.create(BEAR, a);
    let b0 = w.create(BEAR, def);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let _bog = w.create(BOG, def);
    let _crag = w.create(CRAG, def);

    let Outcome::Decision(d) = w.attack_all(&[sw, mw, van], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(d.seat, def);

    assert_eq!((b0.slot, b1.slot, b2.slot), (503, 504, 505));
    let offered = w.codes(&d);
    assert_eq!(
        offered,
        vec![
            block_code(503, 2),
            block_code(504, 2),
            block_code(505, 2),
            done_code(),
        ]
    );
}

/// CR 702.14c, 509.1b (case b): defender controls no matching land (none, plus
/// a nonmatching Island and another seat's Swamp and Mountain); all three
/// blockers are offered against both landwalkers.
#[test]
fn landwalk_defender_holds_no_matching_land_offers_all_pairs() {
    let mut w = W::new(17);
    let a = w.active();
    let def = next(a);
    let other = (0u8..4).find(|&s| s != a && s != def).unwrap();
    let sw = w.create(SWAMP_WALKER, a);
    let mw = w.create(MOUNTAIN_WALKER, a);
    let b0 = w.create(BEAR, def);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    // Non-matching basic land on defender, matching lands on a third seat.
    let _atoll = w.create(ATOLL, def);
    let _other_bog = w.create(BOG, other);
    let _other_crag = w.create(CRAG, other);

    let Outcome::Decision(d) = w.attack_all(&[sw, mw], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(d.seat, def);

    assert_eq!((b0.slot, b1.slot, b2.slot), (502, 503, 504));
    let offered = w.codes(&d);
    assert_eq!(
        offered,
        vec![
            block_code(502, 0),
            block_code(502, 1),
            block_code(503, 0),
            block_code(503, 1),
            block_code(504, 0),
            block_code(504, 1),
            done_code(),
        ]
    );

    // Applying a block (exercises `block::declare` validation path too).
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(d2) = w.apply(&d, 0) else {
        panic!("expected follow-up DeclareBlockers decision");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(d2.kind, DecisionKind::DeclareBlockers);
    assert_eq!(
        w.codes(&d2),
        vec![
            block_code(503, 0),
            block_code(503, 1),
            block_code(504, 0),
            block_code(504, 1),
            done_code(),
        ]
    );
}

/// CR 702.14c, 509.1b (case c): defender controls only one of the two types
/// (Swamp); the swampwalker (row 0) cannot be blocked while the mountainwalker
/// (row 1) is offered for all three blockers.
#[test]
fn landwalk_defender_holds_one_of_two_types_blocks_only_unmatched() {
    let mut w = W::new(19);
    let a = w.active();
    let def = next(a);
    let sw = w.create(SWAMP_WALKER, a);
    let mw = w.create(MOUNTAIN_WALKER, a);
    let b0 = w.create(BEAR, def);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let _bog = w.create(BOG, def);

    let Outcome::Decision(d) = w.attack_all(&[sw, mw], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(d.seat, def);

    assert_eq!((b0.slot, b1.slot, b2.slot), (502, 503, 504));
    let offered = w.codes(&d);
    assert_eq!(
        offered,
        vec![
            block_code(502, 1),
            block_code(503, 1),
            block_code(504, 1),
            done_code(),
        ]
    );
}

/// CR 702.14c, 613.1f: a landwalker that lost all abilities via layer 6 can be
/// blocked even while the defender controls both matching lands.
#[test]
fn landwalk_lost_all_abilities_allows_blocking() {
    let mut w = W::new(23);
    let a = w.active();
    let def = next(a);
    let sw = w.create(SWAMP_WALKER, a);
    let mw = w.create(MOUNTAIN_WALKER, a);
    let b0 = w.create(BEAR, def);
    let b1 = w.create(BEAR, def);
    let b2 = w.create(BEAR, def);
    let _bog = w.create(BOG, def);
    let _crag = w.create(CRAG, def);

    // Strip all abilities from the swampwalker (row 0) via layer 6 RemoveAll.
    w.add_effect(sw, REMOVE_ALL, a);

    let Outcome::Decision(d) = w.attack_all(&[sw, mw], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    let offered = w.codes(&d);
    assert_eq!(
        offered,
        vec![
            block_code(b0.slot, 0),
            block_code(b1.slot, 0),
            block_code(b2.slot, 0),
            done_code(),
        ]
    );
}

/// CR 702.14c, 702.111b: menace + landwalk checks both menace's second-blocker
/// requirement and the landwalk land mask consistently.
#[test]
fn landwalk_with_menace_respects_defender_lands() {
    let mut w = W::new(29);
    let a = w.active();
    let def = next(a);
    let mw = w.create(MENACE_WALKER, a);
    let b0 = w.create(BEAR, def);
    let b1 = w.create(BEAR, def);

    // Without a Swamp, both blockers can pair up to block the menace swampwalker.
    let Outcome::Decision(d) = w.attack_all(&[mw], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(
        w.codes(&d),
        vec![block_code(b0.slot, 0), block_code(b1.slot, 0), done_code()]
    );

    // With a Swamp, even two blockers cannot block it.
    let mut w2 = W::new(29);
    let a2 = w2.active();
    let def2 = next(a2);
    let mw2 = w2.create(MENACE_WALKER, a2);
    let _b0 = w2.create(BEAR, def2);
    let _b1 = w2.create(BEAR, def2);
    let _bog = w2.create(BOG, def2);
    let o = w2.attack_all(&[mw2], def2);
    assert!(!matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers));
    assert_eq!(w2.life(def2 as usize), 18);
}

struct CountingProg {
    calls: Cell<u32>,
}

impl Program for CountingProg {
    fn face(&self, card: u16, face: u8) -> Face {
        Cards.face(card, face)
    }

    fn subtypes(&self, card: u16, face: u8) -> Subtypes {
        self.calls.set(self.calls.get() + 1);
        Cards.subtypes(card, face)
    }

    fn has_landwalk(&self) -> bool {
        Cards.has_landwalk()
    }

    fn basic_land_subtypes(&self) -> [u16; 5] {
        Cards.basic_land_subtypes()
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        Cards.statics(card, face)
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        Cards.part(routine, part)
    }
}

/// CR 702.14c and `docs/hld/10-combat.md` "Landwalk": when the program has
/// landwalk faces (`has_landwalk() == true`) but no attacker attacking the
/// defending seat has landwalk, enumerating `DeclareBlockers` skips the
/// basic-land subtype scan (`subtypes()` is called 0 times for the defender's
/// lands).
#[test]
fn no_landwalker_attacking_reads_no_land_subtypes() {
    let mut w = W::new(31);
    let a = w.active();
    let def = next(a);
    let van = w.create(BEAR, a);
    let b0 = w.create(BEAR, def);
    let _bog = w.create(BOG, def);
    let _crag = w.create(CRAG, def);

    let Outcome::Decision(d) = w.attack_all(&[van], def) else {
        panic!("expected DeclareBlockers decision");
    };
    assert_eq!(d.kind, DecisionKind::DeclareBlockers);
    assert_eq!(d.seat, def);

    let prog = CountingProg {
        calls: Cell::new(0),
    };
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &prog, &mut *w.x);
    let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    let f = cx.frame(d.frame).unwrap();
    let armed = gx_alloc::check::arm();
    let n = gx_core::legal::fill(&mut cx, f, d.kind) as usize;
    assert_eq!(armed.disarm(), 0, "legal::fill allocated");
    assert_eq!(
        &cx.env.legal[..n],
        &[block_code(b0.slot, 0), done_code()],
        "vanilla attacker is still blockable"
    );
    assert_eq!(
        prog.calls.get(),
        0,
        "DeclareBlockers enumeration read land subtypes despite no landwalk attacker"
    );
}
