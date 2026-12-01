//! Review fixes in replacement and `act` (docs/hld/07-replacement.md
//! "Entry numbering", "Decider", "Damage"; REVIEW-main F2, F7, F21). Every
//! engine call is armed and allocates nothing.

gx_alloc::install!();

use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Env, FrameKind, StoreRng};
use gx_core::replace;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{PullCx, ViewId};
use gx_view::repl_index::{self, stub};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::CREATURE;
/// A creature a layer-2 effect hands to seat 1 (D12, CR 613.1b).
const STOLEN: u16 = 0x0100;
const STATIC: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];

/// Every card is a 1/1 creature. `DIE_TO_EXILE` loses all its abilities
/// in layer 6 (CR 613.1f); `STOLEN` is controlled by seat 1 in layer 2.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            stub::DIE_TO_EXILE | STOLEN => &STATIC,
            _ => &[],
        }
    }
    fn part(&self, _routine: u16, _i: u8) -> Option<Part> {
        None
    }
}

/// `Prog` with the per-card part: the static's routine is the card's.
struct Parts;

impl Program for Parts {
    fn face(&self, card: u16, face: u8) -> Face {
        Prog.face(card, face)
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match card {
            stub::DIE_TO_EXILE => &LOSE,
            STOLEN => &STEAL,
            _ => Prog.statics(card, face),
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let base = Part {
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        match (routine, i) {
            (1, 0) => Some(base),
            (2, 0) => Some(Part {
                layer: layer::L2,
                op: Op::Control,
                arg: 1,
                ..base
            }),
            _ => None,
        }
    }
}

const LOSE: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];
const STEAL: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut t = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
        };
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &Parts, &mut *t.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
        t
    }
    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }
    fn act(&mut self, rows: &[Event]) -> Result<Acted, act::ActError> {
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let armed = gx_alloc::check::arm();
        let r = act::act_observed::<NoJournal, (), St, _>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&Parts, &mut *self.x),
            p,
            &mut NoObserve,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }
    fn cands(&mut self) -> Vec<usize> {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &Parts, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.top().unwrap();
        let mut m = rframe::choices(&mut *self.g, f);
        let mut out = Vec::new();
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            out.push(i);
        }
        out
    }
}

/// F2 (blocker), CR 613.1f, 616.1, D17: a permanent that lost all its
/// abilities offers no replacement; a draw choice between two others is
/// answered, not refused for a numbering mismatch.
#[test]
fn replace_choice_beside_a_permanent_that_lost_all_abilities() {
    let mut t = Game::new();
    t.card(stub::DIE_TO_EXILE, 0, zone::battlefield(4));
    for _ in 0..4 {
        t.card(7, 0, zone::library(0));
    }
    t.card(stub::DRAW_TWO, 0, zone::battlefield(4));
    t.card(stub::DRAW_TO_LIFE, 0, zone::battlefield(4));
    assert!(matches!(
        t.act(&[Event::draw(0, 0, 0)]).unwrap(),
        Acted::Suspended { .. }
    ));
    let c = t.cands();
    assert_eq!(c.len(), 2);
    let armed = gx_alloc::check::arm();
    let r = rframe::answer::<NoJournal, (), St, StoreRng>(
        &mut t.g,
        &mut t.d,
        &mut (),
        &mut Env::new(&mut StoreRng, &Parts, &mut *t.x),
        c[1] as u16,
    );
    assert_eq!(armed.disarm(), 0);
    assert!(r.is_ok(), "the answer was refused: {r:?}");
    assert_eq!(t.g.seats[0].life, 21, "the draw became a life gain");
}

/// F7, CR 616.1, 613.1b, D12: the decider for an object's event is its
/// layer-2 controller.
#[test]
fn replace_decider_is_the_layer_2_controller() {
    let mut t = Game::new();
    let o = t.card(STOLEN, 0, zone::battlefield(4));
    let mv = Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    let mut pcx = PullCx::new(&Parts, &mut *t.x);
    let armed = gx_alloc::check::arm();
    pcx.pull(&*t.g, &mut *t.d, ViewId::Chars).unwrap();
    let who = replace::decider(&mut *t.g, &gx_view::derive::Buffer::view(&*t.d), &mv);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(who, 1);
}

/// F21 (damage half), CR 702.26b: damage to a phased-out creature marks
/// nothing.
#[test]
fn replace_damage_to_a_phased_out_creature_marks_nothing() {
    let mut t = Game::new();
    let o = t.card(7, 1, zone::battlefield(4));
    // `PhaseOut` has no fold yet: the status bit, then a full rebuild.
    t.g.slots[o.slot as usize].status |= zone::status::PHASED_OUT;
    *t.d = Dv::ZERO;
    let dmg = Event::new(K::DamageDealt, 0)
        .with_a(0)
        .with_b(o.to_u32())
        .with_c(2);
    t.act(&[dmg]).unwrap();
    assert_eq!(t.g.slots[o.slot as usize].damage, 0);
}
