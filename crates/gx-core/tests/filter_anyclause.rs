//! A target filter that is a union of clauses with one signature ("a Plains
//! or an Island you control", CR 115.1, 109.5) lists a candidate that fits
//! any clause and no other, at four seats. Invented cards; every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::{Atom, Clause, Filter, SUBTYPE_CELLS, Subtypes, atom, cmp, patch};
use gx_prog::spell::Target;
use gx_state::event::{Event, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::LAND;
const PLAINS_LAND: u16 = 101;
const ISLAND_LAND: u16 = 102;
const SWAMP_LAND: u16 = 103;
const PLAINS: u16 = 1;
const ISLAND: u16 = 2;
const SWAMP: u16 = 3;

/// Three invented lands, each with one subtype.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: LAND,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        let mut s = [0; SUBTYPE_CELLS];
        s[0] = match card {
            PLAINS_LAND => PLAINS,
            ISLAND_LAND => ISLAND,
            SWAMP_LAND => SWAMP,
            _ => 0,
        };
        s
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _i: u8) -> Option<Part> {
        None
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
        let deck: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let decks: [&[u16]; 4] = [&deck; 4];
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
        let mut o = w.step();
        for _ in 0..200 {
            match o {
                Outcome::Decision(d) if d.kind != DecisionKind::Priority => o = w.apply(&d),
                _ => break,
            }
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &gx_core::control::Decision) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            0,
        )
        .unwrap()
    }

    /// Puts `card` on the battlefield, owned and controlled by `seat`.
    fn create(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(seat);
        r
    }

    fn legal(&mut self, spec: &Target, o: ObjRef, by: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        gx_core::target::legal(&mut cx, spec, o.to_u32(), (by, 0), 0).unwrap()
    }
}

/// "Target Plains or Island you control": two clauses of one signature.
fn spec() -> Target {
    let clause = Clause {
        mask: 0xffff,
        want: u128::from(LAND),
        patch: patch::CTRL_EQ,
    };
    let is = |id: u16, clauses: u8| Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id as i16,
        clauses,
    };
    let mut f = Filter::ANY;
    f.clauses[0] = clause;
    f.clauses[1] = clause;
    f.n = 2;
    f.atoms[0] = is(PLAINS, 0b01);
    f.atoms[1] = is(ISLAND, 0b10);
    f.atoms_n = 2;
    Target {
        zones: 1 << 2,
        types: LAND,
        players: false,
        filter: f.with_reads(),
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    }
}

#[test]
fn a_union_of_clauses_lists_each_clauses_candidates() {
    let mut w = W::new(11);
    let plains = w.create(PLAINS_LAND, 0);
    let island = w.create(ISLAND_LAND, 0);
    let swamp = w.create(SWAMP_LAND, 0);
    let theirs = w.create(ISLAND_LAND, 2);
    let spec = spec();
    let armed = gx_alloc::check::arm();
    assert!(w.legal(&spec, plains, 0), "the first clause's subtype");
    assert!(w.legal(&spec, island, 0), "the second clause's subtype");
    assert!(!w.legal(&spec, swamp, 0), "a third type is no candidate");
    assert!(!w.legal(&spec, theirs, 0), "you control binds both clauses");
    assert_eq!(armed.disarm(), 0);
}
